//! View › Split: the window's page area in two panes, one above the other, each showing the same document with its own
//! scroll position, divided by a bar the user drags. Both panes edit the one document and share its selection; the
//! pane clicked last is the active one (it follows the caret, keeps the keyboard and opens the menus). Remove Split,
//! the same command again, a double click on the bar or dragging the bar to an edge goes back to one pane.

use craft::pages::ui::PageViewState;
use egui::{Rect, Sense, Ui, UiBuilder, pos2, vec2};

use crate::WordApp;

/// The split's state, kept by the window's canvas while the window shows two panes.
#[derive(Clone, Debug)]
pub(crate) struct SplitPanes {
    /// The page view of the pane that isn't active (the active pane's is the canvas's own `view`).
    pub(crate) other: PageViewState,
    /// The top pane's share of the page area's height.
    pub(crate) fraction: f32,
    /// Whether the top pane is the active one.
    pub(crate) top_active: bool,
    /// Where the bar was drawn last.
    pub(crate) bar: Rect,
    /// When the bar was last clicked (input time, seconds): a second click soon after is a double click.
    last_click: Option<f64>,
}

impl SplitPanes {
    /// A split at the middle with `view` (the one pane's view until now) in both panes; the bottom pane is active.
    pub(crate) fn new(view: &PageViewState) -> SplitPanes {
        SplitPanes { other: view.clone(), fraction: 0.5, top_active: false, bar: Rect::NOTHING, last_click: None }
    }
}

/// The longest gap between the two clicks of a double click on the bar, seconds (Windows' default).
const DOUBLE_CLICK: f64 = 0.5;
/// The divider's height in points.
const BAR: f32 = 6.0;
/// The smallest pane, as a share of the page area: dragging the bar past it removes the split, as in Word.
const LEAST: f32 = 0.08;

/// The top pane, the bar and the bottom pane in `full`, with the top pane taking `fraction` of the room.
pub(crate) fn rects(full: Rect, fraction: f32) -> (Rect, Rect, Rect) {
    let room = (full.height() - BAR).max(0.0);
    let top_h = (room * fraction.clamp(0.0, 1.0)).round();
    let top = Rect::from_min_size(full.min, vec2(full.width(), top_h));
    let bar = Rect::from_min_size(pos2(full.min.x, top.max.y), vec2(full.width(), BAR));
    let bottom = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
    (top, bar, bottom)
}

/// Turns the split on or off (`value`, else the other way); the result says which.
pub(crate) fn toggle(app: &mut WordApp, value: Option<bool>) -> bool {
    // While the panes draw, their state is out of the canvas (`split_alive` says it is on).
    let current = app.canvas.split.is_some() || app.canvas.split_alive;
    let on = value.unwrap_or(!current);
    if on && !current {
        app.canvas.split = Some(SplitPanes::new(&app.canvas.view));
    } else if !on {
        // One pane again: the active pane's view stays.
        app.canvas.split = None;
        app.canvas.split_alive = false;
    }
    // The keyboard goes to the active pane (a pane is a page view of its own).
    app.canvas.focus_pending = true;
    on
}

/// Whether the window shows two panes.
pub(crate) fn is_on(app: &WordApp) -> bool {
    app.canvas.split.is_some() || app.canvas.split_alive
}

