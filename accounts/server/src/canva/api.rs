//! Canva's Connect API over HTTPS (reqwest with rustls), as its documentation describes it
//! (`docs/canva.md` lists the pages): the OAuth token endpoint (authorization code with PKCE,
//! refresh, revoke) with the client credentials in a Basic header, and the REST calls with the
//! person's bearer token. Nothing here logs a token, a file or a design's content.

use std::time::Duration;

use axum::body::Bytes;
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Canva's REST API (`https://api.canva.com/rest/v1`).
pub const API_URL: &str = "https://api.canva.com/rest/v1";
/// Where people sign in to Canva and allow the integration.
pub const AUTHORIZE_URL: &str = "https://www.canva.com/api/oauth/authorize";
/// How long one call may take (uploads of large files included).
pub const TIMEOUT: Duration = Duration::from_secs(240);
/// The largest JSON answer read from Canva.
const MAX_ANSWER: usize = 4 * 1024 * 1024;
/// The longest Canva message passed on.
const MAX_MESSAGE_CHARS: usize = 300;

/// Why a call to Canva didn't work. Messages are safe to show and to log: no token.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// The access token is no longer accepted (401).
    Unauthorized,
    /// Canva's rate limit (429), with its `Retry-After` in seconds when it sent one.
    RateLimited(Option<u64>, String),
    /// Canva answered with another error: its HTTP status, `code` and `message`.
    Refused(u16, String, String),
    /// Canva couldn't be reached, or answered with something that isn't its API's JSON.
    Unreachable(String),
}

/// The tokens the token endpoint answers with.
#[derive(Debug)]
pub struct Tokens {
    pub access: String,
    pub refresh: String,
    /// Seconds the access token lasts.
    pub expires_in: i64,
    pub scope: String,
}

/// A PKCE pair: the verifier (kept by the server) and its S256 challenge (sent to Canva).
pub fn pkce_pair() -> Result<(String, String), String> {
    // 48 random bytes are 64 characters of base64url: inside Canva's 43 to 128, all allowed.
    let mut raw = [0u8; 48];
    getrandom::fill(&mut raw).map_err(|e| format!("no random numbers: {e}"))?;
    let verifier = URL_SAFE_NO_PAD.encode(raw);
    Ok((verifier.clone(), challenge(&verifier)))
}

/// The S256 challenge of `verifier`: SHA-256, base64url without padding.
pub fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// A random `state` for the authorization request.
pub fn random_state() -> Result<String, String> {
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).map_err(|e| format!("no random numbers: {e}"))?;
    Ok(URL_SAFE_NO_PAD.encode(raw))
}

/// What a REST call sends.
#[derive(Clone, Debug)]
pub enum Body {
    None,
    Json(Value),
    /// A file: its bytes and its metadata header (`Import-Metadata`, `Asset-Upload-Metadata`).
    File {
        bytes: Bytes,
        header: &'static str,
        metadata: Value,
    },
}

/// One REST call: the method, the path under the API's address and the query.
#[derive(Clone, Debug)]
pub struct Call {
    pub method: reqwest::Method,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub body: Body,
}

impl Call {
    pub fn get(path: impl Into<String>) -> Call {
        Call { method: reqwest::Method::GET, path: path.into(), query: Vec::new(), body: Body::None }
    }

    pub fn post(path: impl Into<String>, body: Body) -> Call {
        Call { method: reqwest::Method::POST, path: path.into(), query: Vec::new(), body }
    }
}

/// Canva's API: the HTTP client, the addresses and the integration's credentials.
pub struct Api<'a> {
    pub http: &'a reqwest::Client,
    pub api_url: &'a str,
    pub client_id: &'a str,
    pub client_secret: &'a str,
}

/// `message` cut to a sensible length, without anything that looks like a bearer token.
pub fn clean(message: &str) -> String {
    let cut: String = message.chars().take(MAX_MESSAGE_CHARS).collect();
    cut.split(' ')
        .map(|w| if w.len() > 60 && w.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')) { "[…]" } else { w })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The HTTP client for Canva.
pub fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        .connect_timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("turaoffice-server")
        .build()
        .map_err(|e| format!("the HTTP client for Canva can't be set up: {e}"))
}

async fn read_json(r: reqwest::Response) -> Result<(u16, Option<u64>, Value), Failure> {
    let status = r.status().as_u16();
    let retry = r.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok());
    let mut r = r;
    let mut body = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|e| Failure::Unreachable(format!("Canva's answer broke off: {}", clean(&e.to_string()))))? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_ANSWER {
            return Err(Failure::Unreachable("Canva's answer is too large.".into()));
        }
    }
    let v = if body.is_empty() { Value::Object(Default::default()) } else { serde_json::from_slice(&body).unwrap_or(Value::Null) };
    Ok((status, retry, v))
}

