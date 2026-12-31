//! The Canva pane in the window, against the in-memory Canva API of the server, with requests
//! finishing before `run` returns. No browser opens: addresses only queue in the window.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use serde_json::json;
use turappt_account::docs::Transport;
use turappt_account::fake_canva::{FakeCanva, PIXEL_PNG};
use turappt_engine::Session;

use crate::{Services, SlideApp};

fn window(fake: &FakeCanva) -> Harness<'static, SlideApp> {
    let mut h = crate::test_harness::harness_with(
        Session::with_new(),
        Services::default(),
        Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).with_step_dt(1.0 / 60.0),
        |_| {},
    );
    let app = h.state_mut();
    // The window would move requests off its thread on its first frame.
    app.canva_ui.background = true;
    app.session.canva.set_background(None);
    app.session.canva.set_poll(Duration::ZERO);
    let f = fake.clone();
    app.session.canva.set_transport(Some(Arc::new(move || Arc::new(f.clone()) as Arc<dyn Transport>)));
    h.run_steps(2);
    h
}

#[test]
fn the_pane_shows_the_notice_then_connects_then_inserts_a_design_as_a_picture() {
    let fake = FakeCanva::new();
    fake.add_design("DAF1", "Conference poster", &[("png", vec![PIXEL_PNG.to_vec()])]);
    let mut h = window(&fake);
    h.state_mut().run("view.pane", json!({"pane": "canva"})).unwrap();
    h.run_steps(3);
    h.get_by_label_contains("What is sent");
    h.get_by_label("I agree, continue").click();
    h.run_steps(3);
    assert!(fake.consented());
    h.get_by_label("Connect to Canva").click();
    h.run_steps(3);
    assert_eq!(fake.connect_started(), 1);
    assert!(h.state().canva_ui.connecting.is_some(), "the pane waits for the browser to come back");
    h.get_by_label_contains("Waiting for Canva");
    fake.finish_connect();
    h.get_by_label("Check again").click();
    h.run_steps(4);
    assert!(h.state().canva_ui.connecting.is_none());
    h.get_by_label("Conference poster");
    let shapes = |h: &Harness<'static, SlideApp>| h.state().session.active().unwrap().current_slide().unwrap().shapes.len();
    let before = shapes(&h);
    h.get_by_label("Insert as picture").click();
    h.run_steps(4);
    assert_eq!(shapes(&h), before + 1);
    assert_eq!(fake.exported(), vec![("DAF1".to_string(), "png".to_string(), vec![1])]);
}

#[test]
fn bring_back_asks_before_replacing_the_slides() {
    let fake = FakeCanva::new();
    fake.ready();
    let mut h = window(&fake);
    h.state_mut().run("view.pane", json!({"pane": "canva"})).unwrap();
    h.run_steps(3);
    h.get_by_label("Open in Canva").click();
    h.run_steps(3);
    let sent = fake.imported();
    assert_eq!(sent.len(), 1);
    let design = h.state().session.canva.opened(h.state().session.active().unwrap().uid).unwrap().id.clone();
    let mut other = Session::with_new();
    other.execute("slide.new", &json!({"title": "Edited in Canva"})).unwrap();
    fake.add_design(&design, "Edited", &[("pptx", vec![turappt_engine::cmd::file::save_bytes(&other.doc().unwrap().doc, "pptx").unwrap()])]);
    let before = h.state().session.active().unwrap().doc.slides.len();
    h.get_by_label("Bring back from Canva").click();
    h.run_steps(3);
    assert!(h.state().canva_ui.confirm.is_some());
    assert_eq!(h.state().session.active().unwrap().doc.slides.len(), before, "nothing changes before the choice");
    h.get_by_label("Replace all slides").click();
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().doc.slides.len(), 2);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(h.state().session.active().unwrap().doc.slides.len(), before);
}
