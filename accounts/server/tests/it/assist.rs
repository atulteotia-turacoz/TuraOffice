//! The AI writing assistant (`docs/ai-assistant.md`) over real HTTP, against a small fake of
//! Anthropic's and OpenAI's APIs started here, so no test reaches the internet or uses a real key:
//! the status, saving and removing keys on the website (and that a key never comes back), the
//! request checks, `no_key`, `assist_disabled`, the size limit, the rate limit, both providers'
//! success paths, refusals, truncation, provider errors without the key, and the organisation's key.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use turaoffice_server::Running;
use turaoffice_server::assist::secret::SecretKey;
use turaoffice_server::assist::{self, Mode, Settings};

use super::documents::{Res, call, server_with};
use super::roles_site::{Browser, agent, json_call, login, token_of};
use super::{ROOT, ROOT_PASSWORD};

const SECRET: &str = "test secret for the assistant, long enough to use";
const CLAUDE_KEY: &str = "sk-ant-api03-TESTKEYTESTKEY-wxyz";
const OPENAI_KEY: &str = "sk-proj-TESTOPENAIKEY-9876";
const ORG_KEY: &str = "sk-ant-api03-ORGANISATIONKEY-0000";

/// One request the fake got: the path, the headers (lowercase names) and the JSON body.
#[derive(Clone, Debug)]
struct Seen {
    path: String,
    headers: Vec<(String, String)>,
    body: Value,
}

impl Seen {
    fn header(&self, name: &str) -> &str {
        self.headers.iter().find(|(k, _)| k == name).map_or("", |(_, v)| v.as_str())
    }
}

