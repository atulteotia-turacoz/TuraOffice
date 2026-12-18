//! Which display the show and Presenter View go on, and moving their windows there.
//!
//! As in PowerPoint, with Presenter View and two or more displays the show goes on a display other than the one
//! TuraPPT's window is on (the projector), and Presenter View goes on the window's display (the laptop). Set Up Slide
//! Show can name the show's display instead (`show.monitor`), and Swap Displays exchanges the two while the show
//! runs. When the show ends, the main window goes back where it was.
//!
//! The main window is moved before it goes full screen: full screen takes the display the window is on. A show that
//! moves holds the window out of full screen until the move is reported (or a few passes go by on a platform that
//! doesn't report it), and Swap Displays leaves full screen, moves, and enters it again.

use craft::behavior::Monitor;
use craft::host::target::WindowState;
use craft::ui::runtime::windows::WindowHost;
use egui::{Context, Pos2, Rect, ViewportId, vec2};

/// Passes to wait for a window to report a move or a change of full screen before going on without it.
pub(crate) const SETTLE_PASSES: u32 = 30;

/// The displays a show uses: the audience's, and Presenter View's when it has one of its own.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Screens {
    pub audience: Monitor,
    pub presenter: Option<Monitor>,
}

/// Whether `a` and `b` are the same display: same name and size, same place.
pub(crate) fn same(a: &Monitor, b: &Monitor) -> bool {
    a.key == b.key && a.pos_px == b.pos_px
}

/// The displays for a show, from the connected `monitors` and the one the main window is on (`here`; the first
/// listed when unknown). `chosen` names the show's display (`""`: automatic). `presenter`: Presenter View is wanted.
///
/// Automatic: with Presenter View and two or more displays, the show takes the largest display other than `here`;
/// otherwise it stays on `here`. Presenter View takes `here`, or the first other display when the show was put on
/// `here`. `None` when the platform lists no display.
pub(crate) fn choose(monitors: &[Monitor], here: Option<&Monitor>, chosen: &str, presenter: bool) -> Option<Screens> {
    let here = here.filter(|h| monitors.iter().any(|m| same(m, h))).or_else(|| monitors.first())?;
    let named = (!chosen.is_empty()).then(|| monitors.iter().find(|m| m.key.name == chosen)).flatten();
    let area = |m: &Monitor| u64::from(m.size_px[0]) * u64::from(m.size_px[1]);
    let audience = match named {
        Some(m) => m,
        None if presenter => {
            // The largest of the others; the first listed among equals.
            let mut best: Option<&Monitor> = None;
            for m in monitors.iter().filter(|m| !same(m, here)) {
                if best.is_none_or(|b| area(m) > area(b)) {
                    best = Some(m);
                }
            }
            best.unwrap_or(here)
        }
        None => here,
    };
    let presenter = presenter.then(|| if same(here, audience) { monitors.iter().find(|m| !same(m, audience)) } else { Some(here) }).flatten();
    Some(Screens { audience: audience.clone(), presenter: presenter.cloned() })
}

/// The part of `monitor` a window may take (its work area, else all of it), in the points of a window at `scale`.
pub(crate) fn work_points(monitor: &Monitor, scale: f32) -> Rect {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let (pos, size) = monitor.work_px.unwrap_or((monitor.pos_px, monitor.size_px));
    Rect::from_min_size(Pos2::new(pos[0] as f32 / scale, pos[1] as f32 / scale), vec2(size[0] as f32 / scale, size[1] as f32 / scale))
}

/// The display a window with outer rect `rect` (points at `scale`) is on: the one its centre is on, else the one it
/// overlaps most. `None` without a rect or a display under it.
pub(crate) fn window_display(monitors: &[Monitor], rect: Option<Rect>, scale: f32) -> Option<Monitor> {
    let rect = rect?;
    let px = Rect::from_min_max(rect.min * scale, rect.max * scale);
    if let Some(m) = monitors.iter().find(|m| m.rect_px().contains(px.center())) {
        return Some(m.clone());
    }
    let overlap = |m: &Monitor| {
        let i = m.rect_px().intersect(px);
        if i.is_positive() { i.width() * i.height() } else { 0.0 }
    };
    monitors.iter().filter(|m| overlap(m) > 0.0).max_by(|a, b| overlap(a).total_cmp(&overlap(b))).cloned()
}

/// Where to put the main window on its way to `monitor`: centred, at most 80% of the work area, so it lies clearly on
/// that display before it fills it.
fn landing(monitor: &Monitor, scale: f32, size: egui::Vec2) -> Rect {
    let work = work_points(monitor, scale);
    let size = size.min(work.size() * 0.8).max(vec2(200.0, 150.0).min(work.size()));
    Rect::from_center_size(work.center(), size)
}

/// Where the show's windows are in their placing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Stage {
    /// The displays aren't chosen yet: the show's first pass.
    #[default]
    Plan,
    /// The main window was sent to the show's display; waiting for it to arrive (passes waited).
    Moving(u32),
    /// Swap Displays: waiting for the main window to leave full screen (passes waited).
    Leaving(u32),
    /// The windows are where they go.
    Ready,
}

