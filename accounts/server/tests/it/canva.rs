//! Canva (`docs/canva.md`) over real HTTP, against a small fake of Canva's Connect API started
//! here, so no test reaches Canva: the switches, consent, the sign-in with PKCE and the callback,
//! sealed tokens, refreshing (before the end and after a 401), one refresh token used once,
//! designs and thumbnails, creating, importing and exporting with job polling and streamed files,
//! Canva's rate limit, and disconnecting (revoking at Canva).

use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use serde_json::{Value, json};
use turaoffice_server::assist::Settings as AssistSettings;
use turaoffice_server::assist::secret::SecretKey;
use turaoffice_server::canva::{self, Settings};
use turaoffice_server::{App, Store};

use super::documents::{Res, call};
use super::roles_site::{Browser, agent, login, token_of};
use super::{ROOT, ROOT_PASSWORD};

const CLIENT_ID: &str = "OC-test-client";
const CLIENT_SECRET: &str = "cnvca-test-secret-never-shown";
const SECRET: &str = "test secret for canva tokens, long enough to use";

/// What the fake saw and decides.
#[derive(Default)]
struct FakeState {
    /// (path, headers, body) of every request.
    seen: Vec<(String, Vec<(String, String)>, Vec<u8>)>,
    /// Access tokens Canva accepts now.
    valid_access: Vec<String>,
    /// Refresh tokens Canva accepts now (each once).
    valid_refresh: Vec<String>,
    /// Tokens revoked.
    revoked: Vec<String>,
    /// Tokens issued so far.
    issued: u32,
    /// `expires_in` of the next tokens.
    expires_in: i64,
    /// The verifier of the last code exchange.
    verifier: String,
    /// The next REST call with a valid token answers 401 once.
    refuse_once: bool,
    /// Polls of the export job so far.
    export_polls: u32,
}

pub(super) struct Fake {
    url: String,
    state: Arc<Mutex<FakeState>>,
}

impl Fake {
    pub(super) fn start() -> Fake {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(FakeState { expires_in: 14_400, ..FakeState::default() }));
        let (s, u) = (state.clone(), url.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (s, u) = (s.clone(), u.clone());
                std::thread::spawn(move || answer(stream, &s, &u));
            }
        });
        Fake { url, state }
    }

    fn with<T>(&self, f: impl FnOnce(&mut FakeState) -> T) -> T {
        f(&mut self.state.lock().unwrap())
    }

    fn calls_to(&self, path: &str) -> usize {
        self.with(|s| s.seen.iter().filter(|(p, _, _)| p.split('?').next() == Some(path)).count())
    }

    fn last_to(&self, path: &str) -> (String, Vec<(String, String)>, Vec<u8>) {
        self.with(|s| s.seen.iter().rev().find(|(p, _, _)| p.split('?').next() == Some(path)).cloned().unwrap())
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> &'a str {
    headers.iter().find(|(k, _)| k == name).map_or("", |(_, v)| v.as_str())
}

fn form(body: &[u8]) -> HashMap<String, String> {
    url::form_urlencoded::parse(body).into_owned().collect()
}

fn answer(stream: TcpStream, state: &Mutex<FakeState>, base: &str) {
    let mut r = BufReader::new(stream.try_clone().unwrap());
    let mut first = String::new();
    if r.read_line(&mut first).is_err() {
        return;
    }
    let mut parts = first.split(' ');
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let mut headers = Vec::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
        if let Some((k, v)) = line.trim_end().split_once(':') {
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_string());
            if k == "content-length" {
                length = v.parse().unwrap_or(0);
            }
            headers.push((k, v));
        }
    }
    let mut body = vec![0; length];
    let _ = r.read_exact(&mut body);
    let (status, extra, content_type, reply) = {
        let mut s = state.lock().unwrap();
        s.seen.push((path.clone(), headers.clone(), body.clone()));
        route(&mut s, &method, &path, &headers, &body, base)
    };
    let mut w = stream;
    let _ = write!(w, "HTTP/1.1 {status} X\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n", reply.len());
    let _ = w.write_all(&reply);
}

