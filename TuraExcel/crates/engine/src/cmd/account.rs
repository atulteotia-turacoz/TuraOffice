//! File › Account: signing in to TuraExcel through the Tura account server, as commands
//! (`crate::account`). The title bar's account button and File › Account run these; so can the
//! CLI and MCP. Passwords are taken from the parameters and never returned; the token is never
//! returned. None of these commands is journaled or undoable, so a password never reaches the
//! journal a script or a crash report could show.

use serde_json::{Value, json};
use turaexcel_account::Role;
use zeroize::Zeroizing;

use super::{CommandSpec, bad, cmd, str_param};
use crate::account::{self, Op};
use crate::{EngineError, Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(query "account.status", "Account", ["File", "Account"], None,
            "{} → {signedIn, user: {id, email, displayName, initials, isAdmin, role: user|admin|superadmin, apps: [turaword|turappt|turaexcel]}|null, server, busy: request|null, error: text|null, errorKind: badInvite|noAppAccess|unreachable|other|null, notice: text|null, signup: invite|open|closed|null, available, signInRequired, access: {state: granted|offline|blocked|checking, daysLeft: 1-7|null, reason: text|null, reasonKind: signedOut|sessionEnded|noAppAccess|disabled|refused|neverVerified|offlineTooLong|null, lastVerified: seconds since 1970|null, open}, revoked: text|null} (who is signed in and whether TuraExcel may be used; the first call tries the sign-in saved in the keychain; never the token)",
            super::always, status),
        cmd!(query "account.author", "Comment Author", [], None,
            "{name (1 to 100 characters)} → {name} (the name new comments, notes and replies are signed with and new workbooks' Author; the window sets it to the signed-in account's name, and the browser version to the website's)",
            super::always, author),
        cmd!(query "account.check", "Check Access", ["File", "Account"], None,
            "{} → the status (asks the server again whether the signed-in account may still use TuraExcel; access.state becomes granted, offline (the server can't be reached, up to 7 days after the last check, with daysLeft) or blocked (with reason); a refusal forgets the saved sign-in; in the app it runs in the background)",
            available, check),
        cmd!(query "account.signIn", "Sign In", ["File", "Account"], None,
            "{email, password (never returned or journaled)} → the status (signs in to the account server for TuraExcel and keeps the session in the keychain; in the app it runs in the background and returns started: true, so follow it with account.status; an account that may not use TuraExcel fails with errorKind noAppAccess)",
            available, sign_in),
        cmd!(query "account.register", "Create Account", ["File", "Account"], None,
            "{email, password (8 characters or more), displayName, inviteCode? (needed when account.signup says invite)} → as account.signIn (creates the account and signs in to it; a wrong, expired, revoked or used-up code fails with errorKind badInvite)",
            available, register),
        cmd!(query "account.signup", "Sign-up Mode", ["File", "Account"], None,
            "{} → the status with signup: invite|open|closed (who may create an account on the server; in the app it runs in the background)",
            available, signup),
        cmd!(query "account.signOut", "Sign Out", ["File", "Account"], None,
            "{} → the status (ends the session on the server and forgets it on this computer; signed out here even when the server can't be reached)",
            available, sign_out),
        cmd!(query "account.update", "Account Name", ["File", "Account"], None,
            "{displayName (up to 100 characters)} → the status (changes the signed-in account's display name)",
            available, update),
        cmd!(query "account.changePassword", "Change Password", ["File", "Account"], None,
            "{oldPassword, newPassword (8 characters or more)} → the status (signed in; signs out the account's other sessions; neither password is returned)",
            available, change_password),
        cmd!(query "account.server", "Account Server", ["File", "Account"], None,
            "{url? (https://…; or http:// to this computer; an empty text for the default https://turaoffice.turacoz.com)} → {server, setting, override} (without url it reports; with it it saves the Preferences setting; TURAEXCEL_ACCOUNT_SERVER or TURA_ACCOUNT_SERVER override the setting)",
            super::always, set_server),
        cmd!(query "account.invites.create", "Create Invite", ["File", "Account"], None,
            "{uses?: 1 to 1000 (default 1), expiresDays?: 1 to 365 (default: never expires), label? (up to 100 characters; who it is for)} → {code, invite: {id, label, createdBy, createdAt, expiresAt, maxUses, uses, status}} (administrators; the code is in this result only and never shown again; in the app it runs in the background and File › Account shows the code once)",
            admin_only, invites_create),
        cmd!(query "account.invites.list", "Invites", ["File", "Account"], None,
            "{} → {invites: [{id, label, createdBy, createdAt, expiresAt, maxUses, uses, status: active|used|expired|revoked}]} (administrators; newest first; never a code)",
            admin_only, invites_list),
        cmd!(query "account.invites.revoke", "Revoke Invite", ["File", "Account"], None,
            "{id (an invite's id from account.invites.list)} → the invites as account.invites.list (administrators; the code no longer creates accounts)",
            admin_only, invites_revoke),
        cmd!(query "account.users.list", "Users", ["File", "Account"], None,
            "{} → {users: [{id, email, displayName, isAdmin, role: user|admin|superadmin, apps: [turaword|turappt|turaexcel], disabled, createdAt}]} (administrators)",
            admin_only, users_list),
        cmd!(query "account.users.disable", "Disable User", ["File", "Account"], None,
            "{id (an account's id from account.users.list)} → the accounts as account.users.list (administrators; ends its sessions; an admin changes regular users only; never your own account)",
            admin_only, users_disable),
        cmd!(query "account.users.enable", "Enable User", ["File", "Account"], None,
            "{id (an account's id from account.users.list)} → the accounts as account.users.list (administrators; lets a disabled account sign in again)",
            admin_only, users_enable),
        cmd!(query "account.users.apps", "User Apps", ["File", "Account"], None,
            "{id (an account's id from account.users.list), apps: [turaword|turappt|turaexcel] (every app it may use; [] for none)} → the accounts as account.users.list (administrators; an admin changes regular users; a superadmin anyone)",
            admin_only, users_apps),
        cmd!(query "account.users.role", "User Role", ["File", "Account"], None,
            "{id (an account's id from account.users.list), role: user|admin|superadmin} → the accounts as account.users.list (superadmins only; refused when it would leave no superadmin)",
            superadmin_only, users_role),
    ]
}

