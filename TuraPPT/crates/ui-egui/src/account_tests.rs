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

/// A window that requires a sign-in, as the desktop app does, with nothing open yet and the sample
/// deck waiting for access.
fn gated_window(api: &FakeApi, now: i64) -> (Harness<'static, SlideApp>, Arc<std::sync::atomic::AtomicI64>) {
    account::isolate_this_thread();
    let a = api.clone();
    account::set_api(Some(Arc::new(move |_: &str| Box::new(a.clone()) as Box<dyn turappt_account::Api>)));
    account::set_vault(Arc::new(turappt_account::MemoryVault::new()));
    let clock = Arc::new(std::sync::atomic::AtomicI64::new(now));
    let read = clock.clone();
    account::set_clock(Some(Arc::new(move || read.load(std::sync::atomic::Ordering::SeqCst))));
    account::reset();
    let mut h = crate::test_harness::harness(Session::default(), Services::default());
    h.state_mut().account.background = true;
    account::set_background(None);
    h.state_mut().session.prefs.account_server = turappt_account::DEFAULT_SERVER.into();
    h.state_mut().require_sign_in();
    h.state_mut().after_access(|app| turappt_engine::sample::open_sample(&mut app.session).unwrap());
    h.run_steps(3);
    (h, clock)
}

fn shows(h: &Harness<'_, SlideApp>, label: &str) -> bool {
    h.query_all_by(|node| node.label().is_some_and(|l| l.contains(label))).next().is_some()
}

fn ribbon_shown(h: &Harness<'_, SlideApp>) -> bool {
    h.query_all_by(|node| node.label().is_some_and(|l| l == "Ribbon")).next().is_some()
}

#[test]
fn a_required_sign_in_shows_the_gate_and_nothing_else_works() {
    let api = FakeApi::new();
    let (mut h, _) = gated_window(&api, 1_800_000_000);
    assert!(h.state().gate_closed());
    assert!(shows(&h, "Sign in to use TuraPPT."), "the sign-in page is up");
    assert!(shows(&h, "Create an account"));
    assert!(shows(&h, "Account server: https://turaoffice.turacoz.com"));
    assert!(!ribbon_shown(&h), "no ribbon behind the gate");
    assert!(h.state().session.documents().is_empty(), "the sample waits for access");
    assert!(h.state_mut().run("file.new", json!({})).is_err());
    assert!(h.state_mut().run("view.sorter", json!({})).is_err());
    assert!(h.state_mut().run("app.palette", json!({})).is_err());
    h.run_steps(2);
    assert!(h.state().session.documents().is_empty());
}

#[test]
fn signing_in_at_the_gate_opens_what_waited() {
    let api = FakeApi::new();
    api.add_user("ada@example.com", "correct horse", "Ada Lovelace", false);
    let (mut h, _) = gated_window(&api, 1_800_000_000);
    h.state_mut().run("account.signIn", json!({"email": "ada@example.com", "password": "correct horse"})).unwrap();
    h.run_steps(4);
    assert!(!h.state().gate_closed());
    assert_eq!(h.state().session.documents().len(), 1, "the sample opened once access was granted");
    assert!(ribbon_shown(&h), "the editor is usable");
    assert!(h.state().offline_notice().is_none());
    h.state_mut().run("slide.new", json!({})).unwrap();
}

#[test]
fn a_refused_sign_in_keeps_the_gate_with_the_reason() {
    let api = FakeApi::new();
    api.add_user("ada@example.com", "correct horse", "Ada", false);
    api.add_user_as("w@example.com", "long enough", "Word Only", Role::User, &["turaword"]);
    let (mut h, _) = gated_window(&api, 1_800_000_000);
    assert!(h.state_mut().run("account.signIn", json!({"email": "ada@example.com", "password": "wrong one!"})).is_err());
    assert!(h.state_mut().run("account.signIn", json!({"email": "w@example.com", "password": "long enough"})).is_err());
    h.run_steps(3);
    assert!(h.state().gate_closed());
    assert!(shows(&h, "can't use TuraPPT"), "the server's reason shows on the gate");
    assert!(h.state().session.documents().is_empty());
}

