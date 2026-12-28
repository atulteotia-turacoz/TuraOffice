//! The loopback callback's query string: checked against its attempt before anything is used.

use percent_encoding::percent_decode_str;

use crate::authorize::Attempt;
use crate::{DYNAMIC_CLIENT, Error};

/// The `name=value` pairs of a query string, decoded (`+` is a space).
pub fn parse_query(q: &str) -> Vec<(String, String)> {
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            let dec = |s: &str| percent_decode_str(&s.replace('+', " ")).decode_utf8_lossy().into_owned();
            (dec(k), dec(v))
        })
        .collect()
}

/// A callback that passed its checks.
#[derive(Clone, PartialEq, Eq)]
pub struct Callback {
    pub code: String,
    /// The client to exchange the code with: the issued one of a new registration, else the
    /// attempt's own.
    pub client_id: String,
    /// The callback's `scope`, when given (the token response's scope decides).
    pub scope: Option<String>,
}

impl std::fmt::Debug for Callback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Callback").field("client_id", &self.client_id).field("scope", &self.scope).finish_non_exhaustive()
    }
}

/// Checks a callback's query against `attempt`: the `state` first (an answer for another attempt is
/// ignored, even an error), the issuer when given (RFC 9207), then a declined or failed
/// authorization, the issued client id of a new registration (`oaiapp_…`; never
/// `dynamic_agent_client`), and a signing-in-again answer naming no other client.
pub fn check(query: &str, attempt: &Attempt, issuer: &str) -> Result<Callback, Error> {
    let params = parse_query(query);
    let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    if get("state") != Some(attempt.state.as_str()) {
        return Err(Error::StateMismatch);
    }
    if let Some(iss) = get("iss")
        && iss.trim_end_matches('/') != issuer.trim_end_matches('/')
    {
        return Err(Error::StateMismatch);
    }
    if let Some(e) = get("error") {
        return Err(match e {
            "access_denied" => Error::Denied,
            other => Error::Failed {
                status: 0,
                code: crate::error::short(other),
                message: crate::error::short(get("error_description").unwrap_or_default()),
            },
        });
    }
    let code = get("code").filter(|c| !c.is_empty()).ok_or_else(|| Error::Protocol("the sign-in answer has no code".into()))?;
    let returned = get("client_id").filter(|c| !c.is_empty());
    let client_id = match (&attempt.client_id, returned) {
        (None, Some(id)) if id != DYNAMIC_CLIENT => id.to_string(),
        (None, _) => return Err(Error::RegistrationIncomplete),
        (Some(saved), Some(id)) if id != saved => return Err(Error::ClientMismatch),
        (Some(saved), _) => saved.clone(),
    };
    Ok(Callback { code: code.to_string(), client_id, scope: get("scope").map(str::to_string) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authorize::redirect_uri;

    fn attempt(client: Option<&str>) -> Attempt {
        Attempt::new(redirect_uri(1455), client.map(str::to_string)).unwrap()
    }

    #[test]
    fn a_new_registration_keeps_the_issued_oaiapp_client_id() {
        let a = attempt(None);
        let q = format!(
            "code=abc&scope=chatgpt.tokens.use.direct+email+offline_access+openid+profile+resource.invoke&state={}&client_id=oaiapp_123",
            a.state
        );
        let c = check(&q, &a, crate::ISSUER).unwrap();
        assert_eq!(c.code, "abc");
        assert_eq!(c.client_id, "oaiapp_123");
        assert_eq!(c.scope.as_deref(), Some("chatgpt.tokens.use.direct email offline_access openid profile resource.invoke"));
    }

    #[test]
    fn a_new_registration_without_an_issued_id_is_incomplete() {
        let a = attempt(None);
        assert_eq!(check(&format!("code=abc&state={}", a.state), &a, crate::ISSUER), Err(Error::RegistrationIncomplete));
        let q = format!("code=abc&state={}&client_id=dynamic_agent_client", a.state);
        assert_eq!(check(&q, &a, crate::ISSUER), Err(Error::RegistrationIncomplete));
    }

    #[test]
    fn a_wrong_or_missing_state_is_refused_before_anything_else() {
        let a = attempt(None);
        assert_eq!(check("code=abc&state=other&client_id=oaiapp_1", &a, crate::ISSUER), Err(Error::StateMismatch));
        assert_eq!(check("code=abc&client_id=oaiapp_1", &a, crate::ISSUER), Err(Error::StateMismatch));
        // Even a refusal must carry this attempt's state to count.
        assert_eq!(check("error=access_denied&state=other", &a, crate::ISSUER), Err(Error::StateMismatch));
    }

    #[test]
    fn a_declined_sign_in_stops_without_a_code() {
        let a = attempt(None);
        assert_eq!(check(&format!("error=access_denied&state={}", a.state), &a, crate::ISSUER), Err(Error::Denied));
    }

    #[test]
    fn another_issuer_is_refused() {
        let a = attempt(None);
        let q = format!("code=abc&state={}&client_id=oaiapp_1&iss=https%3A%2F%2Fevil.example", a.state);
        assert_eq!(check(&q, &a, crate::ISSUER), Err(Error::StateMismatch));
        let q = format!("code=abc&state={}&client_id=oaiapp_1&iss=https%3A%2F%2Fauth.openai.com", a.state);
        assert!(check(&q, &a, crate::ISSUER).is_ok());
    }

    #[test]
    fn signing_in_again_keeps_the_saved_client_and_refuses_another() {
        let a = attempt(Some("oaiapp_saved"));
        let c = check(&format!("code=abc&state={}", a.state), &a, crate::ISSUER).unwrap();
        assert_eq!(c.client_id, "oaiapp_saved");
        let q = format!("code=abc&state={}&client_id=oaiapp_other", a.state);
        assert_eq!(check(&q, &a, crate::ISSUER), Err(Error::ClientMismatch));
    }

    #[test]
    fn queries_are_decoded() {
        let p = parse_query("a=1%202&b=x+y&c&=z");
        assert_eq!(p[0], ("a".into(), "1 2".into()));
        assert_eq!(p[1], ("b".into(), "x y".into()));
        assert_eq!(p[2], ("c".into(), String::new()));
    }
}
