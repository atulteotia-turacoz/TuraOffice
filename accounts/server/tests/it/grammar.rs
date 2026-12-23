//! Grammar checks (`docs/grammar-check.md`) over real HTTP, against a small fake LanguageTool
//! started here: whether checking is available, UTF-16 to `char` offsets, the length limit,
//! sign-in, app access, the browser versions' form token, the rate limit and LanguageTool being
//! down.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use turaoffice_server::Running;

use super::documents::{Res, call, server_with};
use super::roles_site::{Browser, agent, json_call, login, token_of};
use super::{ROOT, ROOT_PASSWORD};

/// What the fake does.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Answers like LanguageTool: a misspelling at each `teh`.
    Works,
    /// Answers 500 to everything.
    Broken,
}

/// A fake LanguageTool on a free port (its thread ends with the test binary).
struct FakeLt {
    url: String,
    checks: Arc<AtomicUsize>,
    /// The last check's form fields.
    last: Arc<Mutex<Vec<(String, String)>>>,
}

impl FakeLt {
    fn start(mode: Mode) -> FakeLt {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let checks = Arc::new(AtomicUsize::new(0));
        let last = Arc::new(Mutex::new(Vec::new()));
        let (c, l) = (checks.clone(), last.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (c, l) = (c.clone(), l.clone());
                std::thread::spawn(move || answer(stream, mode, &c, &l));
            }
        });
        FakeLt { url, checks, last }
    }
}

/// `+` and `%XX` decoded.
fn form_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
                i += 2;
            }
            x => out.push(x),
        }
        i += 1;
    }
    String::from_utf8(out).unwrap()
}