/// The name new comments and notes are signed with: the signed-in account's, never a placeholder.
fn author(s: &mut Session, v: &Value) -> Result<Value> {
    let name = str_param(v, "name").map(str::trim).unwrap_or_default();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        return Err(bad("account.author", "`name` must be 1 to 100 characters without control characters"));
    }
    let before = std::mem::replace(&mut s.prefs.user_name, name.to_string());
    // A blank workbook made before the account's name arrived (the desktop's Book1 at start)
    // takes the name as its Author too, while nothing in it has changed.
    let mut renamed = Vec::new();
    for d in &mut s.docs {
        let pristine = !d.is_dirty() && d.path.is_none() && d.undo.is_empty() && d.wb.props.author == before;
        if pristine && before != name && s.cloud.doc(d.uid).is_none() {
            let mut wb = (*d.wb).clone();
            wb.props.author = name.to_string();
            d.wb = std::sync::Arc::new(wb);
            d.saved = d.wb.clone();
            renamed.push(d.uid);
        }
    }
    Ok(json!({"name": name, "workbooks": renamed.len()}))
}

/// Accounts need an HTTP client and a keychain: not in the browser.
fn available(_: &Session) -> std::result::Result<(), String> {
    if account::available() { Ok(()) } else { Err("accounts aren't available in the browser".into()) }
}

/// Signed in with at least `role` on the account server.
fn signed_in_as(s: &Session, role: Role) -> std::result::Result<(), String> {
    available(s)?;
    let server = account::server(s).map_err(|_| "the account server address is not valid".to_string())?;
    match account::user(&server) {
        None => Err("sign in first".into()),
        Some(u) if u.role < role => Err(match role {
            Role::Superadmin => "only a superadmin of the account server can do this".into(),
            _ => "only an administrator of the account server can do this".into(),
        }),
        Some(_) => Ok(()),
    }
}

fn admin_only(s: &Session) -> std::result::Result<(), String> {
    signed_in_as(s, Role::Admin)
}

fn superadmin_only(s: &Session) -> std::result::Result<(), String> {
    signed_in_as(s, Role::Superadmin)
}

fn server(s: &Session) -> Result<String> {
    account::server(s).map_err(EngineError::Other)
}

/// Runs `op`; the status afterwards, or `started: true` with the status while it runs on a thread.
fn run(s: &mut Session, op: Op) -> Result<Value> {
    let server = server(s)?;
    let running = account::start(op, &server).map_err(EngineError::Other)?;
    let mut st = account::status(&server);
    if running && let Some(o) = st.as_object_mut() {
        o.insert("started".into(), json!(true));
    }
    Ok(st)
}

/// A text parameter that must be given, trimmed.
fn text(cmd: &str, v: &Value, k: &str) -> Result<String> {
    match str_param(v, k).map(str::trim) {
        Some(x) if !x.is_empty() => Ok(x.to_string()),
        _ => Err(bad(cmd, format!("`{k}` (text) is required"))),
    }
}

/// A password parameter, wiped from memory when dropped; never trimmed.
fn secret(cmd: &str, v: &Value, k: &str) -> Result<Zeroizing<String>> {
    match v.get(k) {
        Some(Value::String(x)) if !x.is_empty() => Ok(Zeroizing::new(x.clone())),
        _ => Err(bad(cmd, format!("`{k}` (text) is required"))),
    }
}

fn checked(cmd: &str, r: std::result::Result<(), turaexcel_account::Error>) -> Result<()> {
    r.map_err(|e| bad(cmd, e.to_string()))
}

fn status(s: &mut Session, _: &Value) -> Result<Value> {
    let server = server(s)?;
    account::restore_once(&server);
    Ok(account::status(&server))
}

fn check(s: &mut Session, _: &Value) -> Result<Value> {
    run(s, Op::Check)
}

