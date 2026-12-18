//! JJ3: `show.presenter` answers the setting and where presenter view appears.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::json;

use crate::Services;
use crate::test_harness::{harness, harness_with};
use craft::behavior::{Monitor, MonitorKey};
use craft::window::system::FakeSystem;
use std::sync::Arc;
use turappt_engine::Session;

#[test]
fn show_presenter_answers_on_and_window() {
    let mut h = harness(Session::with_new(), Services::default());
    let app = h.state_mut();
    let v = app.run("show.presenter", json!({"on": true})).unwrap();
    assert_eq!(v, json!({"on": true, "window": true}));
    let v = app.run("show.presenter", json!({})).unwrap();
    assert_eq!(v["on"], false, "no `on` toggles: {v}");
}

#[test]
fn presenter_view_needs_a_second_display() {
    // One display: the presenter window covered the show (or the show covered it) and the
    // hidden window stalled every frame.
    let presenter = |displays: Option<usize>, setting: bool| {
        let system = Arc::new(FakeSystem::default());
        system.set_monitors(
            (0..displays.unwrap_or(0))
                .map(|i| Monitor::new(MonitorKey::new(format!("Display {i}"), [1280, 800]), [i as i32 * 1280, 0], [1280, 800], 1.0))
                .collect(),
        );
        let mut h = harness_with(
            Session::with_new(),
            Services::default(),
            egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)),
            move |platform| platform.install.window_system = system,
        );
        h.state_mut().ui.presenter_view = setting;
        h.state_mut().start_show(0, false);
        h.run_steps(3);
        h.state().show.as_ref().map(|s| s.presenter)
    };
    assert_eq!(presenter(Some(1), true), Some(false));
    assert_eq!(presenter(Some(2), true), Some(true));
    assert_eq!(presenter(None, true), Some(true), "a host that can't count displays keeps Presenter View");
    assert_eq!(presenter(Some(2), false), Some(false), "the setting still turns it off");
}

/// Tells the app its main window's place on the desktop, as eframe reports it from the OS.
fn place_window(h: &mut egui_kittest::Harness<'_, crate::SlideApp>, at: egui::Pos2) {
    let info = h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default();
    info.inner_rect = Some(egui::Rect::from_min_size(at, egui::vec2(1200.0, 780.0)));
    info.outer_rect = Some(egui::Rect::from_min_size(at - egui::vec2(0.0, 20.0), egui::vec2(1200.0, 800.0)));
}

/// Every outer position the app sent a window over `steps` passes, by viewport.
fn moves(h: &mut egui_kittest::Harness<'_, crate::SlideApp>, steps: usize) -> Vec<(egui::ViewportId, egui::Pos2)> {
    let mut out = Vec::new();
    for _ in 0..steps {
        h.step();
        for (id, viewport) in &h.output().viewport_output {
            for command in &viewport.commands {
                if let egui::ViewportCommand::OuterPosition(at) = command {
                    out.push((*id, *at));
                }
            }
        }
    }
    out
}

#[test]
fn the_show_goes_on_the_other_display_and_the_window_comes_back_after() {
    let system = Arc::new(FakeSystem::default());
    system.set_monitors(vec![
        Monitor::new(MonitorKey::new("Built-in", [1440, 900]), [0, 0], [1440, 900], 1.0),
        Monitor::new(MonitorKey::new("Projector", [1920, 1080]), [1440, 0], [1920, 1080], 1.0),
    ]);
    let mut h = harness_with(
        Session::with_new(),
        Services::default(),
        egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)),
        move |platform| platform.install.window_system = system,
    );
    place_window(&mut h, egui::pos2(100.0, 50.0));
    h.run_steps(2);
    h.state_mut().ui.presenter_view = true;
    h.state_mut().start_show(0, false);
    let sent = moves(&mut h, 4);
    let root: Vec<_> = sent.iter().filter(|(id, _)| *id == egui::ViewportId::ROOT).map(|(_, at)| *at).collect();
    assert!(root.iter().any(|at| at.x >= 1440.0), "the main window goes to the projector before it fills it: {sent:?}");
    let show = h.state().show.as_ref().unwrap();
    assert_eq!(show.placement.screens.as_ref().map(|s| s.audience.key.name.as_str()), Some("Projector"));
    assert_eq!(show.placement.screens.as_ref().and_then(|s| s.presenter.as_ref()).map(|m| m.key.name.as_str()), Some("Built-in"));
    assert!(h.state().show_restore.is_some(), "where the window was is kept");
    assert!(
        matches!(h.state().show.as_ref().unwrap().placement.stage, crate::show::screens::Stage::Moving(_)),
        "held out of full screen while it moves"
    );
    // The OS reports the window on the projector: the show fills it.
    place_window(&mut h, egui::pos2(1800.0, 140.0));
    moves(&mut h, 2);
    assert_eq!(h.state().show.as_ref().unwrap().placement.stage, crate::show::screens::Stage::Ready);
    // Swap Displays exchanges them: the window leaves full screen, goes to the laptop and fills it.
    h.state_mut().run("show.swapDisplays", json!({})).unwrap();
    let swapped = moves(&mut h, 3);
    assert!(swapped.iter().any(|(id, at)| *id == egui::ViewportId::ROOT && at.x < 1440.0), "{swapped:?}");
    let screens = h.state().show.as_ref().unwrap().placement.screens.clone().unwrap();
    assert_eq!((screens.audience.key.name.as_str(), screens.presenter.map(|m| m.key.name)), ("Built-in", Some("Projector".into())));
    // Ending the show sends the window back.
    h.state_mut().run("show.end", json!({})).unwrap();
    let back = moves(&mut h, 3);
    assert!(back.iter().any(|(id, at)| *id == egui::ViewportId::ROOT && at.x < 1440.0), "the window comes back: {back:?}");
    assert!(h.state().show_restore.is_none());
}

#[test]
fn a_chosen_display_takes_the_show_and_one_display_moves_nothing() {
    let run = |displays: usize, chosen: &str| {
        let system = Arc::new(FakeSystem::default());
        system.set_monitors(
            (0..displays)
                .map(|i| Monitor::new(MonitorKey::new(format!("Display {i}"), [1280, 800]), [i as i32 * 1280, 0], [1280, 800], 1.0))
                .collect(),
        );
        let mut h = harness_with(
            Session::with_new(),
            Services::default(),
            egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 780.0)),
            move |platform| platform.install.window_system = system,
        );
        place_window(&mut h, egui::pos2(40.0, 10.0));
        h.run_steps(2);
        assert_eq!(h.state_mut().run("show.monitor", json!({"name": chosen})).unwrap()["name"], chosen);
        h.state_mut().ui.presenter_view = false;
        h.state_mut().start_show(0, false);
        moves(&mut h, 4)
    };
    let one = run(1, "");
    assert!(one.is_empty(), "one display: the show fills it where it is: {one:?}");
    assert!(run(2, "").is_empty(), "no Presenter View, automatic: the show stays on the window's display");
    assert!(run(2, "Display 1").iter().any(|(id, at)| *id == egui::ViewportId::ROOT && at.x >= 1280.0), "the chosen display takes the show");
}
