//! The EndNote provider's interface commands (Citations tab with EndNote picked as the provider):
//! `ui.endnote.importLibrary` asks for a reference file and imports it into the user's library,
//! `ui.endnote.exportTraveling` saves the references the document carries as EndNote XML, and
//! `ui.endnote.library` opens the library search. The work is done by the `endnote.*` engine
//! commands, which agents run directly.

use craft::host::PickRequest;
use serde_json::{Value, json};

use crate::WordApp;
use crate::file_dialogs::{AfterPick, Asked, open_filters};

/// Handles `ui.endnote.*`; `None` when `id` isn't one.
pub(crate) fn command(app: &mut WordApp, id: &str, _params: &Value) -> Option<Result<Value, String>> {
    let name = id.strip_prefix("ui.endnote.")?;
    Some(match name {
        "library" => {
            let _ = crate::dialogs::open(app, "endnoteInsertCitation", &Value::Null);
            Ok(json!({"pending": "endnoteInsertCitation"}))
        }
        "importLibrary" => {
            let mut req = PickRequest::open("references");
            for (label, exts) in open_filters("references") {
                req = req.filter(tl!(label), exts);
            }
            asked(app.ask_file(req, AfterPick::References))
        }
        "exportTraveling" => export(app),
        _ => Err(format!("unknown command {id}")),
    })
}

/// Export to EndNote: the document's references as an EndNote XML file, which EndNote imports.
fn export(app: &mut WordApp) -> Result<Value, String> {
    let r = app.session.run("endnote.exportTraveling", &json!({})).map_err(|e| e.to_string())?;
    let records = r.get("records").and_then(Value::as_u64).unwrap_or(0) as usize;
    if records == 0 {
        return Err(tl!("This document has no citations to export.").to_string());
    }
    let xml = r.get("xml").and_then(Value::as_str).unwrap_or_default().as_bytes().to_vec();
    let req = PickRequest::save("references")
        .file_name(format!("{}.xml", app.title_stem()))
        .suggested_extension("xml")
        .filter(tl!("EndNote XML"), &["xml"]);
    asked(app.save_bytes(req, xml, AfterPick::ReferencesExported { records }))
}

fn asked(a: Asked) -> Result<Value, String> {
    match a {
        Asked::Busy => Err(tl!("A file dialog is already open.").to_string()),
        Asked::Pending => Ok(json!({"pending": true})),
        Asked::Done(r) => r,
    }
}

/// How long the document must rest before instant formatting formats typed citations.
const INSTANT_DELAY: f64 = 1.5;

/// What instant formatting remembers between frames (in egui's memory): the document and
/// revision last seen, when they changed, and the typed citations it last tried to format.
#[derive(Clone, Default)]
struct Instant {
    seen: (u64, u64),
    since: f64,
    tried: Vec<String>,
}

/// Instant formatting (EndNote provider): once the document has rested, typed citations such
/// as `{Rivera, 2019 #7}` are formatted (`endnote.update`, one undo step). The same typed
/// citations that matched nothing are not tried again until they change.
pub(crate) fn tick(app: &mut WordApp, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    instant_step(app, ctx, now);
}

/// One frame of instant formatting at time `now` (seconds).
pub(crate) fn instant_step(app: &mut WordApp, ctx: &egui::Context, now: f64) {
    if app.ui.citation_provider != "endnote" || app.file_dialog_open() {
        return;
    }
    let id = egui::Id::unique("turaword-endnote-instant");
    let seen = (app.session.document_id(), app.session.rev());
    let mut st: Instant = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    if st.seen != seen {
        st.seen = seen;
        st.since = now;
        ctx.data_mut(|d| d.insert_temp(id, st));
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(INSTANT_DELAY));
        return;
    }
    if now - st.since < INSTANT_DELAY || st.since.is_infinite() {
        return;
    }
    st.since = f64::INFINITY;
    let lay = turaword_engine::cmd::endnote::layout(&app.session.doc);
    let typed = if lay.instant { turaword_engine::cmd::endnote::typed_citations(&app.session.doc) } else { Vec::new() };
    let run = !typed.is_empty() && typed != st.tried;
    st.tried = typed;
    ctx.data_mut(|d| d.insert_temp(id, st));
    if run && let Err(e) = app.run("endnote.update", json!({})) {
        app.status(e);
    }
}
