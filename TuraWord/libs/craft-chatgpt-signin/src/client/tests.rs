//! The whole flow against a local server playing OpenAI: browser, callback, code exchange with PKCE,
//! ID token, scope, storage, refresh with rotation, models, streaming, errors and sign-out.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::*;
use crate::callback::parse_query;
use crate::idtoken::tests::{jwks, sign};
use crate::store::tests::temp_dir;
use crate::testserver::{Req, Resp, TestServer, start};

const CLIENT: &str = "oaiapp_test";

#[derive(Default)]
struct Fake {
    /// The last authorization request's parameters.
    authorize: Vec<(String, String)>,
    /// Grant `chatgpt.tokens.use.direct`.
    plan: bool,
    /// The callback's `state` is replaced with this.
    wrong_state: Option<String>,
    expires_in: u64,
    used_refresh: Vec<String>,
    refreshes: u32,
    refresh_error: Option<&'static str>,
    responses: Option<Resp>,
    revoke_status: u16,
}

fn param(p: &[(String, String)], k: &str) -> String {
    p.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default()
}

fn token_answer(f: &mut Fake, base: &str, r: &Req) -> Resp {
    match r.field("grant_type").as_deref() {
        Some("authorization_code") => {
            let a = &f.authorize;
            let verifier = r.field("code_verifier").unwrap_or_default();
            let good = r.field("client_id").as_deref() == Some(CLIENT)
                && r.field("code").as_deref() == Some("code-1")
                && crate::pkce::challenge(&verifier) == param(a, "code_challenge")
                && r.field("redirect_uri") == Some(param(a, "redirect_uri"))
                && r.field("resource").as_deref() == Some(crate::RESOURCE)
                && r.field("client_secret").is_none();
            if !good {
                return Resp::json(400, &json!({"error": "invalid_grant"}));
            }
            let now = crate::now();
            let id = sign(
                "k1",
                &json!({"iss": base, "aud": CLIENT, "exp": now + 3600, "nonce": param(a, "nonce"), "sub": "user-1", "email": "writer@example.com"}),
            );
            let scope = if f.plan { "chatgpt.tokens.use.direct email offline_access openid profile resource.invoke" } else { "email openid profile" };
            Resp::json(
                200,
                &json!({"access_token": "at-0", "refresh_token": "rt-0", "id_token": id, "token_type": "Bearer", "expires_in": f.expires_in, "scope": scope}),
            )
        }
        Some("refresh_token") => {
            let rt = r.field("refresh_token").unwrap_or_default();
            if let Some(e) = f.refresh_error {
                return Resp::json(400, &json!({"error": e}));
            }
            if f.used_refresh.contains(&rt) || r.field("client_id").as_deref() != Some(CLIENT) || r.field("scope").is_some() {
                return Resp::json(400, &json!({"error": "refresh_token_reused"}));
            }
            f.used_refresh.push(rt);
            f.refreshes += 1;
            let n = f.refreshes;
            Resp::json(
                200,
                &json!({"access_token": format!("at-{n}"), "refresh_token": format!("rt-{n}"), "expires_in": 3600, "scope": "chatgpt.tokens.use.direct openid"}),
            )
        }
        _ => Resp::json(400, &json!({"error": "unsupported_grant_type"})),
    }
}

fn server(fake: Arc<Mutex<Fake>>) -> TestServer {
    let base_cell: Arc<Mutex<String>> = Arc::default();
    let base_for = base_cell.clone();
    let s = start(move |r| {
        let base = base_for.lock().unwrap().clone();
        let mut f = fake.lock().unwrap();
        match (r.method.as_str(), r.path.as_str()) {
            ("POST", "/api/accounts/oauth/token") => token_answer(&mut f, &base, r),
            ("GET", "/.well-known/jwks.json") => Resp::json(200, &jwks("k1")),
            ("POST", "/api/accounts/oauth/revoke") => Resp { status: f.revoke_status, content_type: "text/plain", body: String::new() },
            ("GET", "/v1/models") if r.header("authorization").is_some_and(|h| h.starts_with("Bearer at-")) => Resp::json(
                200,
                &json!({"models": [{"slug": "m-flag", "display_name": "Flagship", "visibility": "list"}, {"slug": "m-hidden", "visibility": "hide"}]}),
            ),
            ("POST", "/v1/responses") => f.responses.take().unwrap_or_else(|| {
                Resp::sse(
                    "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Done\"}\n\n\
                     data: {\"type\":\"response.completed\",\"response\":{\"model\":\"m-flag\"}}\n\n",
                )
            }),
            _ => Resp::json(404, &json!({"error": "not_found"})),
        }
    });
    *base_cell.lock().unwrap() = s.base.clone();
    s
}

