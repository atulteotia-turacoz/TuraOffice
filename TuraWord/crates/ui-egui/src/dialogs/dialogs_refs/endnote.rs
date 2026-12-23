//! The EndNote provider's dialogs (Citations tab, provider EndNote): Insert Citation (search the
//! user's library and the references the document carries, pick one or more), Edit & Manage
//! Citations (each citation's references with prefix, suffix, pages, author and year left out,
//! order and removal) and Configure Bibliography (style, title, font, indents, spacing). Each ends
//! in the `endnote.*` command an agent would run.

use craft::behavior::{Mixed, Selection, SelectionChange, keyed};
use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, CollectionEvent, Entry, Props as _, SelectMode, Show as _, ShowCollection as _, ShowContainer as _};
use craft::ui::form::Field;
use craft::ui::layout_components::Row;
use craft::ui::list::{List, ListRow};
use craft::ui::patterns::form_dialogs::FormCx;
use craft::ui::pickers::Select;
use craft::ui::runtime::env::Label;
use craft::ui::text::{NumberField, TextField};
use egui::Ui;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use turaword_engine::cmd::endnote as en;
use turaword_reflib::Record;

use crate::WordApp;
use crate::dialogs::host::{Asks, WordForm};

/// Most rows the Insert Citation list shows; a narrower search finds the rest.
const MAX_ROWS: usize = 500;

/// One row of a reference list: `Author, Year — Title (#number)`.
fn row_text(r: &Record) -> String {
    let who = r.first_author_last();
    let more = if r.authors.len() > 1 { format!(" {}", tl!("et al.")) } else { String::new() };
    format!("{who}{more}, {} — {} (#{})", r.year, r.title, r.rec_number)
}

/// A text box with its label, returning what was typed this pass.
fn text_box(ui: &mut Ui, label: &str, value: &str) -> Option<String> {
    let title = Label::from(label.to_string());
    Field::new(title.clone())
        .show(ui, |ui, _| TextField::new(title.clone(), Bind::given(value.to_string())).show(ui).value().cloned())
        .inner
        .flatten()
}

/// A number box with its label and range, returning the number typed this pass.
fn number_box(ui: &mut Ui, label: &str, value: f32, range: std::ops::RangeInclusive<f64>) -> Option<f32> {
    let title = Label::from(label.to_string());
    let typed = Field::new(title.clone())
        .show(ui, |ui, _| NumberField::new(title.clone(), Bind::given(Some(f64::from(value)))).range(range.clone()).show(ui).edit.value().cloned())
        .inner
        .flatten();
    typed.flatten().map(|x| x as f32)
}

// ---------------------------------------------------------------------------------------------
// Insert Citation

/// Insert Citation: a search box over the library, the matches, and Insert for the picked ones.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InsertCitationForm {
    /// What the search box holds: words that each match an author, year, title, journal or
    /// keyword (`author:`, `year:`, `title:`, `journal:`, `keyword:` narrow a word to one field).
    pub query: String,
    /// The picked record numbers, in the order they were picked.
    pub picked: Vec<u32>,
    /// The matches as (record number, row text), read before every pass.
    #[serde(skip)]
    pub rows: Vec<(u32, String)>,
    /// How many references there are to search.
    #[serde(skip)]
    pub total: usize,
}