/// A show's displays and the state of placing its windows.
#[derive(Clone, Debug, Default)]
pub(crate) struct Placement {
    pub stage: Stage,
    pub screens: Option<Screens>,
    /// Presenter View's window was placed on its display.
    pub presenter_placed: bool,
    /// Swap Displays was asked for and is not done yet.
    pub swap: bool,
}

impl Placement {
    /// Whether the show has a display for each window, so Swap Displays can exchange them.
    pub(crate) fn can_swap(&self) -> bool {
        self.screens.as_ref().is_some_and(|s| s.presenter.is_some())
    }
}

/// Where the main window goes back to when the show ends: its outer rect in desktop pixels, and the passes waited for
/// it to leave full screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Restore {
    pub rect_px: Rect,
    pub waited: u32,
}

/// Places the main window for a show this pass. `fills_screen`: the show takes the whole screen. `presenter`:
/// Presenter View is wanted. Records where the window was in `restore` (unless a restore is pending already). Returns
/// whether the show must stay out of full screen this pass, while the window moves.
pub(crate) fn place_audience(
    ctx: &Context,
    placement: &mut Placement,
    restore: &mut Option<Restore>,
    chosen: &str,
    presenter: bool,
    fills_screen: bool,
) -> bool {
    let host = WindowHost::of(ctx);
    let root = host.facts(ViewportId::ROOT);
    let scale = root.and_then(|f| f.scale).unwrap_or_else(|| ctx.pixels_per_point());
    let monitors = host.monitors();
    let here = || window_display(&monitors, root.map(|f| f.outer.unwrap_or(f.inner)), scale).or_else(|| host.monitor_of(ViewportId::ROOT));
    let on = |m: &Monitor| here().is_some_and(|here| same(&here, m));
    let send_to = |monitor: &Monitor, restore: &mut Option<Restore>| {
        if let Some(facts) = root {
            let outer = facts.outer.unwrap_or(facts.inner);
            if restore.is_none() {
                *restore = Some(Restore { rect_px: Rect::from_min_max(outer.min * scale, outer.max * scale), waited: 0 });
            }
            host.set_outer(ViewportId::ROOT, landing(monitor, scale, outer.size()));
        }
    };
    match placement.stage {
        Stage::Plan => {
            placement.screens = choose(&monitors, here().as_ref(), chosen, presenter);
            let Some(audience) = placement.screens.as_ref().map(|s| s.audience.clone()) else {
                placement.stage = Stage::Ready;
                return false;
            };
            let full = root.is_some_and(|f| f.state == WindowState::Fullscreen);
            if !fills_screen || full || root.is_none() || on(&audience) {
                placement.stage = Stage::Ready;
                return false;
            }
            send_to(&audience, restore);
            placement.stage = Stage::Moving(0);
            ctx.request_repaint();
            true
        }
        Stage::Moving(waited) => {
            let arrived = placement.screens.as_ref().is_some_and(|s| on(&s.audience));
            if arrived || waited >= SETTLE_PASSES {
                placement.stage = Stage::Ready;
                return false;
            }
            placement.stage = Stage::Moving(waited + 1);
            ctx.request_repaint();
            true
        }
        Stage::Leaving(waited) => {
            let left = root.is_none_or(|f| f.state != WindowState::Fullscreen);
            if left || waited >= SETTLE_PASSES {
                if let Some(audience) = placement.screens.as_ref().map(|s| s.audience.clone()) {
                    send_to(&audience, restore);
                }
                placement.stage = Stage::Moving(0);
            } else {
                placement.stage = Stage::Leaving(waited + 1);
            }
            ctx.request_repaint();
            true
        }
        Stage::Ready => {
            if !std::mem::take(&mut placement.swap) {
                return false;
            }
            let Some(screens) = placement.screens.as_mut() else { return false };
            let Some(presenter) = screens.presenter.take() else { return false };
            screens.presenter = Some(std::mem::replace(&mut screens.audience, presenter));
            placement.presenter_placed = false;
            if fills_screen {
                placement.stage = Stage::Leaving(0);
            } else {
                let audience = screens.audience.clone();
                send_to(&audience, restore);
                placement.stage = Stage::Moving(0);
            }
            ctx.request_repaint();
            true
        }
    }
}

/// Puts Presenter View's window (`viewport`) on its display, once it has reported its rect. A presenter drawn as a
/// layer of the main window (no OS windows) is left alone.
pub(crate) fn place_presenter(ctx: &Context, placement: &mut Placement, viewport: Option<ViewportId>) {
    if placement.presenter_placed {
        return;
    }
    let Some(viewport) = viewport.filter(|v| *v != ViewportId::ROOT) else { return };
    let Some(monitor) = placement.screens.as_ref().and_then(|s| s.presenter.clone()) else { return };
    let host = WindowHost::of(ctx);
    let Some(facts) = host.facts(viewport) else { return };
    let scale = facts.scale.unwrap_or(monitor.scale);
    placement.presenter_placed = host.set_outer(viewport, work_points(&monitor, scale));
}

