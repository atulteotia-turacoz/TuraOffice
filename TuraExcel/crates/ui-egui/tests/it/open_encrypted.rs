//! Opening a password-protected workbook asks for its password (#11).

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable as _;
use serde_json::json;
use turaexcel_engine::{Session, core::CellRef, core::Value};
use turaexcel_ui_egui::{Inbox, Services, SheetApp};

const PW: &str = "synthetic-pw-8842";

fn harness(services: Services) -> egui_kittest::Harness<'static, SheetApp> {
    crate::support::services_harness(services, 4)
}

/// A workbook with 42 in A1, saved as `.xlsx` and encrypted with `PW`.
fn encrypted_bytes() -> Vec<u8> {
    let mut s = Session::new();
    s.new_workbook();
    s.run("cell.set", json!({"cell": "A1", "input": "42"})).unwrap();
    let xlsx = turaexcel_engine::io::save_bytes(&s.active().unwrap().wb, "book.xlsx").unwrap();
    turaexcel_xlsx::testing::encrypt_workbook(&xlsx, PW)
}

/// `encrypted_bytes()` written to `Secret.xlsx` in a fresh temp dir named after `tag`.
fn encrypted_file(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("turaexcel-encrypted-ui-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Secret.xlsx");
    std::fs::write(&path, encrypted_bytes()).unwrap();
    path
}

fn dialog(h: &egui_kittest::Harness<'static, SheetApp>) -> Option<String> {
    h.state().dialog.as_ref().map(|d| d.name().to_string())
}

fn a1(h: &egui_kittest::Harness<'static, SheetApp>) -> Value {
    h.state().session.active().unwrap().wb.active().unwrap().value(CellRef::parse("A1").unwrap())
}