impl WordForm for InsertCitationForm {
    fn key(&self) -> &'static str {
        "endnoteInsertCitation"
    }

    fn title(&self) -> Label {
        Label::from(tl!("Insert Citation").to_string())
    }

    fn ok_label(&self) -> Option<Label> {
        Some(Label::from(tl!("Insert").to_string()))
    }

    fn commands(&self) -> Vec<(String, Value)> {
        if self.picked.is_empty() {
            return Vec::new();
        }
        vec![("endnote.insertCitation".to_string(), json!({"ids": self.picked}))]
    }

    fn prepare(&mut self, app: &WordApp) {
        let lib = &app.session.reflib;
        let mut rows: Vec<(u32, String)> = lib.search(&self.query).into_iter().take(MAX_ROWS).map(|r| (r.rec_number, row_text(r))).collect();
        // The references the document carries but the library lacks (a document from someone
        // else), so they can be cited again.
        let carried = en::traveling_library(&app.session.doc);
        let extra: Vec<&Record> = carried.iter().filter(|r| lib.get(r.rec_number).is_none_or(|l| !l.same_work(r))).collect();
        self.total = lib.records.len() + extra.len();
        for r in extra {
            if rows.len() < MAX_ROWS && r.matches(&self.query) && !rows.iter().any(|(n, _)| *n == r.rec_number) {
                rows.push((r.rec_number, format!("{} [{}]", row_text(r), tl!("in this document"))));
            }
        }
        self.rows = rows;
        // A pick the search no longer shows stays picked: it is still inserted.
    }

    fn body(&mut self, ui: &mut Ui, _cx: &mut FormCx<'_, '_>, asks: &mut Vec<Asks>) -> bool {
        if let Some(q) = text_box(ui, tl!("Find (author, year, title, journal or keyword):"), &self.query) {
            self.query = q;
        }
        let keys: Vec<u32> = self.rows.iter().map(|(n, _)| *n).collect();
        let source = keyed(keys.as_slice(), |n: &u32| *n);
        let selection = Selection::new(self.picked.clone(), self.picked.last().copied(), None);
        let rows = &self.rows;
        let shown = List::<u32>::new(Label::from(tl!("References:").to_string()))
            .select(SelectMode::Multi)
            .max_rows(12)
            .empty(Label::from(
                if self.total == 0 { tl!("The library is empty: import references from the Citations tab.") } else { tl!("No reference matches.") }
                    .to_string(),
            ))
            .selection(Bind::given(selection))
            .show_items(ui, &source, &mut |n, _| {
                ListRow::new(Label::from(rows.iter().find(|(k, _)| k == n).map(|(_, t)| t.clone()).unwrap_or_default()))
            });
        for event in shown.events {
            match event {
                CollectionEvent::Selection { change: SelectionChange::Set(keys), .. } => self.picked = keys,
                CollectionEvent::Selection { change: SelectionChange::Toggle(key), .. } => {
                    if let Some(at) = self.picked.iter().position(|k| *k == key) {
                        self.picked.remove(at);
                    } else {
                        self.picked.push(key);
                    }
                }
                CollectionEvent::Selection { change: SelectionChange::Clear, .. } => self.picked.clear(),
                CollectionEvent::Activate { .. } => asks.push(Asks::Accept),
                _ => {}
            }
        }
        let n = self.picked.len().to_string();
        ui.label(crate::i18n::fmt(tl!("{n} picked"), &[("n", &n)]));
        !self.picked.is_empty()
    }
}

// ---------------------------------------------------------------------------------------------
// Edit & Manage Citations

/// One reference of a citation as the dialog edits it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ItemEdit {
    pub id: u32,
    /// The row text, read when the dialog opens.
    pub text: String,
    pub prefix: String,
    pub suffix: String,
    pub pages: String,
    pub exclude_author: bool,
    pub exclude_year: bool,
}

impl ItemEdit {
    fn params(&self) -> Value {
        json!({"id": self.id, "prefix": self.prefix, "suffix": self.suffix, "pages": self.pages, "excludeAuthor": self.exclude_author, "excludeYear": self.exclude_year})
    }
}

/// Edit & Manage Citations: every citation of the document, the picked one's references editable.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EditCitationsForm {
    /// Each citation's references as edited.
    pub citations: Vec<Vec<ItemEdit>>,
    /// As they were when the dialog opened: OK changes only the citations that differ.
    pub original: Vec<Vec<ItemEdit>>,
    /// The citation shown.
    pub current: usize,
    /// Read from the document once.
    pub loaded: bool,
}