type Reply = (u16, String, &'static str, Vec<u8>);

fn json_reply(status: u16, v: Value) -> Reply {
    (status, String::new(), "application/json", v.to_string().into_bytes())
}

fn design(id: &str, base: &str) -> Value {
    json!({"id": id, "title": format!("Design {id}"), "page_count": 2, "created_at": 1_700_000_000, "updated_at": 1_700_000_100,
           "thumbnail": {"width": 320, "height": 180, "url": format!("{base}/files/thumb-{id}.png")},
           "urls": {"edit_url": format!("https://www.canva.com/design/{id}/edit"), "view_url": format!("https://www.canva.com/design/{id}/view")}})
}

fn issue(s: &mut FakeState) -> Value {
    s.issued += 1;
    let (a, r) = (format!("access-{}", s.issued), format!("refresh-{}", s.issued));
    s.valid_access.push(a.clone());
    s.valid_refresh.push(r.clone());
    json!({"access_token": a, "refresh_token": r, "token_type": "Bearer", "expires_in": s.expires_in, "scope": canva::SCOPES})
}

fn route(s: &mut FakeState, method: &str, path: &str, headers: &[(String, String)], body: &[u8], base: &str) -> Reply {
    let basic = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{CLIENT_ID}:{CLIENT_SECRET}")));
    let p = path.split('?').next().unwrap_or("");
    if p == "/oauth/token" || p == "/oauth/revoke" {
        if header(headers, "authorization") != basic {
            return json_reply(401, json!({"code": "invalid_client", "message": "bad client"}));
        }
        let f = form(body);
        if p == "/oauth/revoke" {
            s.revoked.push(f.get("token").cloned().unwrap_or_default());
            return json_reply(200, json!({}));
        }
        return match f.get("grant_type").map(String::as_str) {
            Some("authorization_code") if f.get("code").map(String::as_str) == Some("good-code") => {
                s.verifier = f.get("code_verifier").cloned().unwrap_or_default();
                json_reply(200, issue(s))
            }
            Some("refresh_token") => {
                let t = f.get("refresh_token").cloned().unwrap_or_default();
                if let Some(i) = s.valid_refresh.iter().position(|r| *r == t) {
                    s.valid_refresh.remove(i);
                    json_reply(200, issue(s))
                } else {
                    json_reply(400, json!({"code": "invalid_grant", "message": "refresh token already used"}))
                }
            }
            _ => json_reply(400, json!({"code": "invalid_grant", "message": "bad code"})),
        };
    }
    if let Some(name) = p.strip_prefix("/files/") {
        let bytes = if name.starts_with("thumb") { b"\x89PNG thumb".to_vec() } else { format!("file {name}").into_bytes() };
        let ct = if name.ends_with(".pptx") { "application/vnd.openxmlformats-officedocument.presentationml.presentation" } else { "image/png" };
        return (200, String::new(), ct, bytes);
    }
    let token = header(headers, "authorization").strip_prefix("Bearer ").unwrap_or("").to_string();
    if !s.valid_access.contains(&token) {
        return json_reply(401, json!({"code": "invalid_access_token", "message": format!("token {token} not valid")}));
    }
    if s.refuse_once {
        s.refuse_once = false;
        s.valid_access.retain(|a| *a != token);
        return json_reply(401, json!({"code": "invalid_access_token", "message": "revoked"}));
    }
    match (method, p) {
        ("GET", "/designs") => {
            if path.contains("PLEASE_LIMIT") {
                return (
                    429,
                    "Retry-After: 9\r\n".into(),
                    "application/json",
                    json!({"code": "too_many_requests", "message": "slow"}).to_string().into_bytes(),
                );
            }
            json_reply(200, json!({"items": [design("DAF1", base), design("DAF2", base)], "continuation": "next-page"}))
        }
        ("GET", "/designs/DAF1") => json_reply(200, json!({"design": design("DAF1", base)})),
        ("GET", _) if p.starts_with("/designs/") => json_reply(404, json!({"code": "design_not_found", "message": "no such design"})),
        ("POST", "/designs") => {
            let b: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
            assert_eq!(b["design_type"]["type"], "custom");
            json_reply(200, json!({"design": design("DNEW", base)}))
        }
        ("POST", "/imports") => json_reply(200, json!({"job": {"id": "imp-1", "status": "in_progress"}})),
        ("GET", "/imports/imp-1") => {
            json_reply(200, json!({"job": {"id": "imp-1", "status": "success", "result": {"designs": [design("DIMP", base)]}}}))
        }
        ("POST", "/exports") => json_reply(200, json!({"job": {"id": "exp-1", "status": "in_progress"}})),
        ("GET", "/exports/exp-1") => {
            s.export_polls += 1;
            if s.export_polls == 1 {
                json_reply(200, json!({"job": {"id": "exp-1", "status": "in_progress"}}))
            } else {
                json_reply(200, json!({"job": {"id": "exp-1", "status": "success", "urls": [format!("{base}/files/page-1.pptx")]}}))
            }
        }
        ("GET", "/exports/exp-bad") => json_reply(
            200,
            json!({"job": {"id": "exp-bad", "status": "failed", "error": {"code": "license_required", "message": "premium element"}}}),
        ),
        _ => json_reply(404, json!({"code": "not_found", "message": "no route"})),
    }
}

pub(super) fn canva_settings(fake: &Fake) -> Settings {
    Settings {
        client_id: Some(CLIENT_ID.into()),
        client_secret: Some(CLIENT_SECRET.into()),
        api_url: fake.url.clone(),
        authorize_url: format!("{}/authorize", fake.url),
        allow_http_downloads: true,
        max_upload: 1024 * 1024,
    }
}

/// The server's set-up for Canva against `fake`: the secret that seals tokens and Canva's settings.
pub(super) fn configure<S: Store>(fake: &Fake) -> impl FnOnce(App<S>) -> App<S> + Send + 'static {
    let settings = canva_settings(fake);
    move |app| {
        app.with_assist(AssistSettings { secret: Some(SecretKey::from_setting(SECRET).unwrap()), ..AssistSettings::default() }).with_canva(settings)
    }
}

fn person(base: &str, email: &str) -> String {
    let mut b = Browser::new(base);
    let form = [("display_name", "Ada"), ("email", email), ("password", "long enough")];
    assert_eq!(b.post("/signup", &form, None).0, 303);
    let (s, v) = login(&agent(), base, email, "long enough", None);
    assert_eq!(s, 200, "{v}");
    format!("Bearer {}", token_of(&v))
}

fn get(base: &str, auth: &str, path: &str) -> Res {
    call("GET", &format!("{base}{path}"), &[("Authorization", auth)], None)
}

fn post(base: &str, auth: &str, path: &str, body: Value) -> Res {
    call("POST", &format!("{base}{path}"), &[("Authorization", auth), ("Content-Type", "application/json")], Some(body.to_string().into_bytes()))
}