fn sign_in(s: &mut Session, v: &Value) -> Result<Value> {
    const ID: &str = "account.signIn";
    let email = text(ID, v, "email")?;
    let password = secret(ID, v, "password")?;
    checked(ID, turaexcel_account::check_email(&email))?;
    run(s, Op::SignIn { email, password })
}

fn register(s: &mut Session, v: &Value) -> Result<Value> {
    const ID: &str = "account.register";
    let email = text(ID, v, "email")?;
    let password = secret(ID, v, "password")?;
    let display_name = text(ID, v, "displayName")?;
    let invite_code = match v.get("inviteCode") {
        None | Some(Value::Null) => None,
        Some(Value::String(c)) => Some(c.trim().to_string()).filter(|c| !c.is_empty()).map(Zeroizing::new),
        Some(_) => return Err(bad(ID, "`inviteCode` must be text")),
    };
    checked(ID, turaexcel_account::check_email(&email))?;
    checked(ID, turaexcel_account::check_new_password(&password))?;
    checked(ID, turaexcel_account::check_display_name(&display_name))?;
    run(s, Op::Register { email, password, display_name, invite_code })
}

fn signup(s: &mut Session, _: &Value) -> Result<Value> {
    run(s, Op::Signup)
}

fn sign_out(s: &mut Session, _: &Value) -> Result<Value> {
    run(s, Op::SignOut)
}

fn require_signed_in(s: &Session, cmd: &str) -> Result<()> {
    if account::user(&server(s)?).is_none() {
        return Err(EngineError::Disabled(cmd.into(), "you are not signed in".into()));
    }
    Ok(())
}

fn update(s: &mut Session, v: &Value) -> Result<Value> {
    const ID: &str = "account.update";
    let display_name = text(ID, v, "displayName")?;
    checked(ID, turaexcel_account::check_display_name(&display_name))?;
    require_signed_in(s, ID)?;
    run(s, Op::Update { display_name })
}

fn change_password(s: &mut Session, v: &Value) -> Result<Value> {
    const ID: &str = "account.changePassword";
    let old = secret(ID, v, "oldPassword")?;
    let new = secret(ID, v, "newPassword")?;
    checked(ID, turaexcel_account::check_new_password(&new))?;
    require_signed_in(s, ID)?;
    run(s, Op::ChangePassword { old, new })
}

fn set_server(s: &mut Session, v: &Value) -> Result<Value> {
    const ID: &str = "account.server";
    match v.get("url") {
        None | Some(Value::Null) => {}
        Some(Value::String(u)) => {
            s.prefs.account_server = if u.trim().is_empty() { String::new() } else { turaexcel_account::check_server(u).map_err(|e| bad(ID, e))? };
        }
        Some(_) => return Err(bad(ID, "`url` must be text")),
    }
    Ok(json!({"server": account::server(s).ok(), "setting": s.prefs.account_server, "override": turaexcel_account::env_server()}))
}

/// The invites as last fetched, under `invites` (with the status, or `started` while running).
fn with_invites(mut r: Value, server: &str) -> Value {
    if let Some(o) = r.as_object_mut() {
        o.insert("invites".into(), account::invites(server).map_or(Value::Null, |l| l.iter().map(account::invite_json).collect()));
    }
    r
}

fn with_users(mut r: Value, server: &str) -> Value {
    if let Some(o) = r.as_object_mut() {
        o.insert("users".into(), account::users(server).map_or(Value::Null, |l| l.iter().map(account::admin_user_json).collect()));
    }
    r
}

fn id_param(cmd: &str, v: &Value) -> Result<i64> {
    v.get("id").and_then(Value::as_i64).filter(|id| *id > 0).ok_or_else(|| bad(cmd, "`id` (a whole number from the list) is required"))
}

fn invites_create(s: &mut Session, v: &Value) -> Result<Value> {
    const ID: &str = "account.invites.create";
    let uses = match v.get("uses") {
        None | Some(Value::Null) => 1,
        Some(u) => u.as_i64().and_then(|u| i32::try_from(u).ok()).ok_or_else(|| bad(ID, "`uses` must be a whole number"))?,
    };
    let expires_days = match v.get("expiresDays") {
        None | Some(Value::Null) => None,
        Some(d) => Some(d.as_u64().and_then(|d| u32::try_from(d).ok()).ok_or_else(|| bad(ID, "`expiresDays` must be a whole number of days"))?),
    };
    let label = match v.get("label") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(l)) => l.trim().to_string(),
        Some(_) => return Err(bad(ID, "`label` must be text")),
    };
    let new = turaexcel_account::NewInvite { uses, expires_days, label };
    checked(ID, turaexcel_account::check_new_invite(&new))?;
    let server = server(s)?;
    let mut r = run(s, Op::CreateInvite(new))?;
    if r.get("started").is_none() {
        // Done here (the CLI, MCP): the code goes in this result, and nowhere else.
        let code = account::take_fresh_code();
        let newest = account::invites(&server).and_then(|l| l.into_iter().max_by_key(|i| i.id));
        if let Some(o) = r.as_object_mut() {
            o.insert("code".into(), code.map_or(Value::Null, |c| json!(c.as_str())));
            o.insert("invite".into(), newest.as_ref().map_or(Value::Null, account::invite_json));
        }
    }
    Ok(r)
}

