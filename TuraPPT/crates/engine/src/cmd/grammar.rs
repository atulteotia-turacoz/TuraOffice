//! Grammar and style checks through the organisation's LanguageTool behind the TuraOffice server
//! (`crate::grammar`, `docs/grammar-check.md`): check a text or the presentation, list the
//! matches, apply a replacement (an undoable edit), ignore a match.

use serde_json::{Value, json};
use turappt_account::grammar::{AUTO, GrammarError};

use super::{CommandSpec, always, bad, cmd, has_doc, str_param, usize_param};
use crate::{EngineError, Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            query "grammar.status",
            "Grammar Checking Status",
            [],
            None,
            "{} → {setting, enabled, available?, languages: [{code, name}], reason?: offline|unavailable|rateLimited|signedOut|noAccess|server, message?, pending, checked} (setting: Preferences › Proofing; enabled: the setting is on, the server checks grammar and checking isn't paused)",
            always,
            |s, _| Ok(crate::grammar::status(s))
        ),
        cmd!(
            query "grammar.tick",
            "Grammar Checking Pass",
            [],
            None,
            "{} → grammar.status with {changed} (the window runs it: applies finished checks, queues unchecked text boxes, current slide first, the one being typed in after a pause, and starts at most three checks)",
            always,
            |s, _| Ok(crate::grammar::tick(s))
        ),
        cmd!(
            noundo "grammar.check",
            "Check Grammar",
            [],
            None,
            "{text, lang?} → {language, matches: [{offset, length, message, short_message?, replacements, rule: {id, category, issue_type}}]} (offsets in chars; lang defaults to auto) | {slide?} → [grammar.list entries] (checks the presentation's text boxes; in the window and the browser they are queued and {queued} comes back, {pending: true} for a text)",
            always,
            check
        ),
        cmd!(
            query "grammar.list",
            "Grammar Matches",
            [],
            None,
            "{slide?} → [{slide, shape, row?, col?, para, start, end, text, message, shortMessage?, replacements, rule, category, issueType}] (checked text boxes of the presentation, without ignored matches; empty while checking is off or paused)",
            has_doc,
            list
        ),
        cmd!(
            "grammar.apply",
            "Apply Grammar Suggestion",
            [],
            None,
            "{shape, row?, col?, para, start, text, to} → {changed} (replace the matched text at para/start, when it is still there, with a replacement; an undo step)",
            has_doc,
            apply
        ),
        cmd!(
            noundo "grammar.ignore",
            "Ignore Grammar Match",
            [],
            None,
            "{rule, text} → {ignored} (skip matches of that rule on that text for the rest of the session; not an undo step)",
            always,
            ignore
        ),
    ]
}

fn refused(e: &GrammarError) -> EngineError {
    EngineError::Other(e.to_string())
}

fn check(s: &mut Session, p: &Value) -> Result<Value> {
    if !s.prefs.grammar_server {
        return Err(bad("grammar.check", "grammar checking with the organisation's server is turned off (Preferences › Proofing)"));
    }
    if let Some(text) = str_param(p, "text") {
        let lang = str_param(p, "lang").filter(|l| !l.trim().is_empty()).unwrap_or(AUTO).to_string();
        return match crate::grammar::check_text(s, text, &lang).map_err(|e| refused(&e))? {
            Some(matches) => Ok(json!({"language": lang, "matches": matches})),
            None => Ok(json!({"pending": true})),
        };
    }
    s.doc()?;
    let slide = usize_param(p, "slide");
    let queued = crate::grammar::check_document(s, slide).map_err(|e| refused(&e))?;
    if s.grammar.pending() > 0 {
        return Ok(json!({"queued": queued}));
    }
    list(s, p)
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    s.doc()?;
    Ok(Value::Array(crate::grammar::placed(s, usize_param(p, "slide")).iter().map(crate::grammar::Placed::json).collect()))
}

