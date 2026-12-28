//! The ID token's checks: RS256 signature against OpenAI's published keys (JWKS), issuer, audience
//! (the issued client id), expiry and the attempt's nonce.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use serde_json::Value;

use crate::http::Http;
use crate::{Endpoints, Error};

/// Seconds of clock difference allowed on the expiry.
const LEEWAY: u64 = 120;

/// The identity an ID token proves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Claims {
    pub subject: String,
    pub email: String,
}

fn bad(m: &str) -> Error {
    Error::IdToken(m.into())
}

fn part(p: &str) -> Result<Vec<u8>, Error> {
    URL_SAFE_NO_PAD.decode(p.trim_end_matches('=')).map_err(|_| bad("it isn't valid base64url"))
}

fn json_part(p: &str) -> Result<Value, Error> {
    serde_json::from_slice(&part(p)?).map_err(|_| bad("it isn't valid JSON"))
}

/// The key in `jwks` (`{"keys": [...]}`) for `kid` (or the only RSA key when the token names none).
fn key<'a>(jwks: &'a Value, kid: Option<&str>) -> Result<&'a Value, Error> {
    let keys: Vec<&Value> =
        jwks.get("keys").and_then(Value::as_array).into_iter().flatten().filter(|k| k.get("kty").and_then(Value::as_str) == Some("RSA")).collect();
    match kid {
        Some(kid) => keys.into_iter().find(|k| k.get("kid").and_then(Value::as_str) == Some(kid)).ok_or_else(|| bad("its signing key is unknown")),
        None if keys.len() == 1 => Ok(keys[0]),
        None => Err(bad("it names no signing key")),
    }
}

/// Checks `token` and returns the identity it proves.
pub fn validate(token: &str, jwks: &Value, issuer: &str, client_id: &str, nonce: &str, now: u64) -> Result<Claims, Error> {
    let mut parts = token.split('.');
    let (Some(h), Some(c), Some(s), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return Err(bad("it isn't a signed token"));
    };
    let header = json_part(h)?;
    if header.get("alg").and_then(Value::as_str) != Some("RS256") {
        return Err(bad("it isn't signed with RS256"));
    }
    let k = key(jwks, header.get("kid").and_then(Value::as_str))?;
    let n = part(k.get("n").and_then(Value::as_str).unwrap_or_default())?;
    let e = part(k.get("e").and_then(Value::as_str).unwrap_or_default())?;
    let signing_input = &token[..h.len() + 1 + c.len()];
    RsaPublicKeyComponents { n: &n, e: &e }
        .verify(&RSA_PKCS1_2048_8192_SHA256, signing_input.as_bytes(), &part(s)?)
        .map_err(|_| bad("its signature is wrong"))?;
    let claims = json_part(c)?;
    let str_claim = |k: &str| claims.get(k).and_then(Value::as_str).unwrap_or_default();
    if str_claim("iss").trim_end_matches('/') != issuer.trim_end_matches('/') {
        return Err(bad("it comes from another issuer"));
    }
    let aud_ok = match claims.get("aud") {
        Some(Value::String(a)) => a == client_id,
        Some(Value::Array(a)) => a.iter().any(|x| x.as_str() == Some(client_id)),
        _ => false,
    };
    if !aud_ok {
        return Err(bad("it is for another app"));
    }
    match claims.get("exp").and_then(Value::as_u64) {
        Some(exp) if exp + LEEWAY > now => {}
        _ => return Err(bad("it has expired")),
    }
    if nonce.is_empty() || str_claim("nonce") != nonce {
        return Err(bad("it is for another sign-in attempt"));
    }
    let subject = str_claim("sub");
    if subject.is_empty() {
        return Err(bad("it names no account"));
    }
    Ok(Claims { subject: subject.into(), email: str_claim("email").into() })
}

