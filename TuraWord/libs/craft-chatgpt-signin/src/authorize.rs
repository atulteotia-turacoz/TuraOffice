//! One authorization attempt and its URL.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

use crate::pkce::{Pkce, random_token};
use crate::{CALLBACK_PATH, DYNAMIC_CLIENT, Endpoints, Error, RESOURCE, SCOPES};

/// Characters left as they are in a query value: RFC 3986's unreserved set.
const QUERY: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

/// URL-encodes one query value.
pub fn encode(v: &str) -> String {
    utf8_percent_encode(v, QUERY).to_string()
}

/// The callback address for `port`: `http://127.0.0.1:<port>/auth/callback` (never `localhost`).
pub fn redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}{CALLBACK_PATH}")
}

/// Everything one attempt keeps until its callback: fresh `state`, `nonce` and PKCE values, the exact
/// callback address, and the client being signed in again (`None`: a new registration).
#[derive(Clone)]
pub struct Attempt {
    pub state: String,
    pub nonce: String,
    pub pkce: Pkce,
    pub redirect_uri: String,
    /// The saved issued client id when signing in again.
    pub client_id: Option<String>,
}

impl std::fmt::Debug for Attempt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Attempt").field("redirect_uri", &self.redirect_uri).field("client_id", &self.client_id).finish_non_exhaustive()
    }
}

impl Attempt {
    /// A fresh attempt answering on `redirect_uri`.
    pub fn new(redirect_uri: String, client_id: Option<String>) -> Result<Attempt, Error> {
        Ok(Attempt { state: random_token(32)?, nonce: random_token(32)?, pkce: Pkce::new()?, redirect_uri, client_id })
    }
}

/// What else the authorization request carries.
#[derive(Clone, Debug, Default)]
pub struct Hints<'a> {
    /// The app's name, sent only with a new registration.
    pub agent_name: &'a str,
    /// This computer's stable host id.
    pub host_id: &'a str,
    /// The ID token of this account's previous sign-in (signing in again only).
    pub id_token: Option<&'a str>,
    /// The saved email (signing in again only).
    pub login_hint: Option<&'a str>,
}

/// The authorization URL for `attempt`. It may carry an ID token hint: never log it.
pub fn url(endpoints: &Endpoints, attempt: &Attempt, hints: &Hints<'_>) -> String {
    let mut q: Vec<(&str, &str)> = Vec::new();
    match &attempt.client_id {
        None => {
            q.push(("client_id", DYNAMIC_CLIENT));
            q.push(("agent_name_hint", hints.agent_name));
        }
        Some(id) => {
            q.push(("client_id", id));
            if let Some(t) = hints.id_token.filter(|t| !t.is_empty()) {
                q.push(("id_token_hint", t));
            }
            if let Some(e) = hints.login_hint.filter(|e| !e.is_empty()) {
                q.push(("login_hint", e));
            }
        }
    }
    q.push(("ext_agent_host_id", hints.host_id));
    q.push(("response_type", "code"));
    q.push(("redirect_uri", &attempt.redirect_uri));
    q.push(("scope", SCOPES));
    q.push(("resource", RESOURCE));
    q.push(("state", &attempt.state));
    q.push(("nonce", &attempt.nonce));
    q.push(("code_challenge_method", "S256"));
    q.push(("code_challenge", &attempt.pkce.challenge));
    let query: Vec<String> = q.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect();
    format!("{}?{}", endpoints.authorize, query.join("&"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(url: &str) -> Vec<(String, String)> {
        let q = url.split_once('?').map(|x| x.1).unwrap_or_default();
        crate::callback::parse_query(q)
    }

    fn get<'a>(p: &'a [(String, String)], k: &str) -> Option<&'a str> {
        p.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
    }

    #[test]
    fn a_first_sign_in_registers_with_the_app_name_and_host() {
        let a = Attempt::new(redirect_uri(1455), None).unwrap();
        let u = url(&Endpoints::default(), &a, &Hints { agent_name: "TuraWord", host_id: "urn:uuid:x", id_token: Some("t"), login_hint: None });
        assert!(u.starts_with("https://auth.openai.com/api/accounts/authorize?"));
        let p = params(&u);
        assert_eq!(get(&p, "client_id"), Some("dynamic_agent_client"));
        assert_eq!(get(&p, "agent_name_hint"), Some("TuraWord"));
        assert_eq!(get(&p, "ext_agent_host_id"), Some("urn:uuid:x"));
        assert_eq!(get(&p, "redirect_uri"), Some("http://127.0.0.1:1455/auth/callback"));
        assert_eq!(get(&p, "scope"), Some(SCOPES));
        assert_eq!(get(&p, "resource"), Some("https://api.openai.com/v1"));
        assert_eq!(get(&p, "response_type"), Some("code"));
        assert_eq!(get(&p, "code_challenge_method"), Some("S256"));
        assert_eq!(get(&p, "code_challenge"), Some(a.pkce.challenge.as_str()));
        assert_eq!(get(&p, "state"), Some(a.state.as_str()));
        assert_eq!(get(&p, "nonce"), Some(a.nonce.as_str()));
        // A new registration sends no ID token hint, and the verifier never leaves the app.
        assert_eq!(get(&p, "id_token_hint"), None);
        assert!(!u.contains(&a.pkce.verifier));
    }

    #[test]
    fn signing_in_again_uses_the_issued_client_and_hints_without_the_name() {
        let a = Attempt::new(redirect_uri(50123), Some("oaiapp_abc".into())).unwrap();
        let u = url(
            &Endpoints::default(),
            &a,
            &Hints { agent_name: "TuraPPT", host_id: "urn:uuid:y", id_token: Some("idt"), login_hint: Some("a@b.example") },
        );
        let p = params(&u);
        assert_eq!(get(&p, "client_id"), Some("oaiapp_abc"));
        assert_eq!(get(&p, "agent_name_hint"), None);
        assert_eq!(get(&p, "id_token_hint"), Some("idt"));
        assert_eq!(get(&p, "login_hint"), Some("a@b.example"));
        assert_eq!(get(&p, "ext_agent_host_id"), Some("urn:uuid:y"));
        assert!(u.contains("login_hint=a%40b.example"));
    }

    #[test]
    fn attempts_are_fresh() {
        let a = Attempt::new(redirect_uri(1), None).unwrap();
        let b = Attempt::new(redirect_uri(1), None).unwrap();
        assert_ne!(a.state, b.state);
        assert_ne!(a.nonce, b.nonce);
        assert_ne!(a.state, a.nonce);
    }
}
