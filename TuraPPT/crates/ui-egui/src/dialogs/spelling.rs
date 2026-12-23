//! Document spelling and grammar review and exact-location edits through engine commands. Grammar
//! and style matches from the organisation's server (`grammar.list`) are walked with the misspelt
//! words, in document order; the note shows the current match's message, or why grammar checking
//! is paused.

use craft::text::ui::spelling::{CheckSpellingDialog, SpellingAction, SpellingItem, SpellingScope};
use craft::ui::dialog::{DialogHost, DialogId};
use craft::ui::runtime::env::{Label, Word, WordTemplate, Words};
use egui::Context;
use serde_json::{Value, json};

use crate::SlideApp;

/// Opens a modeless spelling walk and reveals its first occurrence.
pub(crate) fn open(app: &mut SlideApp, _ctx: &Context, host: &mut DialogHost, _params: &Value) -> Result<Option<DialogId>, String> {
    let (items, locations) = items(app, &[]);
    let info = app.run("review.dictionary", json!({}))?;
    let first = items.first().cloned();
    app.dialogs.spelling = Some(SpellingRun { locations, dictionary: dictionary_line(&info, &app.host.words()) });
    let note = note(app, first.as_ref());
    let dialog = CheckSpellingDialog::new(items).scope(SpellingScope::Document).note(note).modeless();
    reveal(app, dialog.current());
    Ok(Some(host.open(dialog)))
}

/// Applies spelling actions and settles completed checks, reporting whether an action was consumed.
pub(crate) fn pump(app: &mut SlideApp, _ctx: &Context, host: &mut DialogHost) -> bool {
    if host.take::<CheckSpellingDialog>().is_some() {
        app.dialogs.spelling = None;
    }
    let Some(dialog) = host.get_mut::<CheckSpellingDialog>() else { return false };
    let Some(action) = dialog.take_action() else { return false };
    apply_action(app, action);
    true
}

/// Refreshes the modeless check and reveals the current item after an action consumed in this pass.
pub(crate) fn refresh(app: &mut SlideApp, _ctx: &Context, host: &mut DialogHost, acted: bool) {
    let Some(dialog) = host.get_mut::<CheckSpellingDialog>() else { return };
    let ignored = dialog.ignored().to_vec();
    let (items, locations) = items(app, &ignored);
    let dictionary = app.dialogs.spelling.take().map(|run| run.dictionary).unwrap_or_default();
    app.dialogs.spelling = Some(SpellingRun { locations, dictionary });
    if dialog.items() != items.as_slice() {
        dialog.set_items(items);
    }
    let current = dialog.current().cloned();
    let note = note(app, current.as_ref());
    dialog.set_note(Some(note));
    if acted {
        reveal(app, dialog.current());
    }
}

/// Engine locations parallel to the dialog's items, indexed by `SpellingItem::object`.
#[derive(Default)]
pub(crate) struct SpellingRun {
    /// The engine's paragraph, character offset, slide and optional shape/cell for each item;
    /// grammar matches carry `grammar: true` with their message and rule.
    pub(crate) locations: Vec<Value>,
    /// Which dictionary spelling uses, for the note.
    pub(crate) dictionary: String,
}

/// The note under the walk: the current grammar match's message; else the dictionary, with why
/// grammar checking is paused when it is.
fn note(app: &SlideApp, item: Option<&SpellingItem>) -> Label {
    let run = app.dialogs.spelling.as_ref();
    if let Some(location) = item.and_then(|item| location(app, item)).filter(|l| l["grammar"].as_bool().unwrap_or(false)) {
        return location["message"].as_str().unwrap_or_default().to_string().into();
    }
    let dictionary = run.map(|r| r.dictionary.clone()).unwrap_or_default();
    match app.session.grammar.failure().filter(|_| app.session.prefs.grammar_server) {
        Some(why) => format!("{dictionary} {}", tl!(&why.to_string())).into(),
        None => dictionary.into(),
    }
}

/// The sort place of a location: slide, then notes after the slide's shapes, shape, cell, paragraph, start.
fn place(location: &Value) -> (usize, bool, u64, usize, usize, usize, usize) {
    (
        index(location, "slide"),
        location["notes"].as_bool().unwrap_or(false),
        location["shape"].as_u64().unwrap_or(0),
        index(location, "row"),
        index(location, "col"),
        index(location, "para"),
        index(location, "start"),
    )
}