fn code(r: &Res) -> String {
    r.json()["code"].as_str().unwrap_or_default().to_string()
}

fn switch(base: &str, on: bool) {
    let mut root = Browser::new(base);
    assert_eq!(root.post("/signin", &[("email", ROOT), ("password", ROOT_PASSWORD)], None).0, 303);
    let page = root.get("/admin").2;
    assert!(page.contains("id=\"canva\""), "the Admin page has a Canva section");
    let csrf = Browser::csrf(&page);
    let (s, loc, body) = root.post("/admin/canva", &[("csrf", &csrf), ("enabled", if on { "yes" } else { "no" })], None);
    assert_eq!((s, loc.as_str()), (303, "/admin?done=canva_org#canva"), "{body}");
}

/// Connects the account through the fake: the authorize address, then Canva's redirect back.
fn connect(base: &str, auth: &str, fake: &Fake) {
    let r = post(base, auth, "/v1/canva/connect", json!({}));
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let url = url::Url::parse(r.json()["url"].as_str().unwrap()).unwrap();
    assert_eq!(url.path(), "/authorize");
    let q: HashMap<String, String> = url.query_pairs().into_owned().collect();
    assert_eq!(q["client_id"], CLIENT_ID);
    assert_eq!(q["response_type"], "code");
    assert_eq!(q["code_challenge_method"], "S256");
    assert_eq!(q["scope"], canva::SCOPES);
    assert_eq!(q["redirect_uri"], format!("{base}/oauth/canva/callback"));
    assert!(!url.as_str().contains(CLIENT_SECRET));
    // Canva sends the browser back; the server exchanges the code with the verifier.
    let back = call("GET", &format!("{base}/oauth/canva/callback?code=good-code&state={}", q["state"]), &[], None);
    assert_eq!(back.status, 200, "{}", String::from_utf8_lossy(&back.body));
    assert!(String::from_utf8_lossy(&back.body).contains("Canva is connected"));
    let verifier = fake.with(|s| s.verifier.clone());
    assert_eq!(canva::api::challenge(&verifier), q["code_challenge"]);
    let (_, h, b) = fake.last_to("/oauth/token");
    assert!(header(&h, "authorization").starts_with("Basic "));
    assert_eq!(form(&b)["redirect_uri"], q["redirect_uri"]);
    // The state works once.
    let again = call("GET", &format!("{base}/oauth/canva/callback?code=good-code&state={}", q["state"]), &[], None);
    assert_eq!(again.status, 400);
}

/// The checks before anything reaches Canva: the organisation's switch, consent and the notice.
fn switches_and_consent(base: &str, auth: &str, fake: &Fake) {
    let st = get(base, auth, "/v1/canva").json();
    assert_eq!((st["available"].as_bool(), st["reason"].as_str()), (Some(false), Some("organisation")), "{st}");
    assert_eq!(st["connected"], false);
    assert!(st["notice"].as_str().unwrap().contains("Canva"));
    let r = post(base, auth, "/v1/canva/connect", json!({}));
    assert_eq!((r.status, code(&r)), (403, "canva_disabled".to_string()));
    switch(base, true);
    // No consent yet: nothing reaches Canva, not even the sign-in.
    let r = post(base, auth, "/v1/canva/connect", json!({}));
    assert_eq!((r.status, code(&r)), (428, "consent_required".to_string()));
    assert_eq!(get(base, auth, "/v1/canva/designs").status, 428);
    let r = post(base, auth, "/v1/canva/consent", json!({"accept": true, "version": canva::NOTICE_VERSION + 1}));
    assert_eq!((r.status, code(&r)), (409, "notice_changed".to_string()));
    let r = post(base, auth, "/v1/canva/consent", json!({"accept": true, "version": canva::NOTICE_VERSION}));
    assert_eq!(r.status, 200);
    assert_eq!(r.json()["consent"]["given"], true);
    assert_eq!(r.json()["available"], true);
    // Not connected yet.
    let r = get(base, auth, "/v1/canva/designs");
    assert_eq!((r.status, code(&r)), (412, "not_connected".to_string()));
    assert_eq!(fake.calls_to("/designs"), 0);
}

/// Lists, thumbnails, creating, importing and exporting.
fn designs_and_jobs(base: &str, auth: &str, fake: &Fake) {
    let r = get(base, auth, "/v1/canva/designs?query=poster&limit=500&sort_by=modified_descending");
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let v = r.json();
    assert_eq!(v["designs"].as_array().unwrap().len(), 2);
    assert_eq!(v["continuation"], "next-page");
    assert_eq!(v["designs"][0]["thumbnail"]["path"], "/v1/canva/designs/DAF1/thumbnail");
    assert!(!r.body.windows(6).any(|w| w == b"access"), "no token in the answer");
    let (sent, _, _) = fake.last_to("/designs");
    assert!(sent.contains("query=poster") && sent.contains("limit=100") && sent.contains("sort_by=modified_descending"), "{sent}");
    assert_eq!(get(base, auth, "/v1/canva/designs?sort_by=random").status, 400);
    // Thumbnails stream through the server.
    let t = get(base, auth, "/v1/canva/designs/DAF2/thumbnail");
    assert_eq!((t.status, t.body.as_slice()), (200, b"\x89PNG thumb".as_slice()));
    assert_eq!(get(base, auth, "/v1/canva/designs/DAF1").json()["design"]["edit_url"], "https://www.canva.com/design/DAF1/edit");
    assert_eq!(get(base, auth, "/v1/canva/designs/NOPE").status, 404);
    assert_eq!(get(base, auth, "/v1/canva/designs/..%2Fx").status, 400);

    // A design the size of a 16:9 slide; sizes outside Canva's limits never reach it.
    let r = post(base, auth, "/v1/canva/designs", json!({"title": "Slide", "width": 1920, "height": 1080}));
    assert_eq!((r.status, r.json()["design"]["id"].as_str()), (200, Some("DNEW")));
    assert_eq!(post(base, auth, "/v1/canva/designs", json!({"width": 10, "height": 1080})).status, 400);

    imports(base, auth, fake);
    exports(base, auth, fake);
}

