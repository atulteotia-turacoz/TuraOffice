//! The connector's OAuth 2.1 authorization server, as Claude's custom connectors expect it
//! (claude.com/docs/connectors/building/authentication) and the MCP authorization specification
//! describes it:
//!
//! - `GET /.well-known/oauth-protected-resource[/mcp]`: the MCP server's metadata (RFC 9728).
//! - `GET /.well-known/oauth-authorization-server`: the authorization server's (RFC 8414), with
//!   PKCE S256, public clients (`none`), Client ID Metadata Documents and the `iss` parameter.
//! - `POST /oauth/register`: Dynamic Client Registration (RFC 7591), public clients only.
//! - `GET`/`POST /oauth/authorize`: TuraOffice sign-in, then the consent page with the AI notice.
//! - `POST /oauth/token`: codes (PKCE checked) and refresh tokens (rotated) for tokens.
//! - `POST /oauth/revoke`: token revocation (RFC 7009).
//!
//! Redirects go only to Claude's callbacks (`https://claude.ai/api/mcp/auth_callback`, and the
//! claude.com one) and to loopback `/callback` addresses on any port (Claude Code).

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{self, post};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{ACCESS_TTL, CODE_TTL, REFRESH_TTL, SCOPE_READ, SCOPE_WRITE};
use crate::assist::NOTICE_VERSION;
use crate::crypto;
use crate::site::{self, Fields, Visitor, esc, field};
use crate::store::{NewGrant, NewTokens, OAuthClient, OAuthCode, Refreshed};
use crate::{App, Store, User};

/// Claude's OAuth callbacks.
pub const CLAUDE_CALLBACKS: [&str; 2] = ["https://claude.ai/api/mcp/auth_callback", "https://claude.com/api/mcp/auth_callback"];
/// The most redirect URIs a client may register.
const MAX_REDIRECTS: usize = 10;
/// The largest client metadata document read.
const MAX_CIMD_BYTES: usize = 16 * 1024;
/// How long fetching a client metadata document may take.
const CIMD_TIMEOUT: Duration = Duration::from_secs(5);
/// The longest client name kept.
const MAX_CLIENT_NAME: usize = 100;

pub fn routes<S: Store>() -> Router<Arc<App<S>>> {
    Router::new()
        .route("/.well-known/oauth-protected-resource", routing::get(resource_metadata::<S>))
        .route("/.well-known/oauth-protected-resource/mcp", routing::get(resource_metadata::<S>))
        .route("/.well-known/oauth-authorization-server", routing::get(server_metadata::<S>))
        .route("/oauth/register", post(register::<S>))
        .route("/oauth/authorize", routing::get(authorize_page::<S>).post(authorize_post::<S>))
        .route("/oauth/token", post(token::<S>))
        .route("/oauth/revoke", post(revoke::<S>))
}

// Metadata.

fn no_base() -> Response {
    crate::error(StatusCode::MISDIRECTED_REQUEST, "The server doesn't know its public address: set TURAOFFICE_PUBLIC_URL.")
}

/// A JSON answer anyone may read (metadata).
fn public_json(v: Value) -> Response {
    let mut r = axum::Json(v).into_response();
    let h = r.headers_mut();
    h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=300"));
    r
}

/// The MCP server's URL for `base`.
pub fn resource_of(base: &str) -> String {
    format!("{base}/mcp")
}

/// The protected resource metadata's URL for `base` (what a 401 points to).
pub fn resource_metadata_url(base: &str) -> String {
    format!("{base}/.well-known/oauth-protected-resource/mcp")
}

async fn resource_metadata<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap) -> Response {
    let Some(base) = app.connector.base(&headers) else { return no_base() };
    public_json(json!({
        "resource": resource_of(&base),
        "authorization_servers": [base],
        "scopes_supported": [SCOPE_READ, SCOPE_WRITE],
        "bearer_methods_supported": ["header"],
        "resource_name": "TuraOffice",
        "resource_documentation": format!("{base}/account#claude"),
    }))
}

async fn server_metadata<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap) -> Response {
    let Some(base) = app.connector.base(&headers) else { return no_base() };
    public_json(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/oauth/authorize"),
        "token_endpoint": format!("{base}/oauth/token"),
        "registration_endpoint": format!("{base}/oauth/register"),
        "revocation_endpoint": format!("{base}/oauth/revoke"),
        "scopes_supported": [SCOPE_READ, SCOPE_WRITE, "offline_access"],
        "response_types_supported": ["code"],
        "response_modes_supported": ["query"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "token_endpoint_auth_methods_supported": ["none"],
        "revocation_endpoint_auth_methods_supported": ["none"],
        "code_challenge_methods_supported": ["S256"],
        "client_id_metadata_document_supported": true,
        "authorization_response_iss_parameter_supported": true,
        "service_documentation": format!("{base}/account#claude"),
    }))
}

// Redirect URIs.

