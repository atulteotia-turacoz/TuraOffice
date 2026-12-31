//! The Canva pane (Insert › Insert from Canva): the person's own Canva account through the
//! TuraOffice server (`turappt_engine::canva`). It shows the server's notice and waits for the
//! person to agree, then offers Connect to Canva (Canva's sign-in opens in the browser; the pane
//! checks back until the account is connected), then the person's designs with thumbnails and a
//! search: each can be inserted as a picture or as slides, or opened in Canva. Open in Canva sends
//! the presentation; Create a design in Canva makes one the size of the slide; Bring back from
//! Canva gets the design opened earlier and asks whether its slides replace the presentation's or
//! follow them. Everything goes through the `canva.*` commands; what changes the presentation is
//! `canva.place`, one undoable step.

use std::collections::HashMap;
use std::sync::Arc;

use craft::i18n::Word;
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Props as _, Show as _, Sizing};
use craft::ui::display::{Divider, Shade, Text};
use craft::ui::text::TextField;
use serde_json::{Value, json};

use super::{SlideApp, Ui};

/// How often the pane asks whether Canva's sign-in has finished.
const CONNECT_CHECK: std::time::Duration = std::time::Duration::from_secs(3);
/// How long it keeps asking.
const CONNECT_WAIT: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// The pane's state in the window.
#[derive(Default)]
pub struct CanvaUi {
    pub query: String,
    /// The pane asked the server for the status (once per visit, so a failure isn't repeated
    /// every frame).
    asked: bool,
    /// The designs were listed since the account was connected.
    listed: bool,
    /// Requests wake the window (set on the first frame).
    background: bool,
    /// Waiting for the browser to come back from Canva: (started, last check).
    connecting: Option<(std::time::Instant, std::time::Instant)>,
    /// A design brought back, waiting for the person to choose replace or append.
    pub confirm: Option<u64>,
    /// Thumbnails as textures, by design id, with the list revision they were made at.
    pictures: HashMap<String, (u64, egui::TextureHandle)>,
}

impl std::fmt::Debug for CanvaUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CanvaUi").field("query", &self.query).field("confirm", &self.confirm).finish_non_exhaustive()
    }
}