fn items(app: &mut SlideApp, ignored: &[String]) -> (Vec<SpellingItem>, Vec<Value>) {
    let mut locations = app.run("review.spelling", json!({"ignore": ignored})).unwrap_or_default().as_array().cloned().unwrap_or_default();
    // Grammar matches already checked (the window checks in the background), in document order.
    let grammar = app.session.execute("grammar.list", &json!({})).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    locations.extend(grammar.into_iter().map(|mut g| {
        g["grammar"] = json!(true);
        g["word"] = g["text"].clone();
        g["suggestions"] = g["replacements"].clone();
        g
    }));
    locations.sort_by_key(place);
    let items = locations
        .iter()
        .enumerate()
        .map(|(at, location)| {
            // Keep the engine order: object remains the location index even after Ignore skips it.
            let suggestions =
                location["suggestions"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default();
            let item = SpellingItem::new(
                at as u64,
                index(location, "start")..index(location, "end"),
                location["word"].as_str().unwrap_or_default(),
                suggestions,
            );
            if location["repeated"].as_bool().unwrap_or(false) && !location["notes"].as_bool().unwrap_or(false) {
                item.repeated(index(location, "deleteFrom")..index(location, "end"))
            } else {
                item
            }
        })
        .collect();
    (items, locations)
}

fn apply_action(app: &mut SlideApp, action: SpellingAction) {
    match action {
        SpellingAction::Change { item, to, .. } => {
            if let Some(location) = location(app, &item) {
                if location["grammar"].as_bool().unwrap_or(false) {
                    grammar_apply(app, &location, &to);
                } else if location["notes"].as_bool().unwrap_or(false) {
                    change_in_notes(app, &location, &to);
                } else {
                    change_at(app, &location, &item.word, &to, item.range.start);
                }
            }
        }
        SpellingAction::ChangeAll { item, to, .. } => match location(app, &item).filter(|l| l["grammar"].as_bool().unwrap_or(false)) {
            // A grammar match belongs to its sentence: only this one changes.
            Some(location) => grammar_apply(app, &location, &to),
            None => {
                let _ = app.run("review.spellingChange", json!({"word": item.word, "to": to, "all": true}));
            }
        },
        SpellingAction::Delete { item, .. } => {
            if let Some(location) = location(app, &item)
                && let Some(range) = item.delete
                && let Some(paragraph) = paragraph(app, &location)
            {
                let gap: String = paragraph.chars().skip(range.start).take(range.end.saturating_sub(range.start)).collect();
                change_at(app, &location, &gap, "", range.start);
            }
        }
        SpellingAction::Add(word) => {
            let _ = app.run("review.addToDictionary", json!({"word": word}));
        }
        SpellingAction::Ignore(item) => {
            if let Some(location) = location(app, &item).filter(|l| l["grammar"].as_bool().unwrap_or(false)) {
                let _ = app.run("grammar.ignore", json!({"rule": location["rule"], "text": location["text"]}));
            }
        }
        SpellingAction::Relist => {}
        _ => {}
    }
}

fn grammar_apply(app: &mut SlideApp, location: &Value, to: &str) {
    let mut params = json!({"shape": location["shape"], "para": location["para"], "start": location["start"], "text": location["text"], "to": to});
    if let (Some(row), Some(col)) = (location.get("row"), location.get("col")) {
        params["row"] = row.clone();
        params["col"] = col.clone();
    }
    let _ = app.run("grammar.apply", params);
}

fn location(app: &SlideApp, item: &SpellingItem) -> Option<Value> {
    app.dialogs.spelling.as_ref()?.locations.get(usize::try_from(item.object).ok()?).cloned()
}

fn index(location: &Value, key: &str) -> usize {
    location[key].as_u64().and_then(|v| usize::try_from(v).ok()).unwrap_or_default()
}

fn paragraph(app: &SlideApp, location: &Value) -> Option<String> {
    let st = app.session.active()?;
    let slide = st.doc.slides.get(index(location, "slide"))?;
    let shape = turappt_model::find_shape(&slide.shapes, turappt_model::ShapeId(u32::try_from(location["shape"].as_u64()?).ok()?))?;
    let body = match (location.get("row"), location.get("col"), &shape.kind) {
        (Some(_), Some(_), turappt_model::ShapeKind::Table(table)) => &table.cell(index(location, "row"), index(location, "col"))?.text,
        _ => shape.text.as_ref()?,
    };
    Some(body.paragraphs.get(index(location, "para"))?.text())
}

fn change_at(app: &mut SlideApp, location: &Value, word: &str, to: &str, start: usize) {
    let mut params = json!({"shape": location["shape"], "para": location["para"], "start": start, "word": word, "to": to});
    if let (Some(row), Some(col)) = (location.get("row"), location.get("col")) {
        params["row"] = row.clone();
        params["col"] = col.clone();
    }
    let _ = app.run("review.spellingChange", params);
}

fn change_in_notes(app: &mut SlideApp, location: &Value, to: &str) {
    let slide = index(location, "slide");
    let notes = app.session.active().and_then(|st| st.doc.slides.get(slide)).map(|s| s.notes_text()).unwrap_or_default();
    let word = location["word"].as_str().unwrap_or_default();
    let start = index(location, "start");
    let end = start.saturating_add(word.chars().count());
    let lines: Vec<String> = notes
        .split('\n')
        .enumerate()
        .map(|(at, line)| {
            let mut chars: Vec<char> = line.chars().collect();
            if at == index(location, "para") && chars.get(start..end).is_some_and(|c| c.iter().collect::<String>() == word) {
                chars.splice(start..end, to.chars());
                chars.into_iter().collect()
            } else {
                line.to_owned()
            }
        })
        .collect();
    let _ = app.run("slide.notes", json!({"text": lines.join("\n"), "index": slide}));
}

fn reveal(app: &mut SlideApp, item: Option<&SpellingItem>) {
    if let Some(location) = item.and_then(|item| location(app, item)) {
        let _ = app.run("slide.go", json!({"index": location["slide"]}));
        if let Some(shape) = location.get("shape") {
            let _ = app.run("edit.select", json!({"ids": [shape]}));
        }
    }
}

fn dictionary_line(info: &Value, words: &Words) -> String {
    if info["available"].as_bool().unwrap_or(false) {
        let dictionary =
            info["found"].as_str().map(|f| f.rsplit(['/', '\\']).next().unwrap_or(f)).unwrap_or_else(|| info["lang"].as_str().unwrap_or_default());
        WordTemplate::new(words.get(Word::plain("Dictionary: {dictionary}"))).fill(&[("dictionary", dictionary)])
    } else {
        let fallback = words.get(Word::plain("a dictionaries folder"));
        let folder = info["folders"].as_array().and_then(|a| a.get(1).or(a.first())).and_then(Value::as_str).unwrap_or(&fallback);
        WordTemplate::new(
            words.get(Word::plain(
                "No {lang} dictionary is installed, so only common misspellings are found. Put a Hunspell .aff/.dic pair in {folder}.",
            )),
        )
        .fill(&[("lang", info["lang"].as_str().unwrap_or("en-US")), ("folder", folder)])
    }
}
