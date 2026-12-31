//! Insert › Canva: the person's own Canva account through the TuraOffice server
//! (`turaword_engine::cmd::canva`). The dialog shows the server's notice and waits for the person
//! to agree, then offers Connect to Canva (Canva's sign-in opens in the browser; the dialog checks
//! back until the account is connected), then the person's designs with thumbnails and a search:
//! Insert puts the picked design's first page in at the caret as a picture. Open in Canva sends
//! the document as .docx or PDF and opens the new design in the browser. Every action is a
//! `canva.*` command, so agents and the CLI can do the same without the dialog.

use craft::behavior::keyed;
use craft::theme::variant::Tone;
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Entry, Props as _, SelectMode, Show as _, ShowCollection as _, ShowContainer as _};
use craft::ui::dialog::DialogId;
use craft::ui::display::Text;
use craft::ui::layout_components::Row;
use craft::ui::list::{List, ListRow, ThumbSize};
use craft::ui::notices::{Notice, NoticeLayout};
use craft::ui::patterns::form_dialogs::{FormButtons, FormCx};
use craft::ui::pickers::Select;
use craft::ui::runtime::env::Label;
use craft::ui::text::TextField;
use egui::Ui;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use turaword_engine::cmd::canva;

use super::addins::{select_from, selection_of};
use crate::WordApp;
use crate::dialogs::host::{Asks, WordForm, labelled, open_form};

/// The dialog's key.
pub(crate) const KEY: &str = "canva";
/// How often the dialog asks whether Canva's sign-in has finished, in seconds.
const CONNECT_CHECK: f64 = 3.0;
/// How long it keeps asking, in seconds.
const CONNECT_WAIT: f64 = 15.0 * 60.0;
/// A thumbnail's longest side, in pixels.
const THUMB_SIDE: u32 = 96;

/// One design as the dialog lists it.
#[derive(Clone, Default, PartialEq)]
struct Row1 {
    id: String,
    title: String,
    pages: Option<u32>,
}

/// The Canva dialog's value.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct CanvaForm {
    pub query: String,
    pub selected: Option<usize>,
    /// What Open in Canva sends: `docx` or `pdf`.
    pub format: String,
    /// `canva.status` as the engine knows it (copied before every pass).
    #[serde(skip)]
    summary: Value,
    #[serde(skip)]
    designs: Vec<Row1>,
    #[serde(skip)]
    more: bool,
    #[serde(skip)]
    busy: bool,
    /// The thumbnails' bytes and the list revision they belong to.
    #[serde(skip)]
    pictures: Vec<Option<std::sync::Arc<Vec<u8>>>>,
    #[serde(skip)]
    revision: u64,
    #[serde(skip)]
    textures: Vec<Option<egui::TextureHandle>>,
    #[serde(skip)]
    textures_at: Option<u64>,
    /// The status was asked for once; the list was asked for since the account was connected.
    #[serde(skip)]
    asked: bool,
    #[serde(skip)]
    listed: bool,
    /// Waiting for the browser to come back from Canva: (started, last check), egui time.
    #[serde(skip)]
    connecting: Option<(f64, f64)>,
}

impl CanvaForm {
    fn textures(&mut self, ctx: &egui::Context) {
        if self.textures_at == Some(self.revision) && self.textures.len() == self.pictures.len() {
            return;
        }
        self.textures_at = Some(self.revision);
        self.textures = self
            .pictures
            .iter()
            .enumerate()
            .map(|(i, bytes)| {
                let img = turaword_geom::picture::decode_memory(bytes.as_deref()?).ok()?.thumbnail(THUMB_SIDE, THUMB_SIDE).to_rgba8();
                let image = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                Some(ctx.load_texture(format!("turaword.canva.{i}"), image, egui::TextureOptions::LINEAR))
            })
            .collect();
    }

