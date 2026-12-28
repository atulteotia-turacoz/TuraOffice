//! `POST /mcp`: the connector's MCP server over Streamable HTTP, answering each JSON-RPC request
//! with one JSON body (no server-sent events, no sessions). Protocol versions 2025-03-26,
//! 2025-06-18 and 2025-11-25 (the `initialize` handshake).
//!
//! Every request needs an access token for this server (`Authorization: Bearer`); without a valid
//! one the answer is 401 with `WWW-Authenticate` pointing at the protected resource metadata, which
//! is how Claude finds the authorization server.

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde_json::{Value, json};

use super::oauth::{resource_metadata_url, resource_of};
use super::{SCOPE_WRITE, SCOPES, tools};
use crate::store::Grant;
use crate::{App, Store, User, crypto};

/// The protocol versions spoken, newest first.
pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
/// The largest request accepted (a document to create comes in one).
pub const MAX_BODY: usize = 960 * 1024;

const INSTRUCTIONS: &str = "TuraOffice holds the person's Word (.docx), PowerPoint (.pptx) and Excel (.xlsx) documents: \
their own and those shared with them. Use list_documents or search_documents to find a document, then read_document \
with its id. Documents can contain confidential medical or study information: use only what the person's request \
needs, and quote it faithfully. create_document makes a new document owned by the person; add_document_version \
replaces the text of a Word document with a new version (earlier versions are kept). Ask before writing.";

/// Who is calling: the account and its connection, and the site's address.
pub(crate) struct Caller {
    pub user: User,
    pub grant: Grant,
    pub base: String,
}

impl Caller {
    pub fn may_write(&self) -> bool {
        self.grant.scope.split(' ').any(|s| s == SCOPE_WRITE)
    }
}

pub fn routes<S: Store>() -> Router<Arc<App<S>>> {
    Router::new().route("/mcp", post(handle::<S>).get(not_allowed).delete(not_allowed).layer(DefaultBodyLimit::max(MAX_BODY)))
}

/// GET (a server-sent event stream) and DELETE (ending a session) are not offered.
async fn not_allowed() -> Response {
    let mut r = (StatusCode::METHOD_NOT_ALLOWED, "Use POST.").into_response();
    r.headers_mut().insert(header::ALLOW, HeaderValue::from_static("POST"));
    r
}

/// 401 with the challenge Claude follows to the authorization server.
fn unauthorized(base: &str, why: Option<&str>) -> Response {
    let mut challenge = String::from("Bearer ");
    if let Some(w) = why {
        challenge.push_str(&format!("error=\"invalid_token\", error_description=\"{w}\", "));
    }
    challenge.push_str(&format!("resource_metadata=\"{}\", scope=\"{SCOPES}\"", resource_metadata_url(base)));
    let mut r = (StatusCode::UNAUTHORIZED, axum::Json(json!({ "error": "invalid_token", "error_description": why.unwrap_or("Sign in is needed.") })))
        .into_response();
    if let Ok(v) = HeaderValue::from_str(&challenge) {
        r.headers_mut().insert(header::WWW_AUTHENTICATE, v);
    }
    r
}

/// 403 for a tool that needs the write scope.
pub(crate) fn insufficient_scope(base: &str) -> Response {
    let challenge = format!(
        "Bearer error=\"insufficient_scope\", scope=\"{SCOPES}\", resource_metadata=\"{}\", error_description=\"Creating documents needs the documents.write permission.\"",
        resource_metadata_url(base)
    );
    let mut r = (StatusCode::FORBIDDEN, axum::Json(json!({ "error": "insufficient_scope" }))).into_response();
    if let Ok(v) = HeaderValue::from_str(&challenge) {
        r.headers_mut().insert(header::WWW_AUTHENTICATE, v);
    }
    r
}

/// Whether a browser's `Origin` may call: this site, claude.ai or claude.com (none: not a browser).
fn origin_allowed(headers: &HeaderMap, base: &str) -> bool {
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else { return true };
    let origin = origin.trim_end_matches('/');
    origin.eq_ignore_ascii_case(base) || ["https://claude.ai", "https://claude.com"].contains(&origin)
}

