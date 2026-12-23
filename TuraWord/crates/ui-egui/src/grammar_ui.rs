//! The window's side of grammar checking with the organisation's server
//! ([`turaword_engine::grammar_server`]): checks run in the background as typing pauses, and their
//! matches are underlined with a dotted line in a colour of their own (spelling has a red wave, the
//! built-in grammar check a double line, proofing add-ins dashes), named in a tooltip and to
//! screen readers. The context menu and the Editor pane offer each match's replacements and Ignore.

use craft::behavior::kurbo::Point;
use craft::pages::ui::PageBody;
use egui::{Pos2, Rect, Sense, Ui};
use turaword_doc::Pos;
use turaword_engine::grammar_server::{self, GrammarIssue};
use turaword_layout::DocLayout;

use crate::WordApp;

/// Most matches underlined at once.
const MAX_SHOWN: usize = 500;

/// Once per frame: background requests repaint the window as answers come, and checking goes on
/// when the document has paused.
pub(crate) fn tick(app: &mut WordApp, ctx: &egui::Context) {
    if !grammar_server::has_notify(&app.session) {
        let repaint = ctx.clone();
        grammar_server::set_notify(&mut app.session, Some(std::sync::Arc::new(move || repaint.request_repaint())));
    }
    let now = ctx.input(|i| i.time);
    if let Some(wait) = grammar_server::tick(&mut app.session, now) {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait.clamp(0.05, 300.0)));
    }
}

/// The shown match at `at`, if any (the context menu's).
pub(crate) fn shown_at(app: &mut WordApp, at: &Pos) -> Option<GrammarIssue> {
    if !grammar_server::enabled(&app.session) {
        return None;
    }
    grammar_server::issue_at(&mut app.session, at)
}

/// The underline's colour: the theme's information colour.
pub fn colour(ui: &Ui) -> egui::Color32 {
    craft::ui::style::rgba_color(craft::ui::runtime::env::Env::of(ui).tokens.color.status.info.solid)
}

/// A match's heading: the server's message (in the text's language), else its short message.
pub(crate) fn heading(issue: &GrammarIssue) -> String {
    if !issue.message.is_empty() {
        issue.message.clone()
    } else if !issue.short_message.is_empty() {
        issue.short_message.clone()
    } else {
        tl!("Possible grammar or style issue").to_string()
    }
}

/// The tooltip and the screen reader's name for an underline.
pub fn tip(issue: &GrammarIssue) -> String {
    tl!("Grammar and style (organisation's server): {message}").replace("{message}", &heading(issue))
}

/// The matches under the shown pages: a dotted line under each flagged stretch, with a tooltip.
pub(crate) fn show(app: &mut WordApp, ui: &mut Ui, layout: &DocLayout, body: &PageBody<'_>) {
    let list = grammar_server::shown(&mut app.session);
    if list.is_empty() {
        return;
    }
    let colour = colour(ui);
    let painter = ui.painter_at(body.rect);
    for (k, issue) in list.iter().take(MAX_SHOWN).enumerate() {
        let (from, to) = (issue.start_pos(), issue.end_pos());
        for (page, r) in layout.selection_rects(&app.session.doc, &from, &to, app.session.page_hint) {
            let Some(placed) = body.pages.iter().find(|p| p.page == page) else { continue };
            let a = placed.to_screen(Point::new(f64::from(r.x), f64::from(r.bottom())));
            let z = placed.to_screen(Point::new(f64::from(r.x + r.w), f64::from(r.bottom())));
            dotted(&painter, a, z, colour);
            let hit = Rect::from_min_max(placed.to_screen(Point::new(f64::from(r.x), f64::from(r.y))), z + egui::vec2(0.0, 2.0));
            let resp = ui.interact(hit, ui.scope_id().with(("grammarServerIssue", k, page)), Sense::hover());
            let label = tip(issue);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, false, &label));
            resp.on_hover_text(label);
        }
    }
}

/// Round dots from `a` to `z`: a shape of its own, so colour isn't the only thing telling it from
/// the spelling, grammar and add-in lines.
fn dotted(painter: &egui::Painter, a: Pos2, z: Pos2, colour: egui::Color32) {
    let step = 3.0;
    let mut x = a.x + 1.0;
    while x <= z.x {
        painter.circle_filled(egui::pos2(x, a.y + 1.5), 1.0, colour);
        x += step;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::json;
    use turaword_account::fake_grammar::FakeGrammar;
    use turaword_doc::{Document, StoryRef};
    use turaword_engine::{Selection, Session};

    use super::grammar_server;
    use crate::WordApp;

    /// Right-clicking (here, the keyboard's context menu) inside a match from the server shows its
    /// message, its replacements and Ignore; choosing a replacement changes the text.
    #[test]
    fn the_context_menu_offers_the_servers_replacements_and_ignore() {
        let server = FakeGrammar::new().flag("fire are", "AGREEMENT", "The subject and verb don't agree.", &["fires are", "fire is"]);
        let mut s = Session::new(Document::from_text("The fire are hot"));
        let fake = server.clone();
        grammar_server::set_transport(&mut s, Some(Arc::new(move || Box::new(fake.clone()))));
        // Checked before the window runs: without the window's notifier the check finishes now.
        s.run("review.grammarCheck", &json!({})).unwrap();
        s.sel = Selection::caret(turaword_doc::Pos::body(0, 6));
        let app = WordApp::new(s, crate::Services::default());
        let mut h = crate::test_harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_eframe(|_| app);
        h.run_steps(4);
        h.state_mut().run("ui.contextMenu", json!({})).unwrap();
        h.run_steps(4);
        assert!(h.state().canvas.context_grammar.is_some(), "the menu found the match");
        let row =
            |h: &egui_kittest::Harness<'_, WordApp>, name: &str| h.query_all_by_label(name).any(|n| n.accesskit_node().role() == Role::MenuItem);
        assert!(h.query_all_by_label("The subject and verb don't agree.").next().is_some(), "the message heads the rows");
        assert!(row(&h, "fires are") && row(&h, "fire is"), "both replacements");
        assert!(row(&h, "Ignore"));
        h.query_all_by_label("fires are").find(|n| n.accesskit_node().role() == Role::MenuItem).expect("the replacement row").click();
        h.run_steps(4);
        assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), "The fires are hot");
        h.state_mut().run("edit.undo", json!({})).unwrap();
        assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), "The fire are hot", "an ordinary, undoable edit");
    }
}