#[test]
fn offline_within_seven_days_opens_with_a_notice() {
    let api = FakeApi::new();
    api.add_user("ada@example.com", "correct horse", "Ada Lovelace", false);
    let (mut h, clock) = gated_window(&api, 1_800_000_000);
    h.state_mut().run("account.signIn", json!({"email": "ada@example.com", "password": "correct horse"})).unwrap();
    h.run_steps(3);
    // The next start, two days later and offline (the memory vault is kept, as the keychain is).
    clock.fetch_add(2 * 24 * 60 * 60, std::sync::atomic::Ordering::SeqCst);
    api.set_down(true);
    account::reset();
    h.run_steps(4);
    assert!(!h.state().gate_closed(), "offline within the seven days");
    let notice = h.state().offline_notice().unwrap().to_string();
    assert_eq!(notice, "Offline — signed in as ada@example.com. Connect within 5 days to keep using TuraPPT.");
    assert!(ribbon_shown(&h));
    // Past the seven days a check shuts the gate.
    clock.fetch_add(5 * 24 * 60 * 60, std::sync::atomic::Ordering::SeqCst);
    h.state_mut().run("account.check", json!({})).unwrap();
    h.run_steps(3);
    assert!(h.state().gate_closed());
    assert!(shows(&h, "more than 7 days"));
}

#[test]
fn a_refusal_in_a_recheck_offers_save_all_and_quit_and_keeps_the_work() {
    let api = FakeApi::new();
    api.add_user("ada@example.com", "correct horse", "Ada", false);
    let (mut h, _) = gated_window(&api, 1_800_000_000);
    h.state_mut().run("account.signIn", json!({"email": "ada@example.com", "password": "correct horse"})).unwrap();
    h.run_steps(3);
    h.state_mut().run("slide.new", json!({})).unwrap();
    let slides = h.state().session.active().unwrap().doc.slides.len();
    assert!(h.state().session.active().unwrap().is_dirty());
    // An administrator takes TuraPPT away; the next check hears it.
    api.set_apps("ada@example.com", &["turaword"]);
    h.state_mut().run("account.check", json!({})).unwrap();
    h.run_steps(3);
    assert!(h.state().gate_closed());
    assert!(shows(&h, "Save all and quit"), "the window offers to save and quit");
    assert!(shows(&h, "can't use TuraPPT"));
    assert!(!ribbon_shown(&h), "editing is off");
    assert!(h.state_mut().run("slide.new", json!({})).is_err());
    let doc = h.state().session.active().unwrap();
    assert!(doc.is_dirty(), "nothing was discarded");
    assert_eq!(doc.doc.slides.len(), slides);
}

#[test]
fn signing_out_asks_about_unsaved_changes_then_returns_to_the_gate() {
    let api = FakeApi::new();
    api.add_user("ada@example.com", "correct horse", "Ada", false);
    let (mut h, _) = gated_window(&api, 1_800_000_000);
    h.state_mut().run("account.signIn", json!({"email": "ada@example.com", "password": "correct horse"})).unwrap();
    h.run_steps(3);
    h.state_mut().run("slide.new", json!({})).unwrap();
    crate::account_ui::act(h.state_mut(), crate::account_ui::TitleAction::SignOut);
    h.run_steps(3);
    // The changed presentation is asked about first: still signed in, nothing closed.
    assert!(h.state().closing_busy());
    assert!(!h.state().gate_closed());
    assert_eq!(h.state().session.documents().len(), 1);
}

#[test]
fn signing_out_with_nothing_unsaved_returns_to_the_gate() {
    let api = FakeApi::new();
    api.add_user("ada@example.com", "correct horse", "Ada", false);
    let (mut h, _) = gated_window(&api, 1_800_000_000);
    h.state_mut().run("account.signIn", json!({"email": "ada@example.com", "password": "correct horse"})).unwrap();
    h.run_steps(3);
    assert!(!h.state().session.active().unwrap().is_dirty());
    crate::account_ui::act(h.state_mut(), crate::account_ui::TitleAction::SignOut);
    h.run_steps(3);
    assert!(h.state().gate_closed());
    assert!(h.state().session.documents().is_empty());
    assert!(shows(&h, "Sign in to use TuraPPT."));
}

