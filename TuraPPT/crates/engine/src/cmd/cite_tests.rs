//! Citations driven through the commands: import, insert from the library and from Zotero (a fake),
//! numbering across slides, styles, refresh, the bibliography slide, undo and a .pptx round trip.
//! Every reference is made up.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use serde_json::{Value, json};
use turappt_zotero::fake::FakeZotero;

use crate::cite;
use crate::{DocState, Session};

const RIS: &str = "TY  - JOUR\r\nAU  - Rivera, Alex B.\r\nAU  - Mei, Chris\r\nTI  - Sleep and memory in older adults\r\nT2  - Journal of Sleep Research\r\nJ2  - J Sleep Res\r\nPY  - 2019\r\nVL  - 28\r\nIS  - 3\r\nSP  - 112\r\nEP  - 119\r\nDO  - 10.1000/jsr.1\r\nER  - \r\nTY  - BOOK\r\nAU  - Lee, Dana\r\nTI  - Clinical Trials\r\nPB  - Example Press\r\nCY  - Boston\r\nPY  - 2021\r\nER  - \r\n";
const NBIB: &str = "PMID- 31234567\nTI  - Statins and the heart: a randomized trial.\nFAU - Okafor, Ngozi\nAU  - Okafor N\nDP  - 2020 Jan 15\nTA  - N Engl J Med\nJT  - The New England journal of medicine\nVI  - 382\nIP  - 3\nPG  - 201-210\n";
const BIB: &str = "@article{park2018, author = {Park, Ji Hoon}, title = {Exercise and mood}, journal = {Lancet}, year = {2018}, pages = {1--9}}\n";
const ENXML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><xml><records><record><rec-number>42</rec-number><ref-type name="Journal Article">17</ref-type><contributors><authors><author>Abebe, Tsion</author></authors></contributors><titles><title>Malaria vaccines</title><secondary-title>Vaccine</secondary-title></titles><dates><year>2017</year></dates></record></records></xml>"#;

/// A deck with `n` blank slides, each with a text box holding `text`; returns the box ids.
fn deck(n: usize, text: &str) -> (Session, Vec<u64>) {
    let mut s = Session::with_new();
    let mut ids = Vec::new();
    for i in 0..n {
        if i > 0 || s.doc().unwrap().doc.slides.is_empty() {
            s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
        } else {
            s.execute("slide.layout", &json!({"layout": "blank"})).unwrap();
        }
        let id = s.execute("insert.textBox", &json!({"rect": [100, 100, 500, 80]})).unwrap()["id"].as_u64().unwrap();
        s.execute("text.set", &json!({"id": id, "text": text})).unwrap();
        ids.push(id);
    }
    s.execute("edit.select", &json!({"ids": []})).unwrap();
    (s, ids)
}

fn import(s: &mut Session) {
    let r = s.execute("cite.import", &json!({"data": RIS})).unwrap();
    assert_eq!(r["added"], 2, "{r}");
    s.execute("cite.import", &json!({"data": NBIB})).unwrap();
}

/// Library record number of the record whose title starts with `title`.
fn rec(s: &Session, title: &str) -> u32 {
    s.cite.library().records.iter().find(|r| r.title.starts_with(title)).unwrap().rec_number
}

fn goto(s: &mut Session, slide: usize) {
    s.execute("slide.go", &json!({"index": slide})).unwrap();
}

/// Puts the caret at char `at` of paragraph 0 of box `id` on slide `slide`.
fn caret(s: &mut Session, slide: usize, id: u64, at: usize) {
    goto(s, slide);
    s.execute("text.edit", &json!({"id": id, "at": [0, at]})).unwrap();
}

fn text_of(s: &Session, slide: usize, id: u64) -> String {
    let st = s.doc().unwrap();
    st.doc.slides[slide].shape(turappt_model::ShapeId(id as u32)).unwrap().text.as_ref().unwrap().text()
}