impl EditCitationsForm {
    /// The form for the document: the citation at the caret shown first.
    pub fn read(app: &WordApp) -> EditCitationsForm {
        let fields = en::citation_fields(&app.session.doc);
        let caret = app.session.sel.ordered().0;
        let current = fields
            .iter()
            .position(|f| {
                f.start.story == caret.story
                    && (&f.start.path, f.start.off) <= (&caret.path, caret.off)
                    && (&caret.path, caret.off) <= (&f.end.path, f.end.off)
            })
            .unwrap_or(0);
        let citations: Vec<Vec<ItemEdit>> = fields
            .iter()
            .map(|f| {
                f.items
                    .iter()
                    .map(|i| ItemEdit {
                        id: i.record.rec_number,
                        text: row_text(&i.record),
                        prefix: i.prefix.clone(),
                        suffix: i.suffix.clone(),
                        pages: i.pages.clone(),
                        exclude_author: i.exclude_author,
                        exclude_year: i.exclude_year,
                    })
                    .collect()
            })
            .collect();
        EditCitationsForm { original: citations.clone(), citations, current, loaded: true }
    }
}

impl WordForm for EditCitationsForm {
    fn key(&self) -> &'static str {
        "endnoteEditCitations"
    }

    fn title(&self) -> Label {
        Label::from(tl!("Edit & Manage Citations").to_string())
    }

    /// The changed citations, last first, so removing one doesn't move the ones still to edit.
    fn commands(&self) -> Vec<(String, Value)> {
        let mut v = Vec::new();
        for (i, items) in self.citations.iter().enumerate().rev() {
            if self.original.get(i) != Some(items) {
                v.push(("endnote.editCitation".to_string(), json!({"index": i, "items": items.iter().map(ItemEdit::params).collect::<Vec<_>>()})));
            }
        }
        v
    }

    fn body(&mut self, ui: &mut Ui, _cx: &mut FormCx<'_, '_>, _asks: &mut Vec<Asks>) -> bool {
        if self.citations.is_empty() {
            ui.label(tl!("This document has no citations."));
            return false;
        }
        let entries: Vec<Entry<usize>> = self
            .citations
            .iter()
            .enumerate()
            .map(|(i, items)| {
                let who: Vec<&str> = items.iter().map(|it| it.text.split(" — ").next().unwrap_or("")).collect();
                let text = if items.is_empty() { tl!("(removed)").to_string() } else { who.join("; ") };
                Entry::new(i, Label::from(format!("{}. {text}", i + 1)))
            })
            .collect();
        let title = Label::from(tl!("Citation:").to_string());
        let picked = Field::new(title.clone())
            .show(ui, |ui, _| Select::new(title.clone(), Bind::given(Mixed::Same(self.current)), &entries).show(ui).value().copied())
            .inner
            .flatten();
        if let Some(i) = picked {
            self.current = i.min(self.citations.len() - 1);
        }
        let current = self.current.min(self.citations.len() - 1);
        let Some(items) = self.citations.get_mut(current) else { return false };
        let count = items.len();
        let mut action: Option<(usize, i8)> = None;
        for (at, it) in items.iter_mut().enumerate() {
            ui.separator();
            ui.strong(&it.text);
            Row::new().show(ui, |ui, _| {
                if let Some(t) = text_box(ui, tl!("Prefix:"), &it.prefix) {
                    it.prefix = t;
                }
                if let Some(t) = text_box(ui, tl!("Suffix:"), &it.suffix) {
                    it.suffix = t;
                }
                if let Some(t) = text_box(ui, tl!("Pages:"), &it.pages) {
                    it.pages = t;
                }
            });
            Row::new().show(ui, |ui, _| {
                Checkbox::new(Bind::bound(&mut it.exclude_author)).label(Label::from(tl!("Exclude author").to_string())).show(ui);
                Checkbox::new(Bind::bound(&mut it.exclude_year)).label(Label::from(tl!("Exclude year").to_string())).show(ui);
                if Button::new(Label::from(tl!("Move Up").to_string())).enabled(at > 0).show(ui).clicked() {
                    action = Some((at, -1));
                }
                if Button::new(Label::from(tl!("Move Down").to_string())).enabled(at + 1 < count).show(ui).clicked() {
                    action = Some((at, 1));
                }
                if Button::new(Label::from(tl!("Remove Citation").to_string())).show(ui).clicked() {
                    action = Some((at, 0));
                }
            });
        }
        match action {
            Some((at, 0)) => {
                items.remove(at);
            }
            Some((at, -1)) => items.swap(at, at - 1),
            Some((at, _)) => items.swap(at, at + 1),
            None => {}
        }
        if items.is_empty() {
            ui.label(tl!("No references left: OK deletes this citation."));
        }
        true
    }
}