fn invites_list(s: &mut Session, _: &Value) -> Result<Value> {
    let server = server(s)?;
    Ok(with_invites(run(s, Op::ListInvites)?, &server))
}

fn invites_revoke(s: &mut Session, v: &Value) -> Result<Value> {
    let id = id_param("account.invites.revoke", v)?;
    let server = server(s)?;
    Ok(with_invites(run(s, Op::RevokeInvite(id))?, &server))
}

fn users_list(s: &mut Session, _: &Value) -> Result<Value> {
    let server = server(s)?;
    Ok(with_users(run(s, Op::ListUsers)?, &server))
}

fn set_disabled(s: &mut Session, v: &Value, disabled: bool) -> Result<Value> {
    let cmd = if disabled { "account.users.disable" } else { "account.users.enable" };
    let id = id_param(cmd, v)?;
    let server = server(s)?;
    if disabled && account::user(&server).is_some_and(|u| u.id == id) {
        return Err(bad(cmd, "You can't disable your own account."));
    }
    Ok(with_users(run(s, Op::SetDisabled { id, disabled })?, &server))
}

fn users_disable(s: &mut Session, v: &Value) -> Result<Value> {
    set_disabled(s, v, true)
}

fn users_enable(s: &mut Session, v: &Value) -> Result<Value> {
    set_disabled(s, v, false)
}

fn users_apps(s: &mut Session, v: &Value) -> Result<Value> {
    const ID: &str = "account.users.apps";
    let id = id_param(ID, v)?;
    let Some(list) = v.get("apps").and_then(Value::as_array) else {
        return Err(bad(ID, "`apps` (a list such as [\"turaword\", \"turaexcel\"]) is required"));
    };
    let names: Vec<&str> = list.iter().map(|a| a.as_str().ok_or_else(|| bad(ID, "each app in `apps` must be text"))).collect::<Result<_>>()?;
    let apps = turaexcel_account::check_apps(&names).map_err(|e| bad(ID, e.to_string()))?;
    let server = server(s)?;
    Ok(with_users(run(s, Op::SetApps { id, apps })?, &server))
}

