//! Grammar checking with the server, against the in-memory grammar server: mapping character
//! offsets back to the paragraph, the cache and its invalidation on edit, replacements as undoable
//! edits, Ignore, failures, the pause before checking and the limit on requests waiting.

use std::sync::Arc;

use serde_json::json;
use turaword_account::fake_grammar::FakeGrammar;
use turaword_account::grammar::Language;
use turaword_doc::{Document, StoryRef};

use super::{DEBOUNCE, MAX_IN_FLIGHT, checking, issues, server_language, set_policy, set_transport, tick};
use crate::Session;
use crate::server_docs::TransportFactory;

fn fake() -> FakeGrammar {
    FakeGrammar::new().flag("teh", "TYPO", "Possible typo", &["the", "ten"]).flag("is is", "DOUBLE", "Repeated word", &["is"])
}

fn session(text: &str, server: &FakeGrammar) -> Session {
    let mut s = Session::new(Document::from_text(text));
    let server = server.clone();
    let factory: TransportFactory = Arc::new(move || Box::new(server.clone()));
    set_transport(&mut s, Some(factory));
    s
}

fn body(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

/// Offsets count characters: a match after characters outside the Basic Multilingual Plane (one
/// `char`, four UTF-8 bytes, two UTF-16 units) lands on the right bytes of the paragraph.
#[test]
fn matches_after_astral_characters_land_on_the_right_bytes() {
    let server = fake();
    let text = "😀 𝒳 teh end";
    let mut s = session(text, &server);
    let r = s.run("review.grammarCheck", &json!({})).unwrap();
    let found = r["issues"].as_array().unwrap();
    assert_eq!(found.len(), 1, "{r}");
    assert_eq!(found[0]["text"], "teh");
    assert_eq!(found[0]["start"]["off"].as_u64(), Some(text.find("teh").unwrap() as u64));
    assert_eq!(found[0]["replacements"], json!(["the", "ten"]));
}

/// The server's misspellings aren't shown: the built-in spelling check underlines those.
#[test]
fn the_servers_misspellings_are_left_to_the_spelling_check() {
    let server = fake().flag_misspelling("Kilns", &["Kills"]);
    let mut s = session("Kilns teh", &server);
    let r = s.run("review.grammarCheck", &json!({})).unwrap();
    let texts: Vec<&str> = r["issues"].as_array().unwrap().iter().filter_map(|i| i["text"].as_str()).collect();
    assert_eq!(texts, vec!["teh"]);
}

/// Only the server's spelling rules are left out: LanguageTool gives "a apple" (rule `EN_A_VS_AN`)
/// the issue type `misspelling` too, but in category `MISC`, and the built-in check doesn't find it.
#[test]
fn a_grammar_rule_typed_as_a_misspelling_is_shown() {
    let server = fake().flag_misspelling("Kilns", &["Kills"]).flag_as("a apple", "EN_A_VS_AN", "MISC", "misspelling", &["an apple"]);
    let mut s = session("Kilns ate a apple", &server);
    let r = s.run("review.grammarCheck", &json!({})).unwrap();
    let texts: Vec<&str> = r["issues"].as_array().unwrap().iter().filter_map(|i| i["text"].as_str()).collect();
    assert_eq!(texts, vec!["a apple"]);
    s.run("review.grammarApply", &json!({"pos": r["issues"][0]["start"]})).unwrap();
    assert_eq!(body(&s), "Kilns ate an apple");
}

/// A tracked deletion isn't sent, yet a match after it maps back past it.
#[test]
fn deleted_text_is_left_out_and_offsets_map_around_it() {
    let server = fake();
    let mut s = session("", &server);
    s.view.proofing = false;
    s.run("document.setText", &json!({"text": "Hello big teh world"})).unwrap();
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    s.run("select.range", &json!({"anchor": {"block": 0, "off": 6}, "focus": {"block": 0, "off": 10}})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    s.run("review.grammarCheck", &json!({})).unwrap();
    assert_eq!(server.checked().last().map(|(t, _)| t.as_str()), Some("Hello teh world"), "the deleted word isn't sent");
    let list = issues(&mut s);
    assert_eq!(list.len(), 1);
    let para = &s.doc.para(StoryRef::Body, &list[0].path).unwrap().text;
    assert_eq!(&para[list[0].start..list[0].end], "teh");
}

/// Unchanged paragraphs aren't sent again; an edit hides the edited paragraph's matches at once
/// (the others stay), and the next check sends that paragraph alone.
#[test]
fn answers_are_cached_by_text_and_an_edit_invalidates_its_paragraph() {
    let server = fake();
    let mut s = session("One teh\nTwo teh", &server);
    s.run("review.grammarCheck", &json!({})).unwrap();
    assert_eq!(server.checked().len(), 2);
    assert_eq!(issues(&mut s).len(), 2);
    s.run("review.grammarCheck", &json!({})).unwrap();
    assert_eq!(server.checked().len(), 2, "nothing new to send");
    // Edit the first paragraph: its match goes before any answer comes.
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "X"})).unwrap();
    let now = issues(&mut s);
    assert_eq!(now.len(), 1, "{now:?}");
    assert_eq!(now[0].path, turaword_doc::Path::top(1));
    s.run("review.grammarCheck", &json!({})).unwrap();
    assert_eq!(server.checked().len(), 3, "only the edited paragraph went");
    assert_eq!(server.checked()[2].0, "XOne teh");
    assert_eq!(issues(&mut s).len(), 2);
}