/// Once per frame: applies finished requests and acts on them.
pub(crate) fn tick(app: &mut SlideApp, ctx: &egui::Context) {
    if !app.canva_ui.background {
        app.canva_ui.background = true;
        let wake = ctx.clone();
        app.session.canva.set_background(Some(Arc::new(move || wake.request_repaint())));
    }
    if app.session.canva.wants_tick()
        && let Ok(v) = app.run("canva.tick", json!({}))
    {
        for e in v["events"].as_array().cloned().unwrap_or_default() {
            event(app, &e);
        }
    }
    if let Some((started, last)) = app.canva_ui.connecting {
        let now = std::time::Instant::now();
        let connected = app.session.canva.status().is_some_and(|s| s.connected);
        if connected || now.duration_since(started) > CONNECT_WAIT {
            app.canva_ui.connecting = None;
        } else if now.duration_since(last) >= CONNECT_CHECK && !app.session.canva.busy(Some("status")) {
            app.canva_ui.connecting = Some((started, now));
            let _ = app.run("canva.status", json!({"refresh": true}));
        }
        ctx.request_repaint_after(CONNECT_CHECK);
    }
    if app.session.canva.busy(None) {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

fn event(app: &mut SlideApp, e: &Value) {
    match e["kind"].as_str().unwrap_or_default() {
        "connect" => {
            if let Some(url) = e["url"].as_str() {
                app.open_url(url);
                let now = std::time::Instant::now();
                app.canva_ui.connecting = Some((now, now));
                app.set_status(tl!("Finish connecting in the browser, then come back here."));
            }
        }
        "created" | "opened" => {
            if let Some(url) = e["design"]["editUrl"].as_str() {
                app.open_url(url);
            }
            let msg = if e["kind"] == "opened" {
                tl!("The presentation is open in Canva in your browser.")
            } else {
                tl!("The new design is open in Canva in your browser.")
            };
            app.set_status(msg);
        }
        "ready" => ready(app, e),
        "listed" => app.canva_ui.listed = true,
        "failed" => {
            if e["code"] == "not_connected" {
                app.canva_ui.listed = false;
            }
            app.set_status(tl!(e["message"].as_str().unwrap_or_default()).to_string());
        }
        _ => {}
    }
}

/// A fetched design: inserted at once, or (brought back) waiting for replace or append.
fn ready(app: &mut SlideApp, e: &Value) {
    let Some(result) = e["result"].as_u64() else { return };
    if e["purpose"] == "bringBack" {
        app.canva_ui.confirm = Some(result);
        let _ = app.run("view.pane", json!({"pane": "canva"}));
        return;
    }
    let mode = if e["as"] == "pictures" { "picture" } else { "append" };
    match app.run("canva.place", json!({"result": result, "mode": mode})) {
        Ok(_) => app.set_status(tl!("Inserted from Canva.")),
        Err(err) => app.set_status(err),
    }
}

pub(super) fn canva(app: &mut SlideApp, ui: &mut Ui) {
    if let Some(refusal) = app.policy_refusal("canva.designs") {
        Text::new(refusal).shade(Shade::Muted).show(ui);
        return;
    }
    if !app.canva_ui.asked {
        app.canva_ui.asked = true;
        let _ = app.run("canva.status", json!({"refresh": true}));
    }
    let uid = app.session.active().map(|d| d.uid);
    let st = app.session.canva.summary(uid);
    let busy = app.session.canva.busy(None);
    if let Some(msg) = st["error"]["message"].as_str() {
        Text::new(tl!(msg).to_string()).shade(Shade::Muted).show(ui);
    }
    if st["loaded"] != true {
        if busy {
            Text::new(Word::plain(tl!("Checking Canva…"))).shade(Shade::Muted).show(ui);
        } else if Button::new(Word::plain(tl!("Try again"))).show(ui).clicked() {
            let _ = app.run("canva.status", json!({"refresh": true}));
        }
        return;
    }
    if st["available"] != true {
        let reason = st["message"].as_str().unwrap_or("Canva isn't available.");
        Text::new(tl!(reason).to_string()).shade(Shade::Muted).show(ui);
        return;
    }
    if st["consentGiven"] != true {
        notice(app, ui, &st, busy);
        return;
    }
    if st["connected"] != true {
        connect(app, ui, busy);
        return;
    }
    if let Some(result) = app.canva_ui.confirm {
        confirm(app, ui, result);
        Divider::horizontal().show(ui);
    }
    actions(app, ui, &st, busy);
    Divider::horizontal().show(ui);
    designs(app, ui, busy);
}

/// The server's notice: what is sent to Canva, and the choice to go on.
fn notice(app: &mut SlideApp, ui: &mut Ui, st: &Value, busy: bool) {
    Text::new(Word::plain(tl!("Canva is an outside service. Before you connect your Canva account, read what is sent to it:"))).show(ui);
    Text::new(st["notice"].as_str().unwrap_or_default().to_string()).shade(Shade::Muted).show(ui);
    if Button::new(Word::plain(tl!("I agree, continue"))).enabled(!busy).show(ui).clicked() {
        let _ = app.run("canva.consent", json!({"accept": true}));
    }
}

fn connect(app: &mut SlideApp, ui: &mut Ui, busy: bool) {
    Text::new(Word::plain(tl!("Connect your own Canva account. Canva's sign-in opens in your browser; come back here when it says you're done.")))
        .show(ui);
    if Button::new(Word::plain(tl!("Connect to Canva"))).enabled(!busy).show(ui).clicked() {
        let _ = app.run("canva.connect", json!({}));
    }
    if app.canva_ui.connecting.is_some() {
        Text::new(Word::plain(tl!("Waiting for Canva…"))).shade(Shade::Muted).show(ui);
        if Button::new(Word::plain(tl!("Check again"))).enabled(!busy).show(ui).clicked() {
            let _ = app.run("canva.status", json!({"refresh": true}));
        }
    }
    if Button::new(Word::plain(tl!("Withdraw consent"))).enabled(!busy).show(ui).clicked() {
        let _ = app.run("canva.consent", json!({"accept": false}));
    }
}

fn confirm(app: &mut SlideApp, ui: &mut Ui, result: u64) {
    let title = app.session.canva.ready().iter().find(|r| r.id == result).map(|r| (r.title.clone(), r.files.len()));
    let Some((title, _)) = title else {
        app.canva_ui.confirm = None;
        return;
    };
    Text::new(crate::i18n::fmt(tl!("“{title}” is back from Canva. Replace every slide of this presentation with its slides, or add them after the last slide? Undo puts things back."), &[("title", &title)]))
        .show(ui);
    let mut chosen = None;
    if Button::new(Word::plain(tl!("Replace all slides"))).show(ui).clicked() {
        chosen = Some("replace");
    }
    if Button::new(Word::plain(tl!("Add after the last slide"))).show(ui).clicked() {
        chosen = Some("append");
    }
    if Button::new(Word::plain(tl!("Cancel"))).show(ui).clicked() {
        let _ = app.run("canva.drop", json!({"result": result}));
        app.canva_ui.confirm = None;
    }
    if let Some(mode) = chosen {
        app.canva_ui.confirm = None;
        match app.run("canva.place", json!({"result": result, "mode": mode})) {
            Ok(_) => app.set_status(tl!("The slides from Canva are in the presentation.")),
            Err(e) => app.set_status(e),
        }
    }
}

fn actions(app: &mut SlideApp, ui: &mut Ui, st: &Value, busy: bool) {
    let has_doc = app.session.active().is_some();
    if Button::new(Word::plain(tl!("Open in Canva"))).enabled(has_doc && !busy).show(ui).clicked() {
        let _ = app.run("canva.open", json!({}));
    }
    if Button::new(Word::plain(tl!("Create a design in Canva"))).enabled(!busy).show(ui).clicked() {
        let _ = app.run("canva.create", json!({}));
    }
    let opened = st["opened"]["title"].as_str();
    if let Some(title) = opened {
        Text::new(crate::i18n::fmt(tl!("Opened in Canva as “{title}”."), &[("title", title)])).shade(Shade::Muted).show(ui);
    }
    if Button::new(Word::plain(tl!("Bring back from Canva"))).enabled(has_doc && opened.is_some() && !busy).show(ui).clicked() {
        let _ = app.run("canva.bringBack", json!({}));
    }
    if Button::new(Word::plain(tl!("Disconnect from Canva"))).enabled(!busy).show(ui).clicked() {
        app.canva_ui.listed = false;
        let _ = app.run("canva.disconnect", json!({}));
    }
}

fn designs(app: &mut SlideApp, ui: &mut Ui, busy: bool) {
    if !app.canva_ui.listed && !busy {
        app.canva_ui.listed = true;
        let _ = app.run("canva.designs", json!({}));
    }
    let hint = Word::plain(tl!("Search your Canva designs"));
    let entered = TextField::new(hint, Bind::bound(&mut app.canva_ui.query)).placeholder(hint).sizing(Sizing::FillWidth).show(ui).submitted;
    let clicked = Button::new(Word::plain(tl!("Search"))).enabled(!busy).show(ui).clicked();
    if (entered || clicked) && !busy {
        let query = app.canva_ui.query.trim().to_string();
        let _ = app.run("canva.designs", json!({"query": query}));
    }
    if busy {
        Text::new(Word::plain(tl!("Working…"))).shade(Shade::Muted).show(ui);
    }
    let list = app.session.canva.designs().to_vec();
    if list.is_empty() && !busy {
        Text::new(Word::plain(tl!("No designs found."))).shade(Shade::Muted).show(ui);
    }
    let revision = app.session.canva.revision();
    let mut pick: Option<(String, &str)> = None;
    egui::ScrollArea::vertical().id_salt("canva-designs").auto_shrink([false, true]).show(ui, |ui| {
        for d in &list {
            if let Some(texture) = picture(app, ui.ctx(), &d.id, revision) {
                let size = texture.size_vec2();
                let k = (ui.available_width().min(240.0) / size.x.max(1.0)).min(140.0 / size.y.max(1.0)).min(1.0);
                ui.add(egui::Image::new((texture.id(), size * k)));
            }
            Text::new(if d.title.is_empty() { tl!("Untitled design").to_string() } else { d.title.clone() }).show(ui);
            if let Some(n) = d.page_count {
                Text::new(crate::i18n::fmt(tl!("{n} pages"), &[("n", &n.to_string())])).shade(Shade::Muted).show(ui);
            }
            if Button::new(Word::plain(tl!("Insert as picture"))).enabled(!busy && app.session.active().is_some()).show(ui).clicked() {
                pick = Some((d.id.clone(), "pictures"));
            }
            if Button::new(Word::plain(tl!("Insert as slides"))).enabled(!busy && app.session.active().is_some()).show(ui).clicked() {
                pick = Some((d.id.clone(), "slides"));
            }
            if let Some(url) = d.edit_url.clone()
                && Button::new(Word::plain(tl!("Open in Canva"))).show(ui).clicked()
            {
                app.open_url(&url);
            }
            Divider::horizontal().show(ui);
        }
        if app.session.canva.has_more() && Button::new(Word::plain(tl!("More designs"))).enabled(!busy).show(ui).clicked() {
            let _ = app.run("canva.designs", json!({"more": true}));
        }
    });
    if let Some((design, kind)) = pick {
        let _ = app.run("canva.fetch", json!({"design": design, "as": kind}));
    }
}

/// Design `id`'s thumbnail as a texture, made once per list revision.
fn picture(app: &mut SlideApp, ctx: &egui::Context, id: &str, revision: u64) -> Option<egui::TextureHandle> {
    if let Some((rev, texture)) = app.canva_ui.pictures.get(id)
        && *rev == revision
    {
        return Some(texture.clone());
    }
    let bytes = app.session.canva.thumbnail(id)?;
    let img = turappt_render::decode_image(&bytes)?;
    let (w, h) = img.dimensions();
    let image = crate::textures::shrink_to(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw()), 240);
    let texture = ctx.load_texture(format!("canva-thumb:{id}"), image, egui::TextureOptions::LINEAR);
    app.canva_ui.pictures.insert(id.to_string(), (revision, texture.clone()));
    Some(texture)
}

#[cfg(test)]
mod tests;