fn users_role(s: &mut Session, v: &Value) -> Result<Value> {
    const ID: &str = "account.users.role";
    let id = id_param(ID, v)?;
    let role = str_param(v, "role").and_then(Role::parse).ok_or_else(|| bad(ID, "`role` must be user, admin or superadmin"))?;
    let server = server(s)?;
    Ok(with_users(run(s, Op::SetRole { id, role })?, &server))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::{Arc, Mutex, PoisonError};

    use serde_json::json;
    use turaexcel_account::fake::FakeApi;
    use turaexcel_account::{Api as _, MemoryVault, Role};

    use crate::Session;
    use crate::account;

    fn setup() -> (FakeApi, Arc<MemoryVault>) {
        account::isolate_this_thread();
        let api = FakeApi::new();
        let vault = Arc::new(MemoryVault::new());
        let a = api.clone();
        account::set_api(Some(Arc::new(move |_: &str| Box::new(a.clone()) as Box<dyn turaexcel_account::Api>)));
        account::set_vault(vault.clone());
        account::set_background(None);
        account::reset();
        (api, vault)
    }

    fn session() -> Session {
        let mut s = Session::new();
        s.prefs.account_server = "http://127.0.0.1:8787".into();
        s
    }

    fn id_of(users: &serde_json::Value, email: &str) -> i64 {
        users["users"].as_array().unwrap().iter().find(|u| u["email"] == email).unwrap()["id"].as_i64().unwrap()
    }

    /// A policy's locked address wins over the environment variables and the setting (they
    /// used to override it).
    #[test]
    fn a_locked_server_wins_over_the_environment_and_the_setting() {
        setup();
        let s = session();
        assert_eq!(account::server(&s).unwrap(), "http://127.0.0.1:8787");
        account::lock_server(Some("https://accounts.example.com".into()));
        assert_eq!(account::server(&s).unwrap(), "https://accounts.example.com");
        let picked = account::choose_server(Some("https://accounts.example.com".into()), "", Some("https://elsewhere.example".into()));
        assert_eq!(picked.unwrap(), "https://accounts.example.com");
        account::lock_server(Some("  ".into()));
        assert_eq!(account::server(&s).unwrap(), "http://127.0.0.1:8787");
    }

    #[test]
    fn register_sign_in_and_sign_out_keep_no_secret() {
        let (api, vault) = setup();
        let mut s = session();
        let st = s.execute("account.status", json!({})).unwrap();
        assert_eq!(st["signedIn"], false);
        assert_eq!(st["available"], true);

        let r =
            s.execute("account.register", json!({"email": "Ada@Example.com", "password": "correct horse", "displayName": "Ada Lovelace"})).unwrap();
        assert_eq!(r["signedIn"], true);
        assert_eq!(r["user"]["email"], "ada@example.com");
        assert_eq!(r["user"]["initials"], "AL");
        assert_eq!(r["user"]["role"], "user");
        assert_eq!(r["user"]["apps"], json!(["turaword", "turappt", "turaexcel"]));
        let text = r.to_string();
        assert!(!text.contains("correct horse") && !text.contains("fake-token"), "a secret leaked: {text}");
        // Nothing about the account is journaled: no password can reach a script or a report.
        assert!(s.journal.iter().all(|(id, _)| !id.starts_with("account.")), "{:?}", s.journal);
        assert_eq!(vault.len(), 1);

        let r = s.execute("account.update", json!({"displayName": "Ada King"})).unwrap();
        assert_eq!(r["user"]["displayName"], "Ada King");
        s.execute("account.changePassword", json!({"oldPassword": "correct horse", "newPassword": "battery staple"})).unwrap();

        let out = s.execute("account.signOut", json!({})).unwrap();
        assert_eq!(out["signedIn"], false);
        assert!(vault.is_empty());
        assert_eq!(api.sessions(), 0);
        let r = s.execute("account.signIn", json!({"email": "ada@example.com", "password": "battery staple"})).unwrap();
        assert_eq!(r["signedIn"], true);
    }

    #[test]
    fn failures_are_reported_and_leave_the_app_signed_out() {
        let (api, _) = setup();
        let mut s = session();
        api.register("eve@example.com", "long enough", "Eve", None).unwrap();
        let e = s.execute("account.signIn", json!({"email": "eve@example.com", "password": "nope nope"})).unwrap_err();
        assert!(e.to_string().contains("email or password is wrong"), "{e}");
        assert!(!e.to_string().contains("nope nope"), "{e}");
        api.set_down(true);
        let e = s.execute("account.signIn", json!({"email": "eve@example.com", "password": "long enough"})).unwrap_err();
        assert!(e.to_string().contains("Can't reach"), "{e}");
        let st = s.execute("account.status", json!({})).unwrap();
        assert_eq!(st["signedIn"], false);
        assert_eq!(st["errorKind"], "unreachable");
        // The rest of the app works as before.
        s.execute("file.new", json!({})).unwrap();
        s.execute("cell.set", json!({"cell": "A1", "input": "x"})).unwrap();
        // Bad input is refused before anything is sent.
        assert!(s.execute("account.register", json!({"email": "x@y.z", "password": "short", "displayName": "X"})).is_err());
        assert!(s.execute("account.update", json!({"displayName": "X"})).is_err());
        assert!(s.execute("account.signIn", json!({"email": "not an email", "password": "long enough"})).is_err());
    }

    #[test]
    fn an_account_without_turaexcel_is_refused_with_its_own_message() {
        let (api, vault) = setup();
        api.add_user_as("w@example.com", "long enough", "Word Only", Role::User, &["turaword"]);
        let mut s = session();
        let e = s.execute("account.signIn", json!({"email": "w@example.com", "password": "long enough"})).unwrap_err();
        assert!(e.to_string().contains("can't use TuraExcel"), "{e}");
        let st = s.execute("account.status", json!({})).unwrap();
        assert_eq!(st["errorKind"], "noAppAccess");
        assert_eq!(st["signedIn"], false);
        assert!(vault.is_empty());
    }

    #[test]
    fn a_saved_sign_in_is_picked_up_and_an_ended_one_forgotten() {
        let (api, vault) = setup();
        api.register("ada@example.com", "correct horse", "Ada", None).unwrap();
        let mut s = session();
        s.execute("account.signIn", json!({"email": "ada@example.com", "password": "correct horse"})).unwrap();
        // A new run: memory forgotten, the vault kept.
        account::reset();
        let st = s.execute("account.status", json!({})).unwrap();
        assert_eq!(st["signedIn"], true);
        // The password changes elsewhere and this session ends there.
        account::reset();
        let other = api.login("ada@example.com", "correct horse").unwrap().0;
        api.change_password(&other, "correct horse", "battery staple").unwrap();
        let st = s.execute("account.status", json!({})).unwrap();
        assert_eq!(st["signedIn"], false);
        assert!(vault.is_empty());
    }

    #[test]
    fn invite_codes_and_admin_commands() {
        let (api, _) = setup();
        api.set_signup(turaexcel_account::SignupMode::Invite);
        api.add_user("root@example.com", "root password", "Root Admin", true);
        let mut s = session();
        let st = s.execute("account.signup", json!({})).unwrap();
        assert_eq!(st["signup"], "invite");
        let e = s.execute("account.register", json!({"email": "ada@example.com", "password": "correct horse", "displayName": "Ada"})).unwrap_err();
        assert!(e.to_string().contains("invite code"), "{e}");
        assert_eq!(s.execute("account.status", json!({})).unwrap()["errorKind"], "badInvite");
        // Signed out: the admin commands are off.
        assert!(s.commands().iter().any(|c| c.id == "account.invites.create" && !c.enabled));
        assert!(s.execute("account.invites.create", json!({})).is_err());

        s.execute("account.signIn", json!({"email": "root@example.com", "password": "root password"})).unwrap();
        let st = s.execute("account.status", json!({})).unwrap();
        assert_eq!(st["user"]["isAdmin"], true);
        assert_eq!(st["user"]["role"], "admin");
        let made = s.execute("account.invites.create", json!({"uses": 2, "expiresDays": 7, "label": "Ada"})).unwrap();
        let code = made["code"].as_str().unwrap().to_string();
        assert_eq!(made["invite"]["maxUses"], 2);
        // The code is in that result only.
        assert!(account::take_fresh_code().is_none());
        let list = s.execute("account.invites.list", json!({})).unwrap();
        assert!(!list.to_string().contains(&code));
        assert_eq!(list["invites"].as_array().unwrap().len(), 1);
        assert!(s.execute("account.invites.create", json!({"uses": 0})).is_err());
        assert!(s.execute("account.invites.create", json!({"expiresDays": 400})).is_err());
        // An admin is no superadmin.
        let e = s.execute("account.users.role", json!({"id": 1, "role": "admin"})).unwrap_err();
        assert!(e.to_string().contains("superadmin"), "{e}");

        s.execute("account.signOut", json!({})).unwrap();
        s.execute("account.register", json!({"email": "ada@example.com", "password": "correct horse", "displayName": "Ada", "inviteCode": code}))
            .unwrap();
        assert_eq!(s.execute("account.status", json!({})).unwrap()["user"]["isAdmin"], false);
        let e = s.execute("account.invites.list", json!({})).unwrap_err();
        assert!(e.to_string().contains("administrator"), "{e}");

        s.execute("account.signOut", json!({})).unwrap();
        s.execute("account.signIn", json!({"email": "root@example.com", "password": "root password"})).unwrap();
        let users = s.execute("account.users.list", json!({})).unwrap();
        let ada = id_of(&users, "ada@example.com");
        let me = s.execute("account.status", json!({})).unwrap()["user"]["id"].as_i64().unwrap();
        assert!(s.execute("account.users.disable", json!({"id": me})).is_err());
        let after = s.execute("account.users.disable", json!({"id": ada})).unwrap();
        assert!(after["users"].as_array().unwrap().iter().any(|u| u["id"] == ada && u["disabled"] == true));
        let after = s.execute("account.users.enable", json!({"id": ada})).unwrap();
        assert!(after["users"].as_array().unwrap().iter().any(|u| u["id"] == ada && u["disabled"] == false));
        // An admin picks a regular user's apps.
        let after = s.execute("account.users.apps", json!({"id": ada, "apps": ["turaword"]})).unwrap();
        assert!(after["users"].as_array().unwrap().iter().any(|u| u["id"] == ada && u["apps"] == json!(["turaword"])));
        assert!(s.execute("account.users.apps", json!({"id": ada, "apps": ["paint"]})).is_err());
        assert!(s.execute("account.users.apps", json!({"id": ada})).is_err());
        let id = made["invite"]["id"].as_i64().unwrap();
        let r = s.execute("account.invites.revoke", json!({"id": id})).unwrap();
        assert_eq!(r["invites"][0]["status"], "revoked");
        // Signing out forgets what the administrator saw.
        s.execute("account.signOut", json!({})).unwrap();
        assert!(account::invites("http://127.0.0.1:8787").is_none());
        // Ada may no longer use TuraExcel.
        let e = s.execute("account.signIn", json!({"email": "ada@example.com", "password": "correct horse"})).unwrap_err();
        assert!(e.to_string().contains("can't use TuraExcel"), "{e}");
    }

    #[test]
    fn a_superadmin_changes_roles_but_never_leaves_none() {
        let (api, _) = setup();
        api.add_user_as("root@example.com", "root password", "Root", Role::Superadmin, &["turaword", "turaexcel"]);
        api.add_user("bob@example.com", "bob password", "Bob", false);
        let mut s = session();
        s.execute("account.signIn", json!({"email": "root@example.com", "password": "root password"})).unwrap();
        assert_eq!(s.execute("account.status", json!({})).unwrap()["user"]["role"], "superadmin");
        let users = s.execute("account.users.list", json!({})).unwrap();
        let (root, bob) = (id_of(&users, "root@example.com"), id_of(&users, "bob@example.com"));
        let after = s.execute("account.users.role", json!({"id": bob, "role": "admin"})).unwrap();
        assert!(after["users"].as_array().unwrap().iter().any(|u| u["id"] == bob && u["role"] == "admin" && u["isAdmin"] == true));
        // The last superadmin stays one.
        let e = s.execute("account.users.role", json!({"id": root, "role": "user"})).unwrap_err();
        assert!(e.to_string().contains("superadmin"), "{e}");
        assert!(s.execute("account.users.role", json!({"id": bob, "role": "owner"})).is_err());
        // A superadmin changes an admin's apps.
        s.execute("account.users.apps", json!({"id": bob, "apps": []})).unwrap();
        // Handing over: Bob becomes a superadmin, then root steps down and sees no list any more.
        s.execute("account.users.role", json!({"id": bob, "role": "superadmin"})).unwrap();
        let after = s.execute("account.users.role", json!({"id": root, "role": "user"})).unwrap();
        assert_eq!(after["user"]["role"], "user");
        assert!(s.execute("account.users.list", json!({})).is_err());
    }

    #[test]
    fn the_server_setting_refuses_plain_http_to_another_computer() {
        setup();
        let mut s = session();
        assert!(s.execute("account.server", json!({"url": "http://accounts.example.com"})).is_err());
        let r = s.execute("account.server", json!({"url": "https://accounts.example.com/"})).unwrap();
        assert_eq!(r["setting"], "https://accounts.example.com");
        let r = s.execute("account.server", json!({"url": ""})).unwrap();
        assert_eq!(r["setting"], "");
        let r = s.execute("account.server", json!({})).unwrap();
        assert!(r["server"].is_string());
    }

    #[test]
    fn in_the_background_a_request_returns_at_once_and_finishes_later() {
        let (api, _) = setup();
        api.register("ada@example.com", "correct horse", "Ada", None).unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let tx = Mutex::new(tx);
        account::set_background(Some(Arc::new(move || {
            let _ = tx.lock().unwrap_or_else(PoisonError::into_inner).send(());
        })));
        let mut s = session();
        let r = s.execute("account.signIn", json!({"email": "ada@example.com", "password": "correct horse"})).unwrap();
        assert_eq!(r["started"], true);
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        account::set_background(None);
        assert_eq!(s.execute("account.status", json!({})).unwrap()["user"]["displayName"], "Ada");
    }

    const SERVER: &str = "http://127.0.0.1:8787";
    const DAY: i64 = 24 * 60 * 60;

    /// A clock the test moves.
    fn clock(start: i64) -> Arc<std::sync::atomic::AtomicI64> {
        let now = Arc::new(std::sync::atomic::AtomicI64::new(start));
        let read = now.clone();
        account::set_clock(Some(Arc::new(move || read.load(std::sync::atomic::Ordering::SeqCst))));
        now
    }

    #[test]
    fn a_required_sign_in_refuses_everything_but_account_commands_until_granted() {
        let (api, vault) = setup();
        api.add_user("ada@example.com", "correct horse", "Ada", false);
        let now = clock(1_800_000_000);
        account::require_sign_in(true);
        let mut s = session();
        let st = s.execute("account.status", json!({})).unwrap();
        assert_eq!(st["signInRequired"], true);
        assert_eq!(st["access"]["state"], "blocked");
        assert_eq!(st["access"]["reasonKind"], "signedOut");
        let e = s.execute("file.new", json!({})).unwrap_err();
        assert!(e.to_string().contains("Sign in to use TuraExcel"), "{e}");
        assert!(s.execute("cell.set", json!({"cell": "A1", "input": "x"})).is_err());
        // A wrong password keeps the gate shut, with the server's reason.
        assert!(s.execute("account.signIn", json!({"email": "ada@example.com", "password": "nope nope"})).is_err());
        assert!(s.execute("file.new", json!({})).is_err());
        let st = s.execute("account.signIn", json!({"email": "ada@example.com", "password": "correct horse"})).unwrap();
        assert_eq!(st["access"]["state"], "granted");
        assert_eq!(st["access"]["lastVerified"], 1_800_000_000);
        s.execute("file.new", json!({})).unwrap();
        // The confirmation is kept with the token.
        let kept = turaexcel_account::Vault::get(vault.as_ref(), SERVER).unwrap().unwrap();
        assert_eq!(kept.verified.as_ref().map(|v| (v.at, v.email.as_str())), Some((1_800_000_000, "ada@example.com")));
        // A check later moves the confirmation on.
        now.fetch_add(DAY, std::sync::atomic::Ordering::SeqCst);
        let st = s.execute("account.check", json!({})).unwrap();
        assert_eq!(st["access"]["lastVerified"], 1_800_000_000 + DAY);
    }

    #[test]
    fn offline_the_app_keeps_working_for_seven_days_after_the_last_check() {
        let (api, _) = setup();
        api.add_user("ada@example.com", "correct horse", "Ada Lovelace", false);
        let now = clock(1_800_000_000);
        account::require_sign_in(true);
        let mut s = session();
        s.execute("account.signIn", json!({"email": "ada@example.com", "password": "correct horse"})).unwrap();
        // A new run, offline, six days later.
        account::reset();
        api.set_down(true);
        now.fetch_add(6 * DAY, std::sync::atomic::Ordering::SeqCst);
        let st = s.execute("account.status", json!({})).unwrap();
        assert_eq!(st["access"]["state"], "offline", "{st}");
        assert_eq!(st["access"]["daysLeft"], 1);
        assert_eq!(st["user"]["email"], "ada@example.com");
        s.execute("file.new", json!({})).unwrap();
        // A day later the seven days are up: a recheck shuts the gate, and the work may be saved.
        now.fetch_add(DAY, std::sync::atomic::Ordering::SeqCst);
        let st = s.execute("account.check", json!({})).unwrap();
        assert_eq!(st["access"]["reasonKind"], "offlineTooLong");
        assert!(st["access"]["reason"].as_str().unwrap().contains("more than 7 days"));
        assert!(st["revoked"].is_string());
        assert!(account::gate_refusal("slide.new").is_some());
        assert!(account::gate_refusal("file.save").is_none());
        // Back online, the server says yes again.
        api.set_down(false);
        let st = s.execute("account.check", json!({})).unwrap();
        assert_eq!(st["access"]["state"], "granted", "{st}");
    }

    #[test]
    fn a_refusal_in_a_recheck_shuts_the_gate_and_forgets_the_sign_in() {
        for revoke in ["apps", "disabled"] {
            let (api, vault) = setup();
            api.add_user("ada@example.com", "correct horse", "Ada", false);
            clock(1_800_000_000);
            account::require_sign_in(true);
            let mut s = session();
            s.execute("account.signIn", json!({"email": "ada@example.com", "password": "correct horse"})).unwrap();
            s.execute("file.new", json!({})).unwrap();
            if revoke == "apps" {
                api.set_apps("ada@example.com", &["turaword"]);
            } else {
                api.set_disabled("ada@example.com", true);
            }
            let st = s.execute("account.check", json!({})).unwrap();
            assert_eq!(st["access"]["state"], "blocked", "{revoke}");
            assert_eq!(st["access"]["reasonKind"], if revoke == "apps" { "noAppAccess" } else { "sessionEnded" });
            assert_eq!(st["signedIn"], false);
            assert!(st["revoked"].is_string(), "{revoke}");
            assert!(vault.is_empty(), "{revoke}");
            assert!(s.execute("slide.new", json!({})).is_err());
            // The workbook is still there, to be saved.
            assert_eq!(s.documents().len(), 1);
        }
    }

    #[test]
    fn an_old_keychain_entry_without_a_check_needs_the_server() {
        let (api, vault) = setup();
        api.add_user("ada@example.com", "correct horse", "Ada", false);
        clock(1_800_000_000);
        account::require_sign_in(true);
        let (token, _) = api.login("ada@example.com", "correct horse").unwrap();
        // The bare token, as entries were kept before.
        let old = turaexcel_account::StoredSession::decode(token.expose()).unwrap();
        turaexcel_account::Vault::put(vault.as_ref(), SERVER, &old).unwrap();
        api.set_down(true);
        let mut s = session();
        let st = s.execute("account.status", json!({})).unwrap();
        assert_eq!(st["access"]["reasonKind"], "neverVerified", "{st}");
        assert!(s.execute("file.new", json!({})).is_err());
        // Online, the same entry is confirmed and kept with its time.
        api.set_down(false);
        let st = s.execute("account.check", json!({})).unwrap();
        assert_eq!(st["access"]["state"], "granted", "{st}");
        assert!(turaexcel_account::Vault::get(vault.as_ref(), SERVER).unwrap().unwrap().verified.is_some());
    }

    #[test]
    fn without_a_required_sign_in_nothing_is_gated() {
        setup();
        let mut s = session();
        let st = s.execute("account.status", json!({})).unwrap();
        assert_eq!(st["signInRequired"], false);
        assert_eq!(st["access"]["open"], true);
        s.execute("file.new", json!({})).unwrap();
    }
}