/// A loopback redirect URI's host and path (`http://localhost:PORT/callback`), when it is one.
fn loopback(uri: &str) -> Option<(String, String)> {
    let u = url::Url::parse(uri).ok()?;
    let host = u.host_str()?.to_string();
    let ok = u.scheme() == "http"
        && matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]")
        && u.username().is_empty()
        && u.password().is_none()
        && u.query().is_none()
        && u.fragment().is_none();
    ok.then(|| (host, u.path().to_string()))
}

/// Whether a client may use `uri` at all: one of Claude's callbacks, or a loopback `/callback`.
pub fn allowed_redirect(uri: &str) -> bool {
    CLAUDE_CALLBACKS.contains(&uri) || loopback(uri).is_some_and(|(_, path)| path == "/callback")
}

/// Whether `requested` is one of `registered`: the same string, or for loopback the same host
/// and path on any port (RFC 8252).
pub fn redirect_matches(registered: &[String], requested: &str) -> bool {
    if !allowed_redirect(requested) {
        return false;
    }
    registered.iter().any(|r| r == requested || (loopback(r).is_some() && loopback(r) == loopback(requested)))
}

/// The host a redirect goes to, shown on the consent page and the account page.
fn redirect_host(uri: &str) -> String {
    url::Url::parse(uri).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default()
}

/// The origin of a redirect URI, for the consent page's `form-action`.
fn redirect_origin(uri: &str) -> String {
    match loopback(uri) {
        Some((host, _)) => format!("http://{host}:*"),
        None => url::Url::parse(uri).map(|u| u.origin().ascii_serialization()).unwrap_or_default(),
    }
}

// Clients.

/// A client's id from Dynamic Client Registration.
fn is_registered_id(id: &str) -> bool {
    id.len() == 37 && id.starts_with("tura-") && id[5..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether `ip` is an address on the public internet (not loopback, private, link-local,
/// carrier-grade NAT, documentation, multicast or unspecified).
pub fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_broadcast()
                || v.is_documentation()
                || v.is_unspecified()
                || v.is_multicast()
                || o[0] == 0
                || (o[0] == 100 && (64..128).contains(&o[1]))
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
                || (o[0] == 198 && (18..20).contains(&o[1]))
                || o[0] >= 240)
        }
        IpAddr::V6(v) => {
            if let Some(v4) = v.to_ipv4_mapped() {
                return public_ip(IpAddr::V4(v4));
            }
            let s = v.segments();
            !(v.is_loopback()
                || v.is_unspecified()
                || v.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
                || (s[0] == 0x2001 && s[1] == 0x0db8)
                || (s[0] == 0x0064 && s[1] == 0xff9b))
        }
    }
}

/// Checks a Client ID Metadata Document URL: https, a path, no fragment, credentials or dot
/// segments (`allow_http`: tests may use plain HTTP).
pub fn valid_cimd_url(id: &str, allow_http: bool) -> bool {
    let Ok(u) = url::Url::parse(id) else { return false };
    (u.scheme() == "https" || (allow_http && u.scheme() == "http"))
        && u.host_str().is_some()
        && u.path() != "/"
        && u.fragment().is_none()
        && u.username().is_empty()
        && u.password().is_none()
        && u.as_str() == id
        && id.len() <= 512
}