/// The browser version names who signed in on the website: the title bar shows them in place of
/// Sign in, and its Sign out asks the page to leave the website's session.
#[test]
fn the_browser_version_shows_the_websites_account_and_its_sign_out() {
    let mut h = window(&FakeApi::new());
    let user = crate::BrowserAccount { name: "Ada Lovelace".into(), email: "ada@example.com".into() };
    assert_eq!(user.initials(), "AL");
    h.state_mut().browser_account = Some(user);
    h.run_steps(3);
    assert!(title_bar_has(&h, "Ada Lovelace"), "the website's account isn't in the title bar");
    assert!(!title_bar_has(&h, "Sign in"));
    assert!(matches!(TitleAccount::of(h.state()), TitleAccount::Website { .. }));
    assert!(!h.state_mut().take_browser_sign_out());
    crate::account_ui::act(h.state_mut(), crate::account_ui::TitleAction::WebsiteSignOut);
    assert!(h.state_mut().take_browser_sign_out(), "Sign out didn't reach the page");
    assert!(!h.state_mut().take_browser_sign_out(), "the page signs out once");
    // Without a website account there is nothing to sign out of.
    h.state_mut().browser_account = None;
    assert!(h.state_mut().run("app.browserSignOut", json!({})).is_err());
}

/// The browser version's File › Account names who signed in on the website, with its Sign out,
/// instead of the desktop sign-in or "Accounts aren't available in the browser".
#[test]
fn the_browser_versions_account_page_shows_the_websites_account() {
    let mut h = window(&FakeApi::new());
    h.state_mut().browser_account = Some(crate::BrowserAccount { name: "Ada Lovelace".into(), email: "ada@example.com".into() });
    account_page(&mut h);
    assert!(page_has(&h, "Ada Lovelace (ada@example.com)"), "the account page doesn't name the website's account");
    assert!(!page_has(&h, "Create account"));
    // The title bar's menu is closed: the one Sign out button is the page's.
    h.get_by_role_and_label(AccessRole::Button, "Sign out").click();
    h.run_steps(3);
    assert!(h.state_mut().take_browser_sign_out(), "the page's Sign out didn't reach the page");
}

fn comment(h: &Harness<'_, SlideApp>, index: usize) -> turappt_model::Comment {
    h.state().session.active().unwrap().doc.slides[0].comments[index].clone()
}

/// Several people comment on the same file on the desktop: each comment and reply is signed by the
/// account signed in at the time, and the Comments pane shows each writer's name.
#[test]
fn comments_and_replies_are_signed_by_the_desktop_account() {
    let api = FakeApi::new();
    api.add_user("ada@example.com", "correct horse", "Ada Lovelace", false);
    api.add_user("grace@example.com", "battery staple", "Grace Hopper", false);
    let mut h = window(&api);
    sign_in(&mut h, "ada@example.com", "correct horse");
    h.state_mut().run("comment.add", json!({"text": "Check the numbers"})).unwrap();
    let first = comment(&h, 0);
    assert_eq!((first.author.as_str(), first.initials.as_str()), ("Ada Lovelace", "AL"));

    h.state_mut().run("account.signOut", json!({})).unwrap();
    h.run_steps(3);
    sign_in(&mut h, "grace@example.com", "battery staple");
    h.state_mut().run("comment.reply", json!({"index": 0, "text": "Fixed"})).unwrap();
    let reply = comment(&h, 0).replies[0].clone();
    assert_eq!((reply.author.as_str(), reply.initials.as_str()), ("Grace Hopper", "GH"));

    h.state_mut().run("view.pane", json!({"pane": "comments"})).unwrap();
    h.run_steps(3);
    for name in ["Ada Lovelace", "Grace Hopper"] {
        assert!(shows(&h, name), "the Comments pane doesn't show {name}");
    }
}

/// The browser version signs comments with the website's account.
#[test]
fn comments_are_signed_by_the_websites_account_in_the_browser() {
    let mut h = window(&FakeApi::new());
    h.state_mut().browser_account = Some(crate::BrowserAccount { name: "Ada Lovelace".into(), email: "ada@example.com".into() });
    h.run_steps(2);
    h.state_mut().run("comment.add", json!({"text": "From the website"})).unwrap();
    let first = comment(&h, 0);
    assert_eq!((first.author.as_str(), first.initials.as_str()), ("Ada Lovelace", "AL"));
}