/// Shows the two panes and the bar in the space `ui` has left. The pane that isn't active is drawn first, with what
/// only the active pane does (following the caret, the menus, the window's page readouts) held back for the active
/// pane, which is drawn last.
pub(crate) fn show(app: &mut WordApp, ui: &mut Ui, mut split: SplitPanes, draw: impl Fn(&mut WordApp, &mut Ui, bool)) {
    app.canvas.split_alive = true;
    let full = ui.available_rect_before_wrap();
    let (top, bar, bottom) = rects(full, split.fraction);
    split.bar = bar;
    let (active, passive) = if split.top_active { (top, bottom) } else { (bottom, top) };
    let salt = |is_top: bool| if is_top { "turaword.splitPane.top" } else { "turaword.splitPane.bottom" };

    // The pane that isn't active, with its own page view.
    std::mem::swap(&mut app.canvas.view, &mut split.other);
    let held = Held::take(app);
    app.canvas.passive_pane = true;
    ui.scope_builder(UiBuilder::new().max_rect(passive).id_salt(salt(!split.top_active)), |ui| {
        ui.set_clip_rect(passive.intersect(ui.clip_rect()));
        draw(app, ui, true);
    });
    app.canvas.passive_pane = false;
    let asked_menu = app.canvas.context_request.take();
    held.restore(app);
    std::mem::swap(&mut app.canvas.view, &mut split.other);
    // A press in it makes it the active pane from the next pass (its press already put the caret there).
    let pressed_in = |r: Rect| ui.input(|i| i.pointer.any_pressed() && i.pointer.press_origin().is_some_and(|p| r.contains(p)));
    let switch = pressed_in(passive) || asked_menu.is_some();

    // The bar: dragged, it moves; double-clicked or dragged to an edge, the split goes.
    let response = ui.interact(bar, bar_id(ui, full), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeVertical);
    let (fill, edge) = {
        let env = craft::ui::runtime::env::Env::of(ui);
        (craft::ui::style::rgba_color(env.tokens.color.surface.background), craft::ui::style::rgba_color(env.tokens.color.line.control_edge))
    };
    ui.painter().rect_filled(bar, 0.0, fill);
    ui.painter().hline(bar.x_range(), bar.top() + 0.5, egui::Stroke::new(1.0, edge));
    ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, egui::Stroke::new(1.0, edge));
    // A double click on the bar removes the split: two clicks within the system's usual double-click time.
    let mut remove = false;
    if response.clicked() {
        let now = ui.input(|i| i.time);
        remove = response.double_clicked() || split.last_click.is_some_and(|t| (0.0..=DOUBLE_CLICK).contains(&(now - t)));
        split.last_click = if remove { None } else { Some(now) };
    }
    if response.dragged() && full.height() > BAR {
        split.fraction = (split.fraction + response.drag_delta().y / (full.height() - BAR)).clamp(0.0, 1.0);
    }
    if response.drag_stopped() && !(LEAST..=1.0 - LEAST).contains(&split.fraction) {
        remove = true;
    }

    // The active pane.
    ui.scope_builder(UiBuilder::new().max_rect(active).id_salt(salt(split.top_active)), |ui| {
        ui.set_clip_rect(active.intersect(ui.clip_rect()));
        draw(app, ui, false);
    });
    if let Some(ask) = asked_menu {
        app.canvas.context_request = Some(ask);
    }
    if switch {
        std::mem::swap(&mut app.canvas.view, &mut split.other);
        split.top_active = !split.top_active;
        ui.ctx().request_repaint();
    }
    // A command run while the panes drew may have removed the split already.
    if !remove && app.canvas.split_alive {
        app.canvas.split = Some(split);
    }
    app.canvas.split_alive = false;
}

/// The bar's id. The layout around the page area can lay it out twice in one pass, at another height the first
/// time (it measures the parts that share the window's height before it gives them their room); the height keeps
/// those two bars apart, and stays the same from pass to pass while the window keeps its size, so a drag carries on.
fn bar_id(ui: &Ui, full: Rect) -> egui::Id {
    ui.scope_id().with(("turaword.splitBar", full.height().round() as i64))
}

/// What only the active pane does, kept aside while the other pane draws.
struct Held {
    scroll_to_caret: bool,
    nav_to_caret: bool,
    focus_pending: bool,
    sync_in: f32,
    sync_out: f32,
    shown: super::ShownPages,
    viewed_page: Option<usize>,
    page_side: Option<f32>,
    mini_anchor: Option<Rect>,
    context_request: Option<super::ContextAsk>,
}

impl Held {
    fn take(app: &mut WordApp) -> Held {
        let c = &mut app.canvas;
        Held {
            scroll_to_caret: std::mem::take(&mut c.scroll_to_caret),
            nav_to_caret: std::mem::take(&mut c.nav_to_caret),
            focus_pending: std::mem::take(&mut c.focus_pending),
            sync_in: std::mem::take(&mut c.sync_in),
            sync_out: c.sync_out,
            shown: c.shown.clone(),
            viewed_page: c.viewed_page,
            page_side: c.page_side,
            mini_anchor: c.mini_anchor,
            context_request: c.context_request.take(),
        }
    }

    fn restore(self, app: &mut WordApp) {
        let c = &mut app.canvas;
        // A caret the other pane's click moved is followed by the active pane too.
        c.scroll_to_caret |= self.scroll_to_caret;
        c.nav_to_caret = self.nav_to_caret;
        c.focus_pending |= self.focus_pending;
        c.sync_in = self.sync_in;
        c.sync_out = self.sync_out;
        c.shown = self.shown;
        c.viewed_page = self.viewed_page;
        c.page_side = self.page_side;
        c.mini_anchor = self.mini_anchor;
        c.context_request = self.context_request;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panes_and_bar_fill_the_area() {
        let full = Rect::from_min_size(pos2(10.0, 20.0), vec2(800.0, 606.0));
        let (top, bar, bottom) = rects(full, 0.5);
        assert_eq!(top.min, full.min);
        assert_eq!(top.max.y, bar.min.y);
        assert_eq!(bar.max.y, bottom.min.y);
        assert_eq!(bottom.max, full.max);
        assert_eq!(top.height(), bottom.height());
        let (top, _, bottom) = rects(full, 0.25);
        assert!(top.height() < bottom.height());
    }
}
