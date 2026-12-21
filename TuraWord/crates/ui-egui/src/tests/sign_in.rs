//! The desktop app's sign-in gate ([`crate::sign_in_gate`]): the editor works only for an account
//! the server lets use TuraWord, 7 days offline after the last check, and a refusal while open
//! keeps every document.

use super::*;
use egui::accesskit::Role;
use turaword_account::{MemoryVault, SessionRecord, Vault as _};
use turaword_engine::account;

type H = egui_kittest::Harness<'static, WordApp>;

const EMAIL: &str = "ada@example.com";
const PASSWORD: &str = "correct horse";

/// A fake server with Ada's account, this thread's own vault, and a window with the gate on.
fn gated() -> (turaword_account::fake::FakeApi, Arc<MemoryVault>, H) {
    let (api, vault) = server_and_vault();
    (api, vault, harness(app().require_sign_in()))
}

fn server_and_vault() -> (turaword_account::fake::FakeApi, Arc<MemoryVault>) {
    let api = fake_account_server();
    api.add_user(EMAIL, PASSWORD, "Ada Lovelace", false);
    let vault = Arc::new(MemoryVault::new());
    account::set_vault(vault.clone());
    (api, vault)
}

/// As [`gated`], with a session kept from an earlier run that the server confirmed `ago` before
/// now; `down`: the server can't be reached.
fn gated_with_session(ago: chrono::TimeDelta, down: bool) -> (turaword_account::fake::FakeApi, Arc<MemoryVault>, H) {
    let (api, vault) = server_and_vault();
    let a = app().require_sign_in();
    let at = account::server(&a.session).unwrap();
    let (token, user) = turaword_account::Api::login(&api, EMAIL, PASSWORD).unwrap();
    let now = chrono::DateTime::from_timestamp(i64::try_from(turaword_engine::cmd::now_unix()).unwrap(), 0).unwrap();
    vault.put(&at, &SessionRecord::verified(token, &user, now - ago)).unwrap();
    api.set_down(down);
    (api, vault, harness(a))
}

fn server(h: &H) -> String {
    account::server(&h.state().session).unwrap()
}

fn body(h: &H) -> String {
    h.state().session.doc.plain_text(turaword_doc::StoryRef::Body)
}

fn type_into(h: &mut H, field: &str, text: &str) {
    h.get_by_label(field).click();
    h.run_steps(2);
    h.event(egui::Event::Text(text.into()));
    h.step();
}

fn locked(h: &egui_kittest::Harness<'_, WordApp>) -> bool {
    h.state().dialog_host.open_dialogs().iter().any(|d| d.key.as_deref() == Some(crate::sign_in_gate::LOCKED_DIALOG))
}

fn status_text(h: &H) -> String {
    h.state().status.as_ref().map(|s| s.text.clone()).unwrap_or_default()
}

#[test]
fn the_editor_waits_behind_the_sign_in_screen_until_the_account_may_use_it() {
    let (_api, _vault, mut h) = gated();
    h.run_steps(3);
    assert!(h.state().sign_in_gate_closed());
    assert!(h.query_by_role_and_label(Role::PasswordInput, "Password:").is_some(), "the sign-in screen's password field");
    for button in ["Sign in", "Create an account", "Quit", "Change server…"] {
        assert!(h.query_by_role_and_label(Role::Button, button).is_some(), "no {button} button");
    }
    // Nothing edits the document behind it, from any route.
    assert!(h.state_mut().run("text.insert", json!({"text": "x"})).is_err());
    assert!(h.state_mut().execute("text.insert", json!({"text": "x"})).is_err());
    assert_eq!(body(&h), "");
    // The account's own commands still run.
    assert!(h.state_mut().execute("account.status", json!({})).is_ok());

    type_into(&mut h, "Email:", EMAIL);
    type_into(&mut h, "Password:", PASSWORD);
    h.get_by_role_and_label(Role::Button, "Sign in").click();
    assert!(step_until(&mut h, |h| !h.state().sign_in_gate_closed()), "signing in opens the editor");
    h.state_mut().run("text.insert", json!({"text": "Hello"})).unwrap();
    assert_eq!(body(&h), "Hello");
    account::set_api(None);
    account::reset();
}