    fn connect_body(&mut self, ui: &mut Ui, asks: &mut Vec<Asks>) {
        Text::new(Label::from(
            tl!("Connect your own Canva account. Canva's sign-in opens in your browser; come back here when it says you're done.").to_string(),
        ))
        .show(ui);
        let now = ui.input(|i| i.time);
        if Button::new(Label::from(tl!("Connect to Canva").to_string())).enabled(!self.busy).show(ui).clicked() {
            asks.push(Asks::Run("canva.connect".into(), json!({})));
            self.connecting = Some((now, now));
        }
        if let Some((started, last)) = self.connecting {
            Text::new(Label::from(tl!("Waiting for Canva…").to_string())).show(ui);
            let check = Button::new(Label::from(tl!("Check again").to_string())).enabled(!self.busy).show(ui).clicked();
            if now - started > CONNECT_WAIT {
                self.connecting = None;
            } else if check || (now - last >= CONNECT_CHECK && !self.busy) {
                self.connecting = Some((started, now));
                asks.push(Asks::Run("canva.status".into(), json!({"refresh": true})));
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(CONNECT_CHECK));
        }
        if Button::new(Label::from(tl!("Withdraw consent").to_string())).enabled(!self.busy).show(ui).clicked() {
            asks.push(Asks::Run("canva.consent".into(), json!({"accept": false})));
        }
    }

    fn designs_body(&mut self, ui: &mut Ui, asks: &mut Vec<Asks>) {
        self.connecting = None;
        if !self.listed && !self.busy {
            self.listed = true;
            asks.push(Asks::Run("canva.designs".into(), json!({})));
        }
        let mut go = false;
        Row::new().show(ui, |ui, _| {
            let typed = labelled(ui, tl!("Search your Canva designs:").to_string(), |name, ui| {
                TextField::search(name, Bind::bound(&mut self.query)).submits().show(ui)
            });
            go |= typed.is_some_and(|o| o.submitted);
            go |= Button::new(Label::from(tl!("Search").to_string())).enabled(!self.busy).show(ui).clicked();
        });
        if go && !self.busy {
            self.selected = None;
            asks.push(Asks::Run("canva.designs".into(), json!({"query": self.query.trim()})));
        }
        self.textures(ui.ctx());
        let keys: Vec<usize> = (0..self.designs.len()).collect();
        let source = keyed(keys.as_slice(), |i: &usize| *i);
        let (designs, textures) = (&self.designs, &self.textures);
        let shown = List::<usize>::new(Label::from(tl!("Your designs:").to_string()))
            .select(SelectMode::Single)
            .max_rows(6)
            .empty(Label::from(if self.busy { tl!("Working…") } else { tl!("No designs found.") }.to_string()))
            .selection(Bind::given(selection_of(self.selected)))
            .show_items(ui, &source, &mut |i, _| {
                let d = designs.get(*i).cloned().unwrap_or_default();
                let title = if d.title.is_empty() { tl!("Untitled design").to_string() } else { d.title };
                let mut row = ListRow::new(Label::from(title));
                if let Some(n) = d.pages {
                    row = row.trailing(Label::from(tl!("{n} pages").replace("{n}", &n.to_string())));
                }
                let tex = textures.get(*i).cloned().flatten().map(|t| t.id());
                row.thumb(ThumbSize::Large, move |cx, rect| {
                    if let Some(tex) = tex {
                        cx.painter.image(tex, rect, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)), egui::Color32::WHITE);
                    }
                })
            });
        select_from(shown.events, &mut self.selected);
        Row::new().show(ui, |ui, _| {
            let picked = self.selected.and_then(|i| self.designs.get(i)).map(|d| d.id.clone());
            if Button::new(Label::from(tl!("Insert as picture").to_string())).enabled(picked.is_some() && !self.busy).show(ui).clicked()
                && let Some(id) = picked
            {
                asks.push(Asks::Run("canva.insert".into(), json!({"design": id})));
            }
            if self.more && Button::new(Label::from(tl!("More designs").to_string())).enabled(!self.busy).show(ui).clicked() {
                asks.push(Asks::Run("canva.designs".into(), json!({"more": true})));
            }
        });
        let formats = [
            Entry::new("docx".to_string(), Label::from(tl!("Word document (.docx)").to_string())),
            Entry::new("pdf".to_string(), Label::from(tl!("PDF").to_string())),
        ];
        Row::new().show(ui, |ui, _| {
            let format = if self.format == "pdf" { "pdf" } else { "docx" }.to_string();
            if let Some(f) =
                Select::new(Label::from(tl!("Send as").to_string()), Bind::given(format.clone()), &formats).show(ui).events.committed().cloned()
            {
                self.format = f;
            }
            if Button::new(Label::from(tl!("Open in Canva").to_string())).enabled(!self.busy).show(ui).clicked() {
                asks.push(Asks::Run("canva.open".into(), json!({"format": format})));
            }
        });
        if let Some(title) = self.summary["opened"]["title"].as_str() {
            Text::new(Label::from(tl!("Opened in Canva as “{title}”.").replace("{title}", title))).show(ui);
        }
        if Button::new(Label::from(tl!("Disconnect from Canva").to_string())).enabled(!self.busy).show(ui).clicked() {
            self.listed = false;
            asks.push(Asks::Run("canva.disconnect".into(), json!({})));
        }
    }
}

