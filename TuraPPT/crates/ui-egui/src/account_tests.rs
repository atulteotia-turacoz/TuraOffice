//! The account in the window: Sign in in the title bar while signed out, the initials once signed
//! in, File › Account's Invites and users for administrators only and its role picker for
//! superadmins only. Each test has an account of its own on its thread, against a fake server.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;

use egui::accesskit::Role as AccessRole;
use egui_kittest::kittest::{NodeT as _, Queryable};
use egui_kittest::{Harness, Node};
use serde_json::json;
use turappt_account::Role;
use turappt_account::fake::FakeApi;
use turappt_engine::{Session, account};

use crate::account_ui::TitleAccount;
use crate::{Services, SlideApp};

/// A window whose account talks to `api`, with requests finishing before `run` returns.
fn window(api: &FakeApi) -> Harness<'static, SlideApp> {
    account::isolate_this_thread();
    let a = api.clone();
    account::set_api(Some(Arc::new(move |_: &str| Box::new(a.clone()) as Box<dyn turappt_account::Api>)));
    account::set_vault(Arc::new(turappt_account::MemoryVault::new()));
    account::reset();
    let mut h = crate::test_harness::harness(Session::with_new(), Services::default());
    // The window would move requests to a thread on its first frame.
    h.state_mut().account.background = true;
    account::set_background(None);
    h.state_mut().session.prefs.account_server = turappt_account::DEFAULT_SERVER.into();
    h.run_steps(2);
    h
}

/// The title bar's items, not the File view's.
fn in_title_bar(node: &Node<'_>) -> bool {
    node.accesskit_node().bounding_box().is_some_and(|bounds| bounds.y1 <= 44.0)
}

fn title_bar_has(h: &Harness<'_, SlideApp>, label: &str) -> bool {
    h.query_all_by(|node| node.label().is_some_and(|l| l == label)).any(|node| in_title_bar(&node))
}

fn sign_in(h: &mut Harness<'_, SlideApp>, email: &str, password: &str) {
    h.state_mut().run("account.signIn", json!({"email": email, "password": password})).unwrap();
    h.run_steps(3);
}

fn account_page(h: &mut Harness<'_, SlideApp>) {
    h.state_mut().run("app.backstage", json!({"page": "account"})).unwrap();
    // The page asks for the invites, then the users, a frame each.
    h.run_steps(6);
}

fn page_has(h: &Harness<'_, SlideApp>, label: &str) -> bool {
    h.get_by_role_and_label(AccessRole::Group, "File view").query_all_by_label_contains(label).next().is_some()
}

#[test]
fn the_title_bar_offers_sign_in_while_signed_out() {
    let api = FakeApi::new();
    let mut h = window(&api);
    assert!(title_bar_has(&h, "Sign in"), "Sign in is in the title bar");
    // It opens File › Account, where the form signs in.
    let button = h.query_all_by(|node| node.label().is_some_and(|l| l == "Sign in")).find(in_title_bar).unwrap();
    button.click();
    h.run_steps(3);
    assert_eq!(h.state().backstage.as_ref().map(|b| b.page), Some(crate::backstage::Page::Account));
    assert!(page_has(&h, "TuraPPT works fully without an account"));
}

#[test]
fn signing_in_shows_the_accounts_initials() {
    let api = FakeApi::new();
    api.add_user("ada@example.com", "correct horse", "Ada Lovelace", false);
    let mut h = window(&api);
    sign_in(&mut h, "ada@example.com", "correct horse");
    assert!(!title_bar_has(&h, "Sign in"), "Sign in gives way to the account");
    assert!(title_bar_has(&h, "Ada Lovelace"), "the account's button is named by the account");
    match TitleAccount::of(h.state()) {
        TitleAccount::SignedIn { initials, role, .. } => {
            assert_eq!(initials, "AL");
            assert_eq!(role, Role::User);
        }
        _ => panic!("signed in"),
    }
    assert!(h.state().status.as_ref().is_some_and(|(m, _)| m.contains("Signed in as Ada Lovelace")));
    // Signing out brings Sign in back; the presentation is as it was.
    h.state_mut().run("account.signOut", json!({})).unwrap();
    h.run_steps(3);
    assert!(title_bar_has(&h, "Sign in"));
    assert_eq!(h.state().session.documents().len(), 1);
}

#[test]
fn invites_and_users_show_for_administrators_only() {
    let api = FakeApi::new();
    api.add_user("user@example.com", "user password", "Una User", false);
    api.add_user("admin@example.com", "admin password", "Adam Admin", true);
    let mut h = window(&api);
    sign_in(&mut h, "user@example.com", "user password");
    account_page(&mut h);
    assert!(page_has(&h, "Role: User"));
    assert!(!page_has(&h, "Invites and users"), "a regular user doesn't see the section");

    h.state_mut().run("account.signOut", json!({})).unwrap();
    sign_in(&mut h, "admin@example.com", "admin password");
    account_page(&mut h);
    assert!(page_has(&h, "Role: Administrator"));
    assert!(page_has(&h, "Invites and users"));
    assert!(page_has(&h, "Una User (user@example.com)"), "the users are listed");
    // Each account has its app boxes; an admin has no role picker.
    let view = h.get_by_role_and_label(AccessRole::Group, "File view");
    assert!(view.query_all_by_role_and_label(AccessRole::CheckBox, "TuraPPT").count() >= 2);
    assert_eq!(
        view.query_all_by_role(AccessRole::ComboBox).filter(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with("Role of"))).count(),
        0
    );
}

#[test]
fn only_a_superadmin_gets_the_role_picker() {
    let api = FakeApi::new();
    api.add_user_as("root@example.com", "root password", "Ruth Root", Role::Superadmin, &["turaword", "turappt"]);
    api.add_user("bob@example.com", "bob password", "Bob Builder", false);
    let mut h = window(&api);
    sign_in(&mut h, "root@example.com", "root password");
    account_page(&mut h);
    assert!(page_has(&h, "Role: Superadmin"));
    let view = h.get_by_role_and_label(AccessRole::Group, "File view");
    let pickers: Vec<String> = view
        .query_all_by_role(AccessRole::ComboBox)
        .filter_map(|n| n.accesskit_node().label().map(|l| l.to_string()))
        .filter(|l| l.starts_with("Role of"))
        .collect();
    assert!(pickers.iter().any(|l| l == "Role of Bob Builder"), "{pickers:?}");
    assert!(pickers.iter().any(|l| l == "Role of Ruth Root"), "{pickers:?}");
}

#[test]
fn a_policy_that_turns_accounts_off_hides_sign_in() {
    let api = FakeApi::new();
    let mut h = window(&api);
    let policy =
        crate::policy::Policy::parse(r#"{"disable": ["account.*"]}"#, Path::new("/org"), &|_| Err("no file".into()), &|_| Err("no folder".into()));
    h.state_mut().set_policy(policy);
    h.run_steps(2);
    assert!(!title_bar_has(&h, "Sign in"));
    assert!(h.state_mut().run("account.signIn", json!({"email": "a@b.c", "password": "long enough"})).is_err());
}