/// The client a Client ID Metadata Document describes: fetched with no redirects, from a public
/// address only (unless `allow_http`, for tests), at most [`MAX_CIMD_BYTES`].
async fn fetch_cimd(id: &str, allow_http: bool) -> Result<OAuthClient, String> {
    if !valid_cimd_url(id, allow_http) {
        return Err("The client id is not a valid client metadata document URL.".into());
    }
    let u = url::Url::parse(id).map_err(|e| e.to_string())?;
    let host = u.host_str().unwrap_or_default().trim_start_matches('[').trim_end_matches(']').to_string();
    let port = u.port_or_known_default().unwrap_or(443);
    let addrs: Vec<SocketAddr> = tokio::time::timeout(CIMD_TIMEOUT, tokio::net::lookup_host((host.as_str(), port)))
        .await
        .map_err(|_| "The client's address can't be found in time.".to_string())?
        .map_err(|_| "The client's address can't be found.".to_string())?
        .collect();
    let Some(addr) = addrs.first().copied() else { return Err("The client's address can't be found.".into()) };
    if !allow_http && !addrs.iter().all(|a| public_ip(a.ip())) {
        return Err("The client metadata document is not on a public address.".into());
    }
    let client = reqwest::Client::builder()
        .timeout(CIMD_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("turaoffice-server")
        .resolve(&host, addr)
        .build()
        .map_err(|e| format!("can't fetch the client metadata document: {e}"))?;
    let mut resp = client
        .get(id)
        .header(header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|_| "The client metadata document can't be fetched.".to_string())?;
    if resp.status() != reqwest::StatusCode::OK {
        return Err(format!("The client metadata document answered {}.", resp.status().as_u16()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|_| "The client metadata document broke off.".to_string())? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_CIMD_BYTES {
            return Err("The client metadata document is too large.".into());
        }
    }
    let doc: Value = serde_json::from_slice(&body).map_err(|_| "The client metadata document is not JSON.".to_string())?;
    client_from_cimd(id, &doc)
}

/// The client a metadata document describes, checked.
pub fn client_from_cimd(id: &str, doc: &Value) -> Result<OAuthClient, String> {
    if doc.get("client_id").and_then(Value::as_str) != Some(id) {
        return Err("The client metadata document's client_id is not its own URL.".into());
    }
    match doc.get("token_endpoint_auth_method").and_then(Value::as_str) {
        None | Some("none") => {}
        Some(_) => return Err("Only public clients (token_endpoint_auth_method none) can connect.".into()),
    }
    let uris = redirect_list(doc.get("redirect_uris"))?;
    Ok(OAuthClient { client_id: id.to_string(), kind: "cimd".into(), name: client_name(doc), redirect_uris: uris })
}

fn client_name(doc: &Value) -> String {
    let name = doc.get("client_name").and_then(Value::as_str).unwrap_or("").trim();
    let name: String = name.chars().filter(|c| !c.is_control()).take(MAX_CLIENT_NAME).collect();
    if name.is_empty() { "An unnamed client".into() } else { name }
}

/// The redirect URIs of a registration or metadata document: 1 to 10, every one allowed.
fn redirect_list(v: Option<&Value>) -> Result<Vec<String>, String> {
    let list = v.and_then(Value::as_array).ok_or("redirect_uris must be a list.")?;
    if list.is_empty() || list.len() > MAX_REDIRECTS {
        return Err(format!("Give 1 to {MAX_REDIRECTS} redirect_uris."));
    }
    let mut out = Vec::new();
    for u in list {
        let u = u.as_str().ok_or("redirect_uris must be strings.")?;
        if !allowed_redirect(u) {
            return Err(format!("The redirect URI {u} is not allowed: only Claude's callback and loopback /callback addresses are."));
        }
        out.push(u.to_string());
    }
    Ok(out)
}

/// The client `id`: registered here, or (an https URL) described by its metadata document, which
/// is fetched again when `fetch` and kept.
async fn find_client<S: Store>(app: &App<S>, id: &str, fetch: bool) -> Result<OAuthClient, String> {
    let unknown = || "This client is not registered with TuraOffice. Remove the connector in Claude and add it again.".to_string();
    if is_registered_id(id) {
        return match app.store.oauth_client(id).await {
            Ok(Some(c)) if c.kind == "dcr" => Ok(c),
            Ok(_) => Err(unknown()),
            Err(e) => Err(format!("The account service is unavailable ({e:?}).")),
        };
    }
    if !valid_cimd_url(id, app.connector.settings.allow_http_cimd) {
        return Err(unknown());
    }
    if !fetch && let Ok(Some(c)) = app.store.oauth_client(id).await {
        return Ok(c);
    }
    let c = fetch_cimd(id, app.connector.settings.allow_http_cimd).await?;
    if let Err(e) = app.store.save_oauth_client(&c).await {
        log::warn!("connector: couldn't keep a client metadata document: {e:?}");
    }
    Ok(c)
}

/// The address a request comes from: the proxy's `X-Real-IP` when the peer is loopback.
fn client_address(peer: SocketAddr, headers: &HeaderMap) -> String {
    if peer.ip().is_loopback()
        && let Some(ip) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<IpAddr>().ok())
    {
        return ip.to_string();
    }
    peer.ip().to_string()
}

fn oauth_error(status: StatusCode, error: &str, description: &str) -> Response {
    let mut r = (status, axum::Json(json!({ "error": error, "error_description": description }))).into_response();
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

/// `POST /oauth/register`: registers a public client whose redirect URIs are all allowed.
async fn register<S: Store>(State(app): State<Arc<App<S>>>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, body: Bytes) -> Response {
    let who = format!("reg:{}", client_address(peer, &headers));
    let now = Instant::now();
    if app.connector.registrations.blocked(&who, now) {
        return oauth_error(StatusCode::TOO_MANY_REQUESTS, "invalid_request", "Too many registrations from this address. Try again later.");
    }
    app.connector.registrations.failed(&who, now);
    let Ok(doc) = serde_json::from_slice::<Value>(&body) else {
        return oauth_error(StatusCode::BAD_REQUEST, "invalid_client_metadata", "Send the client's metadata as JSON.");
    };
    let uris = match redirect_list(doc.get("redirect_uris")) {
        Ok(u) => u,
        Err(m) => return oauth_error(StatusCode::BAD_REQUEST, "invalid_redirect_uri", &m),
    };
    if let Some(m) = doc.get("token_endpoint_auth_method").and_then(Value::as_str)
        && m != "none"
    {
        return oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            "Only public clients (token_endpoint_auth_method none) are registered.",
        );
    }
    let id = match crypto::random_hex::<16>() {
        Ok(h) => format!("tura-{h}"),
        Err(e) => return crate::internal(e),
    };
    let client = OAuthClient { client_id: id.clone(), kind: "dcr".into(), name: client_name(&doc), redirect_uris: uris };
    if let Err(e) = app.store.save_oauth_client(&client).await {
        return crate::store_error(e);
    }
    log::info!("connector: client {id} registered");
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut r = (
        StatusCode::CREATED,
        axum::Json(json!({
            "client_id": id,
            "client_id_issued_at": at,
            "client_name": client.name,
            "redirect_uris": client.redirect_uris,
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
        })),
    )
        .into_response();
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

// The authorisation request.

/// An authorisation request, checked.
struct Request {
    client: OAuthClient,
    redirect_uri: String,
    state: Option<String>,
    code_challenge: String,
    scope: Vec<&'static str>,
    resource: String,
    issuer: String,
}

/// Why a request can't go on: shown on a page (the client or redirect is wrong, so nothing goes
/// back), or sent back to the client.
enum Bad {
    Page(String),
    Back { redirect_uri: String, state: Option<String>, error: &'static str, description: String },
}

fn get<'a>(q: &'a HashMap<String, String>, k: &str) -> Option<&'a str> {
    q.get(k).map(String::as_str).filter(|v| !v.is_empty())
}

/// The scopes asked for (none: both); `Err` for one this server doesn't know.
fn scopes(asked: Option<&str>) -> Result<Vec<&'static str>, String> {
    let mut out = vec![SCOPE_READ];
    let Some(asked) = asked else {
        out.push(SCOPE_WRITE);
        return Ok(out);
    };
    for s in asked.split(' ').filter(|s| !s.is_empty()) {
        match s {
            SCOPE_READ | "offline_access" => {}
            SCOPE_WRITE => {
                if !out.contains(&SCOPE_WRITE) {
                    out.push(SCOPE_WRITE);
                }
            }
            other => return Err(format!("The scope {other} is not offered.")),
        }
    }
    Ok(out)
}