fn imports(base: &str, auth: &str, fake: &Fake) {
    // Import: the type is checked by its content; the title goes base64 in Import-Metadata.
    let pptx_type = "application/vnd.openxmlformats-officedocument.presentationml.presentation";
    let imp = |ct: &str, body: &[u8]| {
        call(
            "POST",
            &format!("{base}/v1/canva/imports?title=Quarterly%20review"),
            &[("Authorization", auth), ("Content-Type", ct)],
            Some(body.to_vec()),
        )
    };
    assert_eq!(imp("text/plain", b"PK\x03\x04").status, 400);
    assert_eq!(imp(pptx_type, b"not a zip").status, 400);
    assert_eq!(imp(pptx_type, &vec![b'P'; 1024 * 1024 + 100]).status, 413);
    let r = imp(pptx_type, b"PK\x03\x04 a presentation");
    assert_eq!((r.status, r.json()["job"]["id"].as_str()), (200, Some("imp-1")), "{}", String::from_utf8_lossy(&r.body));
    let (_, h, b) = fake.last_to("/imports");
    assert_eq!(b, b"PK\x03\x04 a presentation");
    let meta: Value = serde_json::from_str(header(&h, "import-metadata")).unwrap();
    assert_eq!(meta["title_base64"], base64::engine::general_purpose::STANDARD.encode("Quarterly review"));
    assert_eq!(meta["mime_type"], pptx_type);
    let j = get(base, auth, "/v1/canva/imports/imp-1").json();
    assert_eq!((j["job"]["status"].as_str(), j["job"]["designs"][0]["id"].as_str()), (Some("success"), Some("DIMP")));
}

fn exports(base: &str, auth: &str, fake: &Fake) {
    // Export: polled until done, then the file streams through the server.
    assert_eq!(post(base, auth, "/v1/canva/exports", json!({"design_id": "DIMP", "format": "gif"})).status, 400);
    let r = post(base, auth, "/v1/canva/exports", json!({"design_id": "DIMP", "format": "pptx"}));
    assert_eq!(r.json()["job"]["id"], "exp-1");
    let (_, _, b) = fake.last_to("/exports");
    assert_eq!(serde_json::from_slice::<Value>(&b).unwrap(), json!({"design_id": "DIMP", "format": {"type": "pptx"}}));
    assert_eq!(get(base, auth, "/v1/canva/exports/exp-1").json()["job"]["status"], "in_progress");
    let done = get(base, auth, "/v1/canva/exports/exp-1").json();
    assert_eq!(done["job"]["status"], "success");
    assert_eq!(done["job"]["files"][0], "/v1/canva/exports/exp-1/files/0");
    let f = get(base, auth, "/v1/canva/exports/exp-1/files/0");
    assert_eq!((f.status, f.body.as_slice()), (200, b"file page-1.pptx".as_slice()));
    assert!(f.headers["content-type"].contains("presentationml"));
    assert_eq!(get(base, auth, "/v1/canva/exports/exp-1/files/5").status, 404);
    let bad = get(base, auth, "/v1/canva/exports/exp-bad").json();
    assert_eq!((bad["job"]["status"].as_str(), bad["job"]["error"]["code"].as_str()), (Some("failed"), Some("license_required")));
    assert_eq!(get(base, auth, "/v1/canva/exports/exp-bad/files/0").status, 409);

    // Canva's rate limit comes back as 429 with its Retry-After.
    let r = get(base, auth, "/v1/canva/designs?query=PLEASE_LIMIT");
    assert_eq!((r.status, code(&r), r.headers.get("retry-after").map(String::as_str)), (429, "canva_rate_limited".to_string(), Some("9")));
}

/// Refreshing: after a 401 the server refreshes once and tries again; a token near its end is
/// refreshed first; each refresh token is used once.
fn refreshing(base: &str, auth: &str, fake: &Fake) {
    let before = fake.calls_to("/oauth/token");
    fake.with(|s| s.refuse_once = true);
    assert_eq!(get(base, auth, "/v1/canva/designs").status, 200);
    assert_eq!(fake.calls_to("/oauth/token"), before + 1);
    // Tokens that end in a minute are refreshed before the next call.
    fake.with(|s| s.expires_in = 1);
    fake.with(|s| s.refuse_once = true);
    assert_eq!(get(base, auth, "/v1/canva/designs").status, 200);
    assert_eq!(fake.calls_to("/oauth/token"), before + 2);
    fake.with(|s| s.expires_in = 14_400);
    assert_eq!(get(base, auth, "/v1/canva/designs").status, 200);
    assert_eq!(fake.calls_to("/oauth/token"), before + 3, "the short-lived token was refreshed first");
    let used = fake
        .with(|s| s.seen.iter().filter(|(p, _, _)| p == "/oauth/token").map(|(_, _, b)| form(b).get("refresh_token").cloned()).collect::<Vec<_>>());
    let refreshes: Vec<_> = used.into_iter().flatten().collect();
    let mut unique = refreshes.clone();
    unique.dedup();
    assert_eq!(refreshes, unique, "each refresh token is sent once");
    // When Canva refuses the refresh token, the connection is forgotten.
    fake.with(|s| {
        s.valid_refresh.clear();
        s.refuse_once = true;
    });
    let r = get(base, auth, "/v1/canva/designs");
    assert_eq!((r.status, code(&r)), (412, "not_connected".to_string()));
    assert_eq!(get(base, auth, "/v1/canva").json()["connected"], false);
}