#[test]
fn every_import_format_is_read_and_duplicates_are_skipped() {
    let mut s = Session::with_new();
    assert_eq!(s.execute("cite.import", &json!({"data": RIS})).unwrap()["format"], "ris");
    let r = s.execute("cite.import", &json!({"data": NBIB})).unwrap();
    assert_eq!((r["added"].as_u64(), r["format"].as_str()), (Some(1), Some("nbib")));
    assert_eq!(s.execute("cite.import", &json!({"data": BIB})).unwrap()["format"], "bib");
    assert_eq!(s.execute("cite.import", &json!({"data": ENXML, "format": "xml"})).unwrap()["added"], 1);
    let again = s.execute("cite.import", &json!({"data": RIS})).unwrap();
    assert_eq!((again["added"].as_u64(), again["skipped"].as_u64(), again["total"].as_u64()), (Some(0), Some(2), Some(5)));
    assert!(s.execute("cite.import", &json!({"data": "hello"})).is_err());
    let found = s.execute("cite.library", &json!({"query": "author:okafor"})).unwrap();
    assert_eq!(found["total"], 1);
    assert_eq!(found["records"][0]["year"], "2020");
    let n = found["records"][0]["rec"].as_u64().unwrap();
    assert_eq!(s.execute("cite.libraryRemove", &json!({"recs": [n]})).unwrap()["removed"], 1);
    assert_eq!(s.execute("cite.library", &json!({})).unwrap()["total"], 4);
    // The library goes through JSON for the host to keep.
    let json = s.cite.library_json();
    let mut other = Session::with_new();
    let g = other.cite.generation();
    other.cite.load_library(&json);
    assert_eq!(other.cite.library().records.len(), 4);
    assert_ne!(other.cite.generation(), g);
}

#[test]
fn citations_are_numbered_by_first_appearance_across_slides() {
    let (mut s, ids) = deck(2, "Sleep matters.");
    import(&mut s);
    let (sleep, trials, statins) = (rec(&s, "Sleep"), rec(&s, "Clinical"), rec(&s, "Statins"));
    caret(&mut s, 1, ids[1], 14);
    let r = s.execute("cite.insert", &json!({"recs": [trials]})).unwrap();
    assert_eq!(r["text"], "(1)", "{r}");
    caret(&mut s, 0, ids[0], 5);
    let r = s.execute("cite.insert", &json!({"recs": [sleep, statins]})).unwrap();
    assert_eq!(r["text"], "(1, 2)");
    assert_eq!(text_of(&s, 0, ids[0]), "Sleep(1, 2) matters.");
    assert_eq!(text_of(&s, 1, ids[1]), "Sleep matters.(3)", "renumbered after the earlier citation");
    // The caret is after the new citation, so typing goes on there.
    s.execute("text.insert", &json!({"text": "!"})).unwrap();
    assert_eq!(text_of(&s, 0, ids[0]), "Sleep(1, 2)! matters.");
    // Citing an already cited work again uses its number.
    caret(&mut s, 0, ids[0], 21);
    assert_eq!(s.execute("cite.insert", &json!({"recs": [trials], "pages": "12"})).unwrap()["text"], "(3, p. 12)");
    let list = s.execute("cite.list", &json!({})).unwrap();
    assert_eq!(list["citations"].as_array().unwrap().len(), 3);
    assert_eq!(list["records"].as_array().unwrap().len(), 3);
    assert_eq!(list["style"], "Vancouver");
}

#[test]
fn an_insert_is_one_undo_step() {
    let (mut s, ids) = deck(1, "Sleep matters.");
    import(&mut s);
    let sleep = rec(&s, "Sleep");
    caret(&mut s, 0, ids[0], 14);
    s.execute("cite.insert", &json!({"recs": [sleep]})).unwrap();
    assert_eq!(text_of(&s, 0, ids[0]), "Sleep matters.(1)");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(text_of(&s, 0, ids[0]), "Sleep matters.");
    let st = s.doc().unwrap();
    assert!(cite::tag(&st.doc.tags, cite::DECK_TAG).is_none());
    assert!(st.doc.slides[0].shapes.iter().all(|x| cite::tag(&x.tags, cite::SHAPE_TAG).is_none()));
    // Not editing text: refused.
    s.execute("text.exit", &json!({})).unwrap();
    assert!(s.execute("cite.insert", &json!({"recs": [sleep]})).is_err());
}