/// Whether a PKCE challenge or verifier has the right form: 43 to 128 unreserved characters.
fn pkce_form(s: &str) -> bool {
    (43..=128).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

/// The S256 challenge of a verifier.
pub fn s256(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

async fn check_request<S: Store>(app: &App<S>, headers: &HeaderMap, q: &HashMap<String, String>, fetch: bool) -> Result<Request, Bad> {
    let Some(issuer) = app.connector.base(headers) else {
        return Err(Bad::Page("The server doesn't know its public address. Ask your TuraOffice administrator to set TURAOFFICE_PUBLIC_URL.".into()));
    };
    let Some(client_id) = get(q, "client_id") else { return Err(Bad::Page("The request names no client (client_id).".into())) };
    let client = find_client(app, client_id, fetch).await.map_err(Bad::Page)?;
    let redirect_uri = match get(q, "redirect_uri") {
        Some(r) if redirect_matches(&client.redirect_uris, r) => r.to_string(),
        Some(_) => return Err(Bad::Page("The client asked to return to an address it didn't register. Nothing was sent.".into())),
        None if client.redirect_uris.len() == 1 => client.redirect_uris[0].clone(),
        None => return Err(Bad::Page("The request names no redirect_uri.".into())),
    };
    let state = get(q, "state").map(str::to_string);
    let back = |error: &'static str, description: &str| Bad::Back {
        redirect_uri: redirect_uri.clone(),
        state: state.clone(),
        error,
        description: description.into(),
    };
    if get(q, "response_type") != Some("code") {
        return Err(back("unsupported_response_type", "Only response_type=code is supported."));
    }
    let code_challenge = match (get(q, "code_challenge"), get(q, "code_challenge_method")) {
        (Some(c), Some("S256")) if pkce_form(c) => c.to_string(),
        _ => return Err(back("invalid_request", "PKCE with code_challenge_method=S256 is required.")),
    };
    let scope = scopes(get(q, "scope")).map_err(|m| back("invalid_scope", &m))?;
    let resource = resource_of(&issuer);
    if let Some(r) = get(q, "resource")
        && r.trim_end_matches('/') != resource
    {
        return Err(back("invalid_target", "The resource is not this TuraOffice server's MCP address."));
    }
    Ok(Request { client, redirect_uri, state, code_challenge, scope, resource, issuer })
}

/// The redirect back to the client with `params`, and `state` and `iss`.
fn back_url(redirect_uri: &str, params: &[(&str, &str)], state: Option<&str>, iss: Option<&str>) -> String {
    let Ok(mut u) = url::Url::parse(redirect_uri) else { return redirect_uri.to_string() };
    {
        let mut q = u.query_pairs_mut();
        for (k, v) in params {
            q.append_pair(k, v);
        }
        if let Some(s) = state {
            q.append_pair("state", s);
        }
        if let Some(i) = iss {
            q.append_pair("iss", i);
        }
    }
    u.to_string()
}

fn see_other(to: &str) -> Response {
    let mut r = (StatusCode::SEE_OTHER, [(header::LOCATION, to.to_string())]).into_response();
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

fn bad_response(b: Bad, who: Option<&Visitor>, issuer: Option<&str>) -> Response {
    match b {
        Bad::Page(m) => message_page(StatusCode::BAD_REQUEST, "Claude can't connect", &m, who, None),
        Bad::Back { redirect_uri, state, error, description } => {
            see_other(&back_url(&redirect_uri, &[("error", error), ("error_description", &description)], state.as_deref(), issuer))
        }
    }
}

/// A page, with a custom `form-action` when it posts back to a client's redirect.
fn page_with(status: StatusCode, title: &str, who: Option<&Visitor>, main: &str, form_to: Option<&str>) -> Response {
    let body = site::page(title, who.map(|v| (&v.user, v.csrf.as_str())), main);
    let mut r = site::html(status, body);
    if let Some(origin) = form_to {
        let csp = format!(
            "default-src 'none'; style-src 'self'; img-src 'self' data:; form-action 'self' {origin}; frame-ancestors 'none'; base-uri 'none'"
        );
        if let Ok(v) = HeaderValue::from_str(&csp) {
            r.headers_mut().insert(header::CONTENT_SECURITY_POLICY, v);
        }
    }
    r
}

fn message_page(status: StatusCode, title: &str, message: &str, who: Option<&Visitor>, back: Option<&str>) -> Response {
    let link = back.map(|b| format!("<p><a class=\"button\" href=\"{}\">Return to Claude</a></p>", esc(b))).unwrap_or_default();
    let main = format!("<section class=\"narrow\"><h1>{}</h1>{}{link}</section>", esc(title), site::notice("error", message));
    page_with(status, title, who, &main, None)
}

/// `GET /oauth/authorize`: sign in, then the consent page.
async fn authorize_page<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Response {
    let who = match site::visitor(&app, &headers).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let req = match check_request(&app, &headers, &q, true).await {
        Ok(r) => r,
        Err(b) => {
            let iss = app.connector.base(&headers);
            return bad_response(b, who.as_ref(), iss.as_deref());
        }
    };
    let Some(v) = who else {
        let mut back = url::form_urlencoded::Serializer::new(String::new());
        back.extend_pairs(q.iter());
        let next = format!("/oauth/authorize?{}", back.finish());
        let next: String = url::form_urlencoded::byte_serialize(next.as_bytes()).collect();
        return see_other(&format!("/signin?next={next}"));
    };
    match consent_page(&app, &v, &req).await {
        Ok(r) => r,
        Err(r) => *r,
    }
}

/// The explanation when the account may not use the connector now, with a way back to Claude.
fn refused_page(v: &Visitor, req: &Request, why: super::Refusal) -> Response {
    let back =
        back_url(&req.redirect_uri, &[("error", "access_denied"), ("error_description", why.message())], req.state.as_deref(), Some(&req.issuer));
    message_page(StatusCode::FORBIDDEN, "Claude can't connect to your account", why.message(), Some(v), Some(&back))
}

async fn consent_page<S: Store>(app: &App<S>, v: &Visitor, req: &Request) -> Result<Response, crate::Early> {
    let rec = app.store.assist_of(v.user.id).await.map_err(|e| Box::new(site::unavailable(e)))?;
    let org = app.store.assist_org().await.map_err(|e| Box::new(site::unavailable(e)))?;
    let view = crate::assist::view(&app.assist.settings, &org, &v.user, &rec);
    if let Some(why) = super::refusal(&view, false) {
        return Ok(refused_page(v, req, why));
    }
    let host = redirect_host(&req.redirect_uri);
    let loop_warning = if loopback(&req.redirect_uri).is_some() {
        site::notice(
            "error",
            "This client returns to a program on your own computer (localhost), such as Claude Code. Allow it only if you started \
             the connection yourself just now.",
        )
    } else {
        String::new()
    };
    let client_shown = if req.client.kind == "cimd" { req.client.client_id.clone() } else { format!("registered client {}", req.client.client_id) };
    let hidden = |k: &str, val: &str| format!("<input type=\"hidden\" name=\"{k}\" value=\"{}\">", esc(val));
    let mut fields = hidden("csrf", &v.csrf);
    fields.push_str(&hidden("client_id", &req.client.client_id));
    fields.push_str(&hidden("redirect_uri", &req.redirect_uri));
    fields.push_str(&hidden("response_type", "code"));
    fields.push_str(&hidden("code_challenge", &req.code_challenge));
    fields.push_str(&hidden("code_challenge_method", "S256"));
    fields.push_str(&hidden("scope", &req.scope.join(" ")));
    fields.push_str(&hidden("resource", &req.resource));
    if let Some(s) = &req.state {
        fields.push_str(&hidden("state", s));
    }
    let consent = if view.consented {
        format!(
            "<p class=\"hint\">You have agreed to the AI notice (version {NOTICE_VERSION}); you can read it again or withdraw on your account page.</p>"
        )
    } else {
        format!(
            "<h2>The AI notice</h2>{}<label class=\"check\"><input type=\"checkbox\" name=\"agree\" value=\"yes\" required> \
             I have read the notice and agree to it</label><input type=\"hidden\" name=\"version\" value=\"{NOTICE_VERSION}\">",
            crate::assist::notice_html()
        )
    };
    let write = if req.scope.contains(&SCOPE_WRITE) {
        "<label class=\"check\"><input type=\"checkbox\" name=\"write\" value=\"yes\" checked> Also let it create new documents in your name \
         and add new versions to your Word documents (earlier versions are kept)</label>"
    } else {
        ""
    };
    let main = format!(
        "<section class=\"narrow wide\"><h1>Connect Claude to your TuraOffice documents?</h1>\
         <p><strong>{}</strong> wants to use your TuraOffice account <strong>{}</strong>. That name is given by the client itself; \
         TuraOffice can't verify it.</p>\
         <dl class=\"facts\"><dt>Returns to</dt><dd><strong>{}</strong></dd><dt>Client</dt><dd><code>{}</code></dd></dl>{loop_warning}\
         <p>If you allow it, Claude can list, open and search the TuraOffice documents you own or that are shared with you, whenever \
         it decides that helps with what you ask it. What it reads goes to Anthropic under your own Claude plan. You can disconnect \
         it at any time on your account page.</p>\
         <form method=\"post\" action=\"/oauth/authorize\" class=\"stack\">{fields}{consent}{write}\
         <div class=\"row-form\"><button class=\"button primary\" type=\"submit\" name=\"decision\" value=\"allow\">Allow</button>\
         <button class=\"button\" type=\"submit\" name=\"decision\" value=\"deny\" formnovalidate>Deny</button></div></form></section>",
        esc(&req.client.name),
        esc(&v.user.email),
        esc(&host),
        esc(&client_shown),
    );
    Ok(page_with(StatusCode::OK, "Connect Claude", Some(v), &main, Some(&redirect_origin(&req.redirect_uri))))
}

/// `POST /oauth/authorize`: the person allowed or denied the connection.
async fn authorize_post<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, body: Bytes) -> Response {
    let f: Fields = url::form_urlencoded::parse(&body).into_owned().collect();
    let v = match site::posted(&app, &headers, &f, "/account").await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let q: HashMap<String, String> = f.iter().cloned().collect();
    let req = match check_request(&app, &headers, &q, false).await {
        Ok(r) => r,
        Err(b) => {
            let iss = app.connector.base(&headers);
            return bad_response(b, Some(&v), iss.as_deref());
        }
    };
    if field(&f, "decision") != "allow" {
        log::info!("connector: account {} denied client {}", v.user.id, req.client.client_id);
        let to = back_url(
            &req.redirect_uri,
            &[("error", "access_denied"), ("error_description", "The person denied the connection.")],
            req.state.as_deref(),
            Some(&req.issuer),
        );
        return see_other(&to);
    }
    match super::check(&app, &v.user, false).await {
        Ok(Ok(())) => {}
        Ok(Err(why)) => return refused_page(&v, &req, why),
        Err(e) => return site::unavailable(e),
    }
    let rec = match app.store.assist_of(v.user.id).await {
        Ok(r) => r,
        Err(e) => return site::unavailable(e),
    };
    if !rec.consent.is_some_and(|c| c.version == NOTICE_VERSION) {
        if field(&f, "agree") != "yes" || field(&f, "version") != NOTICE_VERSION.to_string() {
            return match consent_page(&app, &v, &req).await {
                Ok(r) => r,
                Err(r) => *r,
            };
        }
        if let Err(e) = crate::assist::record_consent(&app, v.user.id, Some(NOTICE_VERSION)).await {
            return site::unavailable(e);
        }
    }
    let mut scope = vec![SCOPE_READ];
    if req.scope.contains(&SCOPE_WRITE) && field(&f, "write") == "yes" {
        scope.push(SCOPE_WRITE);
    }
    let (code, hash) = match crypto::new_token() {
        Ok(t) => t,
        Err(e) => return crate::internal(e),
    };
    let c = OAuthCode {
        client_id: req.client.client_id.clone(),
        user_id: v.user.id,
        redirect_uri: req.redirect_uri.clone(),
        code_challenge: req.code_challenge.clone(),
        resource: req.resource.clone(),
        scope: scope.join(" "),
    };
    if let Err(e) = app.store.create_oauth_code(hash, &c, CODE_TTL).await {
        return site::unavailable(e);
    }
    log::info!("connector: account {} allowed client {} ({})", v.user.id, req.client.client_id, c.scope);
    see_other(&back_url(&req.redirect_uri, &[("code", &code)], req.state.as_deref(), Some(&req.issuer)))
}

// Tokens.

fn token_answer(access: &str, refresh: &str, scope: &str) -> Response {
    let mut r = axum::Json(json!({
        "access_token": access,
        "token_type": "Bearer",
        "expires_in": ACCESS_TTL.as_secs(),
        "refresh_token": refresh,
        "scope": scope,
    }))
    .into_response();
    let h = r.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    r
}

/// New tokens: (access token, refresh token, what the store keeps).
fn new_tokens() -> Result<(String, String, NewTokens), String> {
    let (access, ah) = crypto::new_token()?;
    let (refresh, rh) = crypto::new_token()?;
    Ok((access, refresh, NewTokens { access: ah, access_ttl: ACCESS_TTL, refresh: rh, refresh_ttl: REFRESH_TTL }))
}

fn invalid_grant(why: &str) -> Response {
    oauth_error(StatusCode::BAD_REQUEST, "invalid_grant", why)
}

/// `POST /oauth/token`.
async fn token<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, body: Bytes) -> Response {
    let form: HashMap<String, String> = url::form_urlencoded::parse(&body).into_owned().collect();
    if headers.contains_key(header::AUTHORIZATION) {
        return oauth_error(StatusCode::UNAUTHORIZED, "invalid_client", "Clients of this server are public: send client_id, no credentials.");
    }
    match get(&form, "grant_type") {
        Some("authorization_code") => exchange_code(&app, &form).await,
        Some("refresh_token") => refresh(&app, &form).await,
        Some(_) => oauth_error(StatusCode::BAD_REQUEST, "unsupported_grant_type", "Use authorization_code or refresh_token."),
        None => oauth_error(StatusCode::BAD_REQUEST, "invalid_request", "grant_type is missing."),
    }
}