#[cfg(test)]
mod author_tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use crate::Session;

    #[test]
    fn comments_are_signed_with_the_name_the_account_gives() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("account.author", json!({"name": " Ada Lovelace "})).unwrap();
        s.execute("review.newComment", json!({"cell": "A1", "text": "Check this"})).unwrap();
        let c = s.active().unwrap().wb.active().unwrap().comments.values().next().unwrap().author.clone();
        assert_eq!(c, "Ada Lovelace");
        assert!(s.execute("account.author", json!({"name": "  "})).is_err());
        assert!(s.execute("account.author", json!({"name": "a\nb"})).is_err());
        assert_eq!(s.prefs.user_name, "Ada Lovelace");
    }

    /// The desktop makes Book1 before the saved sign-in is read: its Author was the placeholder.
    #[test]
    fn a_blank_workbook_made_before_the_name_arrived_takes_it_as_author() {
        let mut s = Session::new();
        s.new_workbook();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": "kept"})).unwrap();
        let r = s.execute("account.author", json!({"name": "Ada Lovelace"})).unwrap();
        assert_eq!(r["workbooks"], 1);
        let docs = s.documents();
        assert_eq!(docs[0].wb.props.author, "Ada Lovelace");
        assert!(!docs[0].is_dirty(), "only who it is by changed, not the workbook");
        // A workbook with changes keeps what it had; it is saved under the name it was made with.
        assert_eq!(docs[1].wb.props.author, "TuraExcel User");
        s.new_workbook();
        assert_eq!(s.active().unwrap().wb.props.author, "Ada Lovelace");
    }
}