#[test]
fn styles_change_every_citation_and_superscript_is_raised() {
    let (mut s, ids) = deck(1, "Sleep matters.");
    import(&mut s);
    let sleep = rec(&s, "Sleep");
    caret(&mut s, 0, ids[0], 14);
    s.execute("cite.insert", &json!({"recs": [sleep]})).unwrap();
    let styles = s.execute("cite.styles", &json!({})).unwrap();
    assert_eq!(styles["styles"].as_array().unwrap().len(), turappt_reflib::style::STYLES.len());
    s.execute("text.exit", &json!({})).unwrap();
    s.execute("cite.style", &json!({"style": "APA 7th"})).unwrap();
    assert_eq!(text_of(&s, 0, ids[0]), "Sleep matters.(Rivera & Mei, 2019)");
    s.execute("cite.style", &json!({"style": "ama"})).unwrap();
    assert_eq!(text_of(&s, 0, ids[0]), "Sleep matters.1");
    let st = s.doc().unwrap();
    let para = &st.doc.slides[0].shape(turappt_model::ShapeId(ids[0] as u32)).unwrap().text.as_ref().unwrap().paragraphs[0];
    let last = para.runs.last().unwrap();
    assert_eq!((last.text.as_str(), last.props.baseline), ("1", Some(0.3)));
    assert!(para.runs[0].props.baseline.is_none_or(|b| b == 0.0), "the sentence isn't raised");
    assert_eq!(s.execute("cite.styles", &json!({})).unwrap()["current"], "AMA 11th");
    assert!(s.execute("cite.style", &json!({"style": "no such"})).is_err());
    // One undo puts the previous style back.
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(text_of(&s, 0, ids[0]), "Sleep matters.(Rivera & Mei, 2019)");
}