async fn exchange_code<S: Store>(app: &App<S>, form: &HashMap<String, String>) -> Response {
    let (Some(code), Some(verifier)) = (get(form, "code"), get(form, "code_verifier")) else {
        return oauth_error(StatusCode::BAD_REQUEST, "invalid_request", "code and code_verifier are required.");
    };
    let Some(hash) = crypto::token_hash(code) else { return invalid_grant("The code is not valid.") };
    let c = match app.store.take_oauth_code(hash).await {
        Ok(Some(c)) => c,
        Ok(None) => return invalid_grant("The code is not valid, has expired or was used already."),
        Err(e) => return crate::store_error(e),
    };
    if get(form, "client_id").is_some_and(|id| id != c.client_id) {
        return invalid_grant("The code was issued to another client.");
    }
    if get(form, "redirect_uri").is_some_and(|r| r != c.redirect_uri) {
        return invalid_grant("The redirect_uri is not the one the code was issued for.");
    }
    if !pkce_form(verifier) || s256(verifier) != c.code_challenge {
        return invalid_grant("The code_verifier doesn't match the code_challenge.");
    }
    if get(form, "resource").is_some_and(|r| r.trim_end_matches('/') != c.resource) {
        return oauth_error(StatusCode::BAD_REQUEST, "invalid_target", "The resource is not the one the code was issued for.");
    }
    let user: User = match app.store.account(c.user_id).await {
        Ok(Some(a)) if !a.disabled => a.user,
        Ok(_) => return invalid_grant("The account is disabled or gone."),
        Err(e) => return crate::store_error(e),
    };
    match super::check(app, &user, true).await {
        Ok(Ok(())) => {}
        Ok(Err(why)) => return invalid_grant(why.message()),
        Err(e) => return crate::store_error(e),
    }
    let name = match app.store.oauth_client(&c.client_id).await {
        Ok(Some(cl)) => cl.name,
        Ok(None) => "An unnamed client".into(),
        Err(e) => return crate::store_error(e),
    };
    let (access, refresh, tokens) = match new_tokens() {
        Ok(t) => t,
        Err(e) => return crate::internal(e),
    };
    let grant = NewGrant {
        user_id: user.id,
        client_id: c.client_id.clone(),
        client_name: name,
        redirect_host: redirect_host(&c.redirect_uri),
        resource: c.resource.clone(),
        scope: c.scope.clone(),
        consent_version: NOTICE_VERSION,
    };
    match app.store.create_grant(&grant, tokens).await {
        Ok(Some(g)) => {
            log::info!("connector: account {} connected client {} (grant {})", user.id, g.client_id, g.id);
            token_answer(&access, &refresh, &g.scope)
        }
        Ok(None) => invalid_grant("The account is gone."),
        Err(e) => crate::store_error(e),
    }
}

