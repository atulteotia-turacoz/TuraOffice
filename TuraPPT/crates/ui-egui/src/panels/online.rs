//! The Online Pictures and Icons pane (Insert › Online Pictures, Online Icons): search Openverse,
//! Wikimedia Commons or Iconify, see each result's licence and creator, and insert one with its
//! credit (`online.insert`). Searches and downloads run off the UI thread through the session's
//! fetcher; the engine command inserts the downloaded bytes.
//!
//! Before the first search the pane says that the words typed are sent to the named outside
//! service and waits for the person to agree (`online.acknowledge`). When online resources are
//! turned off (Preferences, the organisation's policy or the account server) it says why and
//! searches nothing.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};

use craft::i18n::Word;
use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, Sizing};
use craft::ui::display::{Divider, Shade, Text};
use craft::ui::pickers::Select;
use craft::ui::text::TextField;
use serde_json::{Value, json};
use turappt_account::online::{self, Hit, Provider};

use super::{SlideApp, Ui};

/// What a background job hands back.
enum Done {
    Results(Result<Vec<Hit>, String>),
    Thumb(String, Option<egui::ColorImage>),
    Picture(Box<Hit>, Result<Vec<u8>, String>),
}

/// The pane's state in the window.
#[derive(Default)]
pub struct OnlineUi {
    /// `openverse`, `wikimedia` or `iconify`; empty: Openverse.
    pub provider: String,
    pub query: String,
    pub results: Vec<Hit>,
    pub error: Option<String>,
    /// Put the credit line on the slide under the picture as well as in the notes.
    pub credit_on_slide: bool,
    busy: bool,
    jobs: Option<(std::sync::mpsc::Sender<Done>, Receiver<Done>)>,
    thumbs: HashMap<String, Option<egui::TextureHandle>>,
}

impl OnlineUi {
    fn provider(&self) -> Provider {
        Provider::from_id(&self.provider).unwrap_or(Provider::Openverse)
    }

    fn sender(&mut self) -> std::sync::mpsc::Sender<Done> {
        self.jobs.get_or_insert_with(channel).0.clone()
    }
}

/// Runs `job` on its own thread and wakes the window when it is done.
fn spawn(app: &mut SlideApp, ctx: &egui::Context, job: impl FnOnce() -> Done + Send + 'static) {
    let tx = app.online_ui.sender();
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new().name("online-resources".into()).spawn(move || {
        let _ = tx.send(job());
        ctx.request_repaint();
    });
    if let Err(e) = spawned {
        app.online_ui.error = Some(e.to_string());
        app.online_ui.busy = false;
    }
}

/// Takes what finished since the last frame.
fn collect(app: &mut SlideApp, ctx: &egui::Context) {
    let Some((_, rx)) = &app.online_ui.jobs else { return };
    let done: Vec<Done> = rx.try_iter().collect();
    for d in done {
        match d {
            Done::Results(Ok(hits)) => {
                app.online_ui.busy = false;
                app.online_ui.error = hits.is_empty().then(|| tl!("Nothing found. Try other words or another source.").to_string());
                app.online_ui.results = hits;
            }
            Done::Results(Err(e)) => {
                app.online_ui.busy = false;
                app.online_ui.error = Some(e);
            }
            Done::Thumb(url, image) => {
                let texture = image.map(|img| ctx.load_texture(format!("online-thumb:{url}"), img, egui::TextureOptions::LINEAR));
                app.online_ui.thumbs.insert(url, texture);
            }
            Done::Picture(hit, Ok(bytes)) => {
                app.online_ui.busy = false;
                let credit = if app.online_ui.credit_on_slide { "slide" } else { "notes" };
                let data = turappt_engine::cmd::base64_encode(&bytes);
                if let Err(e) = app.run("online.insert", json!({"hit": hit, "data": data, "credit": credit})) {
                    app.online_ui.error = Some(e);
                }
            }
            Done::Picture(_, Err(e)) => {
                app.online_ui.busy = false;
                app.online_ui.error = Some(e);
            }
        }
    }
}