/// Choosing a replacement is an ordinary edit: undo brings the text, and with it the match (the
/// same text, so from the cache), back.
#[test]
fn a_replacement_is_an_undoable_edit() {
    let server = fake();
    let mut s = session("This is is teh end", &server);
    s.run("review.grammarCheck", &json!({})).unwrap();
    assert_eq!(issues(&mut s).len(), 2);
    let teh = issues(&mut s).iter().find(|i| i.text == "teh").cloned().unwrap();
    s.run("review.grammarApply", &json!({"pos": crate::cmd::pos_json(&teh.start_pos()), "index": 1})).unwrap();
    assert_eq!(body(&s), "This is is ten end");
    assert!(issues(&mut s).is_empty(), "the edited paragraph's matches wait for its next check");
    s.run("review.grammarCheck", &json!({})).unwrap();
    let double = issues(&mut s).iter().find(|i| i.text == "is is").cloned().unwrap();
    s.run("review.grammarApply", &json!({"pos": crate::cmd::pos_json(&double.start_pos())})).unwrap();
    assert_eq!(body(&s), "This is ten end", "the first replacement by default");
    let sent = server.checked().len();
    s.run("edit.undo", &json!({})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(body(&s), "This is is teh end");
    assert_eq!(issues(&mut s).len(), 2, "the matches are back with their text");
    s.run("review.grammarCheck", &json!({})).unwrap();
    assert_eq!(server.checked().len(), sent, "and came from the cache");
    assert!(s.run("review.grammarApply", &json!({"pos": crate::cmd::pos_json(&teh.start_pos()), "index": 9})).is_err());
}

/// Ignore hides the match (and the same rule on the same text), and the caret finds the match it
/// is in.
#[test]
fn ignore_hides_a_match_and_the_caret_finds_one() {
    let server = fake();
    let mut s = session("A teh B", &server);
    s.run("review.grammarCheck", &json!({})).unwrap();
    s.run("select.range", &json!({"anchor": {"block": 0, "off": 3}, "focus": {"block": 0, "off": 3}})).unwrap();
    let at = s.run("review.grammarIssues", &json!({"atCaret": true})).unwrap();
    assert_eq!(at["issues"][0]["message"], "Possible typo");
    s.run("review.grammarIgnore", &json!({})).unwrap();
    assert!(issues(&mut s).is_empty());
    assert!(s.run("review.grammarIgnore", &json!({})).is_err(), "nothing left there");
}

/// 503, 429 and no network hide the matches quietly and say why; checking resumes after a rest.
#[test]
fn failures_hide_the_matches_and_say_why() {
    let server = fake();
    let mut s = session("A teh B", &server);
    s.run("review.grammarCheck", &json!({})).unwrap();
    assert_eq!(issues(&mut s).len(), 1);
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    server.fail_with(Some(429));
    assert!(s.run("review.grammarCheck", &json!({})).is_err());
    assert!(issues(&mut s).is_empty(), "hidden while it fails");
    let st = s.run("review.grammarServer", &json!({})).unwrap();
    assert_eq!(st["state"], "rateLimited");
    assert!(st["reason"].as_str().is_some_and(|r| !r.is_empty()));
    // As you type: nothing is sent during the rest; afterwards it starts again.
    server.fail_with(None);
    let sent = server.checked().len();
    assert!(tick(&mut s, 1.0).is_some_and(|w| w > 1.0), "resting");
    assert_eq!(server.checked().len(), sent);
    for k in 0..4 {
        tick(&mut s, 200.0 + f64::from(k));
    }
    assert_eq!(server.checked().len(), sent + 1, "checked again after the rest");
    assert_eq!(issues(&mut s).len(), 1);
    // A server without grammar checking.
    server.set_available(false);
    s.run("text.insert", &json!({"text": "?"})).unwrap();
    assert!(s.run("review.grammarCheck", &json!({})).is_err());
    assert_eq!(s.run("review.grammarServer", &json!({})).unwrap()["state"], "unavailable");
    server.set_available(true);
    server.set_offline(true);
    assert!(s.run("review.grammarCheck", &json!({})).is_err());
    assert_eq!(s.run("review.grammarServer", &json!({})).unwrap()["state"], "offline");
}

/// Idle CPU (#review): a server that refuses the status request with an unexpected answer (404: no grammar service
/// there) is not asked again every frame; checking rests, as after any failure, and asks again only after the rest.
#[test]
fn a_server_without_the_grammar_service_is_not_asked_again_every_frame() {
    let server = fake();
    server.fail_with(Some(404));
    let mut s = session("A teh B", &server);
    // A window at 60 frames a second for 20 seconds.
    for frame in 0..1200 {
        tick(&mut s, f64::from(frame) / 60.0);
    }
    assert_eq!(server.requests(), 1, "asked once, then rested");
    assert!(tick(&mut s, 20.0).is_some_and(|wait| wait >= 1.0), "the window is told to wait, not to come back next frame");
    for frame in 0..120 {
        tick(&mut s, 400.0 + f64::from(frame) / 60.0);
    }
    assert!((2..=3).contains(&server.requests()), "asked again after the rest: {}", server.requests());
}

/// Nothing is sent while the document keeps changing; once it rests the caret's paragraph and the
/// rest go, never more than a few waiting at once.
#[test]
fn checking_waits_for_a_pause_and_limits_requests_waiting() {
    let server = fake();
    let text: Vec<String> = (0..10).map(|k| format!("Line {k} teh")).collect();
    let mut s = session(&text.join("\n"), &server);
    crate::grammar_server::set_notify(&mut s, Some(Arc::new(|| {})));
    tick(&mut s, 0.0);
    assert!(server.checked().is_empty(), "no check before the pause");
    let mut t = 0.0;
    while s.grammar_hub.status.is_none() && t < 5.0 {
        t += 0.05;
        tick(&mut s, 0.0);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(server.checked().is_empty(), "the status came, still within the pause");
    tick(&mut s, DEBOUNCE + 0.1);
    assert!(checking(&s) <= MAX_IN_FLIGHT, "{} waiting", checking(&s));
    assert!(server.checked().len() <= MAX_IN_FLIGHT);
    for _ in 0..400 {
        if server.checked().len() == 10 && checking(&s) == 0 {
            break;
        }
        tick(&mut s, DEBOUNCE + 1.0);
        assert!(checking(&s) <= MAX_IN_FLIGHT);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    tick(&mut s, DEBOUNCE + 1.0);
    assert_eq!(server.checked().len(), 10);
    assert_eq!(issues(&mut s).len(), 10);
    assert_eq!(server.status_asked(), 1);
}

/// The organisation's policy turns it off: no check, the setting can't be turned on, nothing shows.
#[test]
fn the_policy_turns_checking_off() {
    let server = fake();
    let mut s = session("A teh B", &server);
    set_policy(&mut s, Some(false));
    assert!(s.run("review.grammarCheck", &json!({})).is_err());
    assert!(s.run("review.grammarServer", &json!({"value": true})).is_err());
    assert_eq!(s.run("review.grammarServer", &json!({})).unwrap()["state"], "policy");
    assert_eq!(tick(&mut s, 10.0), None);
    assert!(server.checked().is_empty() && server.status_asked() == 0);
    // The person's own setting.
    set_policy(&mut s, Some(true));
    let st = s.run("review.grammarServer", &json!({"value": false})).unwrap();
    assert_eq!((st["value"].as_bool(), st["state"].as_str()), (Some(false), Some("off")));
    assert_eq!(tick(&mut s, 20.0), None);
    assert!(server.checked().is_empty());
}

/// A given text is checked on its own, with offsets in characters.
#[test]
fn a_given_text_is_checked_and_listed_by_character() {
    let server = fake();
    let mut s = session("", &server);
    let r = s.run("review.grammarCheck", &json!({"text": "é teh", "language": "en-US"})).unwrap();
    assert_eq!((r["matches"][0]["offset"].as_u64(), r["matches"][0]["length"].as_u64()), (Some(2), Some(3)));
    assert!(s.run("review.grammarCheck", &json!({"text": "x", "language": "not a code"})).is_err());
}

#[test]
fn the_language_is_the_texts_as_the_server_knows_it() {
    let langs = vec![Language { code: "en-US".into(), name: String::new() }, Language { code: "de".into(), name: String::new() }];
    assert_eq!(server_language(Some("en-US".into()), &langs), "en-US");
    assert_eq!(server_language(Some("de-AT".into()), &langs), "de", "its main language");
    assert_eq!(server_language(Some("fr-FR".into()), &langs), "auto", "one the server doesn't check");
    assert_eq!(server_language(None, &langs), "auto");
    assert_eq!(server_language(Some("pl-PL".into()), &[]), "pl-PL", "no list: as it is");
}