/// A client whose "browser" records the authorization request and answers the loopback callback
/// as OpenAI would after the person approves.
fn client(fake: Arc<Mutex<Fake>>, base: &str, dir: &std::path::Path) -> ChatGpt {
    let mut config = Config::new("TuraWord", dir);
    config.endpoints = Endpoints::under(base);
    config.preferred_port = 0;
    config.callback_timeout = Duration::from_secs(20);
    let opener: BrowserOpener = Box::new(move |url: &str| {
        let q = url.split_once('?').map(|x| x.1).unwrap_or_default();
        let p = parse_query(q);
        let mut f = fake.lock().unwrap();
        f.authorize = p.clone();
        let state = f.wrong_state.clone().unwrap_or_else(|| param(&p, "state"));
        let new_registration = param(&p, "client_id") == crate::DYNAMIC_CLIENT;
        let mut back = format!("{}?code=code-1&state={}", param(&p, "redirect_uri"), authorize::encode(&state));
        if new_registration {
            back.push_str(&format!("&client_id={CLIENT}"));
        }
        std::thread::spawn(move || {
            let (host_port, path) = back.trim_start_matches("http://").split_once('/').unwrap();
            let mut s = std::net::TcpStream::connect(host_port).unwrap();
            use std::io::{Read, Write};
            write!(s, "GET /{path} HTTP/1.1\r\nHost: {host_port}\r\n\r\n").unwrap();
            let mut out = String::new();
            let _ = s.read_to_string(&mut out);
        });
        Ok(())
    });
    ChatGpt::new(config, opener)
}

fn setup(name: &str, plan: bool) -> (Arc<Mutex<Fake>>, TestServer, ChatGpt, std::path::PathBuf) {
    let fake = Arc::new(Mutex::new(Fake { plan, expires_in: 3600, revoke_status: 200, ..Fake::default() }));
    let s = server(fake.clone());
    let dir = temp_dir(name);
    let c = client(fake.clone(), &s.base, &dir);
    (fake, s, c, dir)
}

fn ask(c: &ChatGpt) -> Result<Answer, Error> {
    let req = ResponseRequest { model: "m-flag".into(), instructions: "Improve.".into(), history: vec![], input: "text".into() };
    let mut seen = String::new();
    let r = c.respond(&req, &AtomicBool::new(false), &mut |t| seen.push_str(t));
    if let Ok(a) = &r {
        assert_eq!(a.text, seen);
    }
    r
}