/// A thumbnail decoded and shrunk to at most 160 pixels across.
fn thumb_image(bytes: &[u8]) -> Option<egui::ColorImage> {
    let img = turappt_render::decode_image(bytes)?;
    let (w, h) = img.dimensions();
    let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    Some(crate::textures::shrink_to(image, 160))
}

pub(super) fn online(app: &mut SlideApp, ui: &mut Ui) {
    collect(app, ui.ctx());
    if let Some(refusal) = app.policy_refusal("online.search") {
        Text::new(refusal).shade(Shade::Muted).show(ui);
        return;
    }
    let status = app.session.execute("online.status", &json!({})).unwrap_or(Value::Null);
    if status["enabled"].as_bool() != Some(true) {
        let reason = status["reason"].as_str().unwrap_or("Online pictures and icons are not available.");
        Text::new(tl!(reason).to_string()).shade(Shade::Muted).show(ui);
        return;
    }
    let provider = app.online_ui.provider();
    let entries: Vec<Entry<String>> = Provider::ALL.iter().map(|p| Entry::new(p.id().to_string(), Word::plain(p.name()))).collect();
    if let Some(chosen) =
        Select::new(Word::plain(tl!("Source")), Bind::given(provider.id().to_string()), &entries).show(ui).events.committed().cloned()
    {
        app.online_ui.provider = chosen;
        app.online_ui.results.clear();
        app.online_ui.error = None;
    }
    let provider = app.online_ui.provider();
    if status["noticeSeen"].as_bool() != Some(true) {
        notice(app, ui, provider);
        return;
    }
    let hint = Word::plain(if provider == Provider::Iconify { tl!("Search icons") } else { tl!("Search pictures and illustrations") });
    let entered = TextField::new(hint, Bind::bound(&mut app.online_ui.query)).placeholder(hint).sizing(Sizing::FillWidth).show(ui).submitted;
    let clicked = Button::new(Word::plain(tl!("Search"))).enabled(!app.online_ui.busy).show(ui).clicked();
    Text::new(crate::i18n::fmt(tl!("Your search words are sent to {service} ({host})."), &[("service", provider.name()), ("host", provider.host())]))
        .shade(Shade::Muted)
        .show(ui);
    if (entered || clicked) && !app.online_ui.query.trim().is_empty() && !app.online_ui.busy {
        start_search(app, ui.ctx(), provider);
    }
    if let Some(on) = Checkbox::new(Bind::given(app.online_ui.credit_on_slide))
        .label(Word::plain(tl!("Also put the credit on the slide")))
        .show(ui)
        .events
        .committed()
    {
        app.online_ui.credit_on_slide = *on;
    }
    if app.online_ui.busy {
        Text::new(Word::plain(tl!("Working…"))).shade(Shade::Muted).show(ui);
    }
    if let Some(e) = app.online_ui.error.clone() {
        Text::new(tl!(&e).to_string()).shade(Shade::Muted).show(ui);
    }
    Divider::horizontal().show(ui);
    results(app, ui);
}

/// The one-time notice: what is sent where, and the choice to go on.
fn notice(app: &mut SlideApp, ui: &mut Ui, provider: Provider) {
    Text::new(crate::i18n::fmt(
        tl!("Searching sends the words you type to {service} ({host}), an outside service, and downloads the picture you pick from it. Nothing else from your presentation is sent. Your organisation or Preferences can turn online pictures and icons off."),
        &[("service", provider.name()), ("host", provider.host())],
    ))
    .show(ui);
    if Button::new(Word::plain(tl!("I understand, search online"))).show(ui).clicked() {
        let _ = app.run("online.acknowledge", json!({}));
    }
}

fn start_search(app: &mut SlideApp, ctx: &egui::Context, provider: Provider) {
    let Some(fetch) = app.session.online.fetch.clone() else { return };
    let bases = app.session.online.bases.clone();
    let query = app.online_ui.query.trim().to_string();
    app.online_ui.busy = true;
    app.online_ui.error = None;
    app.online_ui.results.clear();
    spawn(app, ctx, move || Done::Results(online::search(fetch.as_ref(), &bases, provider, &query).map_err(|e| e.to_string())));
}