/// A fake of both providers on a free port. What it answers depends on words in the last message:
/// PLEASE_REFUSE, PLEASE_FAIL (a 401 that quotes the key), PLEASE_CUT (the token limit) and
/// PLEASE_FALL_BACK (Claude: a refusal fallback mid-answer).
pub(super) struct Fake {
    url: String,
    calls: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Fake {
    pub(super) fn start() -> Fake {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (c, s) = (calls.clone(), seen.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (c, s) = (c.clone(), s.clone());
                std::thread::spawn(move || answer(stream, &c, &s));
            }
        });
        Fake { url, calls, seen }
    }

    fn last(&self) -> Seen {
        self.seen.lock().unwrap().last().cloned().unwrap()
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

fn last_message(body: &Value) -> String {
    let list = body.get("messages").or_else(|| body.get("input")).and_then(Value::as_array).cloned().unwrap_or_default();
    let content = &list.last().unwrap()["content"];
    match content {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn answer(stream: TcpStream, calls: &AtomicUsize, seen: &Mutex<Vec<Seen>>) {
    let mut r = BufReader::new(stream.try_clone().unwrap());
    let mut first = String::new();
    if r.read_line(&mut first).is_err() {
        return;
    }
    let path = first.split(' ').nth(1).unwrap_or("").to_string();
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
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    calls.fetch_add(1, Ordering::SeqCst);
    let said = last_message(&body);
    let model = body["model"].as_str().unwrap_or("").to_string();
    seen.lock().unwrap().push(Seen { path: path.clone(), headers: headers.clone(), body });
    let key = headers.iter().find(|(k, _)| k == "x-api-key" || k == "authorization").map(|(_, v)| v.clone()).unwrap_or_default();
    let (status, reply) = if path.ends_with("/v1/messages") {
        claude_reply(&said, &model, &key)
    } else if path.ends_with("/v1/responses") {
        openai_reply(&said, &model, &key)
    } else {
        (404, json!({"error": "not found"}))
    };
    let body = reply.to_string();
    let mut w = stream;
    let _ = write!(w, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
}

fn claude_reply(said: &str, model: &str, key: &str) -> (u16, Value) {
    if said.contains("PLEASE_FAIL") {
        return (401, json!({"type": "error", "error": {"type": "authentication_error", "message": format!("invalid x-api-key {key}")}}));
    }
    let message = |content: Value, stop: &str| {
        json!({"id": "msg_1", "type": "message", "role": "assistant", "model": model, "content": content,
               "stop_reason": stop, "stop_sequence": null, "usage": {"input_tokens": 10, "output_tokens": 5}})
    };
    if said.contains("PLEASE_REFUSE") {
        return (200, message(json!([]), "refusal"));
    }
    if said.contains("PLEASE_CUT") {
        return (200, message(json!([{"type": "text", "text": "Half an ans"}]), "max_tokens"));
    }
    if said.contains("PLEASE_FALL_BACK") {
        let content = json!([
            {"type": "text", "text": "from the model that declined"},
            {"type": "fallback", "from": {"model": model}, "to": {"model": "claude-opus-4-8"}, "trigger": {"type": "refusal"}},
            {"type": "text", "text": "From the fallback."}
        ]);
        let mut m = message(content, "end_turn");
        m["model"] = json!("claude-opus-4-8");
        return (200, m);
    }
    (200, message(json!([{"type": "thinking", "thinking": "", "signature": "sig"}, {"type": "text", "text": "Claude's answer."}]), "end_turn"))
}

fn openai_reply(said: &str, model: &str, key: &str) -> (u16, Value) {
    if said.contains("PLEASE_FAIL") {
        return (
            401,
            json!({"error": {"message": format!("Incorrect API key provided: {key}."), "type": "invalid_request_error", "code": "invalid_api_key"}}),
        );
    }
    let content = if said.contains("PLEASE_REFUSE") {
        json!([{"type": "refusal", "refusal": "I can't help with that."}])
    } else {
        json!([{"type": "output_text", "text": "ChatGPT's answer.", "annotations": []}])
    };
    let status = if said.contains("PLEASE_CUT") { "incomplete" } else { "completed" };
    (
        200,
        json!({"id": "resp_1", "object": "response", "model": format!("{model}-2026"), "status": status,
                 "incomplete_details": if said.contains("PLEASE_CUT") { json!({"reason": "max_output_tokens"}) } else { Value::Null },
                 "output": [{"type": "message", "id": "m1", "role": "assistant", "status": "completed", "content": content}]}),
    )
}

pub(super) fn settings(fake: &Fake) -> Settings {
    Settings {
        secret: Some(SecretKey::from_setting(SECRET).unwrap()),
        anthropic_url: Some(fake.url.clone()),
        openai_url: fake.url.clone(),
        ..Settings::default()
    }
}

fn server(s: Settings) -> Running {
    server_with(move |app| app.with_assist(s))
}

/// A new account, signed in on the website and with a bearer token: the browser and the header.
fn person(base: &str, email: &str) -> (Browser, String) {
    let mut b = Browser::new(base);
    let form = [("display_name", "Ada"), ("email", email), ("password", "long enough")];
    assert_eq!(b.post("/signup", &form, None).0, 303);
    let (s, v) = login(&agent(), base, email, "long enough", None);
    assert_eq!(s, 200, "{v}");
    (b, format!("Bearer {}", token_of(&v)))
}

fn status(base: &str, auth: &str) -> Res {
    call("GET", &format!("{base}/v1/assist"), &[("Authorization", auth)], None)
}

fn ask(base: &str, auth: &str, body: Value) -> Res {
    call("POST", &format!("{base}/v1/assist"), &[("Authorization", auth), ("Content-Type", "application/json")], Some(body.to_string().into_bytes()))
}

fn save_key(b: &mut Browser, provider: &str, key: &str) -> (u16, String, String) {
    let csrf = Browser::csrf(&b.get("/account").2);
    b.post("/account/assist/key", &[("csrf", &csrf), ("provider", provider), ("key", key)], None)
}

fn code(r: &Res) -> String {
    r.json()["error"].as_str().unwrap_or_default().to_string()
}

#[test]
fn keys_are_saved_on_the_website_and_never_come_back() {
    let fake = Fake::start();
    let server = server(settings(&fake));
    keys_scenario(&server.url(), &fake);
}

/// A new account's status, and the saves the website refuses.
fn nothing_saved_yet(base: &str, ada: &mut Browser, auth: &str) {
    let r = status(base, auth);
    assert_eq!(r.status, 200);
    let v = r.json();
    assert_eq!(v["enabled"], true);
    assert_eq!(v["providers"], json!([]));
    assert_eq!(v["preferred"], Value::Null);
    assert_eq!(v["own_keys"], json!({"claude": false, "openai": false}));
    assert_eq!(v["org_key"], false);
    assert!(v["notice"].as_str().unwrap().contains("Anthropic"));

    // The account page has the section; a key of the wrong shape is refused.
    let page = ada.get("/account").2;
    assert!(page.contains("AI assistant") && page.contains("/account/assist/key"), "{page}");
    let (s, _, page) = save_key(ada, "claude", OPENAI_KEY);
    assert_eq!(s, 400);
    assert!(page.contains("sk-ant-"), "{page}");
    let (s, _, _) = save_key(ada, "gemini", CLAUDE_KEY);
    assert_eq!(s, 400);
    // From another site: refused.
    let csrf = Browser::csrf(&ada.get("/account").2);
    let fields = [("csrf", csrf.as_str()), ("provider", "claude"), ("key", CLAUDE_KEY)];
    assert_eq!(ada.post("/account/assist/key", &fields, Some("https://evil.example")).0, 403);
    assert_eq!(ada.post("/account/assist/key", &[("csrf", "wrong"), ("provider", "claude"), ("key", CLAUDE_KEY)], None).0, 403);
}

/// Saving, replacing and removing keys on the website, on a server whose assistant talks to
/// `fake` (every store must pass it).
pub(super) fn keys_scenario(base: &str, fake: &Fake) {
    let base = base.to_string();
    let (mut ada, auth) = person(&base, "ada@example.com");

    nothing_saved_yet(&base, &mut ada, &auth);

    // Saved: only the last four characters show, anywhere.
    let (s, loc, _) = save_key(&mut ada, "claude", CLAUDE_KEY);
    assert_eq!((s, loc.as_str()), (303, "/account?done=assist_key#ai"));
    let page = ada.get("/account?done=assist_key").2;
    assert!(page.contains("ending in …wxyz") && page.contains("stored encrypted"), "{page}");
    assert!(!page.contains("TESTKEY"), "the key is on the page");
    let r = status(&base, &auth);
    assert!(!String::from_utf8_lossy(&r.body).contains("TESTKEY"));
    assert_eq!(r.json()["providers"], json!(["claude"]));
    assert_eq!(r.json()["own_keys"], json!({"claude": true, "openai": false}));
    let me = call("GET", &format!("{base}/v1/me"), &[("Authorization", &auth)], None);
    assert!(!String::from_utf8_lossy(&me.body).contains("TESTKEY"));

    // Both keys and a preference.
    assert_eq!(save_key(&mut ada, "openai", OPENAI_KEY).0, 303);
    let csrf = Browser::csrf(&ada.get("/account").2);
    assert_eq!(ada.post("/account/assist/preferred", &[("csrf", &csrf), ("preferred", "openai")], None).0, 303);
    let v = status(&base, &auth).json();
    assert_eq!((v["providers"].clone(), v["preferred"].clone()), (json!(["claude", "openai"]), json!("openai")));
    assert_eq!(ada.post("/account/assist/preferred", &[("csrf", &csrf), ("preferred", "bard")], None).0, 400);

    // Replacing keeps one key; the newest is used.
    assert_eq!(save_key(&mut ada, "claude", "sk-ant-api03-REPLACEDKEY-abcd").0, 303);
    let page = ada.get("/account").2;
    assert!(page.contains("…abcd") && !page.contains("…wxyz"));
    let r = ask(&base, &auth, json!({"app": "turaword", "action": "improve", "text": "Teh drug works.", "provider": "claude"}));
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(fake.last().header("authorization"), "Bearer sk-ant-api03-REPLACEDKEY-abcd");

    // Removing.
    let csrf = Browser::csrf(&ada.get("/account").2);
    assert_eq!(ada.post("/account/assist/remove", &[("csrf", &csrf), ("provider", "claude")], None).0, 303);
    assert_eq!(status(&base, &auth).json()["providers"], json!(["openai"]));
    let r = ask(&base, &auth, json!({"app": "turaword", "action": "improve", "text": "x", "provider": "claude"}));
    assert_eq!((r.status, code(&r)), (412, "no_key".to_string()));
}

#[test]
fn claude_gets_the_settings_and_the_text_as_data() {
    let fake = Fake::start();
    let server = server(settings(&fake));
    let base = server.url();
    let (mut ada, auth) = person(&base, "ada@example.com");
    assert_eq!(save_key(&mut ada, "claude", CLAUDE_KEY).0, 303);

    let r = ask(
        &base,
        &auth,
        json!({"app": "turaword", "action": "improve", "text": "Patients recieved 5 mg/kg of drug X [12].", "instruction": "UK spelling", "language": "en-GB"}),
    );
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(r.json(), json!({"text": "Claude's answer.", "provider": "claude", "model": "claude-opus-5-6", "truncated": false}));
    let seen = fake.last();
    assert_eq!(seen.path, "/v1/messages");
    // The SDK sends the key as a bearer token.
    assert_eq!(seen.header("authorization"), format!("Bearer {CLAUDE_KEY}"), "{:?}", seen.headers);
    assert!(seen.header("anthropic-beta").contains(assist::providers::FALLBACK_BETA), "{:?}", seen.headers);
    let b = &seen.body;
    assert_eq!(b["model"], "claude-opus-5-6");
    assert_eq!(b["max_tokens"], 16_000);
    assert_eq!(b["thinking"]["type"], "adaptive");
    assert_eq!(b["output_config"]["effort"], "medium");
    assert_eq!(b["fallbacks"], "default");
    let system = b["system"].as_str().unwrap_or_else(|| b["system"][0]["text"].as_str().unwrap());
    assert!(system.contains("Never invent references") && system.contains("en-GB"), "{system}");
    let said = last_message(b);
    assert!(said.contains("<document_text>\nPatients recieved 5 mg/kg of drug X [12].\n</document_text>"), "{said}");
    assert!(said.contains("UK spelling"));

    // A follow-up carries the conversation.
    let r = ask(
        &base,
        &auth,
        json!({"app": "turappt", "action": "ask", "instruction": "Shorter?", "history": [
            {"role": "user", "content": "What is an AE?"}, {"role": "assistant", "content": "An adverse event."}]}),
    );
    assert_eq!(r.status, 200);
    let msgs = fake.last().body["messages"].as_array().unwrap().clone();
    assert_eq!(msgs.len(), 3);
    assert_eq!((msgs[0]["role"].as_str(), msgs[1]["role"].as_str(), msgs[2]["role"].as_str()), (Some("user"), Some("assistant"), Some("user")));

    // Truncated, a fallback mid-answer, a refusal, and an error that quotes the key.
    let r = ask(&base, &auth, json!({"app": "turaword", "action": "expand", "text": "PLEASE_CUT"}));
    assert_eq!((r.status, r.json()["truncated"].as_bool(), r.json()["text"].as_str()), (200, Some(true), Some("Half an ans")));
    let r = ask(&base, &auth, json!({"app": "turaword", "action": "expand", "text": "PLEASE_FALL_BACK"}));
    assert_eq!((r.status, r.json()["text"].as_str(), r.json()["model"].as_str()), (200, Some("From the fallback."), Some("claude-opus-4-8")));
    let r = ask(&base, &auth, json!({"app": "turaword", "action": "expand", "text": "PLEASE_REFUSE"}));
    assert_eq!((r.status, code(&r)), (502, "provider_error".to_string()));
    assert!(r.json()["message"].as_str().unwrap().contains("declined"));
    let r = ask(&base, &auth, json!({"app": "turaword", "action": "expand", "text": "PLEASE_FAIL"}));
    assert_eq!((r.status, code(&r)), (502, "provider_error".to_string()));
    let body = String::from_utf8_lossy(&r.body).to_string();
    assert!(body.contains("401") && !body.contains("TESTKEY"), "{body}");
}

#[test]
fn openai_and_the_organisation_key() {
    let fake = Fake::start();
    let mut s = settings(&fake);
    s.mode = Mode::All;
    s.claude_org_key = Some(ORG_KEY.into());
    s.openai_model = "gpt-test".into();
    let server = server(s);
    let base = server.url();
    let (mut ada, auth) = person(&base, "ada@example.com");

    // Without a key of their own, the organisation's Claude key.
    let v = status(&base, &auth).json();
    assert_eq!((v["providers"].clone(), v["org_key"].clone(), v["own_keys"]["claude"].clone()), (json!(["claude"]), json!(true), json!(false)));
    let r = ask(&base, &auth, json!({"app": "turaexcel", "action": "formula", "instruction": "sum of column B where A is \"yes\""}));
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(fake.last().header("authorization"), format!("Bearer {ORG_KEY}"));
    assert!(fake.last().body["system"].to_string().contains("starting with ="));
    let r = ask(&base, &auth, json!({"app": "turaexcel", "action": "explain", "text": "=SUM(A1:A3)", "provider": "openai"}));
    assert_eq!((r.status, code(&r)), (412, "no_key".to_string()));

    // Their own OpenAI key.
    assert_eq!(save_key(&mut ada, "openai", OPENAI_KEY).0, 303);
    let r = ask(
        &base,
        &auth,
        json!({"app": "turaword", "action": "mom", "text": "Ana: we start the trial in May. Ben will draft the SAP by Friday.", "provider": "openai"}),
    );
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(r.json(), json!({"text": "ChatGPT's answer.", "provider": "openai", "model": "gpt-test-2026", "truncated": false}));
    let seen = fake.last();
    assert_eq!(seen.path, "/v1/responses");
    assert_eq!(seen.header("authorization"), format!("Bearer {OPENAI_KEY}"));
    assert_eq!(seen.body["store"], false);
    assert_eq!(seen.body["model"], "gpt-test");
    assert!(seen.body["instructions"].as_str().unwrap().contains("Action items"));
    let r = ask(&base, &auth, json!({"app": "turaword", "action": "shorten", "text": "PLEASE_CUT", "provider": "openai"}));
    assert_eq!((r.status, r.json()["truncated"].as_bool()), (200, Some(true)));
    let r = ask(&base, &auth, json!({"app": "turaword", "action": "shorten", "text": "PLEASE_REFUSE", "provider": "openai"}));
    assert_eq!((r.status, code(&r)), (502, "provider_error".to_string()));
    let r = ask(&base, &auth, json!({"app": "turaword", "action": "shorten", "text": "PLEASE_FAIL", "provider": "openai"}));
    let body = String::from_utf8_lossy(&r.body).to_string();
    assert_eq!(r.status, 502);
    assert!(!body.contains("TESTOPENAIKEY"), "{body}");
}

#[test]
fn checks_come_first_and_nothing_is_sent_when_they_fail() {
    let fake = Fake::start();
    let server = server(settings(&fake));
    let base = server.url();

    // Not signed in.
    let r = call("POST", &format!("{base}/v1/assist"), &[("Content-Type", "application/json")], Some(b"{}".to_vec()));
    assert_eq!((r.status, code(&r)), (401, "not_signed_in".to_string()));
    assert_eq!(call("GET", &format!("{base}/v1/assist"), &[], None).status, 401);

    let (mut ada, auth) = person(&base, "ada@example.com");
    // No key at all.
    let r = ask(&base, &auth, json!({"app": "turaword", "action": "improve", "text": "x"}));
    assert_eq!((r.status, code(&r)), (412, "no_key".to_string()));
    assert_eq!(save_key(&mut ada, "claude", CLAUDE_KEY).0, 303);

    for bad in [
        json!({"app": "excel", "action": "improve", "text": "x"}),
        json!({"app": "turaword", "action": "jailbreak", "text": "x"}),
        json!({"app": "turaword", "action": "improve", "text": " "}),
        json!({"app": "turaword", "action": "translate", "text": "x"}),
        json!({"app": "turaword", "action": "improve", "text": "x", "provider": "gemini"}),
        json!({"app": "turaword", "action": "ask", "instruction": "x", "history": [{"role": "assistant", "content": "a"}]}),
        json!({"text": 5}),
    ] {
        let r = ask(&base, &auth, bad.clone());
        assert_eq!((r.status, code(&r)), (400, "bad_request".to_string()), "{bad}");
    }
    // Too much text, whether the fields add up or the body itself is too large.
    let r = ask(&base, &auth, json!({"app": "turaword", "action": "summarize", "text": "a".repeat(assist::MAX_TEXT_BYTES + 1)}));
    assert_eq!((r.status, code(&r)), (413, "too_large".to_string()));
    let r = ask(&base, &auth, json!({"app": "turaword", "action": "summarize", "text": "\u{1}".repeat(200_000)}));
    assert_eq!(r.status, 413);
    // 400,000 bytes is the most.
    let r = ask(&base, &auth, json!({"app": "turaword", "action": "summarize", "text": "é".repeat(assist::MAX_TEXT_BYTES / 2)}));
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(fake.calls(), 1, "only the last request reached the provider");

    // An app the account may not use.
    let (s, v) = login(&agent(), &base, ROOT, ROOT_PASSWORD, None);
    assert_eq!(s, 200, "{v}");
    let root = format!("Bearer {}", token_of(&v));
    let id = call("GET", &format!("{base}/v1/me"), &[("Authorization", &auth)], None).json()["id"].as_i64().unwrap();
    let (s, _) = json_call(&agent(), "POST", &format!("{base}/v1/admin/users/{id}/apps"), Some(&token_of(&v)), Some(json!({"apps": ["turaword"]})));
    assert_eq!(s, 200);
    let r = ask(&base, &auth, json!({"app": "turappt", "action": "improve", "text": "x"}));
    assert_eq!((r.status, code(&r)), (403, "no_app_access".to_string()));
    let _ = root;

    // The browser versions need the form token, like every change.
    let cookie = ada.cookie.clone().unwrap();
    let csrf = Browser::csrf(&ada.get("/account").2);
    let url = format!("{base}/v1/assist");
    let body = || Some(json!({"app": "turaword", "action": "improve", "text": "x"}).to_string().into_bytes());
    let r = call("POST", &url, &[("Cookie", &cookie), ("Content-Type", "application/json")], body());
    assert_eq!((r.status, code(&r)), (403, "forbidden".to_string()));
    let r = call("POST", &url, &[("Cookie", &cookie), ("Content-Type", "application/json"), ("X-CSRF-Token", &csrf)], body());
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(call("GET", &url, &[("Cookie", &cookie)], None).status, 200);
}

#[test]
fn off_for_the_server_or_one_account() {
    let fake = Fake::start();
    let mut off = settings(&fake);
    off.mode = Mode::Off;
    let server1 = server(off);
    let base = server1.url();
    let (mut ada, auth) = person(&base, "ada@example.com");
    assert_eq!(save_key(&mut ada, "claude", CLAUDE_KEY).0, 303);
    let v = status(&base, &auth).json();
    assert_eq!((v["enabled"].clone(), v["providers"].clone()), (json!(false), json!([])));
    let r = ask(&base, &auth, json!({"app": "turaword", "action": "improve", "text": "x"}));
    assert_eq!((r.status, code(&r)), (403, "assist_disabled".to_string()));
    assert!(ada.get("/account").2.contains("turned off on this server"));

    // An administrator turns it off for one account, and on again.
    let server2 = server(settings(&fake));
    let base = server2.url();
    let (mut bob, auth) = person(&base, "bob@example.com");
    assert_eq!(save_key(&mut bob, "claude", CLAUDE_KEY).0, 303);
    let id = call("GET", &format!("{base}/v1/me"), &[("Authorization", &auth)], None).json()["id"].as_i64().unwrap();
    let mut root = Browser::new(&base);
    assert_eq!(root.post("/signin", &[("email", ROOT), ("password", ROOT_PASSWORD)], None).0, 303);
    let admin = root.get("/admin").2;
    assert!(admin.contains(&format!("/admin/users/{id}/assist")), "{admin}");
    let csrf = Browser::csrf(&admin);
    let (s, loc, _) = root.post(&format!("/admin/users/{id}/assist"), &[("csrf", &csrf), ("enabled", "no")], None);
    assert_eq!((s, loc.as_str()), (303, "/admin?done=assist_off"));
    assert_eq!(status(&base, &auth).json()["enabled"], false);
    let r = ask(&base, &auth, json!({"app": "turaword", "action": "improve", "text": "x"}));
    assert_eq!((r.status, code(&r)), (403, "assist_disabled".to_string()));
    assert!(bob.get("/account").2.contains("administrator turned the AI assistant off"));
    // A user can't do it.
    let csrf_bob = Browser::csrf(&bob.get("/account").2);
    assert_ne!(bob.post(&format!("/admin/users/{id}/assist"), &[("csrf", &csrf_bob), ("enabled", "yes")], None).0, 303);
    assert_eq!(root.post(&format!("/admin/users/{id}/assist"), &[("csrf", &csrf), ("enabled", "yes")], None).0, 303);
    assert_eq!(ask(&base, &auth, json!({"app": "turaword", "action": "improve", "text": "x"})).status, 200);
    assert_eq!(fake.calls(), 1);
}

#[test]
fn requests_are_limited_per_account() {
    let fake = Fake::start();
    let server = server(settings(&fake));
    let base = server.url();
    let (mut ada, ada_auth) = person(&base, "ada@example.com");
    let (mut bob, bob_auth) = person(&base, "bob@example.com");
    assert_eq!(save_key(&mut ada, "claude", CLAUDE_KEY).0, 303);
    assert_eq!(save_key(&mut bob, "claude", CLAUDE_KEY).0, 303);
    let body = json!({"app": "turaword", "action": "improve", "text": "x"});
    for n in 0..assist::PER_WINDOW {
        assert_eq!(ask(&base, &ada_auth, body.clone()).status, 200, "request {n}");
    }
    let r = ask(&base, &ada_auth, body.clone());
    assert_eq!((r.status, code(&r)), (429, "rate_limited".to_string()));
    assert_eq!(status(&base, &ada_auth).status, 200);
    assert_eq!(ask(&base, &bob_auth, body).status, 200);
    assert_eq!(fake.calls(), assist::PER_WINDOW as usize + 1);
}
