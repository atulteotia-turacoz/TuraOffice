//! Grammar and style underlines from the organisation's LanguageTool (`turappt_engine::grammar`):
//! the window runs `grammar.tick` when something may need checking, and draws the current
//! slide's matches as a double straight line in the theme's information tone, unlike spelling's
//! wavy line in the failure tone, so colour isn't the only difference. Right-click on one offers
//! its message, up to five replacements and Ignore (`context_menu`).

use std::sync::Arc;

use craft::theme::variant::Tone;
use craft::ui::canvas_controls::SpellingMarks;
use craft::ui::contract::Show as _;
use craft::ui::primitives::FlagMark;
use craft::ui::runtime::env::with_env;
use serde_json::json;
use turappt_engine::grammar::Placed;
use turappt_engine::{DocState, Session};
use turappt_geom::Point;

/// Screen points between the two lines of a grammar underline.
const GAP_PX: f64 = 2.0;

/// What the window keeps between frames.
#[derive(Default)]
pub struct GrammarMarks {
    /// Checks run off the UI thread from now on (set on the first frame; tests set it first).
    pub background: bool,
    /// Off (tests).
    pub disabled: bool,
    /// The current slide's matches with their document-space underlines.
    lines: Vec<(Placed, Point, Point)>,
    lines_for: Option<(usize, u64, usize, u64)>,
    /// What the last tick saw: (document, revision, slide).
    ticked_for: Option<(usize, u64, usize)>,
    /// When the last tick ran (ms), so a paused check is retried about once a second.
    ticked_at: f64,
    /// The match a context menu is open on.
    pub menu: Option<Placed>,
}

fn doc_key(st: &DocState) -> (usize, u64, usize) {
    (Arc::as_ptr(&st.doc) as usize, st.revision, st.selection.slide)
}

impl GrammarMarks {
    /// The current slide's underlines for `s` (slide coordinates).
    pub fn update(&mut self, s: &Session) -> Vec<(Point, Point)> {
        let Some(st) = s.active() else { return vec![] };
        if self.disabled {
            return vec![];
        }
        let (doc, revision, slide) = doc_key(st);
        let key = (doc, revision, slide, s.grammar.generation());
        if self.lines_for != Some(key) {
            self.lines.clear();
            for m in turappt_engine::grammar::placed(s, Some(slide)) {
                let range = [(m.para, m.start, m.end)];
                let under = match m.at.cell {
                    None => turappt_engine::cmd::text::range_underlines(st, m.at.shape, &range),
                    Some((row, col)) => turappt_engine::cmd::text::cell_range_underlines(st, m.at.shape, row, col, &range),
                };
                self.lines.extend(under.into_iter().map(|(a, b)| (m.clone(), a, b)));
            }
            self.lines_for = Some(key);
        }
        self.lines.iter().map(|(_, a, b)| (*a, *b)).collect()
    }

    /// The match whose underline is at slide point `p` (within `tol` points).
    pub fn match_at(&self, p: Point, tol: f64) -> Option<Placed> {
        self.lines
            .iter()
            .find(|(_, a, b)| {
                let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
                p.x >= x0 - tol && p.x <= x1 + tol && p.y <= a.y.max(b.y) + tol && p.y >= a.y.min(b.y) - 24.0
            })
            .map(|(m, _, _)| m.clone())
    }
}

/// Once per frame: checks run off the UI thread, and `grammar.tick` runs when the presentation
/// changed, results are waiting, a typed box may have paused long enough, or about once a second
/// while checking is paused or unknown.
pub(crate) fn tick(app: &mut crate::SlideApp, ctx: &egui::Context) {
    if app.grammar.disabled || !app.session.prefs.grammar_server {
        return;
    }
    if !app.grammar.background {
        app.grammar.background = true;
        let wake = ctx.clone();
        app.session.grammar.set_background(Some(Arc::new(move || wake.request_repaint())));
    }
    let Some(seen) = app.session.active().map(doc_key) else { return };
    let now = craft::platform::clock::monotonic_ms();
    let idle = app.session.grammar.failure().is_some() || app.session.grammar.generation() == 0;
    let due = app.grammar.ticked_for != Some(seen) || app.session.grammar.wants_tick() || (idle && now - app.grammar.ticked_at >= 1000.0);
    if !due {
        return;
    }
    app.grammar.ticked_for = Some(seen);
    app.grammar.ticked_at = now;
    // A query: no undo step, no journal entry.
    let _ = app.session.execute("grammar.tick", &json!({}));
    if app.session.grammar.wants_tick() {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

/// Shows the grammar marks over the slide picture: two straight lines in the information tone.
pub(crate) fn show_marks(app: &mut crate::SlideApp, ui: &mut egui::Ui, space: &craft::ui::canvas::CanvasSpace) {
    if app.anim_preview_active() {
        return;
    }
    let lines = app.grammar.update(&app.session);
    if lines.is_empty() {
        return;
    }
    let zoom = space.view.zoom.max(0.01);
    let gap = GAP_PX / zoom;
    let doubled: Vec<(Point, Point)> = lines.iter().flat_map(|&(a, b)| [(a, b), (Point::new(a.x, a.y + gap), Point::new(b.x, b.y + gap))]).collect();
    with_env(
        ui,
        |o| {
            o.values.set(FlagMark::Straight);
        },
        |ui| {
            let _ = SpellingMarks::new(&doubled).tone(Tone::Info).show_at(ui, space.view.rect);
        },
    );
}