fn results(app: &mut SlideApp, ui: &mut Ui) {
    let hits = app.online_ui.results.clone();
    let fetch = app.session.online.fetch.clone();
    let mut pick = None;
    egui::ScrollArea::vertical().id_salt("online-results").auto_shrink([false, true]).show(ui, |ui| {
        for (i, hit) in hits.iter().enumerate() {
            match app.online_ui.thumbs.get(&hit.thumb_url) {
                Some(Some(texture)) => {
                    let size = texture.size_vec2();
                    let k = (ui.available_width().min(240.0) / size.x.max(1.0)).min(120.0 / size.y.max(1.0)).min(if hit.icon { 2.0 } else { 1.0 });
                    ui.add(egui::Image::new((texture.id(), size * k)));
                }
                Some(None) => {}
                None => {
                    app.online_ui.thumbs.insert(hit.thumb_url.clone(), None);
                    if let Some(fetch) = fetch.clone() {
                        let url = hit.thumb_url.clone();
                        spawn(app, ui.ctx(), move || {
                            let image = fetch.get(&url, 8 << 20).ok().and_then(|b| thumb_image(&b));
                            Done::Thumb(url, image)
                        });
                    }
                }
            }
            Text::new(hit.title.clone()).show(ui);
            let by = if hit.creator.is_empty() { hit.licence.clone() } else { format!("{} \u{b7} {}", hit.creator, hit.licence) };
            Text::new(by).shade(Shade::Muted).show(ui);
            if hit.needs_credit {
                Text::new(Word::plain(tl!("Credit required: added to the notes and the alt text."))).shade(Shade::Muted).show(ui);
            }
            if Button::new(Word::plain(tl!("Insert"))).enabled(!app.online_ui.busy).show(ui).clicked() {
                pick = Some(i);
            }
            Divider::horizontal().show(ui);
        }
    });
    if let (Some(i), Some(fetch)) = (pick, fetch) {
        let hit = hits[i].clone();
        app.online_ui.busy = true;
        app.online_ui.error = None;
        spawn(app, ui.ctx(), move || {
            let bytes = online::download(fetch.as_ref(), &hit).map_err(|e| e.to_string());
            Done::Picture(Box::new(hit), bytes)
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui_kittest::kittest::Queryable as _;
    use serde_json::json;
    use turappt_account::online::{Bases, FakeFetch};
    use turappt_engine::Session;

    use crate::Services;
    use crate::test_harness::harness;

    #[test]
    fn the_pane_names_the_service_before_the_first_search_and_then_lists_results_with_licences() {
        let body = json!({"results": [{"title": "Microscope", "creator": "Ana Ruiz", "license": "by", "license_version": "4.0", "url": "http://127.0.0.1:1/f/m.png"}]});
        let fetch = FakeFetch::default().answer("http://127.0.0.1:1/ov/", body.to_string());
        let mut h = harness(Session::with_new(), Services::default());
        {
            let app = h.state_mut();
            app.session.online.fetch = Some(Arc::new(fetch));
            app.session.online.bases = Bases {
                openverse: "http://127.0.0.1:1/ov".into(),
                wikimedia: "http://127.0.0.1:1/wm".into(),
                iconify: "http://127.0.0.1:1/ic".into(),
            };
            app.run("view.pane", json!({"pane": "online"})).unwrap();
        }
        h.run();
        h.get_by_label_contains("an outside service");
        h.get_by_label_contains("api.openverse.org");
        h.get_by_label("I understand, search online").click();
        h.run();
        assert!(h.state().session.prefs.online_notice_seen);
        h.state_mut().online_ui.query = "microscope".into();
        h.get_by_label("Search").click();
        for _ in 0..200 {
            h.run();
            if !h.state().online_ui.results.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        h.run();
        assert_eq!(h.state().online_ui.results.len(), 1);
        h.get_by_label_contains("Ana Ruiz \u{b7} CC BY 4.0");
    }
}