#[test]
fn a_first_sign_in_registers_stores_the_issued_client_and_can_ask() {
    let (fake, s, c, dir) = setup("first", true);
    assert_eq!(c.account(), None);
    let acc = c.sign_in(SignInKind::Continue, &AtomicBool::new(false)).unwrap();
    assert_eq!(acc, Account { email: "writer@example.com".into(), subject: "user-1".into(), client_id: CLIENT.into(), plan_usage: true });
    {
        let f = fake.lock().unwrap();
        assert_eq!(param(&f.authorize, "client_id"), "dynamic_agent_client");
        assert_eq!(param(&f.authorize, "agent_name_hint"), "TuraWord");
        assert!(param(&f.authorize, "redirect_uri").starts_with("http://127.0.0.1:"));
        assert!(param(&f.authorize, "redirect_uri").ends_with("/auth/callback"));
    }
    let data = c.store().load().unwrap();
    let rec = data.active().unwrap();
    assert_eq!(rec.client_id, CLIENT);
    assert!(data.ext_agent_host_id.starts_with("urn:uuid:"));
    assert_eq!(c.account(), Some(acc));
    assert_eq!(c.models().unwrap(), vec![Model { slug: "m-flag".into(), display_name: "Flagship".into() }]);
    assert_eq!(ask(&c).unwrap(), Answer { text: "Done".into(), model: "m-flag".into() });
    let sent: serde_json::Value = serde_json::from_str(&s.to("/v1/responses")[0].body).unwrap();
    assert_eq!(sent["store"], json!(false));
    assert_eq!(sent["stream"], json!(true));
    assert_eq!(s.to("/v1/responses")[0].header("authorization"), Some("Bearer at-0"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn signing_in_again_reuses_the_client_and_host_with_hints() {
    let (fake, _s, c, dir) = setup("again", true);
    c.sign_in(SignInKind::Continue, &AtomicBool::new(false)).unwrap();
    let host = c.store().load().unwrap().ext_agent_host_id;
    c.sign_in(SignInKind::Continue, &AtomicBool::new(false)).unwrap();
    let f = fake.lock().unwrap();
    assert_eq!(param(&f.authorize, "client_id"), CLIENT);
    assert_eq!(param(&f.authorize, "agent_name_hint"), "");
    assert_eq!(param(&f.authorize, "ext_agent_host_id"), host);
    assert!(!param(&f.authorize, "id_token_hint").is_empty());
    assert_eq!(param(&f.authorize, "login_hint"), "writer@example.com");
    drop(f);
    assert_eq!(c.store().load().unwrap().accounts.len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_callback_for_another_attempt_is_refused_and_nothing_is_saved() {
    let (fake, s, c, dir) = setup("state", true);
    fake.lock().unwrap().wrong_state = Some("forged".into());
    assert_eq!(c.sign_in(SignInKind::Continue, &AtomicBool::new(false)), Err(Error::StateMismatch));
    assert!(s.to("/api/accounts/oauth/token").is_empty(), "no code exchange");
    assert_eq!(c.account(), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn without_the_plan_scope_the_sign_in_is_kept_but_requests_are_refused() {
    let (_fake, s, c, dir) = setup("noscope", false);
    let acc = c.sign_in(SignInKind::Continue, &AtomicBool::new(false)).unwrap();
    assert!(!acc.plan_usage);
    assert_eq!(ask(&c), Err(Error::NoPlanScope));
    assert!(s.to("/v1/responses").is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn refresh_rotates_the_refresh_token_and_saves_it_with_the_access_token() {
    let (fake, s, c, dir) = setup("refresh", true);
    fake.lock().unwrap().expires_in = 60; // inside the refresh margin
    c.sign_in(SignInKind::Continue, &AtomicBool::new(false)).unwrap();
    assert_eq!(c.access_token().unwrap(), "at-1");
    let rec = c.store().load().unwrap().active().cloned().unwrap();
    assert_eq!(rec.refresh_token.as_deref(), Some("rt-1"));
    assert!(rec.expires_at > crate::now() + 3000);
    // Fresh now: no further refresh.
    assert_eq!(c.access_token().unwrap(), "at-1");
    assert_eq!(s.to("/api/accounts/oauth/token").len(), 2);
    // Expire it again: the rotated token (not the used one) is sent.
    let mut data = c.store().load().unwrap();
    data.active_mut().unwrap().expires_at = 0;
    c.store().save(&data).unwrap();
    assert_eq!(c.access_token().unwrap(), "at-2");
    let reqs = s.to("/api/accounts/oauth/token");
    assert_eq!(reqs.last().unwrap().field("refresh_token").as_deref(), Some("rt-1"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_refresh_token_that_cannot_be_used_clears_the_tokens() {
    let (fake, _s, c, dir) = setup("badrefresh", true);
    fake.lock().unwrap().expires_in = 0;
    c.sign_in(SignInKind::Continue, &AtomicBool::new(false)).unwrap();
    fake.lock().unwrap().refresh_error = Some("invalid_grant");
    assert_eq!(ask(&c), Err(Error::SignInAgain));
    assert_eq!(c.account(), None);
    // The registration stays for the next sign-in.
    assert_eq!(c.store().load().unwrap().active().map(|r| r.client_id.clone()), Some(CLIENT.into()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_usage_limit_and_a_stream_without_completion_are_errors() {
    let (fake, _s, c, dir) = setup("limit", true);
    c.sign_in(SignInKind::Continue, &AtomicBool::new(false)).unwrap();
    fake.lock().unwrap().responses =
        Some(Resp::json(429, &json!({"error": {"code": "subscription_sharing_usage_limit_exceeded", "message": "limit"}})));
    assert_eq!(ask(&c), Err(Error::UsageLimit));
    fake.lock().unwrap().responses = Some(Resp::sse("data: {\"type\":\"response.output_text.delta\",\"delta\":\"x\"}\n\n"));
    assert_eq!(ask(&c), Err(Error::NoCompletion));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sign_out_revokes_then_clears_tokens_and_reports_an_unconfirmed_revocation() {
    let (fake, s, c, dir) = setup("signout", true);
    c.sign_in(SignInKind::Continue, &AtomicBool::new(false)).unwrap();
    assert_eq!(c.sign_out().unwrap(), SignedOut { revoked: true });
    let rev = s.to("/api/accounts/oauth/revoke");
    assert_eq!(rev[0].field("token").as_deref(), Some("rt-0"));
    assert_eq!(rev[0].field("token_type_hint").as_deref(), Some("refresh_token"));
    assert_eq!(rev[0].field("client_id").as_deref(), Some(CLIENT));
    assert_eq!(c.account(), None);
    let data = c.store().load().unwrap();
    let rec = data.active().unwrap();
    assert!(rec.id_token.is_none() && rec.refresh_token.is_none());
    assert!(!data.ext_agent_host_id.is_empty());
    // A refused revocation still clears the tokens, and says so.
    c.sign_in(SignInKind::Continue, &AtomicBool::new(false)).unwrap();
    fake.lock().unwrap().revoke_status = 400;
    assert_eq!(c.sign_out().unwrap(), SignedOut { revoked: false });
    assert_eq!(c.account(), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_cancelled_sign_in_stops_waiting() {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let s = server(fake.clone());
    let dir = temp_dir("cancel");
    let mut config = Config::new("TuraExcel", &dir);
    config.endpoints = Endpoints::under(&s.base);
    config.preferred_port = 0;
    let c = ChatGpt::new(config, Box::new(|_| Ok(())));
    assert_eq!(c.sign_in(SignInKind::Continue, &AtomicBool::new(true)), Err(Error::Cancelled));
    let _ = std::fs::remove_dir_all(dir);
}