async fn authenticate<S: Store>(app: &App<S>, headers: &HeaderMap, base: &str) -> Result<Caller, crate::Early> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, t)| t.trim());
    let Some(token) = token else { return Err(Box::new(unauthorized(base, None))) };
    let Some(hash) = crypto::token_hash(token) else { return Err(Box::new(unauthorized(base, Some("The access token is not valid.")))) };
    match app.store.access_grant(hash).await {
        Ok(Some((user, grant))) if grant.resource == resource_of(base) => Ok(Caller { user, grant, base: base.to_string() }),
        Ok(Some(_)) => Err(Box::new(unauthorized(base, Some("The access token is for another server.")))),
        Ok(None) => Err(Box::new(unauthorized(base, Some("The access token is not valid, has expired or was revoked.")))),
        Err(e) => Err(Box::new(crate::store_error(e))),
    }
}

fn rpc_error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn rpc_result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn json_answer(status: StatusCode, v: &Value) -> Response {
    let mut r = (status, axum::Json(v)).into_response();
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

async fn handle<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(base) = app.connector.base(&headers) else {
        return crate::error(StatusCode::MISDIRECTED_REQUEST, "The server doesn't know its public address: set TURAOFFICE_PUBLIC_URL.");
    };
    if !origin_allowed(&headers, &base) {
        return crate::error(StatusCode::FORBIDDEN, "This origin may not call the TuraOffice MCP server.");
    }
    let caller = match authenticate(&app, &headers, &base).await {
        Ok(c) => c,
        Err(r) => return *r,
    };
    if let Some(v) = headers.get("mcp-protocol-version").and_then(|v| v.to_str().ok())
        && !PROTOCOL_VERSIONS.contains(&v)
    {
        return json_answer(StatusCode::BAD_REQUEST, &rpc_error(&Value::Null, -32600, &format!("Unsupported MCP-Protocol-Version {v}.")));
    }
    let Ok(msg) = serde_json::from_slice::<Value>(&body) else {
        return json_answer(StatusCode::BAD_REQUEST, &rpc_error(&Value::Null, -32700, "Parse error: the body is not JSON."));
    };
    let answers = match &msg {
        Value::Array(list) if list.is_empty() => {
            return json_answer(StatusCode::BAD_REQUEST, &rpc_error(&Value::Null, -32600, "An empty batch."));
        }
        Value::Array(list) => {
            let mut out = Vec::new();
            for m in list {
                match one(&app, &caller, m).await {
                    Ok(Some(a)) => out.push(a),
                    Ok(None) => {}
                    Err(r) => return *r,
                }
            }
            if out.is_empty() { None } else { Some(Value::Array(out)) }
        }
        m => match one(&app, &caller, m).await {
            Ok(a) => a,
            Err(r) => return *r,
        },
    };
    match answers {
        Some(a) => json_answer(StatusCode::OK, &a),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

/// One JSON-RPC message: the answer to a request, nothing for a notification or a response, or an
/// HTTP answer instead (insufficient scope).
async fn one<S: Store>(app: &App<S>, caller: &Caller, m: &Value) -> Result<Option<Value>, crate::Early> {
    let id = m.get("id").cloned();
    if m.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Ok(Some(rpc_error(id.as_ref().unwrap_or(&Value::Null), -32600, "Invalid request: jsonrpc must be 2.0.")));
    }
    let Some(method) = m.get("method").and_then(Value::as_str) else {
        // A response to a request of ours (there are none) or nonsense: nothing to answer.
        return Ok(None);
    };
    let Some(id) = id else {
        // A notification (`notifications/initialized`, `notifications/cancelled`).
        return Ok(None);
    };
    let params = m.get("params").cloned().unwrap_or_else(|| json!({}));
    let answer = match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = if PROTOCOL_VERSIONS.contains(&asked) { asked } else { PROTOCOL_VERSIONS[0] };
            rpc_result(
                &id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": "turaoffice", "title": "TuraOffice", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": INSTRUCTIONS,
                }),
            )
        }
        "ping" => rpc_result(&id, json!({})),
        "tools/list" => rpc_result(&id, json!({ "tools": tools::list(caller.may_write()) })),
        "tools/call" => match tools::call(app, caller, &params).await {
            Ok(result) => rpc_result(&id, result),
            Err(tools::CallError::Rpc(code, message)) => rpc_error(&id, code, &message),
            Err(tools::CallError::Scope) => return Err(Box::new(insufficient_scope(&caller.base))),
        },
        "resources/list" => rpc_result(&id, json!({ "resources": [] })),
        "prompts/list" => rpc_result(&id, json!({ "prompts": [] })),
        _ => rpc_error(&id, -32601, &format!("Method not found: {method}")),
    };
    Ok(Some(answer))
}