/// The answer as success or [`Failure`].
fn judge(status: u16, retry: Option<u64>, v: Value) -> Result<Value, Failure> {
    if (200..300).contains(&status) {
        return if v.is_null() { Err(Failure::Unreachable("Canva answered with something that isn't JSON.".into())) } else { Ok(v) };
    }
    let code = v["code"].as_str().or_else(|| v["error"].as_str()).unwrap_or("error").to_string();
    let message = clean(v["message"].as_str().or_else(|| v["error_description"].as_str()).unwrap_or(""));
    match status {
        401 => Err(Failure::Unauthorized),
        429 => Err(Failure::RateLimited(retry, message)),
        _ => Err(Failure::Refused(status, code, message)),
    }
}

fn unreachable(e: &reqwest::Error) -> Failure {
    let what = if e.is_timeout() { "Canva took too long to answer." } else { "Canva can't be reached." };
    Failure::Unreachable(what.to_string())
}

impl Api<'_> {
    fn basic(&self) -> String {
        format!("Basic {}", STANDARD.encode(format!("{}:{}", self.client_id, self.client_secret)))
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.api_url.trim_end_matches('/'))
    }

    async fn token_call(&self, form: &[(&str, &str)]) -> Result<Tokens, Failure> {
        let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(form).finish();
        let r = self
            .http
            .post(self.url("/oauth/token"))
            .header(reqwest::header::AUTHORIZATION, self.basic())
            .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
            .map_err(|e| unreachable(&e))?;
        let (status, retry, v) = read_json(r).await?;
        let v = judge(status, retry, v)?;
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        let t =
            Tokens { access: s("access_token"), refresh: s("refresh_token"), expires_in: v["expires_in"].as_i64().unwrap_or(0), scope: s("scope") };
        if t.access.is_empty() || t.refresh.is_empty() {
            return Err(Failure::Unreachable("Canva's token answer has no tokens.".into()));
        }
        Ok(t)
    }

    /// Exchanges an authorization code (with the PKCE verifier and the redirect URL sent with it).
    pub async fn exchange(&self, code: &str, verifier: &str, redirect_uri: &str) -> Result<Tokens, Failure> {
        self.token_call(&[("grant_type", "authorization_code"), ("code", code), ("code_verifier", verifier), ("redirect_uri", redirect_uri)]).await
    }

    /// New tokens for a refresh token. Canva's refresh tokens work once: the new one replaces it.
    pub async fn refresh(&self, refresh_token: &str) -> Result<Tokens, Failure> {
        self.token_call(&[("grant_type", "refresh_token"), ("refresh_token", refresh_token)]).await
    }

    /// Revokes an access or refresh token.
    pub async fn revoke(&self, token: &str) -> Result<(), Failure> {
        let body = url::form_urlencoded::Serializer::new(String::new()).append_pair("token", token).finish();
        let r = self
            .http
            .post(self.url("/oauth/revoke"))
            .header(reqwest::header::AUTHORIZATION, self.basic())
            .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
            .map_err(|e| unreachable(&e))?;
        let (status, retry, v) = read_json(r).await?;
        judge(status, retry, v).map(|_| ())
    }

    /// A REST call with the person's access token; Canva's JSON answer.
    pub async fn send(&self, token: &str, call: &Call) -> Result<Value, Failure> {
        let mut url = url::Url::parse(&self.url(&call.path)).map_err(|_| Failure::Unreachable("Canva's address is not valid.".into()))?;
        if !call.query.is_empty() {
            url.query_pairs_mut().extend_pairs(call.query.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        }
        let mut req = self.http.request(call.method.clone(), url).header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"));
        req = match &call.body {
            Body::None => req,
            Body::Json(v) => req.header(reqwest::header::CONTENT_TYPE, "application/json").body(v.to_string()),
            Body::File { bytes, header, metadata } => {
                req.header(reqwest::header::CONTENT_TYPE, "application/octet-stream").header(*header, metadata.to_string()).body(bytes.clone())
            }
        };
        let r = req.send().await.map_err(|e| unreachable(&e))?;
        let (status, retry, v) = read_json(r).await?;
        judge(status, retry, v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_the_documented_shape() {
        let (verifier, challenge_) = pkce_pair().unwrap();
        assert!((43..=128).contains(&verifier.len()));
        assert!(verifier.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')));
        assert_eq!(challenge(&verifier), challenge_);
        // RFC 7636's own example.
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_ne!(pkce_pair().unwrap().0, verifier);
    }

    #[test]
    fn errors_keep_canvas_code_and_drop_tokens() {
        let long = "a".repeat(80);
        let e = judge(403, None, serde_json::json!({"code": "permission_denied", "message": format!("no access for {long}")})).unwrap_err();
        assert_eq!(e, Failure::Refused(403, "permission_denied".into(), "no access for […]".into()));
        assert_eq!(judge(401, None, Value::Null).unwrap_err(), Failure::Unauthorized);
        assert_eq!(judge(429, Some(7), serde_json::json!({"message": "slow down"})).unwrap_err(), Failure::RateLimited(Some(7), "slow down".into()));
        assert!(judge(200, None, Value::Null).is_err());
    }
}