#[test]
fn a_wrong_password_or_an_account_without_turaword_is_told_on_the_screen() {
    let (api, _vault, mut h) = gated();
    h.run_steps(2);
    type_into(&mut h, "Email:", EMAIL);
    type_into(&mut h, "Password:", "not the password");
    h.get_by_role_and_label(Role::Button, "Sign in").click();
    assert!(step_until(&mut h, |h| h.query_by_label_contains("email or password is wrong").is_some()), "the wrong password is said");
    assert!(h.state().sign_in_gate_closed());

    api.set_apps(EMAIL, &["turappt"]);
    type_into(&mut h, "Password:", PASSWORD);
    h.get_by_role_and_label(Role::Button, "Sign in").click();
    assert!(step_until(&mut h, |h| h.query_by_label_contains("can't use TuraWord").is_some()), "no access is said");
    assert!(h.state().sign_in_gate_closed());
    account::set_api(None);
    account::reset();
}

#[test]
fn offline_a_recent_check_opens_the_editor_with_a_notice() {
    let (_api, _vault, mut h) = gated_with_session(chrono::TimeDelta::days(2), true);
    assert!(step_until(&mut h, |h| !h.state().sign_in_gate_closed()), "the editor opens offline");
    h.run_steps(2);
    let status = status_text(&h);
    assert!(status.contains(EMAIL) && status.contains("Offline"), "the offline notice: {status:?}");
    assert!(status.contains('5'), "five days left: {status:?}");
    account::set_api(None);
    account::reset();
}

#[test]
fn offline_after_seven_days_the_sign_in_screen_stays() {
    let (_api, _vault, mut h) = gated_with_session(chrono::TimeDelta::days(8), true);
    assert!(step_until(&mut h, |h| h.query_by_label_contains("more than 7 days ago").is_some()), "the reason shows");
    assert!(h.state().sign_in_gate_closed());
    assert!(h.state_mut().run("text.insert", json!({"text": "x"})).is_err());
    account::set_api(None);
    account::reset();
}

#[test]
fn a_refusal_while_open_keeps_the_work_and_offers_save_all_and_quit() {
    let (api, _vault, mut h) = gated_with_session(chrono::TimeDelta::hours(1), false);
    assert!(step_until(&mut h, |h| !h.state().sign_in_gate_closed()));
    h.state_mut().run("text.insert", json!({"text": "Draft"})).unwrap();
    assert!(h.state().session.dirty);

    // An administrator takes TuraWord away; the next check finds it.
    api.set_apps(EMAIL, &["turappt"]);
    account::recheck(&server(&h));
    assert!(step_until(&mut h, locked), "the Save all and quit dialog opens");
    assert!(h.query_by_role_and_label(Role::Button, "Save all and quit").is_some());
    // Nothing was discarded, and nothing more can be typed.
    assert_eq!(body(&h), "Draft");
    assert!(h.state().session.dirty);
    assert!(!h.state().sign_in_gate_closed(), "the document stays on screen");
    assert!(h.state_mut().run("text.insert", json!({"text": " more"})).is_err());
    assert_eq!(body(&h), "Draft");
    // Saving and quitting still run: Quit asks about the unsaved document instead of quitting.
    h.state_mut().run("ui.quit", json!({})).unwrap();
    assert!(!h.state().quit_requested, "quit waits for the Save Changes answer");
    assert!(h.state().closing.is_some());
    account::set_api(None);
    account::reset();
}

#[test]
fn signing_out_asks_about_unsaved_work_then_returns_to_the_sign_in_screen() {
    let (_api, vault, mut h) = gated_with_session(chrono::TimeDelta::hours(1), false);
    assert!(step_until(&mut h, |h| !h.state().sign_in_gate_closed()));
    h.state_mut().run("text.insert", json!({"text": "Draft"})).unwrap();
    let r = h.state_mut().run("account.signOut", json!({})).unwrap();
    assert_eq!(r["pending"], "saveChanges", "{r}");
    h.run_steps(2);
    assert!(!h.state().sign_in_gate_closed() && account::user(&server(&h)).is_some(), "still signed in while it asks");
    // Don't Save: the document goes, and the sign-in screen comes back.
    h.state_mut().answer_save_changes(craft::quit::CloseAnswer::DontSave).unwrap();
    assert!(step_until(&mut h, |h| h.state().sign_in_gate_closed()), "back to the sign-in screen");
    assert!(vault.is_empty());
    assert_eq!(body(&h), "");
    account::set_api(None);
    account::reset();
}
