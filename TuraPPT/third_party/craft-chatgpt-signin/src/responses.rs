//! `GET /v1/models` and `POST /v1/responses` with the person's own access token.

use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};

use crate::http::{Answer as HttpAnswer, Http};
use crate::{Endpoints, Error};

/// A model the account may use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Model {
    /// Sent as `model`.
    pub slug: String,
    /// Shown in the picker.
    pub display_name: String,
}

/// One earlier turn of a conversation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    /// `user` or `assistant` (anything else is sent as `user`).
    pub role: String,
    pub content: String,
}

/// One request: the instructions (never a system message), the earlier turns and the new input.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResponseRequest {
    pub model: String,
    pub instructions: String,
    pub history: Vec<Turn>,
    pub input: String,
}

/// A complete answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    /// The model that answered, as the stream named it (may be empty).
    pub model: String,
}

/// The JSON body: `"store": false, "stream": true`, the full history in `input` (no
/// `previous_response_id`), and none of the unsupported options (`temperature`, `top_p`,
/// `max_output_tokens`, `metadata`, `truncation`, `user`).
pub fn body(r: &ResponseRequest) -> Value {
    let mut input: Vec<Value> = r
        .history
        .iter()
        .map(|t| {
            let role = if t.role == "assistant" { "assistant" } else { "user" };
            json!({"role": role, "content": t.content})
        })
        .collect();
    input.push(json!({"role": "user", "content": r.input}));
    let mut b = json!({"model": r.model, "input": input, "store": false, "stream": true});
    if !r.instructions.trim().is_empty() {
        b["instructions"] = json!(r.instructions);
    }
    b
}

/// The models to list: `visibility == "list"`, in the server's order.
pub fn parse_models(v: &Value) -> Vec<Model> {
    v.get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|m| m.get("visibility").and_then(Value::as_str) == Some("list"))
        .filter_map(|m| {
            let slug = m.get("slug").and_then(Value::as_str)?.to_string();
            let display_name = m.get("display_name").and_then(Value::as_str).filter(|d| !d.is_empty()).unwrap_or(&slug).to_string();
            Some(Model { slug, display_name })
        })
        .collect()
}

/// The error a failed answer means: a Responses error object (`error.code`, `error.param`) when
/// there is one, else the status (a direct-admission `{"detail": …}` is diagnostic text only).
pub(crate) fn failure(status: u16, body: &str) -> Error {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    if let Some(e) = v.get("error").filter(|e| e.is_object()) {
        let s = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or_default();
        return Error::from_api(status, s("code"), s("message"), s("param"));
    }
    let detail = v.get("detail").and_then(Value::as_str).unwrap_or_default();
    Error::from_api(status, "", detail, "")
}

/// Lists the models.
pub(crate) fn models(http: &Http, endpoints: &Endpoints, token: &str) -> Result<Vec<Model>, Error> {
    let a: HttpAnswer = http.get(&format!("{}/models", endpoints.api), Some(token))?;
    if !a.ok() {
        return Err(failure(a.status, &a.body));
    }
    Ok(parse_models(&a.json()))
}

/// Sends `request` and reads the stream.
pub(crate) fn respond(
    http: &Http,
    endpoints: &Endpoints,
    token: &str,
    request: &ResponseRequest,
    cancel: &AtomicBool,
    on_text: &mut dyn FnMut(&str),
) -> Result<Answer, Error> {
    let (status, mut reader) = http.post_stream(&format!("{}/responses", endpoints.api), token, &body(request).to_string())?;
    if !(200..300).contains(&status) {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut std::io::Read::take(&mut reader, 64 * 1024), &mut text);
        return Err(failure(status, &text));
    }
    crate::sse::read(reader, cancel, on_text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_body_streams_without_storing_and_uses_instructions() {
        let b = body(&ResponseRequest {
            model: "gpt-x".into(),
            instructions: "Be brief.".into(),
            history: vec![Turn { role: "user".into(), content: "Hi".into() }, Turn { role: "assistant".into(), content: "Hello".into() }],
            input: "<document_text>x</document_text>".into(),
        });
        assert_eq!(b["store"], json!(false));
        assert_eq!(b["stream"], json!(true));
        assert_eq!(b["instructions"], json!("Be brief."));
        assert_eq!(b["model"], json!("gpt-x"));
        let input = b["input"].as_array().unwrap();
        assert_eq!(input.len(), 3);
        assert_eq!(input[1]["role"], json!("assistant"));
        assert_eq!(input[2]["content"], json!("<document_text>x</document_text>"));
        assert!(input.iter().all(|m| m["role"] != json!("system")));
        for k in ["temperature", "top_p", "max_output_tokens", "metadata", "truncation", "user", "previous_response_id"] {
            assert!(b.get(k).is_none(), "{k}");
        }
    }

    #[test]
    fn only_listed_models_are_kept_in_order() {
        let v = json!({"models": [
            {"slug": "b", "display_name": "B", "visibility": "list"},
            {"slug": "hidden", "display_name": "H", "visibility": "hide"},
            {"slug": "a", "visibility": "list"}
        ]});
        assert_eq!(
            parse_models(&v),
            vec![Model { slug: "b".into(), display_name: "B".into() }, Model { slug: "a".into(), display_name: "a".into() }]
        );
    }

    #[test]
    fn failures_before_the_stream_are_read_from_the_error_object_or_status() {
        assert_eq!(failure(429, r#"{"error":{"code":"subscription_sharing_usage_limit_exceeded"}}"#), Error::UsageLimit);
        assert_eq!(failure(403, r#"{"error":{"code":"subscription_sharing_user_not_eligible"}}"#), Error::NotEligible);
        assert_eq!(failure(403, r#"{"error":{"code":"subscription_sharing_route_not_supported"}}"#), Error::RouteNotSupported);
        assert_eq!(failure(401, r#"{"detail":"no"}"#), Error::Unauthorized("no".into()));
        assert_eq!(failure(503, r#"{"detail":"off"}"#), Error::TemporarilyUnavailable);
        assert!(matches!(failure(403, r#"{"detail":"region"}"#), Error::Failed { status: 403, .. }));
    }
}