#[test]
fn refresh_renumbers_after_slides_move_and_drops_deleted_citations() {
    let (mut s, ids) = deck(2, "Point.");
    import(&mut s);
    let (sleep, trials) = (rec(&s, "Sleep"), rec(&s, "Clinical"));
    caret(&mut s, 0, ids[0], 6);
    s.execute("cite.insert", &json!({"recs": [sleep]})).unwrap();
    caret(&mut s, 1, ids[1], 6);
    s.execute("cite.insert", &json!({"recs": [trials]})).unwrap();
    s.execute("text.exit", &json!({})).unwrap();
    s.execute("slide.move", &json!({"from": 1, "to": 0})).unwrap();
    let r = s.execute("cite.refresh", &json!({})).unwrap();
    assert_eq!((r["citations"].as_u64(), r["references"].as_u64()), (Some(2), Some(2)));
    // The slide that was second is first now: its citation is (1).
    assert_eq!(text_of(&s, 0, ids[1]), "Point.(1)");
    assert_eq!(text_of(&s, 1, ids[0]), "Point.(2)");
    // Typing over a citation removes it; refresh says so.
    s.execute("text.set", &json!({"id": ids[1], "text": "Point."})).unwrap();
    let r = s.execute("cite.refresh", &json!({})).unwrap();
    assert_eq!(r["missing"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(r["missing"][0]["text"], "(1)");
    assert_eq!((r["citations"].as_u64(), r["references"].as_u64()), (Some(1), Some(1)));
    assert_eq!(text_of(&s, 1, ids[0]), "Point.(1)");
    let st = s.doc().unwrap();
    assert!(st.doc.slides[0].shapes.iter().all(|x| cite::tag(&x.tags, cite::SHAPE_TAG).is_none()));
}

fn bib_lines(s: &Session) -> (usize, String, Vec<String>) {
    let st = s.doc().unwrap();
    let i = (0..st.doc.slides.len()).find(|&i| cite::is_bibliography(&st.doc, i)).unwrap();
    let sl = &st.doc.slides[i];
    let title = sl.shapes.iter().find(|x| x.ph_type().is_some_and(|k| k.is_title())).unwrap().text.as_ref().unwrap().text();
    let body = sl.shapes.iter().find(|x| x.ph.is_some() && x.ph_type().is_some_and(|k| !k.is_title())).unwrap();
    (i, title, body.text.as_ref().unwrap().paragraphs.iter().map(turappt_model::Paragraph::text).collect())
}

#[test]
fn the_bibliography_slide_lists_the_cited_works_in_the_styles_order() {
    let (mut s, ids) = deck(2, "Point.");
    import(&mut s);
    let (sleep, trials) = (rec(&s, "Sleep"), rec(&s, "Clinical"));
    caret(&mut s, 0, ids[0], 6);
    s.execute("cite.insert", &json!({"recs": [trials]})).unwrap();
    caret(&mut s, 1, ids[1], 6);
    s.execute("cite.insert", &json!({"recs": [sleep]})).unwrap();
    let r = s.execute("cite.bibliography", &json!({})).unwrap();
    assert_eq!((r["created"].as_bool(), r["slide"].as_u64(), r["bibliography"].as_bool()), (Some(true), Some(2), Some(true)));
    assert_eq!(s.doc().unwrap().selection.slide, 2, "the new slide is shown");
    let (i, title, lines) = bib_lines(&s);
    assert_eq!((i, title.as_str()), (2, "References"));
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("1. Lee D. Clinical Trials"), "{lines:?}");
    assert!(lines[1].starts_with("2. Rivera AB, Mei C. Sleep and memory in older adults"), "{lines:?}");
    // Author-date: sorted by author, no numbers; the same slide is updated, not a new one.
    s.execute("cite.style", &json!({"style": "APA 7th"})).unwrap();
    let r = s.execute("cite.bibliography", &json!({"title": "Bibliography"})).unwrap();
    assert_eq!(r["created"], false);
    assert_eq!(s.doc().unwrap().doc.slides.len(), 3);
    let (_, title, lines) = bib_lines(&s);
    assert_eq!(title, "Bibliography");
    assert!(lines[0].starts_with("Lee, D. (2021)"), "{lines:?}");
    assert!(lines[1].starts_with("Rivera, A. B., & Mei, C. (2019)"), "{lines:?}");
    // Citing on the bibliography slide is refused.
    let body = s.doc().unwrap().current_slide().unwrap().shapes.iter().find(|x| x.ph.is_some() && !x.ph_type().unwrap().is_title()).unwrap().id;
    s.execute("text.edit", &json!({"id": body.0})).unwrap();
    assert!(s.execute("cite.insert", &json!({"recs": [sleep]})).is_err());
}

#[test]
fn zotero_items_are_cited_and_the_same_item_is_one_reference() {
    let fake = FakeZotero::new();
    fake.add_article("ABCD2345", &[("Rivera", "Alex B.")], "Sleep and memory", "J Sleep Res", "2019");
    fake.add_article("WXYZ6789", &[("Okafor", "Ngozi")], "Statins and the heart", "N Engl J Med", "2020");
    let (mut s, ids) = deck(1, "Point.");
    s.cite.set_zotero(Some(Arc::new(fake.clone())));
    assert_eq!(s.execute("cite.zoteroStatus", &json!({})).unwrap()["running"], true);
    let found = s.execute("cite.zoteroSearch", &json!({"query": "statins"})).unwrap();
    let records = found["records"].as_array().unwrap().clone();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["zoteroKey"], "WXYZ6789");
    caret(&mut s, 0, ids[0], 6);
    assert_eq!(s.execute("cite.insert", &json!({"records": records})).unwrap()["text"], "(1)");
    assert_eq!(s.execute("cite.insert", &json!({"zoteroKeys": ["ABCD2345", "WXYZ6789"]})).unwrap()["text"], "(1, 2)");
    let list = s.execute("cite.list", &json!({})).unwrap();
    assert_eq!(list["records"].as_array().unwrap().len(), 2, "WXYZ6789 is one reference");
    assert_eq!(text_of(&s, 0, ids[0]), "Point.(1)(1, 2)");
    fake.set_api(false);
    let st = s.execute("cite.zoteroStatus", &json!({})).unwrap();
    assert_eq!((st["running"].as_bool(), st["reason"].as_str()), (Some(true), Some("apiOff")));
    assert!(s.execute("cite.zoteroSearch", &json!({"query": "x"})).unwrap_err().to_string().contains("Allow other applications"));
    fake.set_running(false);
    assert_eq!(s.execute("cite.zoteroStatus", &json!({})).unwrap()["reason"], "notRunning");
}