/// The whole flow for one store.
pub(super) fn canva_scenario(base: &str, fake: &Fake) {
    let auth = person(base, "canva-ada@example.com");
    switches_and_consent(base, &auth, fake);
    connect(base, &auth, fake);
    let st = get(base, &auth, "/v1/canva").json();
    assert_eq!(st["connected"], true);
    designs_and_jobs(base, &auth, fake);
    refreshing(base, &auth, fake);

    // Connected again, then disconnected: both tokens revoked at Canva and forgotten.
    connect(base, &auth, fake);
    let r = post(base, &auth, "/v1/canva/disconnect", json!({}));
    assert_eq!(r.json()["connected"], false);
    let revoked = fake.with(|s| s.revoked.clone());
    assert!(revoked.iter().any(|t| t.starts_with("refresh-")) && revoked.iter().any(|t| t.starts_with("access-")), "{revoked:?}");

    // Withdrawing consent disconnects too, and blocks everything again.
    connect(base, &auth, fake);
    let r = post(base, &auth, "/v1/canva/consent", json!({"accept": false}));
    assert_eq!((r.json()["connected"].as_bool(), r.json()["consent"]["given"].as_bool()), (Some(false), Some(false)));
    assert_eq!(get(base, &auth, "/v1/canva/designs").status, 428);

    // An administrator turns Canva off for one account.
    let bob = person(base, "canva-bob@example.com");
    assert_eq!(post(base, &bob, "/v1/canva/consent", json!({"accept": true, "version": canva::NOTICE_VERSION})).status, 200);
    let mut root = Browser::new(base);
    assert_eq!(root.post("/signin", &[("email", ROOT), ("password", ROOT_PASSWORD)], None).0, 303);
    let page = root.get("/admin").2;
    let csrf = Browser::csrf(&page);
    let me = get(base, &bob, "/v1/me").json();
    let bob_id = me["user"]["id"].as_i64().or_else(|| me["id"].as_i64()).unwrap();
    let (s, loc, _) = root.post(&format!("/admin/users/{bob_id}/canva"), &[("csrf", &csrf), ("enabled", "no")], None);
    assert_eq!((s, loc.as_str()), (303, "/admin?done=canva_off"));
    let st = get(base, &bob, "/v1/canva").json();
    assert_eq!(st["reason"], "account");
    assert_eq!(post(base, &bob, "/v1/canva/connect", json!({})).status, 403);

    // Off for everyone: refused.
    switch(base, false);
    assert_eq!(code(&post(base, &auth, "/v1/canva/connect", json!({}))), "canva_disabled");
    // Not signed in.
    assert_eq!(call("GET", &format!("{base}/v1/canva"), &[], None).status, 401);
}

#[test]
fn canva_in_memory() {
    let fake = Fake::start();
    let server = super::documents::server_with(configure::<turaoffice_server::MemoryStore>(&fake));
    canva_scenario(&server.url(), &fake);
}

#[test]
fn canva_without_credentials_is_not_configured() {
    let server = super::documents::server_with(|app| app);
    let base = server.url();
    let auth = person(&base, "plain@example.com");
    let st = get(&base, &auth, "/v1/canva").json();
    assert_eq!((st["available"].as_bool(), st["reason"].as_str()), (Some(false), Some("not_configured")));
    let r = post(&base, &auth, "/v1/canva/connect", json!({}));
    assert_eq!((r.status, code(&r)), (503, "canva_not_configured".to_string()));
}

#[test]
fn an_unknown_or_refused_callback_connects_nothing() {
    let fake = Fake::start();
    let server = super::documents::server_with(configure::<turaoffice_server::MemoryStore>(&fake));
    let base = server.url();
    let auth = person(&base, "cb@example.com");
    switch(&base, true);
    assert_eq!(post(&base, &auth, "/v1/canva/consent", json!({"accept": true, "version": canva::NOTICE_VERSION})).status, 200);
    assert_eq!(call("GET", &format!("{base}/oauth/canva/callback?code=good-code&state=made-up"), &[], None).status, 400);
    let r = post(&base, &auth, "/v1/canva/connect", json!({}));
    let url = url::Url::parse(r.json()["url"].as_str().unwrap()).unwrap();
    let state = url.query_pairs().find(|(k, _)| k == "state").unwrap().1.to_string();
    let denied = call("GET", &format!("{base}/oauth/canva/callback?error=access_denied&state={state}"), &[], None);
    assert!(String::from_utf8_lossy(&denied.body).contains("not connected"));
    assert_eq!(fake.calls_to("/oauth/token"), 0);
    assert_eq!(get(&base, &auth, "/v1/canva").json()["connected"], false);
    // A wrong code: Canva refuses the exchange; nothing is saved.
    let r = post(&base, &auth, "/v1/canva/connect", json!({}));
    let url = url::Url::parse(r.json()["url"].as_str().unwrap()).unwrap();
    let state = url.query_pairs().find(|(k, _)| k == "state").unwrap().1.to_string();
    assert_eq!(call("GET", &format!("{base}/oauth/canva/callback?code=bad&state={state}"), &[], None).status, 502);
    assert_eq!(get(&base, &auth, "/v1/canva").json()["connected"], false);
}

