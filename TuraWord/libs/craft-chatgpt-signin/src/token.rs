//! The token endpoint (code exchange, refresh) and revocation.

use serde::Deserialize;
use serde_json::Value;

use crate::http::{Answer, Http};
use crate::{Endpoints, Error, PLAN_SCOPE, RESOURCE};

/// The token endpoint's answer.
#[derive(Clone, Default, Deserialize, PartialEq, Eq)]
pub struct TokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub id_token: Option<String>,
    #[serde(default)]
    pub token_type: String,
    #[serde(default)]
    pub expires_in: Option<u64>,
    /// Space-separated granted scopes.
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub earliest_refresh_at: Option<Value>,
}

impl std::fmt::Debug for TokenResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenResponse").field("scope", &self.scope).field("expires_in", &self.expires_in).finish_non_exhaustive()
    }
}

impl TokenResponse {
    /// The granted scopes.
    pub fn scopes(&self) -> Vec<String> {
        self.scope.split_whitespace().map(str::to_string).collect()
    }
}

/// Whether a space-separated scope string grants ChatGPT plan usage.
pub fn has_plan_scope(scope: &str) -> bool {
    scope.split_whitespace().any(|s| s == PLAN_SCOPE)
}

/// The OAuth error code of an answer (`{"error": "…"}` or `{"error": {"code": "…"}}`).
pub(crate) fn oauth_error(a: &Answer) -> (String, String) {
    let v = a.json();
    let e = v.get("error");
    let code = e
        .and_then(Value::as_str)
        .or_else(|| e.and_then(|e| e.get("code")).and_then(Value::as_str))
        .or_else(|| v.get("code").and_then(Value::as_str))
        .unwrap_or_default();
    let message =
        v.get("error_description").and_then(Value::as_str).or_else(|| e.and_then(|e| e.get("message")).and_then(Value::as_str)).unwrap_or_default();
    (code.to_string(), crate::error::short(message))
}

/// The error a failed token request means. Codes for a refresh token that can't be used mean
/// signing in again; a server failure keeps the tokens.
fn token_failure(a: &Answer) -> Error {
    let (code, message) = oauth_error(a);
    match code.as_str() {
        "invalid_grant"
        | "invalid_refresh_token"
        | "token_expired"
        | "refresh_token_expired"
        | "refresh_token_invalidated"
        | "refresh_token_reused" => Error::SignInAgain,
        "invalid_client" => Error::InvalidClient,
        _ if a.status >= 500 => Error::TemporarilyUnavailable,
        _ => Error::Failed { status: a.status, code, message },
    }
}

fn parse(a: &Answer) -> Result<TokenResponse, Error> {
    if !a.ok() {
        return Err(token_failure(a));
    }
    let t: TokenResponse = serde_json::from_str(&a.body).map_err(|_| Error::Protocol("the token answer isn't valid".into()))?;
    if t.access_token.is_empty() {
        return Err(Error::Protocol("the token answer has no access token".into()));
    }
    Ok(t)
}

/// Exchanges an authorization code (PKCE, no client secret).
pub(crate) fn exchange(
    http: &Http,
    endpoints: &Endpoints,
    client_id: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> Result<TokenResponse, Error> {
    let a = http.post_form(
        &endpoints.token,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("code", code),
            ("code_verifier", verifier),
            ("redirect_uri", redirect_uri),
            ("resource", RESOURCE),
        ],
    )?;
    parse(&a)
}

/// Refreshes: the answer carries a new access token and a replacement refresh token. No `scope`, so
/// the grant stays as it is.
pub(crate) fn refresh(http: &Http, endpoints: &Endpoints, client_id: &str, refresh_token: &str) -> Result<TokenResponse, Error> {
    let a = http.post_form(
        &endpoints.token,
        &[("grant_type", "refresh_token"), ("client_id", client_id), ("refresh_token", refresh_token), ("resource", RESOURCE)],
    )?;
    parse(&a)
}

/// Revokes a refresh token. `Ok(true)`: confirmed (an empty 200, also for a token already invalid).
pub(crate) fn revoke(http: &Http, endpoints: &Endpoints, client_id: &str, refresh_token: &str) -> Result<bool, Error> {
    let a = http.post_form(&endpoints.revoke, &[("token", refresh_token), ("token_type_hint", "refresh_token"), ("client_id", client_id)])?;
    if a.ok() {
        Ok(true)
    } else if a.status >= 500 {
        Err(Error::TemporarilyUnavailable)
    } else {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(status: u16, body: &str) -> Answer {
        Answer { status, body: body.into() }
    }

    #[test]
    fn the_plan_scope_must_be_granted_exactly() {
        assert!(has_plan_scope("openid chatgpt.tokens.use.direct email"));
        assert!(!has_plan_scope("openid email offline_access resource.invoke"));
        assert!(!has_plan_scope("chatgpt.tokens.use.directx"));
        assert!(!has_plan_scope(""));
    }

    #[test]
    fn refresh_errors_are_sorted_by_code() {
        for code in
            ["invalid_grant", "invalid_refresh_token", "token_expired", "refresh_token_expired", "refresh_token_invalidated", "refresh_token_reused"]
        {
            assert_eq!(token_failure(&answer(400, &format!(r#"{{"error":"{code}"}}"#))), Error::SignInAgain, "{code}");
        }
        assert_eq!(token_failure(&answer(401, r#"{"error":{"code":"refresh_token_reused"}}"#)), Error::SignInAgain);
        assert_eq!(token_failure(&answer(401, r#"{"error":"invalid_client"}"#)), Error::InvalidClient);
        // A server failure keeps the tokens.
        assert_eq!(token_failure(&answer(502, "bad gateway")), Error::TemporarilyUnavailable);
    }

    #[test]
    fn token_answers_need_an_access_token_and_hide_tokens_from_debug_output() {
        let t =
            parse(&answer(200, r#"{"access_token":"at-secret","refresh_token":"rt","scope":"openid chatgpt.tokens.use.direct","expires_in":3600}"#))
                .unwrap();
        assert_eq!(t.scopes(), vec!["openid", "chatgpt.tokens.use.direct"]);
        assert!(!format!("{t:?}").contains("at-secret"));
        assert!(parse(&answer(200, r#"{"access_token":""}"#)).is_err());
        assert!(parse(&answer(200, "nope")).is_err());
    }
}