#[test]
fn opening_an_encrypted_file_asks_for_its_password() {
    let path = encrypted_file("desktop");
    let p = path.to_string_lossy().to_string();
    let mut h = harness(Services::default());
    h.state_mut().open_path(&p);
    h.run_steps(3);
    assert_eq!(dialog(&h).as_deref(), Some("openPassword"));
    assert!(h.state().message.is_none(), "no error box: the dialog asks instead");
    assert!(h.query_by_role(Role::PasswordInput).is_some(), "the password is masked");

    // A wrong password says so, clears the field, and keeps the dialog and its file.
    h.get_by_role(Role::PasswordInput).click();
    h.run_steps(2);
    h.input_mut().events.push(egui::Event::Text("wrong-guess".into()));
    h.run_steps(2);
    h.get_by_label("   OK   ").click();
    h.run_steps(3);
    let msg = h.state().message.as_ref().map(|(_, m)| m.clone()).unwrap_or_default();
    assert!(msg.contains(turaexcel_engine::io::WRONG_PASSWORD), "{msg}");
    assert!(!msg.contains("wrong-guess"), "the password is never quoted: {msg}");
    assert_eq!(dialog(&h).as_deref(), Some("openPassword"));
    assert_eq!(h.state().dialog.as_ref().and_then(|d| d.values.get("password")), Some(&json!("")));
    assert_eq!(h.state().dialog.as_ref().and_then(|d| d.values.get("path")), Some(&json!(p)));
    h.state_mut().message = None;

    // The right one opens the workbook: its file kept (Save encrypts it again with the same
    // password), in Recent, with the notice.
    h.state_mut().dialog.as_mut().unwrap().values.insert("password".into(), json!(PW));
    h.get_by_label("   OK   ").click();
    h.run_steps(3);
    assert_eq!(dialog(&h), None);
    assert_eq!(a1(&h), Value::Number(42.0));
    assert_eq!(h.state().session.active().unwrap().path.as_deref(), Some(p.as_str()));
    assert!(h.state().session.active().unwrap().open_password.is_some());
    assert_eq!(h.state().ui.recent.first(), Some(&p));
    assert!(h.state().notice.as_ref().is_some_and(|n| n.text.contains("password-protected")));
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn cancel_leaves_nothing_open() {
    let path = encrypted_file("cancel");
    let mut h = harness(Services::default());
    let before = h.state().session.documents().len();
    h.state_mut().open_path(&path.to_string_lossy());
    h.run_steps(3);
    assert_eq!(dialog(&h).as_deref(), Some("openPassword"));
    h.get_by_label(" Cancel ").click();
    h.run_steps(3);
    assert_eq!(dialog(&h), None);
    assert_eq!(h.state().session.documents().len(), before);
    assert!(h.state().message.is_none());
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn a_file_picked_on_the_web_asks_for_its_password_too() {
    let inbox: Inbox = Default::default();
    let mut h = harness(Services { inbox: Some(inbox.clone()), ..Default::default() });
    inbox.lock().unwrap().push(("Secret.xlsx".into(), encrypted_bytes()));
    h.run_steps(3);
    assert_eq!(dialog(&h).as_deref(), Some("openPassword"));
    assert!(h.state().dialog.as_ref().is_some_and(|d| d.values.contains_key("base64")));
    h.state_mut().dialog.as_mut().unwrap().values.insert("password".into(), json!(PW));
    h.get_by_label("   OK   ").click();
    h.run_steps(3);
    assert_eq!(dialog(&h), None);
    assert_eq!(a1(&h), Value::Number(42.0));
    assert_eq!(h.state().session.active().unwrap().path, None);
}

#[test]
fn password_protected_open_shows_the_google_sheets_fallback_advisory() {
    let mut session = Session::new();
    session.new_workbook();
    session.run("cell.set", json!({"cell": "A1", "input": r#"=IFERROR(__xludf.DUMMYFUNCTION("QUERY(B1)"),42)"#})).unwrap();
    let plain = turaexcel_xlsx::write_xlsx(&session.active().unwrap().wb).unwrap();
    let encrypted = turaexcel_xlsx::testing::encrypt_workbook(&plain, PW);
    let inbox: Inbox = Default::default();
    let mut h = harness(Services { inbox: Some(inbox.clone()), ..Default::default() });
    inbox.lock().unwrap().push(("Encrypted export.xlsx".into(), encrypted));
    h.run_steps(3);
    assert_eq!(dialog(&h).as_deref(), Some("openPassword"));
    h.state_mut().dialog.as_mut().unwrap().values.insert("password".into(), json!(PW));
    h.get_by_label("   OK   ").click();
    h.run_steps(3);
    assert_eq!(dialog(&h), None);
    assert_eq!(a1(&h), Value::Number(42.0));
    let notice = h.state().notice.as_ref().expect("open notices").text.as_str();
    assert!(notice.contains("password-protected"), "{notice}");
    assert!(notice.contains("may keep returning saved fallback values"), "{notice}");
    assert!(notice.contains("Unsupported functions include QUERY."), "{notice}");
}

#[test]
fn an_untouched_password_field_is_incorrect_not_required() {
    let path = encrypted_file("untouched");
    let mut h = harness(Services::default());
    h.state_mut().open_path(&path.to_string_lossy());
    h.run_steps(3);
    h.get_by_label("   OK   ").click();
    h.run_steps(3);
    let msg = h.state().message.as_ref().map(|(_, m)| m.clone()).unwrap_or_default();
    assert!(msg.contains(turaexcel_engine::io::WRONG_PASSWORD), "{msg}");
    assert_eq!(dialog(&h).as_deref(), Some("openPassword"));
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn the_backstage_closes_once_the_password_opens_the_workbook() {
    let path = encrypted_file("backstage");
    let mut h = harness(Services::default());
    h.state_mut().backstage = Some(turaexcel_ui_egui::backstage::Backstage::new(turaexcel_ui_egui::backstage::Page::Open));
    h.state_mut().open_path(&path.to_string_lossy());
    h.run_steps(3);
    h.state_mut().dialog.as_mut().unwrap().values.insert("password".into(), json!(PW));
    h.get_by_label("   OK   ").click();
    h.run_steps(3);
    assert_eq!(a1(&h), Value::Number(42.0));
    assert!(h.state().backstage.is_none(), "the opened workbook shows, not the Backstage");
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn app_open_over_the_control_channel_never_opens_a_dialog() {
    use turaexcel_ui_egui::control::{Outcome, handle};
    let path = encrypted_file("control");
    let p = path.to_string_lossy().to_string();
    let mut h = harness(Services::default());
    let ctx = h.ctx.clone();
    let reply = |o: Outcome| match o {
        Outcome::Done(v) => v,
        Outcome::Screenshot { .. } => json!(null),
    };
    let r = reply(handle(h.state_mut(), &ctx, "app.open", &json!({"path": p})));
    assert_eq!(r["ok"], json!(false), "{r}");
    assert!(r["error"].as_str().unwrap_or_default().contains(turaexcel_engine::io::PASSWORD_REQUIRED), "{r}");
    assert_eq!(dialog(&h), None, "programmatic calls never open dialogs");
    let r = reply(handle(h.state_mut(), &ctx, "app.open", &json!({"path": p, "password": PW})));
    assert_eq!(r["ok"], json!(true), "{r}");
    assert_eq!(r["result"]["title"], json!("Secret.xlsx"));
    assert_eq!(a1(&h), Value::Number(42.0));
    assert_eq!(h.state().ui.recent.first(), Some(&p));
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

/// File › Info › Encrypt with Password: the dialog sets the password to open, and a mismatched
/// confirmation is refused.
#[test]
fn the_encrypt_dialog_sets_the_password_to_open() {
    let mut h = harness(Services::default());
    h.state_mut().run_or_alert("file.new", json!({}));
    h.state_mut().open_dialog("encryptPassword", json!({}));
    h.run_steps(3);
    assert_eq!(dialog(&h).as_deref(), Some("encryptPassword"));
    let values = &mut h.state_mut().dialog.as_mut().unwrap().values;
    values.insert("password".into(), json!(PW));
    values.insert("confirmPassword".into(), json!("typo"));
    h.get_by_label("   OK   ").click();
    h.run_steps(3);
    assert!(h.state().session.active().unwrap().open_password.is_none(), "mismatched passwords are refused");
    h.state_mut().message = None;
    h.state_mut().open_dialog("encryptPassword", json!({}));
    h.run_steps(3);
    let values = &mut h.state_mut().dialog.as_mut().unwrap().values;
    values.insert("password".into(), json!(PW));
    values.insert("confirmPassword".into(), json!(PW));
    h.get_by_label("   OK   ").click();
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().open_password.as_ref().map(|p| p.get().to_string()).as_deref(), Some(PW));
}

/// File › New › From template… makes an unsaved workbook from the picked template.
#[test]
fn a_new_workbook_from_a_picked_template() {
    let dir = std::env::temp_dir().join(format!("turaexcel-template-ui-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Budget.xltx");
    let mut s = Session::new();
    s.new_workbook();
    s.run("cell.set", json!({"cell": "A1", "input": "42"})).unwrap();
    std::fs::write(&path, turaexcel_engine::io::save_bytes(&s.active().unwrap().wb, "Budget.xltx").unwrap()).unwrap();
    let picked = path.to_string_lossy().to_string();
    let mut h = harness(Services { pick_open: Some(Box::new(move || Some(picked.clone()))), ..Default::default() });
    h.state_mut().run("ui.backstage", json!({"page": "new"})).unwrap();
    h.run_steps(3);
    h.get_by_label("From template…").click();
    h.run_steps(3);
    let d = h.state().session.active().unwrap();
    assert_eq!((d.display_title(), d.path.clone()), ("Budget1".to_string(), None));
    assert_eq!(a1(&h), Value::Number(42.0));
    std::fs::remove_dir_all(dir).unwrap();
}