impl WordForm for CanvaForm {
    fn key(&self) -> &'static str {
        KEY
    }

    fn title(&self) -> Label {
        tl!("Canva").into()
    }

    fn buttons(&self) -> FormButtons {
        FormButtons::Close
    }

    fn modeless(&self) -> bool {
        true
    }

    fn prepare(&mut self, app: &WordApp) {
        let s = &app.session;
        self.summary = canva::summary(s);
        self.busy = canva::busy(s, None);
        self.more = canva::has_more(s);
        self.revision = canva::revision(s);
        let list = canva::designs_list(s);
        self.designs = list.iter().map(|d| Row1 { id: d.id.clone(), title: d.title.clone(), pages: d.page_count }).collect();
        self.pictures = list.iter().map(|d| canva::thumbnail(s, &d.id)).collect();
        if self.selected.is_some_and(|i| i >= self.designs.len()) {
            self.selected = None;
        }
    }

    fn body(&mut self, ui: &mut Ui, _cx: &mut FormCx<'_, '_>, asks: &mut Vec<Asks>) -> bool {
        let st = self.summary.clone();
        if let Some(msg) = st["error"]["message"].as_str() {
            Notice::new(Tone::Bad, Label::from(tl!(msg).to_string())).layout(NoticeLayout::Inline).show(ui);
        }
        if st["loaded"] != true {
            if self.busy {
                Text::new(Label::from(tl!("Checking Canva…").to_string())).show(ui);
            } else if !self.asked {
                self.asked = true;
                asks.push(Asks::Run("canva.status".into(), json!({"refresh": true})));
            } else if Button::new(Label::from(tl!("Try again").to_string())).show(ui).clicked() {
                asks.push(Asks::Run("canva.status".into(), json!({"refresh": true})));
            }
            return false;
        }
        if st["available"] != true {
            let why = st["message"].as_str().unwrap_or("Canva isn't available.");
            Notice::new(Tone::Neutral, Label::from(tl!(why).to_string())).layout(NoticeLayout::Inline).show(ui);
            return false;
        }
        if st["consentGiven"] != true {
            Text::new(Label::from(tl!("Canva is an outside service. Before you connect your Canva account, read what is sent to it:").to_string()))
                .show(ui);
            Text::new(Label::from(st["notice"].as_str().unwrap_or_default().to_string())).show(ui);
            if Button::new(Label::from(tl!("I agree, continue").to_string())).enabled(!self.busy).show(ui).clicked() {
                asks.push(Asks::Run("canva.consent".into(), json!({"accept": true})));
            }
            return false;
        }
        if st["connected"] != true {
            self.listed = false;
            self.connect_body(ui, asks);
            return false;
        }
        self.designs_body(ui, asks);
        false
    }

    fn commands(&self) -> Vec<(String, Value)> {
        Vec::new()
    }
}

/// Opens the dialog `name` when it is this file's.
pub(crate) fn open(app: &mut WordApp, name: &str, _params: &Value, parent: Option<DialogId>) -> Option<DialogId> {
    (name == KEY).then(|| open_form(app, parent, CanvaForm::default()))
}