fn apply(s: &mut Session, p: &Value) -> Result<Value> {
    let text = str_param(p, "text").filter(|t| !t.is_empty()).ok_or_else(|| bad("grammar.apply", "missing `text`"))?;
    let to = str_param(p, "to").ok_or_else(|| bad("grammar.apply", "missing `to`"))?;
    if p.get("shape").and_then(Value::as_u64).is_none() || usize_param(p, "para").is_none() || usize_param(p, "start").is_none() {
        return Err(bad("grammar.apply", "give `shape`, `para` and `start`"));
    }
    let mut params = json!({"shape": p["shape"], "para": p["para"], "start": p["start"], "word": text, "to": to});
    if let (Some(r), Some(c)) = (p.get("row"), p.get("col")) {
        params["row"] = r.clone();
        params["col"] = c.clone();
    }
    super::review::spelling_change(s, &params).map_err(|e| match e {
        EngineError::BadParams { msg: m, .. } => bad("grammar.apply", if m.contains("isn't there") { "the text isn't there any more" } else { &m }),
        other => other,
    })
}

fn ignore(s: &mut Session, p: &Value) -> Result<Value> {
    let rule = str_param(p, "rule").ok_or_else(|| bad("grammar.ignore", "missing `rule`"))?;
    let text = str_param(p, "text").ok_or_else(|| bad("grammar.ignore", "missing `text`"))?;
    s.grammar.ignore(rule, text);
    Ok(json!({"ignored": true}))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::Arc;

    use serde_json::json;
    use turappt_account::fake_grammar::FakeGrammar;

    use crate::Session;

    fn session(fake: &FakeGrammar) -> Session {
        let mut s = Session::with_new();
        let f = fake.clone();
        s.grammar.set_transport(Some(Arc::new(move || Arc::new(f.clone()))));
        s
    }

    fn text_box(s: &mut Session, text: &str) -> u64 {
        s.execute("slide.layout", &json!({"layout": "blank"})).unwrap();
        let id = s.execute("shape.insert", &json!({"preset": "rect", "rect": [100, 100, 400, 200]})).unwrap()["id"].as_u64().unwrap();
        s.execute("text.set", &json!({"id": id, "text": text})).unwrap();
        s.execute("edit.select", &json!({"ids": []})).unwrap();
        id
    }

    #[test]
    fn a_text_is_checked_headless_and_cached() {
        let fake = FakeGrammar::new();
        fake.add_rule("their is", "Did you mean “there is”?", &["there is"]);
        let mut s = session(&fake);
        let v = s.execute("grammar.check", &json!({"text": "Well, their is a cat.", "lang": "en-US"})).unwrap();
        assert_eq!(v["matches"][0]["offset"], 6);
        assert_eq!(v["matches"][0]["replacements"][0], "there is");
        s.execute("grammar.check", &json!({"text": "Well, their is a cat.", "lang": "en-US"})).unwrap();
        assert_eq!(fake.checked_texts().len(), 1, "the same text isn't sent twice");
    }

    #[test]
    fn document_matches_are_placed_by_paragraph_with_non_bmp_text() {
        let fake = FakeGrammar::new();
        fake.add_rule("their is", "Did you mean “there is”?", &["there is"]);
        let mut s = session(&fake);
        // An emoji (two UTF-16 units, one char) before the match in the second paragraph.
        let id = text_box(&mut s, "Title 🎉\n🎉🎉 so their is hope");
        let v = s.execute("grammar.check", &json!({})).unwrap();
        let list = v.as_array().unwrap();
        assert_eq!(list.len(), 1, "{v}");
        let m = &list[0];
        assert_eq!((m["shape"].as_u64(), m["para"].as_u64(), m["start"].as_u64(), m["end"].as_u64()), (Some(id), Some(1), Some(6), Some(14)));
        assert_eq!(m["text"], "their is");
        assert_eq!(m["message"], "Did you mean “there is”?");
        assert_eq!(fake.checked_texts(), vec!["Title 🎉\n🎉🎉 so their is hope".to_string()]);
    }

    #[test]
    fn an_edit_invalidates_matches_until_the_new_text_is_checked() {
        let fake = FakeGrammar::new();
        fake.add_rule("their is", "m", &["there is"]);
        let mut s = session(&fake);
        let id = text_box(&mut s, "so their is hope");
        s.execute("grammar.check", &json!({})).unwrap();
        assert_eq!(s.execute("grammar.list", &json!({})).unwrap().as_array().unwrap().len(), 1);
        s.execute("text.set", &json!({"id": id, "text": "and so their is hope"})).unwrap();
        assert!(s.execute("grammar.list", &json!({})).unwrap().as_array().unwrap().is_empty(), "old offsets never land on new text");
        s.execute("grammar.tick", &json!({})).unwrap();
        let list = s.execute("grammar.list", &json!({})).unwrap();
        assert_eq!(list[0]["start"], 7, "rechecked at its new place");
        assert_eq!(fake.checked_texts().len(), 2);
    }

    #[test]
    fn a_replacement_is_one_undo_step() {
        let fake = FakeGrammar::new();
        fake.add_rule("their is", "m", &["there is"]);
        let mut s = session(&fake);
        let id = text_box(&mut s, "so their is hope");
        let m = s.execute("grammar.check", &json!({})).unwrap()[0].clone();
        let r = s
            .execute("grammar.apply", &json!({"shape": id, "para": m["para"], "start": m["start"], "text": m["text"], "to": m["replacements"][0]}))
            .unwrap();
        assert_eq!(r["changed"], 1);
        let text = |s: &Session| s.active().unwrap().doc.slides[0].shapes.iter().find_map(|sh| sh.text.as_ref().map(|t| t.text())).unwrap();
        assert_eq!(text(&s), "so there is hope");
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(text(&s), "so their is hope");
        // The text moved on: the same offsets refuse rather than cut other words.
        s.execute("text.set", &json!({"id": id, "text": "so we have hope"})).unwrap();
        assert!(s.execute("grammar.apply", &json!({"shape": id, "para": 0, "start": 3, "text": "their is", "to": "there is"})).is_err());
    }

    #[test]
    fn a_box_in_a_language_without_its_own_variant_is_checked_in_the_main_language() {
        let fake = FakeGrammar::new();
        fake.add_rule("He go", "m", &["He goes"]);
        let mut s = session(&fake);
        let id = text_box(&mut s, "He go to school.");
        s.execute("edit.select", &json!({"ids": [id]})).unwrap();
        s.execute("format.language", &json!({"lang": "en-IN"})).unwrap();
        s.execute("edit.select", &json!({"ids": []})).unwrap();
        let v = s.execute("grammar.check", &json!({})).unwrap();
        assert_eq!(v.as_array().map(Vec::len), Some(1), "{v}");
        assert_eq!(fake.checked_languages(), vec!["en".to_string()]);
        // A language the server doesn't know at all goes as auto.
        s.execute("edit.select", &json!({"ids": [id]})).unwrap();
        s.execute("format.language", &json!({"lang": "hi-IN"})).unwrap();
        s.execute("edit.select", &json!({"ids": []})).unwrap();
        assert_eq!(s.execute("grammar.check", &json!({})).unwrap().as_array().map(Vec::len), Some(1));
        assert_eq!(fake.checked_languages().last().map(String::as_str), Some("auto"));
    }

    #[test]
    fn spelling_matches_are_left_to_the_spelling_check_but_grammar_typed_as_misspelling_is_shown() {
        let fake = FakeGrammar::new();
        fake.add_typed_rule("Kilns", "TYPOS", "misspelling", "Possible spelling mistake", &["Kills"]);
        fake.add_typed_rule("a apple", "MISC", "misspelling", "Use an", &["an apple"]);
        let mut s = session(&fake);
        text_box(&mut s, "Kilns ate a apple");
        let v = s.execute("grammar.check", &json!({})).unwrap();
        let texts: Vec<&str> = v.as_array().unwrap().iter().filter_map(|m| m["text"].as_str()).collect();
        assert_eq!(texts, vec!["a apple"]);
    }

    #[test]
    fn ignore_hides_the_match() {
        let fake = FakeGrammar::new();
        fake.add_rule("their is", "m", &["there is"]);
        let mut s = session(&fake);
        text_box(&mut s, "so their is hope");
        let m = s.execute("grammar.check", &json!({})).unwrap()[0].clone();
        s.execute("grammar.ignore", &json!({"rule": m["rule"], "text": m["text"]})).unwrap();
        assert!(s.execute("grammar.list", &json!({})).unwrap().as_array().unwrap().is_empty());
    }

    #[test]
    fn failures_pause_quietly_and_the_setting_turns_it_off() {
        let fake = FakeGrammar::new();
        fake.add_rule("their is", "m", &[]);
        let mut s = session(&fake);
        let now = Arc::new(std::sync::Mutex::new(0.0f64));
        let clock = now.clone();
        s.grammar.set_clock(Some(Arc::new(move || *clock.lock().unwrap())));
        text_box(&mut s, "so their is hope");
        fake.set_available(false);
        let st = s.execute("grammar.tick", &json!({})).unwrap();
        assert_eq!(st["available"], false);
        assert_eq!(st["reason"], "unavailable");
        assert!(fake.checked_texts().is_empty(), "nothing is sent to a server without LanguageTool");
        fake.set_available(true);
        s.execute("grammar.tick", &json!({})).unwrap();
        assert!(fake.checked_texts().is_empty(), "still paused");
        *now.lock().unwrap() += 400_000.0;
        s.execute("grammar.tick", &json!({})).unwrap();
        let st = s.execute("grammar.tick", &json!({})).unwrap();
        assert_eq!(st["enabled"], true, "{st}");
        assert_eq!(s.execute("grammar.list", &json!({})).unwrap().as_array().unwrap().len(), 1);
        // A 429 hides the underlines and says why.
        fake.answer_with(Some(429));
        assert!(s.execute("grammar.check", &json!({"text": "other text"})).is_err());
        let st = s.execute("grammar.status", &json!({})).unwrap();
        assert_eq!(st["reason"], "rateLimited");
        assert!(s.execute("grammar.list", &json!({})).unwrap().as_array().unwrap().is_empty());
        // Off: nothing is sent at all.
        fake.answer_with(None);
        s.prefs.grammar_server = false;
        assert!(s.execute("grammar.check", &json!({"text": "new text"})).is_err());
        *now.lock().unwrap() += 400_000.0;
        s.execute("grammar.tick", &json!({})).unwrap();
        assert_eq!(fake.checked_texts().iter().filter(|t| *t == "new text").count(), 0);
    }

    #[test]
    fn the_box_being_typed_in_waits_for_a_pause() {
        let fake = FakeGrammar::new();
        let mut s = session(&fake);
        let now = Arc::new(std::sync::Mutex::new(0.0f64));
        let clock = now.clone();
        s.grammar.set_clock(Some(Arc::new(move || *clock.lock().unwrap())));
        let id = text_box(&mut s, "Hello there");
        s.execute("text.edit", &json!({"id": id})).unwrap();
        s.execute("grammar.tick", &json!({})).unwrap();
        s.execute("grammar.tick", &json!({})).unwrap();
        assert!(fake.checked_texts().is_empty(), "typing: not yet");
        *now.lock().unwrap() += crate::grammar::DEBOUNCE_MS + 1.0;
        s.execute("grammar.tick", &json!({})).unwrap();
        assert_eq!(fake.checked_texts(), vec!["Hello there".to_string()]);
    }

    #[test]
    fn in_the_background_at_most_three_checks_run_at_once() {
        let fake = FakeGrammar::new();
        fake.add_rule("their is", "m", &["there is"]);
        let mut s = session(&fake);
        s.execute("slide.layout", &json!({"layout": "blank"})).unwrap();
        for i in 0..5 {
            let id = s.execute("shape.insert", &json!({"preset": "rect", "rect": [10 + 60 * i, 10, 50, 50]})).unwrap()["id"].clone();
            s.execute("text.set", &json!({"id": id, "text": format!("box {i}: their is")})).unwrap();
        }
        s.execute("edit.select", &json!({"ids": []})).unwrap();
        let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let w = woken.clone();
        s.grammar.set_background(Some(Arc::new(move || {
            w.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        })));
        // The first pass asks whether the server checks grammar; the next one starts checks.
        s.execute("grammar.tick", &json!({})).unwrap();
        for _ in 0..1000 {
            if woken.load(std::sync::atomic::Ordering::SeqCst) >= 1 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        s.execute("grammar.tick", &json!({})).unwrap();
        assert!(s.grammar.in_flight() <= crate::grammar::MAX_IN_FLIGHT);
        assert_eq!(s.grammar.pending(), 5);
        for _ in 0..2000 {
            s.execute("grammar.tick", &json!({})).unwrap();
            assert!(s.grammar.in_flight() <= crate::grammar::MAX_IN_FLIGHT);
            if s.grammar.pending() == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(s.execute("grammar.list", &json!({})).unwrap().as_array().unwrap().len(), 5);
        assert_eq!(fake.checked_texts().len(), 5, "each box once");
    }
}