async fn refresh<S: Store>(app: &App<S>, form: &HashMap<String, String>) -> Response {
    let Some(token) = get(form, "refresh_token") else {
        return oauth_error(StatusCode::BAD_REQUEST, "invalid_request", "refresh_token is required.");
    };
    let Some(hash) = crypto::token_hash(token) else { return invalid_grant("The refresh token is not valid.") };
    let (access, refresh, tokens) = match new_tokens() {
        Ok(t) => t,
        Err(e) => return crate::internal(e),
    };
    match app.store.refresh_grant(hash, tokens).await {
        Ok(Refreshed::Done(g)) => {
            let other_client = get(form, "client_id").is_some_and(|id| id != g.client_id);
            let other_resource = get(form, "resource").is_some_and(|r| r.trim_end_matches('/') != g.resource);
            if other_client || other_resource {
                let _ = app.store.revoke_grant(g.user_id, g.id).await;
                log::warn!("connector: grant {} revoked: its refresh token came with another client or resource", g.id);
                return invalid_grant("The refresh token was issued to another client.");
            }
            token_answer(&access, &refresh, &g.scope)
        }
        Ok(Refreshed::Reused { recent }) => {
            if !recent {
                log::warn!("connector: a refresh token was used again; its grant is revoked");
            }
            invalid_grant("The refresh token was used already.")
        }
        Ok(Refreshed::Invalid) => invalid_grant("The refresh token is not valid, has expired or was revoked."),
        Err(e) => crate::store_error(e),
    }
}

