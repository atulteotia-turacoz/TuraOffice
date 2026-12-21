//! The window title, Quick Access Toolbar, presentation actions and the account (Sign in, or the
//! signed-in account's initials).

use craft::keymap::CommandRef;
use craft::theme::Variant;
use craft::ui::buttons::{Button, IconButton, ToggleButton};
use craft::ui::contract::{BodyCx, Props as _, Show as _};
use craft::ui::shell::{Title, TitleBar, UnsavedMark};
use serde_json::json;

use crate::SlideApp;
use crate::icons::Icon;

/// Shows the document title and command bars using the host's window frame.
pub fn title_bar(app: &mut SlideApp, ui: &mut egui::Ui, _cx: &mut BodyCx<'_>) {
    let text = app.session.active().map(|doc| doc.title().to_string()).unwrap_or_else(|| "TuraPPT".into());
    let dirty = app.session.active().is_some_and(|doc| doc.is_dirty());
    let title = if dirty { Title::unsaved(text).mark(UnsavedMark::Edited) } else { Title::new(text) };
    let dark = app.ui.brightness == crate::state::Brightness::Dark;
    let mut switch_appearance = false;
    let account = crate::account_ui::TitleAccount::of(app);
    let mut account_action = None;
    // The bar under the OS frame still carries the document's title, centred.
    TitleBar::new().title_when_native().show_titled(
        ui,
        title,
        |ui, _| super::qat::bar(app, ui),
        |ui, _| {
            // The icon names the appearance, so the button rests flat in both, as the old title bar's did: no on plate.
            switch_appearance =
                IconButton::new(if dark { Icon::Sparkle } else { Icon::Palette }.id()).label(tl!("Light/Dark appearance")).show(ui).clicked();
            ToggleButton::command(CommandRef::with_params("view.pane", json!({"pane": "comments", "toggle": true})))
                .label(tl!("Comments"))
                .icon(Icon::CommentsBubble.id())
                .icon_only()
                .show(ui);
            Button::command(CommandRef::new("show.fromCurrent")).label(tl!("  Present  ").trim()).variant(Variant::PRIMARY).show(ui);
            IconButton::command(Icon::Search.id(), "app.palette").label(tl!("Search commands")).show(ui);
            account_action = account.show(ui);
        },
    );
    if switch_appearance {
        let _ = app.run("view.dark", json!({}));
    }
    if let Some(action) = account_action {
        crate::account_ui::act(app, action);
    }
}