/// The server's set-up with `TURAOFFICE_SECRET_KEY` and Canva pointed at `fake`, but no credentials
/// in the environment: a superadmin enters them on the Admin page.
pub(super) fn configure_without_env<S: Store>(fake: &Fake) -> impl FnOnce(App<S>) -> App<S> + Send + 'static {
    let settings = Settings { client_id: None, client_secret: None, ..canva_settings(fake) };
    move |app| {
        app.with_assist(AssistSettings { secret: Some(SecretKey::from_setting(SECRET).unwrap()), ..AssistSettings::default() }).with_canva(settings)
    }
}

fn root_browser(base: &str) -> (Browser, String) {
    let mut root = Browser::new(base);
    assert_eq!(root.post("/signin", &[("email", ROOT), ("password", ROOT_PASSWORD)], None).0, 303);
    let page = root.get("/admin").2;
    (root, page)
}

/// Saves credentials on the Admin page as the superadmin; the redirect and the page after.
fn save_credentials(base: &str, id: &str, secret: &str) -> (u16, String, String) {
    let (mut root, page) = root_browser(base);
    let csrf = Browser::csrf(&page);
    let r = root.post("/admin/canva/credentials", &[("csrf", &csrf), ("action", "save"), ("client_id", id), ("client_secret", secret)], None);
    let after = root.get("/admin").2;
    assert!(!after.contains(secret) || secret.is_empty(), "the Admin page never shows the client secret");
    (r.0, r.1, if r.0 == 303 { after } else { r.2 })
}

/// Someone who isn't a superadmin posts to the credentials form: refused, nothing changes.
fn refused_for(base: &str, email: &str, page: &str) {
    let mut b = Browser::new(base);
    assert_eq!(b.post("/signin", &[("email", email), ("password", "long enough")], None).0, 303);
    let csrf = Browser::csrf(&b.get(page).2);
    assert!(!csrf.is_empty());
    let (s, _, body) = b.post(
        "/admin/canva/credentials",
        &[("csrf", &csrf), ("action", "save"), ("client_id", "OC-EXAMPLE-INTRUDER"), ("client_secret", "cnvca-EXAMPLE-intruder")],
        None,
    );
    assert_eq!(s, 403, "{body}");
    let (s, _, _) = b.post("/admin/canva/credentials", &[("csrf", &csrf), ("action", "remove")], None);
    assert_eq!(s, 403);
}

/// Credentials entered on the Admin page: refused to others, saved sealed, used for the sign-in and
/// Canva's API, an empty secret keeps the saved one, removal keeps people's connections, and the
/// secret never appears in an answer or page.
pub(super) fn credentials_scenario(base: &str, fake: &Fake) {
    let auth = person(base, "creds-ada@example.com");
    let st = get(base, &auth, "/v1/canva").json();
    assert_eq!(st["reason"], "not_configured", "{st}");
    let (_, page) = root_browser(base);
    assert!(page.contains("Client secret: not set"), "{page}");
    assert!(page.contains("action=\"/admin/canva/credentials\""));
    assert!(!page.contains("Remove credentials"), "nothing to remove yet");

    // Not a superadmin: a person, then an administrator.
    refused_for(base, "creds-ada@example.com", "/account");
    let _bob = person(base, "creds-bob@example.com");
    let (_, root_v) = login(&agent(), base, ROOT, ROOT_PASSWORD, None);
    let root_token = token_of(&root_v);
    let (_, me) = login(&agent(), base, "creds-bob@example.com", "long enough", None);
    let bob_id = me["user"]["id"].as_i64().unwrap();
    let (s, _) = super::roles_site::json_call(
        &agent(),
        "POST",
        &format!("{base}/v1/admin/users/{bob_id}/role"),
        Some(&root_token),
        Some(json!({"role": "admin"})),
    );
    assert_eq!(s, 200);
    refused_for(base, "creds-bob@example.com", "/admin");
    let mut bob = Browser::new(base);
    bob.post("/signin", &[("email", "creds-bob@example.com"), ("password", "long enough")], None);
    let bob_page = bob.get("/admin").2;
    assert!(bob_page.contains("Credentials: not set") && !bob_page.contains("name=\"client_secret\""), "an administrator sees the state only");
    assert_eq!(get(base, &auth, "/v1/canva").json()["reason"], "not_configured");

    // Bad values are refused; a first save needs the secret.
    assert_eq!(save_credentials(base, "has space", CLIENT_SECRET).0, 400);
    assert_eq!(save_credentials(base, CLIENT_ID, "").0, 400);
    // The superadmin saves them.
    let (s, loc, after) = save_credentials(base, CLIENT_ID, CLIENT_SECRET);
    assert_eq!((s, loc.as_str()), (303, "/admin?done=canva_credentials#canva"));
    assert!(after.contains("Client secret: set on ") && after.contains(" by Root Admin"), "{after}");
    assert!(after.contains(&format!("value=\"{CLIENT_ID}\"")), "the client ID is shown back");
    assert!(after.contains("Remove credentials"));
    assert!(!after.contains("set in the server&#39;s environment") && !after.contains("set in the server's environment"));
    assert!(!after.contains(CLIENT_SECRET));

    // Canva now works with them: the sign-in carries the client ID, the token calls the secret.
    switches_and_consent(base, &auth, fake);
    connect(base, &auth, fake);
    assert_eq!(get(base, &auth, "/v1/canva/designs").status, 200);

    // An empty secret keeps the saved one.
    let (s, _, _) = save_credentials(base, CLIENT_ID, "");
    assert_eq!(s, 303);
    assert_eq!(get(base, &auth, "/v1/canva/designs").status, 200);

    // Removed: Canva is not set up, but the person's connection is kept and works once they are back.
    let (mut root, page) = root_browser(base);
    let (s, loc, _) = root.post("/admin/canva/credentials", &[("csrf", &Browser::csrf(&page)), ("action", "remove")], None);
    assert_eq!((s, loc.as_str()), (303, "/admin?done=canva_credentials_removed#canva"));
    assert!(root.get("/admin").2.contains("Client secret: not set"));
    let st = get(base, &auth, "/v1/canva").json();
    assert_eq!((st["reason"].as_str(), st["connected"].as_bool()), (Some("not_configured"), Some(true)), "{st}");
    let r = get(base, &auth, "/v1/canva/designs");
    assert_eq!((r.status, code(&r)), (503, "canva_not_configured".to_string()));
    assert_eq!(save_credentials(base, CLIENT_ID, CLIENT_SECRET).0, 303);
    assert_eq!(get(base, &auth, "/v1/canva/designs").status, 200, "the connection made before is still there");

    // Nothing the server answered holds the secret.
    for path in ["/v1/canva", "/v1/canva/designs"] {
        assert!(!String::from_utf8_lossy(&get(base, &auth, path).body).contains(CLIENT_SECRET), "{path}");
    }
    let r = post(base, &auth, "/v1/canva/connect", json!({}));
    assert!(!String::from_utf8_lossy(&r.body).contains(CLIENT_SECRET));
    switch(base, false);
}

