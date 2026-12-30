//! How the main window opens on its first launch.
//!
//! Testers on Windows laptops (a usable area of about 1456 × 819 points) found that TuraPPT did not
//! use the whole screen: with nothing saved the window opened at its 1440 × 900 default size, as a
//! floating window that could be taller than the screen. PowerPoint opens maximized on its first
//! launch, filling the work area (the screen less the taskbar) exactly; so does TuraPPT now, on
//! Windows, Linux and the BSDs. macOS keeps a window: there the system sizes a new window inside the
//! screen's visible frame and "maximize" means full screen, which is not what a first launch wants.
//!
//! A saved placement is restored as it was (maximized or not); one that no longer fits its monitor
//! is maximized on the first frame by `craft::ui::shell::embed::before_ui`. The size a maximized
//! first window restores to (`main`'s `Defaults`) is 1280 × 720, which with a title bar still fits
//! such a laptop's work area; it used to be 1440 × 900, taller than the screen.

use craft::behavior::placement::Placement;

/// Whether the main window opens maximized: on the first launch (nothing saved, or nothing usable)
/// everywhere but macOS, else as the saved placement says.
pub fn opens_maximized(saved: Option<&Placement>, mac: bool) -> bool {
    match saved.and_then(Placement::repaired) {
        Some(placement) => placement.maximized,
        None => !mac,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_launch_opens_maximized_except_on_macos() {
        assert!(opens_maximized(None, false), "Windows and Linux fill the work area on the first launch");
        assert!(!opens_maximized(None, true), "macOS opens a window inside the visible frame");
    }

    #[test]
    fn a_saved_placement_is_restored_as_it_was() {
        let mut saved = Placement::new([1000.0, 700.0], 1.25);
        assert!(!opens_maximized(Some(&saved), false), "a window the user restored stays a window");
        saved.maximized = true;
        assert!(opens_maximized(Some(&saved), false));
        assert!(opens_maximized(Some(&saved), true));
        // A record whose size is no size counts as nothing saved.
        let broken = Placement::new([f32::NAN, 700.0], 1.0);
        assert!(opens_maximized(Some(&broken), false));
    }
}