#[test]
fn provider_is_a_preference() {
    let mut s = Session::with_new();
    assert_eq!(s.execute("cite.provider", &json!({})).unwrap()["value"], "zotero");
    assert_eq!(s.execute("cite.provider", &json!({"value": "endnote"})).unwrap()["value"], "endnote");
    assert_eq!(s.prefs.citation_provider, "endnote");
    assert!(s.execute("cite.provider", &json!({"value": "mendeley"})).is_err());
    let prefs: crate::Prefs = serde_json::from_value(serde_json::to_value(&s.prefs).unwrap()).unwrap();
    assert_eq!(prefs.citation_provider, "endnote");
}

#[test]
fn citations_survive_a_pptx_round_trip() {
    let (mut s, ids) = deck(2, "Point.");
    import(&mut s);
    let (sleep, trials) = (rec(&s, "Sleep"), rec(&s, "Clinical"));
    caret(&mut s, 0, ids[0], 6);
    s.execute("cite.insert", &json!({"recs": [sleep]})).unwrap();
    caret(&mut s, 1, ids[1], 6);
    s.execute("cite.insert", &json!({"recs": [trials]})).unwrap();
    s.execute("cite.bibliography", &json!({})).unwrap();
    let before = s.execute("cite.list", &json!({})).unwrap();
    let bytes = turappt_pptx::export(&s.doc().unwrap().doc).unwrap();
    let back = turappt_pptx::import(&bytes).unwrap();
    // A fresh session (no library) with the reopened file.
    let mut t = Session::with_new();
    let i = t.add_document(DocState::new(back, None, "Reopened".into()));
    t.set_active(i);
    let after = t.execute("cite.list", &json!({})).unwrap();
    let strip =
        |v: &Value| v["citations"].as_array().unwrap().iter().map(|c| (c["text"].clone(), c["recs"].clone(), c["found"].clone())).collect::<Vec<_>>();
    assert_eq!(strip(&after), strip(&before));
    assert_eq!(after["records"], before["records"]);
    assert!(cite::is_bibliography(&t.doc().unwrap().doc, 2));
    // Moving slides and refreshing works on the reopened deck, the bibliography follows.
    t.execute("slide.move", &json!({"from": 1, "to": 0})).unwrap();
    t.execute("cite.refresh", &json!({})).unwrap();
    assert_eq!(text_of(&t, 0, ids[1]), "Point.(1)");
    let (_, _, lines) = bib_lines(&t);
    assert!(lines[0].starts_with("1. Lee D."), "{lines:?}");
    // PowerPoint upper-cases tag names: they are still found.
    let mut doc = (*t.doc().unwrap().doc).clone();
    for (k, _) in &mut doc.tags {
        *k = k.to_ascii_uppercase();
    }
    assert_eq!(cite::deck_data(&doc).records.len(), 2);
}

#[test]
fn hostile_tags_are_bounded() {
    let mut doc = turappt_model::Presentation::default();
    doc.tags.push(("turappt_citations".into(), "{not json".into()));
    assert!(cite::deck_data(&doc).records.is_empty());
    let mut sh = turappt_model::Shape::default();
    sh.tags
        .push((cite::SHAPE_TAG.into(), json!([{"id": 1, "recs": (0..500).collect::<Vec<u32>>(), "text": "x"}, {"id": 2, "text": ""}]).to_string()));
    let cites = cite::shape_cites(&sh);
    assert_eq!(cites.len(), 1, "an empty text is dropped");
    assert_eq!(cites[0].recs.len(), 100);
}
