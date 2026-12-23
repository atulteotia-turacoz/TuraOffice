//! The grammar client: the requests it builds and the answers it reads, against canned answers and
//! the in-memory server. Desktop only: the tests drive the client with `block_on`.
#![cfg(not(target_arch = "wasm32"))]

use std::sync::Mutex;

use serde_json::json;

use super::{GrammarClient, GrammarError, MAX_REPLACEMENTS, MAX_TEXT_CHARS, valid_language};
use crate::documents::{Body, DocError, Method, Reply, Request, Response, Transport, block_on};
use crate::fake_grammar::FakeGrammar;

/// Answers each request with the next canned response and keeps what was asked.
struct Recorder {
    answers: Mutex<Vec<Response>>,
    seen: Mutex<Vec<Request>>,
}

impl Recorder {
    fn new(answers: Vec<Response>) -> Recorder {
        Recorder { answers: Mutex::new(answers.into_iter().rev().collect()), seen: Mutex::new(Vec::new()) }
    }
}

impl Transport for Recorder {
    fn send(&self, request: Request) -> Reply<'_> {
        self.seen.lock().unwrap().push(request);
        let answer = self.answers.lock().unwrap().pop().ok_or(DocError::Offline("no more answers".into()));
        Box::pin(std::future::ready(answer))
    }
}

#[test]
fn a_check_posts_the_text_and_language_as_json() {
    let t = Recorder::new(vec![Response::json(200, &json!({"language": "en-US", "matches": []}))]);
    block_on(GrammarClient::new(&t).check("Their is a cat.", "en-US")).unwrap();
    let seen = t.seen.lock().unwrap();
    assert_eq!((seen[0].method, seen[0].path.as_str()), (Method::Post, "/v1/grammar/check"));
    assert_eq!(seen[0].body, Body::Json(json!({"text": "Their is a cat.", "language": "en-US"})));
}

/// A match past the end of the text is dropped, replacements are capped, and the optional fields
/// may be missing.
#[test]
fn matches_outside_the_text_are_dropped_and_replacements_capped() {
    let many: Vec<String> = (0..9).map(|k| format!("r{k}")).collect();
    let t = Recorder::new(vec![Response::json(
        200,
        &json!({"language": "en-US", "matches": [
            {"offset": 0, "length": 5, "message": "m", "replacements": many, "rule": {"id": "R", "category": "C", "issue_type": "grammar"}},
            {"offset": 3, "length": 99, "message": "too far", "replacements": []},
            {"offset": 4, "length": 1, "message": "no rule"},
        ]}),
    )]);
    let checked = block_on(GrammarClient::new(&t).check("Hello", "auto")).unwrap();
    assert_eq!(checked.matches.len(), 2, "{checked:?}");
    assert_eq!(checked.matches[0].replacements.len(), MAX_REPLACEMENTS);
    assert!(checked.matches[1].rule.id.is_empty() && checked.matches[1].short_message.is_none());
}

#[test]
fn failures_are_told_apart() {
    let t = Recorder::new(vec![
        Response::json(503, &json!({"error": "x", "code": "unavailable"})),
        Response::json(429, &json!({"error": "slow down"})),
        Response::json(401, &json!({})),
        Response::json(400, &json!({"error": "bad language"})),
        Response::json(404, &json!({})),
    ]);
    let c = GrammarClient::new(&t);
    assert_eq!(block_on(c.check("a", "en-US")), Err(GrammarError::Unavailable));
    assert_eq!(block_on(c.check("a", "en-US")), Err(GrammarError::RateLimited));
    assert_eq!(block_on(c.check("a", "en-US")), Err(GrammarError::NotSignedIn));
    assert_eq!(block_on(c.check("a", "en-US")), Err(GrammarError::Rejected("bad language".into())));
    assert_eq!(block_on(c.status()), Err(GrammarError::Unavailable), "an older server without the API");
    assert_eq!(block_on(c.status()), Err(GrammarError::Offline), "nothing came back");
}

/// Nothing is sent for a text the server would refuse.
#[test]
fn too_long_texts_and_bad_languages_are_refused_before_sending() {
    let t = Recorder::new(Vec::new());
    let c = GrammarClient::new(&t);
    let long = "é".repeat(MAX_TEXT_CHARS + 1);
    assert_eq!(block_on(c.check(&long, "en-US")), Err(GrammarError::TooLong));
    assert!(matches!(block_on(c.check("a", "en US\n")), Err(GrammarError::Rejected(_))));
    assert!(t.seen.lock().unwrap().is_empty());
    // The limit counts characters, not bytes: exactly the limit of two-byte characters is sent.
    let t = Recorder::new(vec![Response::json(200, &json!({"language": "en-US", "matches": []}))]);
    assert!(block_on(GrammarClient::new(&t).check(&"é".repeat(MAX_TEXT_CHARS), "en-US")).is_ok());
    assert!(valid_language("auto") && valid_language("en-US") && valid_language("de"));
    assert!(!valid_language("") && !valid_language("-x") && !valid_language("en_US"));
}

/// Against the in-memory server: offsets count characters, so a word after an emoji is found at
/// its character offset, not its byte or UTF-16 offset.
#[test]
fn the_fake_server_counts_offsets_in_characters() {
    let fake = FakeGrammar::new().flag("teh", "TYPO", "Possible typo", &["the"]);
    let c = GrammarClient::new(&fake);
    let status = block_on(c.status()).unwrap();
    assert!(status.available && !status.languages.is_empty());
    let text = "😀 teh end";
    let checked = block_on(c.check(text, "en-US")).unwrap();
    assert_eq!(checked.matches.len(), 1);
    let m = &checked.matches[0];
    assert_eq!(text.chars().skip(m.offset).take(m.length).collect::<String>(), "teh");
    assert_eq!(m.replacements, vec!["the".to_string()]);
    assert_eq!(fake.checked(), vec![(text.to_string(), "en-US".to_string())]);
    fake.fail_with(Some(429));
    assert_eq!(block_on(c.check(text, "en-US")), Err(GrammarError::RateLimited));
    fake.fail_with(None);
    fake.set_available(false);
    assert!(!block_on(c.status()).unwrap().available);
    assert_eq!(block_on(c.check(text, "en-US")), Err(GrammarError::Unavailable));
}