/// `POST /oauth/revoke`: always 200 (RFC 7009).
async fn revoke<S: Store>(State(app): State<Arc<App<S>>>, body: Bytes) -> Response {
    let form: HashMap<String, String> = url::form_urlencoded::parse(&body).into_owned().collect();
    if let Some(hash) = get(&form, "token").and_then(crypto::token_hash)
        && let Err(e) = app.store.revoke_oauth_token(hash).await
    {
        return crate::store_error(e);
    }
    let mut r = StatusCode::OK.into_response();
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirects_go_only_to_claude_and_loopback() {
        assert!(allowed_redirect("https://claude.ai/api/mcp/auth_callback"));
        assert!(allowed_redirect("http://localhost:53682/callback"));
        assert!(allowed_redirect("http://127.0.0.1/callback"));
        for bad in [
            "https://evil.example.com/api/mcp/auth_callback",
            "https://claude.ai/api/mcp/auth_callback?x=1",
            "http://localhost:5000/other",
            "https://localhost/callback",
            "http://localhost.evil.example.com/callback",
            "javascript:alert(1)",
        ] {
            assert!(!allowed_redirect(bad), "{bad}");
        }
        let reg = vec!["http://localhost/callback".to_string(), "https://claude.ai/api/mcp/auth_callback".to_string()];
        assert!(redirect_matches(&reg, "http://localhost:9999/callback"));
        assert!(!redirect_matches(&reg, "http://127.0.0.1:9999/callback"));
        assert!(redirect_matches(&reg, "https://claude.ai/api/mcp/auth_callback"));
        assert!(!redirect_matches(&reg, "https://claude.com/api/mcp/auth_callback"));
        assert_eq!(redirect_origin("http://localhost:1234/callback"), "http://localhost:*");
        assert_eq!(redirect_origin("https://claude.ai/api/mcp/auth_callback"), "https://claude.ai");
    }

    #[test]
    fn metadata_documents_and_addresses() {
        assert!(valid_cimd_url("https://claude.ai/oauth/claude-code-client-metadata", false));
        assert!(!valid_cimd_url("https://claude.ai/", false));
        assert!(!valid_cimd_url("http://claude.ai/x", false));
        assert!(valid_cimd_url("http://127.0.0.1:9/x", true));
        assert!(!valid_cimd_url("https://claude.ai/a/../b", false));
        assert!(!valid_cimd_url("https://u@claude.ai/x", false));
        let id = "https://client.example.com/meta";
        let ok = json!({"client_id": id, "client_name": "Example", "redirect_uris": ["https://claude.ai/api/mcp/auth_callback"]});
        assert_eq!(client_from_cimd(id, &ok).unwrap().name, "Example");
        assert!(client_from_cimd("https://other.example.com/meta", &ok).is_err());
        let evil = json!({"client_id": id, "redirect_uris": ["https://evil.example.com/cb"]});
        assert!(client_from_cimd(id, &evil).is_err());
        let secret = json!({"client_id": id, "redirect_uris": ["http://localhost/callback"], "token_endpoint_auth_method": "private_key_jwt"});
        assert!(client_from_cimd(id, &secret).is_err());
        for ip in ["127.0.0.1", "10.1.2.3", "192.168.1.1", "169.254.169.254", "100.64.0.1", "::1", "fd00::1", "fe80::1", "::ffff:10.0.0.1", "0.0.0.0"]
        {
            assert!(!public_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["160.79.104.10", "2607:6bc0::10"] {
            assert!(public_ip(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn scopes_and_pkce() {
        assert_eq!(scopes(None).unwrap(), vec![SCOPE_READ, SCOPE_WRITE]);
        assert_eq!(scopes(Some("documents.read offline_access")).unwrap(), vec![SCOPE_READ]);
        assert_eq!(scopes(Some(super::super::SCOPES)).unwrap(), vec![SCOPE_READ, SCOPE_WRITE]);
        assert!(scopes(Some("admin")).is_err());
        // RFC 7636's example.
        assert_eq!(s256("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert!(pkce_form("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk") && !pkce_form("short"));
        assert!(is_registered_id(&format!("tura-{}", "a".repeat(32))) && !is_registered_id("tura-x"));
        let u = back_url("https://claude.ai/api/mcp/auth_callback", &[("code", "c d")], Some("s&1"), Some("https://t.example.com"));
        assert_eq!(u, "https://claude.ai/api/mcp/auth_callback?code=c+d&state=s%261&iss=https%3A%2F%2Ft.example.com");
    }
}