/// A name typed in Preferences signs comments whoever is signed in; clearing it follows the account again.
#[test]
fn a_name_typed_in_preferences_wins_over_the_account() {
    use craft::automation::control::{ControlRequest, Reply};
    let api = FakeApi::new();
    api.add_user("ada@example.com", "correct horse", "Ada Lovelace", false);
    let mut h = window(&api);
    sign_in(&mut h, "ada@example.com", "correct horse");
    assert_eq!(h.state().session.prefs.author, "Ada Lovelace");
    let request = |h: &mut Harness<'_, SlideApp>, method: &str, params: serde_json::Value| {
        let (request, _reply) = ControlRequest::new(method, params);
        let ctx = h.ctx.clone();
        let Reply::Done(answer) = crate::control::handle(h.state_mut(), &ctx, &request) else { panic!("{method} must reply") };
        assert_eq!(answer["ok"], true, "{method}: {answer}");
        h.run_steps(2);
    };
    h.state_mut().open_dialog("preferences", json!({}));
    h.run_steps(3);
    request(&mut h, "ui.dialog.set", json!({"dialog": "top", "field": "author", "value": "Dr. A. Lovelace"}));
    request(&mut h, "ui.dialog.confirm", json!({"dialog": "top"}));
    h.run_steps(3);
    assert!(h.state().session.prefs.own_user_name);
    h.state_mut().run("comment.add", json!({"text": "Mine"})).unwrap();
    let first = comment(&h, 0);
    assert_eq!((first.author.as_str(), first.initials.as_str()), ("Dr. A. Lovelace", "DAL"));
    // The website's account doesn't replace it either.
    h.state_mut().browser_account = Some(crate::BrowserAccount { name: "Someone Else".into(), email: "x@example.com".into() });
    h.run_steps(2);
    assert_eq!(h.state().session.prefs.author, "Dr. A. Lovelace");
    h.state_mut().browser_account = None;
    // An empty name follows the account again.
    h.state_mut().open_dialog("preferences", json!({}));
    h.run_steps(3);
    request(&mut h, "ui.dialog.set", json!({"dialog": "top", "field": "author", "value": ""}));
    request(&mut h, "ui.dialog.confirm", json!({"dialog": "top"}));
    h.run_steps(3);
    assert!(!h.state().session.prefs.own_user_name);
    assert_eq!(h.state().session.prefs.author, "Ada Lovelace");
}

/// Offline within the seven days (the cached account), comments and replies carry the account's
/// name and the initials the server gives it, even when the preferences saved by an earlier
/// version still hold its "Presenter" placeholder. Nobody signed in, they carry the computer's
/// user name; never "Presenter".
#[test]
fn offline_comments_are_signed_by_the_cached_account_never_presenter() {
    let api = FakeApi::new();
    api.add_user("ada@example.com", "correct horse", "Ada Lovelace", false);
    let (mut h, clock) = gated_window(&api, 1_800_000_000);
    h.state_mut().run("account.signIn", json!({"email": "ada@example.com", "password": "correct horse"})).unwrap();
    h.run_steps(3);
    // The next start, two days later and offline, with preferences from an earlier version.
    clock.fetch_add(2 * 24 * 60 * 60, std::sync::atomic::Ordering::SeqCst);
    api.set_down(true);
    account::reset();
    let old: turappt_engine::Prefs = serde_json::from_value(json!({"author": "Presenter"})).unwrap();
    h.state_mut().session.prefs = turappt_engine::Prefs { account_server: turappt_account::DEFAULT_SERVER.into(), ..old.sanitized() };
    assert_ne!(h.state().session.prefs.author, "Presenter");
    h.run_steps(4);
    assert!(!h.state().gate_closed(), "offline within the seven days");
    h.state_mut().run("comment.add", json!({"text": "Written offline"})).unwrap();
    let latest = |h: &Harness<'_, SlideApp>| {
        let d = h.state().session.active().unwrap();
        d.doc.slides[d.selection.slide].comments.clone()
    };
    let index = latest(&h).len() - 1;
    h.state_mut().run("comment.reply", json!({"index": index, "text": "And a reply"})).unwrap();
    let first = latest(&h)[index].clone();
    assert_eq!((first.author.as_str(), first.initials.as_str()), ("Ada Lovelace", "AL"));
    assert_eq!((first.replies[0].author.as_str(), first.replies[0].initials.as_str()), ("Ada Lovelace", "AL"));

    // Nobody signed in, accounts not required: the computer's user name.
    let mut h = window(&FakeApi::new());
    h.state_mut().run("comment.add", json!({"text": "Nobody signed in"})).unwrap();
    let c = comment(&h, 0);
    assert_ne!(c.author, "Presenter");
    assert_eq!(c.author, turappt_engine::default_author());
}
