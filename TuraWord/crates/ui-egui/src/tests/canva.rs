//! Insert › Canva against the in-memory Canva API of the server: the notice comes first, Connect
//! to Canva queues Canva's sign-in for the browser and the dialog checks back, then a design goes
//! in as a picture. No browser opens in a test: the address is only asked for.

use super::*;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use turaword_account::fake_canva::{FakeCanva, PIXEL_PNG};

fn app_with(fake: &FakeCanva) -> WordApp {
    let f = fake.clone();
    let mut a = app();
    turaword_engine::server_docs::set_transport(&mut a.session, Some(Arc::new(move || Box::new(f.clone()))));
    turaword_engine::cmd::canva::set_poll(&mut a.session, std::time::Duration::ZERO);
    a
}

#[test]
fn the_dialog_shows_the_notice_connects_and_inserts_a_design() {
    let fake = FakeCanva::new();
    fake.add_design("DAF1", "Conference poster", &[("png", vec![PIXEL_PNG.to_vec()])]);
    let mut a = app_with(&fake);
    a.run("ui.dialog", json!({"name": "canva"})).unwrap();
    let mut h = crate::test_harness::builder().with_size(egui::vec2(1440.0, 1000.0)).build_eframe(|_| a);
    assert!(step_until(&mut h, |h| h.query_by_label_contains("What is sent").is_some()), "the server's notice shows first");
    h.get_by_role_and_label(Role::Button, "I agree, continue").click();
    assert!(step_until(&mut h, |h| h.query_by_role_and_label(Role::Button, "Connect to Canva").is_some()));
    assert!(fake.consented());
    h.get_by_role_and_label(Role::Button, "Connect to Canva").click();
    assert!(step_until(&mut h, |_| fake.connect_started() == 1));
    fake.finish_connect();
    assert!(step_until(&mut h, |h| h.query_by_label("Conference poster").is_some()), "the dialog checks back and lists the designs");
    let before = h.state().session.doc.clone();
    h.get_by_label("Conference poster").click();
    h.step();
    h.get_by_role_and_label(Role::Button, "Insert as picture").click();
    assert!(step_until(&mut h, |h| h.state().session.doc != before), "the picture goes in");
    assert_eq!(fake.exported(), vec![("DAF1".to_string(), "png".to_string(), vec![1])]);
}
