//! File › New › Organisation templates in the window, against the in-memory template library with
//! requests finishing before `run` returns.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use turappt_account::docs::Transport;
use turappt_account::fake_templates::FakeTemplates;
use turappt_engine::Session;

use crate::{Services, SlideApp};

fn template() -> Vec<u8> {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"title": "Agenda"})).unwrap();
    turappt_engine::cmd::file::save_bytes(&s.active().unwrap().doc, "potx").unwrap()
}

fn window(fake: &FakeTemplates) -> Harness<'static, SlideApp> {
    let mut h = crate::test_harness::harness_with(
        Session::with_new(),
        Services::default(),
        Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).with_step_dt(1.0 / 60.0),
        |_| {},
    );
    let app = h.state_mut();
    // The window would move requests off its thread on its first frame.
    app.org_templates_background = true;
    app.session.org_templates.set_background(None);
    let f = fake.clone();
    app.session.org_templates.set_transport(Some(Arc::new(move || Arc::new(f.clone()) as Arc<dyn Transport>)));
    h.run_steps(3);
    h
}

#[test]
fn the_new_page_lists_organisation_templates_by_client_and_opens_one_untitled() {
    let fake = FakeTemplates::new();
    fake.add("Quarterly review", "Example Pharma", "Quarterly review.potx", &template(), None);
    fake.add("Launch plan", "Sample Health", "Launch plan.potx", &template(), None);
    let mut h = window(&fake);
    h.state_mut().run("app.backstage", json!({"page": "new"})).unwrap();
    h.run_steps(6);
    assert!(h.query_by_label("Organisation templates").is_some());
    assert!(h.query_all_by_label_contains("Example Pharma").next().is_some());
    assert!(h.query_all_by_label_contains("Sample Health").next().is_some());
    assert!(h.query_by_label("Template Builder…").is_some());
    let before = h.state().session.documents().len();
    h.get_by_label("Quarterly review").click();
    h.run_steps(4);
    let app = h.state();
    assert_eq!(app.session.documents().len(), before + 1);
    let doc = app.session.active().unwrap();
    assert_eq!((doc.path.as_deref(), doc.doc.slides.len()), (None, 2));
    assert!(app.backstage.is_none(), "the File view closes on opening");
    assert_eq!(fake.downloads(), 1);
}

#[test]
fn the_template_builder_makes_a_template_presentation() {
    let fake = FakeTemplates::new();
    let mut h = window(&fake);
    h.state_mut().open_dialog("templateBuilder", json!({}));
    h.run_steps(6);
    assert!(h.query_all_by_label_contains("Template Builder").next().is_some());
    assert!(h.state().dialogs.template_fields.is_some(), "the preview follows the values");
}