#[test]
fn canva_credentials_from_the_admin_page_in_memory() {
    let fake = Fake::start();
    let server = super::documents::server_with(configure_without_env::<turaoffice_server::MemoryStore>(&fake));
    credentials_scenario(&server.url(), &fake);
}

#[test]
fn the_environment_wins_over_saved_credentials() {
    let fake = Fake::start();
    let server = super::documents::server_with(configure::<turaoffice_server::MemoryStore>(&fake));
    let base = server.url();
    let auth = person(&base, "env@example.com");
    let (s, _, after) = save_credentials(&base, "OC-EXAMPLE-STORED", "cnvca-EXAMPLE-stored-secret");
    assert_eq!(s, 303);
    assert!(after.contains("set in the server's environment") || after.contains("set in the server&#39;s environment"), "{after}");
    assert!(!after.contains("cnvca-EXAMPLE-stored-secret") && !after.contains(CLIENT_SECRET));
    switch(&base, true);
    assert_eq!(post(&base, &auth, "/v1/canva/consent", json!({"accept": true, "version": canva::NOTICE_VERSION})).status, 200);
    // `connect` checks that the sign-in and the code exchange use the environment's client.
    connect(&base, &auth, &fake);
    assert_eq!(get(&base, &auth, "/v1/canva/designs").status, 200);
}

/// The store's Canva records, sealed tokens, and the command line.
pub(super) async fn canva_store<S: Store>(store: &S) {
    use turaoffice_server::CanvaOrg;
    let run = |line: &'static str| super::run(store, line);
    assert_eq!(store.canva_org().await.unwrap(), CanvaOrg { enabled: false }, "off by default");
    assert!(run("canva").await.unwrap().contains("off for everyone"));
    assert!(run("canva --enabled yes").await.unwrap().contains("on for everyone"));
    assert!(store.canva_org().await.unwrap().enabled);
    assert!(run("canva --enabled maybe").await.is_err());
    let id = store.find_account(ROOT).await.unwrap().unwrap().user.id;
    assert!(run("user canva --email root@example.com --enabled no").await.unwrap().contains("off for root@example.com"));
    assert!(store.canva_of(id).await.unwrap().disabled);
    assert_eq!(store.canva_disabled_accounts().await.unwrap(), vec![id]);
    run("user canva --email root@example.com --enabled yes").await.unwrap();
    assert!(store.canva_disabled_accounts().await.unwrap().is_empty());

    canva_store_tokens(store, id).await;
    canva_store_credentials(store, id).await;
}

/// Runs a command line with the server's settings `server`; every secret asked is `typed`.
async fn run_cli<S: Store>(store: &S, args: &str, server: turaoffice_server::cli::Server<'_>, typed: &str) -> Result<String, String> {
    let args: Vec<String> = args.split(' ').map(str::to_string).collect();
    let mut out = Vec::new();
    let mut ask = |_: &str, _: bool| Ok(typed.to_string());
    turaoffice_server::cli::run_with(store, None, server, &args, &mut ask, &mut out).await.map(|()| String::from_utf8(out).unwrap())
}