fn answer(stream: TcpStream, mode: Mode, checks: &AtomicUsize, last: &Mutex<Vec<(String, String)>>) {
    let mut r = BufReader::new(stream.try_clone().unwrap());
    let mut first = String::new();
    if r.read_line(&mut first).is_err() {
        return;
    }
    let mut length = 0;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.eq_ignore_ascii_case("content-length")
        {
            length = v.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    r.read_exact(&mut body).unwrap();
    let (status, reply) = if mode == Mode::Broken {
        (500, json!({"error": "broken"}))
    } else if first.starts_with("GET /v2/languages ") {
        (
            200,
            json!([
                {"name": "English (US)", "code": "en", "longCode": "en-US"},
                {"name": "German (Germany)", "code": "de", "longCode": "de-DE"}
            ]),
        )
    } else if first.starts_with("POST /v2/check ") {
        checks.fetch_add(1, Ordering::SeqCst);
        let fields: Vec<(String, String)> =
            String::from_utf8(body).unwrap().split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (form_decode(k), form_decode(v))).collect();
        let get = |k: &str| fields.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
        let (text, language) = (get("text"), get("language"));
        *last.lock().unwrap() = fields.clone();
        if language == "xx-XX" {
            (400, json!("Error: 'xx-XX' is not a language code known to LanguageTool."))
        } else {
            // A match at each "teh", at its UTF-16 offset, as LanguageTool counts.
            let replacements: Vec<Value> = ["the", "ten", "tea", "tech", "Ted", "tee", "eh"].iter().map(|v| json!({"value": v})).collect();
            let mut matches = Vec::new();
            let mut units = 0;
            for (i, ch) in text.char_indices() {
                if text[i..].starts_with("teh") {
                    matches.push(json!({
                        "message": "Possible spelling mistake found.",
                        "shortMessage": "Spelling mistake",
                        "offset": units,
                        "length": 3,
                        "replacements": replacements,
                        "context": {"text": text, "offset": 0, "length": 3},
                        "sentence": text,
                        "type": {"typeName": "Other"},
                        "rule": {"id": "MORFOLOGIK_RULE_EN_US", "description": "Possible spelling mistake", "issueType": "misspelling",
                                 "category": {"id": "TYPOS", "name": "Possible Typo"}},
                        "ignoreForIncompleteSentence": false,
                        "contextForSureMatch": 0
                    }));
                }
                units += ch.len_utf16();
            }
            let code = if language == "auto" { "en-US".to_string() } else { language.clone() };
            (
                200,
                json!({"software": {"name": "LanguageTool"}, "language": {"name": "x", "code": code, "detectedLanguage": {"code": "en-US"}}, "matches": matches}),
            )
        }
    } else {
        (404, json!("not found"))
    };
    let body = reply.to_string();
    let mut w = stream;
    let _ = write!(w, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
}

/// A server whose grammar checks go to `url`.
fn server(url: Option<String>) -> Running {
    server_with(move |app| app.with_languagetool(url.as_deref()))
}

/// A new account (open sign-up), signed in: its bearer header and id.
fn account(base: &str, email: &str) -> (String, i64) {
    let a = agent();
    let (s, v) =
        json_call(&a, "POST", &format!("{base}/v1/register"), None, Some(json!({"email": email, "password": "long enough", "display_name": "Ada"})));
    assert_eq!(s, 201, "{v}");
    let (s, v) = login(&a, base, email, "long enough", None);
    assert_eq!(s, 200, "{v}");
    (format!("Bearer {}", token_of(&v)), v["user"]["id"].as_i64().unwrap())
}

fn status(base: &str, auth: &str) -> Res {
    call("GET", &format!("{base}/v1/grammar"), &[("Authorization", auth)], None)
}

fn check(base: &str, auth: &str, body: Value) -> Res {
    call(
        "POST",
        &format!("{base}/v1/grammar/check"),
        &[("Authorization", auth), ("Content-Type", "application/json")],
        Some(body.to_string().into_bytes()),
    )
}

#[test]
fn available_and_checking_with_char_offsets() {
    let lt = FakeLt::start(Mode::Works);
    let server = server(Some(format!("{}/", lt.url)));
    let base = server.url();
    let (auth, _) = account(&base, "ada@example.com");

    let r = status(&base, &auth);
    assert_eq!(r.status, 200);
    assert_eq!(
        r.json(),
        json!({"available": true, "languages": [{"code": "en-US", "name": "English (US)"}, {"code": "de-DE", "name": "German (Germany)"}]})
    );

    // Emoji, a skin-tone modifier, mathematical letters (outside the BMP) and accents before the matches.
    let text = "𝔘𝔫𝔦 😀 teh café 👍🏽 teh\nteh";
    let r = check(&base, &auth, json!({"text": text, "language": "en-US"}));
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let v = r.json();
    assert_eq!(v["language"], "en-US");
    let chars: Vec<char> = text.chars().collect();
    let matches = v["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 3);
    for m in matches {
        let (o, l) = (m["offset"].as_u64().unwrap() as usize, m["length"].as_u64().unwrap() as usize);
        assert_eq!(chars[o..o + l].iter().collect::<String>(), "teh", "{m}");
        // Only the contract's fields, at most five replacements.
        let keys: Vec<&str> = m.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys.len(), 6, "{keys:?}");
        for k in ["offset", "length", "message", "short_message", "replacements", "rule"] {
            assert!(keys.contains(&k), "{k} in {keys:?}");
        }
        assert_eq!(m["replacements"], json!(["the", "ten", "tea", "tech", "Ted"]));
        assert_eq!(m["rule"], json!({"id": "MORFOLOGIK_RULE_EN_US", "category": "TYPOS", "issue_type": "misspelling"}));
        assert_eq!(m["short_message"], "Spelling mistake");
    }
    assert_eq!(matches.iter().map(|m| m["offset"].as_u64().unwrap()).collect::<Vec<_>>(), vec![6, 18, 22]);
    // LanguageTool got the text and the language unchanged.
    let last = lt.last.lock().unwrap().clone();
    assert!(last.contains(&("text".to_string(), text.to_string())), "{last:?}");
    assert!(last.contains(&("language".to_string(), "en-US".to_string())));

    // auto answers with the language found.
    let r = check(&base, &auth, json!({"text": "teh", "language": "auto"}));
    assert_eq!((r.status, r.json()["language"].as_str()), (200, Some("en-US")));
    // A blank text needs no LanguageTool.
    let before = lt.checks.load(Ordering::SeqCst);
    let r = check(&base, &auth, json!({"text": "  ", "language": "de-DE"}));
    assert_eq!((r.status, r.json()), (200, json!({"language": "de-DE", "matches": []})));
    assert_eq!(lt.checks.load(Ordering::SeqCst), before);
}

#[test]
fn texts_and_languages_are_checked_first() {
    let lt = FakeLt::start(Mode::Works);
    let server = server(Some(lt.url.clone()));
    let base = server.url();
    let (auth, _) = account(&base, "ada@example.com");

    // 20,000 characters is the most, however many bytes they take.
    let most = "😀".repeat(19_997) + "teh";
    let r = check(&base, &auth, json!({"text": most, "language": "en-US"}));
    assert_eq!(r.status, 200);
    assert_eq!(r.json()["matches"][0]["offset"], 19_997);
    let before = lt.checks.load(Ordering::SeqCst);
    for long in ["a".repeat(20_001), "😀".repeat(20_001), "\u{1}".repeat(60_000)] {
        let r = check(&base, &auth, json!({"text": long, "language": "en-US"}));
        assert_eq!((r.status, r.json()["code"].as_str()), (400, Some("too_long")));
    }
    for bad in ["english", "en_US", "", "en-US; rm"] {
        let r = check(&base, &auth, json!({"text": "teh", "language": bad}));
        assert_eq!((r.status, r.json()["code"].as_str()), (400, Some("bad_language")), "{bad}");
    }
    assert_eq!(lt.checks.load(Ordering::SeqCst), before, "nothing above reached LanguageTool");
    // A code LanguageTool doesn't know.
    let r = check(&base, &auth, json!({"text": "teh", "language": "xx-XX"}));
    assert_eq!((r.status, r.json()["code"].as_str()), (400, Some("bad_language")));
    // Not the expected JSON.
    let r = call(
        "POST",
        &format!("{base}/v1/grammar/check"),
        &[("Authorization", &auth), ("Content-Type", "application/json")],
        Some(b"{\"text\":1}".to_vec()),
    );
    assert_eq!(r.status, 400);
}

#[test]
fn unset_or_down_is_unavailable() {
    // Not set up.
    let server1 = server(None);
    let base = server1.url();
    let (auth, _) = account(&base, "ada@example.com");
    assert_eq!(status(&base, &auth).json(), json!({"available": false, "languages": []}));
    let r = check(&base, &auth, json!({"text": "teh", "language": "en-US"}));
    assert_eq!((r.status, r.json()["code"].as_str()), (503, Some("unavailable")));

    // Set up, but nothing listens there.
    let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let server2 = server(Some(format!("http://{free}")));
    let base = server2.url();
    let (auth, _) = account(&base, "ada@example.com");
    assert_eq!(status(&base, &auth).json(), json!({"available": false, "languages": []}));
    let r = check(&base, &auth, json!({"text": "teh", "language": "en-US"}));
    assert_eq!((r.status, r.json()["code"].as_str()), (503, Some("unavailable")));

    // Answering, but with errors.
    let lt = FakeLt::start(Mode::Broken);
    let server3 = server(Some(lt.url.clone()));
    let base = server3.url();
    let (auth, _) = account(&base, "ada@example.com");
    assert_eq!(status(&base, &auth).json()["available"], false);
    let r = check(&base, &auth, json!({"text": "teh", "language": "en-US"}));
    assert_eq!((r.status, r.json()["code"].as_str()), (503, Some("unavailable")));
}

#[test]
fn only_signed_in_accounts_with_an_app() {
    let lt = FakeLt::start(Mode::Works);
    let server = server(Some(lt.url.clone()));
    let base = server.url();
    let body = json!({"text": "teh", "language": "en-US"}).to_string().into_bytes();
    let url = format!("{base}/v1/grammar/check");
    assert_eq!(call("GET", &format!("{base}/v1/grammar"), &[], None).status, 401);
    assert_eq!(call("POST", &url, &[("Content-Type", "application/json")], Some(body.clone())).status, 401);
    let made_up = format!("Bearer {}", "A".repeat(43));
    assert_eq!(status(&base, &made_up).status, 401);
    // An unsigned-in body that isn't JSON is still "not signed in".
    assert_eq!(call("POST", &url, &[("Content-Type", "application/json")], Some(b"nope".to_vec())).status, 401);

    // An account that may use no app.
    let (auth, id) = account(&base, "bob@example.com");
    let (s, v) = login(&agent(), &base, ROOT, ROOT_PASSWORD, None);
    assert_eq!(s, 200, "{v}");
    let root = format!("Bearer {}", token_of(&v));
    let r = call(
        "POST",
        &format!("{base}/v1/admin/users/{id}/apps"),
        &[("Authorization", &root), ("Content-Type", "application/json")],
        Some(json!({"apps": []}).to_string().into_bytes()),
    );
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(status(&base, &auth).status, 403);
    let r = check(&base, &auth, json!({"text": "teh", "language": "en-US"}));
    assert_eq!((r.status, r.json()["code"].as_str()), (403, Some("no_app_access")));
    assert_eq!(lt.checks.load(Ordering::SeqCst), 0);
    // One app is enough.
    let r = call(
        "POST",
        &format!("{base}/v1/admin/users/{id}/apps"),
        &[("Authorization", &root), ("Content-Type", "application/json")],
        Some(json!({"apps": ["turappt"]}).to_string().into_bytes()),
    );
    assert_eq!(r.status, 200);
    assert_eq!(check(&base, &auth, json!({"text": "teh", "language": "en-US"})).status, 200);
}

#[test]
fn the_browser_versions_need_the_form_token() {
    let lt = FakeLt::start(Mode::Works);
    let server = server(Some(lt.url.clone()));
    let base = server.url();
    let mut browser = Browser::new(&base);
    let form = [("display_name", "Ada"), ("email", "ada@example.com"), ("password", "long enough")];
    assert_eq!(browser.post("/signup", &form, None).0, 303);
    let cookie = browser.cookie.clone().unwrap();
    let csrf = Browser::csrf(&browser.get("/account").2);
    assert!(!csrf.is_empty());

    // Reading needs only the cookie.
    let r = call("GET", &format!("{base}/v1/grammar"), &[("Cookie", &cookie)], None);
    assert_eq!((r.status, r.json()["available"].as_bool()), (200, Some(true)));
    // Checking needs the token, from this site.
    let url = format!("{base}/v1/grammar/check");
    let body = || Some(json!({"text": "teh", "language": "en-US"}).to_string().into_bytes());
    let json = ("Content-Type", "application/json");
    assert_eq!(call("POST", &url, &[("Cookie", &cookie), json], body()).status, 403);
    assert_eq!(call("POST", &url, &[("Cookie", &cookie), json, ("X-CSRF-Token", "wrong")], body()).status, 403);
    let cross = [("Cookie", cookie.as_str()), json, ("X-CSRF-Token", csrf.as_str()), ("Origin", "https://evil.example")];
    assert_eq!(call("POST", &url, &cross, body()).status, 403);
    assert_eq!(lt.checks.load(Ordering::SeqCst), 0);
    let r = call("POST", &url, &[("Cookie", &cookie), json, ("X-CSRF-Token", &csrf)], body());
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(r.json()["matches"][0]["offset"], 0);
}

#[test]
fn checks_are_limited_per_account() {
    let lt = FakeLt::start(Mode::Works);
    let server = server(Some(lt.url.clone()));
    let base = server.url();
    let (ada, _) = account(&base, "ada@example.com");
    let (bob, _) = account(&base, "bob@example.com");
    for n in 0..turaoffice_server::grammar::CHECKS_PER_WINDOW {
        assert_eq!(check(&base, &ada, json!({"text": "fine", "language": "en-US"})).status, 200, "check {n}");
    }
    let r = check(&base, &ada, json!({"text": "fine", "language": "en-US"}));
    assert_eq!(r.status, 429);
    // Reading the status isn't counted, and another account is not affected.
    assert_eq!(status(&base, &ada).status, 200);
    assert_eq!(check(&base, &bob, json!({"text": "fine", "language": "en-US"})).status, 200);
    assert_eq!(lt.checks.load(Ordering::SeqCst), turaoffice_server::grammar::CHECKS_PER_WINDOW as usize + 1);
}
