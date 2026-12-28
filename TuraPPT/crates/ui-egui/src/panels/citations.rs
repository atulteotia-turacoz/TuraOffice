//! The Citations pane (`docs/citations.md`): the provider (Zotero or EndNote), the citation style,
//! a search of the Zotero library on this computer or of the imported EndNote library, and a click
//! on a reference to cite it at the caret; Refresh, Bibliography, Unlink and Import References.
//! Every change goes through the `cite.*` commands.

use std::borrow::Cow;

use craft::behavior::{ColumnKey, ColumnWidth, DisplayOrder, ItemSource};
use craft::i18n::Word;
use craft::ui::buttons::Button;
use craft::ui::contract::{
    ActivateOn, Bind, CollectionEvent, ColumnSpec, Entry, Props as _, SelectMode, Show as _, ShowCollection as _, ShowContainer as _, Sizing,
};
use craft::ui::display::{Divider, Shade, Text};
use craft::ui::layout_components::Row;
use craft::ui::list::{List, ListRow};
use craft::ui::pickers::Select;
use craft::ui::text::TextField;
use serde_json::{Value, json};

use super::{SlideApp, Ui, run};

/// The pane's state in the window.
#[derive(Default)]
pub struct CiteUi {
    pub query: String,
    /// The references found by the last search.
    pub results: Vec<Value>,
    /// Why the last search found nothing, in English.
    pub error: Option<String>,
    /// The EndNote query last listed (EndNote searches as you type).
    listed: Option<(String, u64)>,
}

/// One line for a reference: `Author et al. (Year) Title`.
pub(crate) fn describe(r: &Value) -> String {
    let authors: Vec<&str> = r["authors"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let first = authors.first().map(|a| a.split(',').next().unwrap_or(a).trim().to_string()).unwrap_or_default();
    let who = match authors.len() {
        0 => String::new(),
        1 => first,
        2 => format!("{first} & {}", authors[1].split(',').next().unwrap_or(authors[1]).trim()),
        _ => format!("{first} et al."),
    };
    let year = r["year"].as_str().unwrap_or_default();
    let title = r["title"].as_str().unwrap_or_default();
    let mut out = who;
    if !year.is_empty() {
        out.push_str(&format!(" ({year})"));
    }
    if !title.is_empty() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(title);
    }
    if out.is_empty() { "?".into() } else { out }
}

struct Rows<'a> {
    lines: &'a [String],
}

impl DisplayOrder<usize> for Rows<'_> {
    fn len(&self) -> usize {
        self.lines.len()
    }
    fn key(&self, at: usize) -> usize {
        at
    }
    fn text(&self, at: usize) -> Option<Cow<'_, str>> {
        self.lines.get(at).map(|s| Cow::Borrowed(s.as_str()))
    }
}

impl ItemSource<usize> for Rows<'_> {}

pub(super) fn citations(app: &mut SlideApp, ui: &mut Ui) {
    let current = app.session.execute("cite.provider", &json!({})).ok().and_then(|v| v["value"].as_str().map(str::to_string)).unwrap_or_default();
    let current = if current.is_empty() { "zotero".to_string() } else { current };
    let entries = vec![Entry::new("zotero".to_string(), Word::plain("Zotero")), Entry::new("endnote".to_string(), Word::plain("EndNote"))];
    if let Some(v) = Select::new(Word::plain(tl!("Provider")), Bind::given(current.clone()), &entries).show(ui).events.committed().cloned() {
        run(app, "cite.provider", json!({"value": v}));
        app.cite_ui.results.clear();
        app.cite_ui.error = None;
        app.cite_ui.listed = None;
    }
    style_picker(app, ui);
    Divider::horizontal().show(ui);
    search(app, ui, &current);
    results(app, ui, &current);
    Divider::horizontal().show(ui);
    document_buttons(app, ui, &current);
}

fn style_picker(app: &mut SlideApp, ui: &mut Ui) {
    let Ok(v) = app.session.execute("cite.styles", &json!({})) else { return };
    let current = v["current"].as_str().unwrap_or_default().to_string();
    let entries: Vec<Entry<String>> =
        v["styles"].as_array().into_iter().flatten().filter_map(|s| s["name"].as_str()).map(|n| Entry::new(n.to_string(), n.to_string())).collect();
    let has_doc = app.session.active().is_some();
    let picked =
        Select::new(Word::plain(tl!("Citation style")), Bind::given(current), &entries).enabled(has_doc).show(ui).events.committed().cloned();
    if let Some(style) = picked {
        run(app, "cite.style", json!({"style": style}));
    }
}

