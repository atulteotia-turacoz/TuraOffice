//! File › New's Organisation section against the in-memory template library: the templates show
//! with the client filter, a click starts a new document from one, and a template manager gets
//! Publish to organisation templates on Save As. Templates are synthetic ("Example Pharma").

use super::*;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use turaword_account::Api as _;
use turaword_account::fake::FakeApi;
use turaword_account::fake_templates::FakeTemplates;

const WRITER: &str = "writer@example.com";
const MANAGER: &str = "manager@example.com";

fn library() -> (FakeApi, FakeTemplates) {
    let api = FakeApi::new();
    for email in [WRITER, MANAGER] {
        api.add_user(email, "correct horse", "Someone", false);
        api.set_apps(email, &["turaword"]);
    }
    let lib = FakeTemplates::new(api.clone());
    lib.add_manager(MANAGER);
    let mut t = Session::new(turaword_doc::Document::from_text("Example Pharma report body"));
    t.doc.core.title = "Example Pharma report".into();
    let bytes = turaword_engine::io::save_bytes("Report.dotx", &t.doc).unwrap();
    let png = {
        let img = image::RgbaImage::from_pixel(3, 4, image::Rgba([30, 90, 120, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::from(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    };
    lib.add("turaword", "Example Pharma report", "Example Pharma", "Report.dotx", &bytes, Some(&png));
    lib.add("turaword", "Meeting minutes", "Other Client", "Minutes.dotx", &bytes, None);
    (api, lib)
}

fn app_as(api: &FakeApi, lib: &FakeTemplates, email: &str) -> WordApp {
    let token = api.login(email, "correct horse").unwrap().0;
    let lib = lib.clone();
    let mut a = app();
    turaword_engine::server_docs::set_transport(&mut a.session, Some(Arc::new(move || Box::new(lib.transport(Some(token.clone()))))));
    a
}

#[test]
fn new_lists_the_organisation_s_templates_and_opens_one() {
    let (api, lib) = library();
    let mut a = app_as(&api, &lib, WRITER);
    a.run("ui.backstage", json!({"value": true, "page": "new"})).unwrap();
    let mut h = crate::test_harness::builder().with_size(egui::vec2(1440.0, 1400.0)).build_eframe(|_| a);
    assert!(step_until(&mut h, |h| h.query_by_label("Example Pharma report").is_some()), "the library's templates show");
    assert!(h.query_by_label("Organisation").is_some());
    assert!(h.query_by_label("Meeting minutes").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Template builder…").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Publish to organisation templates…").is_none(), "not for a writer");
    h.get_by_label("Example Pharma report").click();
    assert!(step_until(&mut h, |h| !h.state().ui.backstage), "File closes once the document opens");
    let a = h.state();
    assert_eq!(a.session.path, None);
    assert!(a.session.doc.plain_text(turaword_doc::StoryRef::Body).contains("Example Pharma report body"));
    assert!(a.session.doc.settings.attached_template.is_some());
}

#[test]
fn a_template_manager_can_publish_from_save_as() {
    let (api, lib) = library();
    let mut a = app_as(&api, &lib, MANAGER);
    a.run("file.orgTemplates", json!({})).unwrap();
    a.run("ui.backstage", json!({"value": true, "page": "saveAs"})).unwrap();
    let mut h = crate::test_harness::builder().with_size(egui::vec2(1440.0, 1000.0)).build_eframe(|_| a);
    assert!(step_until(&mut h, |h| h.query_by_role_and_label(Role::Button, "Publish to organisation templates…").is_some()));
}