/// OpenAI's published keys.
pub(crate) fn fetch_jwks(http: &Http, endpoints: &Endpoints) -> Result<Value, Error> {
    let a = http.get(&endpoints.jwks, None)?;
    if !a.ok() {
        return Err(Error::TemporarilyUnavailable);
    }
    Ok(a.json())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{KeyPair, RSA_PKCS1_SHA256, RsaKeyPair};
    use serde_json::json;

    /// A throwaway RSA key made for these tests only (see README.md, Tests); it signs nothing real.
    const TEST_KEY: &[u8] = include_bytes!("../testdata/test-only-rsa-2048.pk8");

    fn pair() -> RsaKeyPair {
        RsaKeyPair::from_pkcs8(TEST_KEY).unwrap()
    }

    /// The test key as a JWKS with `kid`.
    pub fn jwks(kid: &str) -> Value {
        let p = pair();
        let c: RsaPublicKeyComponents<Vec<u8>> = p.public_key().into();
        json!({"keys": [{"kty": "RSA", "kid": kid, "alg": "RS256", "use": "sig", "n": URL_SAFE_NO_PAD.encode(&c.n), "e": URL_SAFE_NO_PAD.encode(&c.e)}]})
    }

    /// `claims` signed with the test key under `kid`.
    pub fn sign(kid: &str, claims: &Value) -> String {
        let h = URL_SAFE_NO_PAD.encode(json!({"alg": "RS256", "typ": "JWT", "kid": kid}).to_string());
        let c = URL_SAFE_NO_PAD.encode(claims.to_string());
        let input = format!("{h}.{c}");
        let p = pair();
        let mut sig = vec![0u8; p.public().modulus_len()];
        p.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), input.as_bytes(), &mut sig).unwrap();
        format!("{input}.{}", URL_SAFE_NO_PAD.encode(sig))
    }

    fn claims(now: u64) -> Value {
        json!({"iss": "https://auth.openai.com", "aud": "oaiapp_1", "exp": now + 3600, "iat": now, "nonce": "n1", "sub": "user-1", "email": "a@b.example"})
    }

    #[test]
    fn a_good_token_gives_its_identity() {
        let now = 1_800_000_000;
        let t = sign("k1", &claims(now));
        let c = validate(&t, &jwks("k1"), crate::ISSUER, "oaiapp_1", "n1", now).unwrap();
        assert_eq!(c, Claims { subject: "user-1".into(), email: "a@b.example".into() });
    }

    #[test]
    fn each_failed_check_refuses_the_token() {
        let now = 1_800_000_000;
        let keys = jwks("k1");
        let t = sign("k1", &claims(now));
        assert!(validate(&t, &keys, crate::ISSUER, "oaiapp_2", "n1", now).is_err(), "audience");
        assert!(validate(&t, &keys, crate::ISSUER, "oaiapp_1", "n2", now).is_err(), "nonce");
        assert!(validate(&t, &keys, "https://evil.example", "oaiapp_1", "n1", now).is_err(), "issuer");
        assert!(validate(&t, &keys, crate::ISSUER, "oaiapp_1", "n1", now + 7200).is_err(), "expiry");
        assert!(validate(&t, &jwks("k2"), crate::ISSUER, "oaiapp_1", "n1", now).is_err(), "unknown key");
        // A changed payload breaks the signature.
        let mut c = claims(now);
        c["sub"] = json!("someone-else");
        let forged = format!("{}.{}.{}", t.split('.').next().unwrap(), URL_SAFE_NO_PAD.encode(c.to_string()), t.split('.').nth(2).unwrap());
        assert_eq!(validate(&forged, &keys, crate::ISSUER, "oaiapp_1", "n1", now), Err(bad("its signature is wrong")));
        // An unsigned token.
        let none = format!("{}.{}.", URL_SAFE_NO_PAD.encode(r#"{"alg":"none"}"#), URL_SAFE_NO_PAD.encode(claims(now).to_string()));
        assert!(validate(&none, &keys, crate::ISSUER, "oaiapp_1", "n1", now).is_err());
    }

    #[test]
    fn an_audience_list_may_hold_the_client() {
        let now = 1_800_000_000;
        let mut c = claims(now);
        c["aud"] = json!(["other", "oaiapp_1"]);
        assert!(validate(&sign("k1", &c), &jwks("k1"), crate::ISSUER, "oaiapp_1", "n1", now).is_ok());
    }
}