fn search(app: &mut SlideApp, ui: &mut Ui, provider: &str) {
    let hint = Word::plain(if provider == "zotero" { tl!("Search your Zotero library") } else { tl!("Search your EndNote library") });
    TextField::new(hint, Bind::bound(&mut app.cite_ui.query)).placeholder(hint).sizing(Sizing::FillWidth).show(ui);
    if provider == "zotero" {
        if Button::new(Word::plain(tl!("Search"))).enabled(!app.cite_ui.query.trim().is_empty()).show(ui).clicked() {
            let q = app.cite_ui.query.trim().to_string();
            match app.session.execute("cite.zoteroSearch", &json!({"query": q})) {
                Ok(v) => {
                    app.cite_ui.results = v["records"].as_array().cloned().unwrap_or_default();
                    app.cite_ui.error = app.cite_ui.results.is_empty().then(|| "No references match.".to_string());
                }
                Err(e) => {
                    app.cite_ui.results.clear();
                    app.cite_ui.error = Some(e.to_string());
                }
            }
        }
        return;
    }
    // EndNote: the library is in memory; it is listed as you type.
    let generation = app.session.cite.generation();
    let key = (app.cite_ui.query.trim().to_string(), generation);
    if app.cite_ui.listed.as_ref() != Some(&key) {
        let v = app.session.execute("cite.library", &json!({"query": key.0, "limit": 200})).unwrap_or(Value::Null);
        app.cite_ui.results = v["records"].as_array().cloned().unwrap_or_default();
        app.cite_ui.error = (v["total"].as_u64() == Some(0))
            .then(|| "Your EndNote library is empty: import references (EndNote XML, RIS, PubMed or BibTeX).".to_string());
        app.cite_ui.listed = Some(key);
    }
}

fn results(app: &mut SlideApp, ui: &mut Ui, provider: &str) {
    if let Some(e) = app.cite_ui.error.clone() {
        Text::new(tl!(&e).to_string()).shade(Shade::Muted).show(ui);
    }
    if app.cite_ui.results.is_empty() {
        return;
    }
    let editing = app.session.active().is_some_and(|st| st.selection.text.is_some());
    if !editing {
        Text::new(Word::plain(tl!("Click in the text of a slide where the citation goes, then click a reference."))).shade(Shade::Muted).show(ui);
    }
    let lines: Vec<String> = app.cite_ui.results.iter().map(describe).collect();
    let source = Rows { lines: &lines };
    const REF: ColumnKey = ColumnKey::new("ref");
    let out = List::<usize>::new(Word::plain("References"))
        .select(SelectMode::None)
        .activate(ActivateOn::Click)
        .natural_height(true)
        .sizing(Sizing::Fill)
        .columns(vec![ColumnSpec::new(REF, Word::plain("Reference"), ColumnWidth::fill(1.0))])
        .header(false)
        .show_items(ui, &source, &mut |key, _| {
            let text = lines[*key].clone();
            ListRow::new(text.clone()).cell(REF, text).cell_tip(REF, Word::plain(tl!("Insert citation")))
        });
    for event in out.events {
        let CollectionEvent::Activate(i) = event else { continue };
        let Some(r) = app.cite_ui.results.get(i).cloned() else { continue };
        let params = if provider == "zotero" { json!({"records": [r]}) } else { json!({"recs": [r["rec"].clone()]}) };
        run(app, "cite.insert", params);
    }
}

fn document_buttons(app: &mut SlideApp, ui: &mut Ui, provider: &str) {
    let has_doc = app.session.active().is_some();
    let mut row = Row::new().wrap(true).show(ui, |ui, _| {
        let mut chosen = None;
        for (id, label) in [("cite.refresh", "Refresh"), ("cite.bibliography", "Bibliography"), ("cite.unlink", "Unlink Citations")] {
            if Button::new(Word::plain(tl!(label))).enabled(has_doc).show(ui).clicked() {
                chosen = Some(id);
            }
        }
        if provider == "endnote" && Button::new(Word::plain(tl!("Import References…"))).show(ui).clicked() {
            chosen = Some("import");
        }
        chosen
    });
    match row.settle(|_, v| *v).flatten() {
        Some("import") => app.pick_and_run("references", "cite.import", json!({})),
        Some(id) => run(app, id, json!({})),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::describe;
    use serde_json::json;

    #[test]
    fn a_reference_line_names_authors_year_and_title() {
        let r = json!({"authors": ["Smith, Jane", "Rao, A"], "year": "2021", "title": "A trial"});
        assert_eq!(describe(&r), "Smith & Rao (2021) A trial");
        let r = json!({"authors": ["Smith, Jane", "Rao, A", "Li, B"], "year": "2021", "title": "T"});
        assert_eq!(describe(&r), "Smith et al. (2021) T");
        assert_eq!(describe(&json!({})), "?");
    }
}