/// Moves the main window back where it was before the show, once the show has ended and the window has left full
/// screen (or a few passes went by). Clears `restore` when done.
pub(crate) fn restore_main(ctx: &Context, restore: &mut Option<Restore>) {
    let Some(r) = restore.as_mut() else { return };
    let host = WindowHost::of(ctx);
    let facts = host.facts(ViewportId::ROOT);
    let full = facts.is_some_and(|f| f.state == WindowState::Fullscreen);
    if full && r.waited < SETTLE_PASSES {
        r.waited += 1;
        ctx.request_repaint();
        return;
    }
    let scale = facts.and_then(|f| f.scale).unwrap_or_else(|| ctx.pixels_per_point()).max(f32::EPSILON);
    let rect = Rect::from_min_max(r.rect_px.min / scale, r.rect_px.max / scale);
    host.set_outer(ViewportId::ROOT, rect);
    *restore = None;
}

#[cfg(test)]
mod tests {
    use super::{choose, same, window_display, work_points};
    use craft::behavior::{Monitor, MonitorKey};

    fn display(name: &str, x: i32, w: u32, h: u32) -> Monitor {
        Monitor::new(MonitorKey::new(name, [w, h]), [x, 0], [w, h], 1.0)
    }

    #[test]
    fn automatic_puts_the_show_on_another_display_and_presenter_view_on_this_one() {
        let laptop = display("Built-in", 0, 1440, 900);
        let small = display("Small", 1440, 1024, 768);
        let projector = display("Projector", 2464, 1920, 1080);
        let all = [laptop.clone(), small.clone(), projector.clone()];
        let s = choose(&all, Some(&laptop), "", true).unwrap();
        assert!(same(&s.audience, &projector), "the largest other display");
        assert!(same(s.presenter.as_ref().unwrap(), &laptop));
        // From the projector, the show goes on the laptop: the largest other one.
        let s = choose(&all, Some(&projector), "", true).unwrap();
        assert!(same(&s.audience, &laptop) && same(s.presenter.as_ref().unwrap(), &projector));
        // Without Presenter View the show stays where the window is.
        let s = choose(&all, Some(&laptop), "", false).unwrap();
        assert!(same(&s.audience, &laptop) && s.presenter.is_none());
        // One display: everything on it, no presenter display.
        let s = choose(std::slice::from_ref(&laptop), Some(&laptop), "", true).unwrap();
        assert!(same(&s.audience, &laptop) && s.presenter.is_none());
        assert!(choose(&[], None, "", true).is_none(), "no displays listed: nothing to place");
    }

    #[test]
    fn a_chosen_display_takes_the_show_and_presenter_view_takes_another() {
        let laptop = display("Built-in", 0, 1440, 900);
        let projector = display("Projector", 1440, 1920, 1080);
        let all = [laptop.clone(), projector.clone()];
        let s = choose(&all, Some(&laptop), "Built-in", true).unwrap();
        assert!(same(&s.audience, &laptop), "the named display, even the window's own");
        assert!(same(s.presenter.as_ref().unwrap(), &projector), "Presenter View goes on the other one");
        let s = choose(&all, Some(&laptop), "Projector", false).unwrap();
        assert!(same(&s.audience, &projector) && s.presenter.is_none());
        // A display that isn't connected any more counts as automatic.
        let s = choose(&all, Some(&laptop), "Gone", true).unwrap();
        assert!(same(&s.audience, &projector));
        // An unknown window display counts as the first listed.
        let s = choose(&all, None, "", true).unwrap();
        assert!(same(&s.audience, &projector) && same(s.presenter.as_ref().unwrap(), &laptop));
    }

    #[test]
    fn work_points_use_the_work_area_and_the_window_scale() {
        let m = Monitor::new(MonitorKey::new("Retina", [2880, 1800]), [0, 0], [2880, 1800], 2.0).with_work_px([0, 50], [2880, 1700]);
        let r = work_points(&m, 2.0);
        assert_eq!((r.min.x, r.min.y, r.width(), r.height()), (0.0, 25.0, 1440.0, 850.0));
        let r = work_points(&display("Plain", 1440, 1920, 1080), 1.0);
        assert_eq!((r.min.x, r.width()), (1440.0, 1920.0));
    }

    #[test]
    fn a_window_is_on_the_display_its_centre_is_on() {
        let laptop = display("Built-in", 0, 1440, 900);
        let projector = display("Projector", 1440, 1920, 1080);
        let all = [laptop.clone(), projector.clone()];
        let r = |x: f32, y: f32| Some(egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(1000.0, 700.0)));
        assert!(same(&window_display(&all, r(40.0, -10.0), 1.0).unwrap(), &laptop), "a top edge above the screen still counts");
        assert!(same(&window_display(&all, r(1200.0, 100.0), 1.0).unwrap(), &projector), "mostly on the projector");
        // Points at scale 2 are pixels / 2.
        assert!(same(&window_display(&all, r(800.0, 50.0), 2.0).unwrap(), &projector));
        assert!(window_display(&all, r(-5000.0, 0.0), 1.0).is_none());
        assert!(window_display(&all, None, 1.0).is_none());
    }
}