/// Saved credentials in the store and on the command line (`canva credentials`).
async fn canva_store_credentials<S: Store>(store: &S, root_id: i64) {
    let key = SecretKey::from_setting(SECRET).unwrap();
    assert!(store.canva_credentials().await.unwrap().is_none());
    let sealed = key.seal_for("canva-client-secret", 0, "cnvca-EXAMPLE-one").unwrap();
    store.set_canva_credentials(Some(("OC-EXAMPLE", &sealed)), Some(root_id)).await.unwrap();
    let c = store.canva_credentials().await.unwrap().unwrap();
    assert_eq!((c.client_id.as_str(), c.set_by.as_deref()), ("OC-EXAMPLE", Some("Root Admin")));
    assert!(c.set_at > 1_700_000_000);
    assert_eq!(key.open_for("canva-client-secret", 0, &c.sealed_secret).as_deref(), Some("cnvca-EXAMPLE-one"));
    assert!(!format!("{c:?}").contains(&format!("{:?}", c.sealed_secret)), "Debug hides the sealed secret");

    canva_credentials_command_line(store, &key).await;
}

/// `canva credentials` on the command line.
async fn canva_credentials_command_line<S: Store>(store: &S, key: &SecretKey) {
    use turaoffice_server::cli;
    let with_key = cli::Server { secret: Some(key), canva_env: false };
    let out = run_cli(store, "canva credentials", with_key, "").await.unwrap();
    assert!(out.contains("client ID OC-EXAMPLE") && out.contains("by Root Admin") && !out.contains("cnvca"), "{out}");
    // The secret is never taken from the command line.
    let e = run_cli(store, "canva credentials --client-id OC-EXAMPLE-2 --client-secret cnvca-EXAMPLE-x", with_key, "").await.unwrap_err();
    assert!(e.contains("never taken from the command line"), "{e}");
    // Without TURAOFFICE_SECRET_KEY it can't be sealed.
    let e = run_cli(store, "canva credentials --client-id OC-EXAMPLE-2", cli::Server::default(), "cnvca-EXAMPLE-two").await.unwrap_err();
    assert!(e.contains("TURAOFFICE_SECRET_KEY"), "{e}");
    let out = run_cli(store, "canva credentials --client-id OC-EXAMPLE-2", with_key, "cnvca-EXAMPLE-two").await.unwrap();
    assert!(out.contains("saved") && !out.contains("cnvca"), "{out}");
    let c = store.canva_credentials().await.unwrap().unwrap();
    assert_eq!((c.client_id.as_str(), c.set_by), ("OC-EXAMPLE-2", None));
    assert_eq!(key.open_for("canva-client-secret", 0, &c.sealed_secret).as_deref(), Some("cnvca-EXAMPLE-two"));
    assert!(run_cli(store, "canva credentials --client-id OC-EXAMPLE-3", with_key, "").await.is_err(), "an empty secret is refused");
    let env = cli::Server { secret: Some(key), canva_env: true };
    assert!(run_cli(store, "canva credentials", env, "").await.unwrap().contains("win over saved credentials"));
    assert!(run_cli(store, "canva credentials --clear --client-id OC-EXAMPLE", with_key, "").await.is_err());
    assert!(run_cli(store, "canva credentials --clear", with_key, "").await.unwrap().contains("removed"));
    assert!(store.canva_credentials().await.unwrap().is_none());
    assert!(run_cli(store, "canva credentials", with_key, "").await.unwrap().contains("No Canva credentials"));
}

async fn canva_store_tokens<S: Store>(store: &S, id: i64) {
    use turaoffice_server::CanvaTokens;
    store.set_canva_consent(id, Some(1)).await.unwrap();
    let c = store.canva_of(id).await.unwrap().consent.unwrap();
    assert!(c.version == 1 && c.at > 1_700_000_000);
    store.set_canva_consent(id, None).await.unwrap();
    assert!(store.canva_of(id).await.unwrap().consent.is_none());

    let key = SecretKey::from_setting(SECRET).unwrap();
    let t = CanvaTokens {
        sealed_access: key.seal_for("canva-access", id, "access-x").unwrap(),
        sealed_refresh: key.seal_for("canva-refresh", id, "refresh-x").unwrap(),
        expires_at: 1_900_000_000,
        scope: canva::SCOPES.into(),
        connected_at: 1_800_000_000,
    };
    store.save_canva_tokens(id, &t).await.unwrap();
    let got = store.canva_of(id).await.unwrap().tokens.unwrap();
    assert_eq!((got.expires_at, got.scope.as_str()), (1_900_000_000, canva::SCOPES));
    assert_eq!(key.open_for("canva-access", id, &got.sealed_access).as_deref(), Some("access-x"));
    // A refresh keeps when the account was connected.
    let first = got.connected_at;
    let newer = CanvaTokens { expires_at: 1_950_000_000, connected_at: first + 1000, ..t };
    store.save_canva_tokens(id, &newer).await.unwrap();
    let got = store.canva_of(id).await.unwrap().tokens.unwrap();
    assert_eq!((got.expires_at, got.connected_at), (1_950_000_000, first));
    assert!(store.delete_canva_tokens(id).await.unwrap());
    assert!(!store.delete_canva_tokens(id).await.unwrap());
    assert!(store.canva_of(id).await.unwrap().tokens.is_none());
    assert_eq!(store.canva_of(-5).await.unwrap(), turaoffice_server::CanvaRecord::default());
}

#[test]
fn canva_store_in_memory() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let store = super::seed(turaoffice_server::MemoryStore::new()).await.unwrap();
        canva_store(&store).await;
    });
}
