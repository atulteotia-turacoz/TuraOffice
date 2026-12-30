//! How the main window opens, and what is remembered of it.
//!
//! Testers on Windows laptops (a usable area of about 1456 × 819 points) found that the Tura apps
//! did not use the whole screen: TuraExcel always opened at 1440 × 900 points, as a floating window
//! taller than such a screen, and remembered nothing of where it had been. Excel opens maximized on
//! its first launch, filling the work area (the screen less the taskbar) exactly; so does TuraExcel
//! now, on Windows, Linux and the BSDs. macOS keeps a window: there the system sizes a new window
//! inside the screen's visible frame and "maximize" means full screen, which a first launch does
//! not want.
//!
//! The main window's placement is saved in `window.json` in the settings folder when the app quits
//! ([`Tracker`]) and restored on the next launch: maximized or not, its size, and its position once
//! the monitors are known ([`restore`]), moved onto a connected monitor and shrunk to its usable
//! area when the monitor it was on is gone or smaller. The size a maximized window restores to is
//! 1280 × 720 points until the user sizes it, which with a title bar fits such a laptop's work
//! area. A window still larger than its monitor is maximized on the first frame by
//! `craft_ui::shell::embed::before_ui`.

use craft_behavior::Monitor;
use craft_behavior::placement::{Defaults, Placement, place};

/// The window size before the user chose one, in points: what a first window restores to.
pub const RESTORE_SIZE: [f32; 2] = [1280.0, 720.0];
/// The smallest window, in points.
pub const MIN_SIZE: [f32; 2] = [640.0, 420.0];

/// The placement defaults: [`RESTORE_SIZE`] and [`MIN_SIZE`].
pub fn defaults() -> Defaults {
    Defaults::new(RESTORE_SIZE, MIN_SIZE)
}

/// Whether the main window opens maximized: on the first launch (nothing saved, or nothing usable)
/// everywhere but macOS, else as the saved placement says.
pub fn opens_maximized(saved: Option<&Placement>, mac: bool) -> bool {
    match saved.and_then(Placement::repaired) {
        Some(placement) => placement.maximized,
        None => !mac,
    }
}

/// The size the main window is created with (and restores to when it opens maximized), in points:
/// the saved one, no smaller than [`MIN_SIZE`], else [`RESTORE_SIZE`].
pub fn open_size(saved: Option<&Placement>) -> [f32; 2] {
    match saved.and_then(Placement::repaired) {
        Some(placement) => [placement.normal.size[0].max(MIN_SIZE[0]), placement.normal.size[1].max(MIN_SIZE[1])],
        None => RESTORE_SIZE,
    }
}

/// Where a restored window goes once the connected `monitors` are known (`home`: the one the
/// window opened on): the saved placement kept on a monitor and within its usable area. `None`
/// when nothing is saved (the system places a first window) or no monitor is listed.
pub fn restore(saved: Option<&Placement>, monitors: &[Monitor], home: Option<usize>, no_position: bool) -> Option<Placement> {
    let saved = saved.and_then(Placement::repaired)?;
    if monitors.is_empty() {
        return None;
    }
    Some(place(Some(&saved), monitors, home, &defaults().with_no_position(no_position)))
}

/// What the main window last reported, kept for saving its placement when the app quits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tracker {
    /// The last size, in points at interface zoom 1, while neither maximized, full screen nor
    /// minimized.
    normal: Option<[f32; 2]>,
    /// The outer top-left corner in physical pixels, from the same moment as `normal`.
    position_px: Option<[i32; 2]>,
    scale: f32,
    zoom: f32,
    maximized: bool,
    fullscreen: bool,
}

impl Tracker {
    /// Takes in what the window reports this frame; `zoom` is the interface zoom factor.
    pub fn observe(&mut self, info: &egui::ViewportInfo, zoom: f32) {
        if info.minimized == Some(true) {
            return;
        }
        let maximized = info.maximized.unwrap_or(false);
        let fullscreen = info.fullscreen.unwrap_or(false);
        self.maximized = maximized;
        self.fullscreen = fullscreen;
        let Some(inner) = info.inner_rect else { return };
        let zoom = if zoom.is_finite() && zoom > 0.0 { zoom } else { 1.0 };
        let scale = info.native_pixels_per_point.filter(|s| s.is_finite() && *s > 0.0).unwrap_or(1.0);
        if maximized || fullscreen {
            return;
        }
        // egui's points include the interface zoom; the saved size is at zoom 1.
        self.normal = Some([inner.width() * zoom, inner.height() * zoom]);
        self.position_px = info.outer_rect.map(|outer| [(outer.min.x * zoom * scale).round() as i32, (outer.min.y * zoom * scale).round() as i32]);
        self.scale = scale;
        self.zoom = zoom;
    }