// ---------------------------------------------------------------------------------------------
// Configure Bibliography

/// Configure Bibliography: the style and the bibliography's layout, kept in the document.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BibliographyForm {
    pub layout: en::Layout,
}

impl BibliographyForm {
    pub fn read(app: &WordApp) -> BibliographyForm {
        BibliographyForm { layout: en::layout(&app.session.doc) }
    }
}

impl WordForm for BibliographyForm {
    fn key(&self) -> &'static str {
        "endnoteBibliography"
    }

    fn title(&self) -> Label {
        Label::from(tl!("Configure Bibliography").to_string())
    }

    fn commands(&self) -> Vec<(String, Value)> {
        let l = &self.layout;
        vec![(
            "endnote.bibliographyLayout".to_string(),
            json!({
                "style": l.style, "title": l.title, "font": l.font, "size": l.size, "firstIndent": l.first_indent,
                "hangingIndent": l.hanging, "lineSpacing": l.line_spacing, "spaceAfter": l.space_after, "startNumber": l.start_number,
            }),
        )]
    }

    fn body(&mut self, ui: &mut Ui, _cx: &mut FormCx<'_, '_>, _asks: &mut Vec<Asks>) -> bool {
        let l = &mut self.layout;
        let styles: Vec<Entry<String>> =
            turaword_reflib::style::STYLES.iter().map(|s| Entry::new(s.name.to_string(), Label::from(tl!(s.name).to_string()))).collect();
        let title = Label::from(tl!("With output style:").to_string());
        let style = Field::new(title.clone())
            .show(ui, |ui, _| Select::new(title.clone(), Bind::given(Mixed::Same(l.style.clone())), &styles).show(ui).value().cloned())
            .inner
            .flatten();
        if let Some(s) = style {
            l.style = s;
        }
        if let Some(t) = text_box(ui, tl!("Bibliography title:"), &l.title) {
            l.title = t;
        }
        if let Some(t) = text_box(ui, tl!("Font (empty: the text's):"), &l.font) {
            l.font = t;
        }
        if let Some(x) = number_box(ui, tl!("Size (pt, 0: the text's):"), l.size, 0.0..=144.0) {
            l.size = x;
        }
        if let Some(x) = number_box(ui, tl!("First line indent (pt):"), l.first_indent, -144.0..=144.0) {
            l.first_indent = x;
        }
        if let Some(x) = number_box(ui, tl!("Hanging indent (pt):"), l.hanging, 0.0..=144.0) {
            l.hanging = x;
        }
        if let Some(x) = number_box(ui, tl!("Line spacing (lines):"), l.line_spacing, 0.5..=5.0) {
            l.line_spacing = x;
        }
        if let Some(x) = number_box(ui, tl!("Space after (pt):"), l.space_after, 0.0..=144.0) {
            l.space_after = x;
        }
        if let Some(x) = number_box(ui, tl!("Start with bibliography number:"), l.start_number as f32, 1.0..=100_000.0) {
            l.start_number = x.round().clamp(1.0, 100_000.0) as u32;
        }
        true
    }
}

/// Opens an EndNote dialog by name; `None` for a name this module does not own.
pub(super) fn open(app: &mut WordApp, name: &str, parent: Option<craft::ui::dialog::DialogId>) -> Option<craft::ui::dialog::DialogId> {
    use crate::dialogs::host::open_form;
    match name {
        "endnoteInsertCitation" => Some(open_form(app, parent, InsertCitationForm::default())),
        "endnoteEditCitations" => {
            let form = EditCitationsForm::read(app);
            Some(open_form(app, parent, form))
        }
        "endnoteBibliography" => {
            let form = BibliographyForm::read(app);
            Some(open_form(app, parent, form))
        }
        _ => None,
    }
}