    /// The placement to save: the last normal size and position, and whether the window was
    /// maximized. `None` until the window reported a size.
    pub fn placement(&self) -> Option<Placement> {
        let size = self.normal?;
        let mut placement = Placement::new(size, if self.scale > 0.0 { self.scale } else { 1.0 });
        placement.position_px = self.position_px;
        if let Some([x, y]) = self.position_px {
            placement.normal.pos = [x as f32 / placement.scale, y as f32 / placement.scale];
        }
        placement.zoom = if self.zoom > 0.0 { self.zoom } else { 1.0 };
        placement.maximized = self.maximized;
        placement.fullscreen = self.fullscreen;
        placement.repaired()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_behavior::MonitorKey;
    use egui::{Rect, ViewportInfo, pos2, vec2};

    // The restore size, with a title bar, fits a 1456 × 819 work area.
    const _: () = assert!(RESTORE_SIZE[0] < 1456.0 && RESTORE_SIZE[1] + 40.0 < 819.0);

    /// The testers' laptop: 1920 × 1080 pixels at 125 %, 1536 × 864 points, with a taskbar.
    fn laptop() -> Monitor {
        Monitor::new(MonitorKey::new("laptop", [1920, 1080]), [0, 0], [1920, 1080], 1.25).with_work_px([0, 0], [1920, 1024])
    }

    #[test]
    fn the_first_launch_opens_maximized_except_on_macos() {
        assert!(opens_maximized(None, false), "Windows and Linux fill the work area on the first launch");
        assert!(!opens_maximized(None, true), "macOS opens a window inside the visible frame");
        assert_eq!(open_size(None), RESTORE_SIZE);
    }

    #[test]
    fn a_saved_placement_is_restored_as_it_was() {
        let mut saved = Placement::new([1000.0, 700.0], 1.25);
        assert!(!opens_maximized(Some(&saved), false), "a window the user restored stays a window");
        assert_eq!(open_size(Some(&saved)), [1000.0, 700.0]);
        saved.maximized = true;
        assert!(opens_maximized(Some(&saved), false));
        assert!(opens_maximized(Some(&saved), true));
        // A record whose size is no size counts as nothing saved.
        let broken = Placement::new([f32::NAN, 700.0], 1.0);
        assert!(opens_maximized(Some(&broken), false));
        assert_eq!(open_size(Some(&broken)), RESTORE_SIZE);
        assert_eq!(open_size(Some(&Placement::new([100.0, 50.0], 1.0))), MIN_SIZE, "never smaller than the minimum");
    }

    #[test]
    fn a_window_saved_on_a_larger_or_lost_monitor_comes_back_inside_the_laptop() {
        // Saved 1800 × 1000 points on a monitor to the right that is no longer connected.
        let mut saved = Placement::new([1800.0, 1000.0], 1.0);
        saved.position_px = Some([2600, 100]);
        let placed = restore(Some(&saved), &[laptop()], Some(0), false).expect("restored");
        let [w, h] = placed.normal.size;
        assert!(w <= 1536.0 && h <= 1024.0 / 1.25, "shrunk to the laptop's work area: {w} × {h}");
        let [x, y] = placed.position_px.expect("a position on the laptop");
        assert!((0..1920).contains(&x) && (0..1080).contains(&y), "moved onto the laptop: {x}, {y}");
        assert_eq!(restore(None, &[laptop()], Some(0), false), None, "a first window is left to the system");
        assert_eq!(restore(Some(&saved), &[], None, false), None, "nothing to check against");
        assert_eq!(restore(Some(&saved), &[laptop()], Some(0), true).and_then(|p| p.position_px), None, "no positions on Wayland");
    }

    fn info(inner: Rect, maximized: bool) -> ViewportInfo {
        ViewportInfo {
            inner_rect: Some(inner),
            outer_rect: Some(Rect::from_min_max(inner.min - vec2(0.0, 30.0), inner.max)),
            maximized: Some(maximized),
            fullscreen: Some(false),
            minimized: Some(false),
            native_pixels_per_point: Some(1.25),
            ..Default::default()
        }
    }

    #[test]
    fn the_tracker_saves_the_last_normal_size_and_whether_it_was_maximized() {
        let mut tracker = Tracker::default();
        assert_eq!(tracker.placement(), None, "nothing reported yet");
        tracker.observe(&info(Rect::from_min_size(pos2(100.0, 130.0), vec2(1000.0, 600.0)), false), 1.0);
        // Maximized: the normal size stays the one before.
        tracker.observe(&info(Rect::from_min_size(pos2(0.0, 30.0), vec2(1536.0, 789.0)), true), 1.0);
        let saved = tracker.placement().expect("a placement");
        assert_eq!(saved.normal.size, [1000.0, 600.0]);
        assert_eq!(saved.position_px, Some([125, 125]), "the outer corner in pixels at 125 %");
        assert!(saved.maximized);
        // Restored at 150 % interface zoom: sizes are saved at zoom 1.
        tracker.observe(&info(Rect::from_min_size(pos2(100.0, 130.0), vec2(600.0, 400.0)), false), 1.5);
        let saved = tracker.placement().expect("a placement");
        assert_eq!(saved.normal.size, [900.0, 600.0]);
        assert!(!saved.maximized);
        // Minimized reports change nothing.
        let mut minimized = info(Rect::from_min_size(pos2(0.0, 0.0), vec2(1.0, 1.0)), false);
        minimized.minimized = Some(true);
        tracker.observe(&minimized, 1.0);
        assert_eq!(tracker.placement().map(|p| p.normal.size), Some([900.0, 600.0]));
    }
}
