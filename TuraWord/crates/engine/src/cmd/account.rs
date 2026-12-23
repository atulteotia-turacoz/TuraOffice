//! Sign-in to TuraWord through the account server, as commands (`crate::account`). The title bar's
//! account button, the Sign-in dialog and File › Account run these; so can the CLI and MCP.
//! Passwords are taken from the parameters and never returned; the token is never returned.

use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::account::{self, Op};
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("account.status", "Account", "File › Account", status)
            .params(r#"{} — who is signed in. The first call tries the sign-in saved in the keychain. Returns {"signedIn": bool, "user": {"id", "email", "displayName", "initials", "isAdmin"}|null, "server": string, "busy": string|null (the request running), "error": string|null (how the last request failed), "errorKind": "badInvite"|"other"|null, "notice": string|null, "signup": "invite"|"open"|"closed"|null (as account.signup last found), "available": bool, "access": {"state": "checking"|"granted"|"offline"|"blocked", "daysLeft"? (offline: days before the server must be reached), "email"? (offline), "reason"?, "reasonKind"?: "noSession"|"sessionEnded"|"noAccess"|"disabled"|"neverVerified"|"offlineTooLong" (blocked)}}; never the token. "access" is the sign-in rule the desktop app opens by: signed in and confirmed by the server, or confirmed in the last 7 days while the server can't be reached."#)
            .pure(),
        CommandSpec::new("account.signIn", "Sign In", "File › Account", sign_in)
            .params(r#"{"email": string, "password": string} — signs in to the account server and keeps the session in the keychain; the user name and initials follow the account's display name unless you typed your own in File › Options. The password is never returned. In the app it runs in the background and returns {"started": true}: follow it with account.status. Elsewhere it returns the status, or fails with the server's reason."#)
            .pure()
            .when(available),
        CommandSpec::new("account.register", "Create Account", "File › Account", register)
            .params(r#"{"email": string, "password": string (8 characters or more), "displayName": string, "inviteCode"?: string (needed when the server's sign-up is by invite: see account.signup)} — creates an account and signs in to it. A wrong, expired, revoked or used-up code fails with one message and status errorKind "badInvite". As account.signIn."#)
            .pure()
            .when(available),
        CommandSpec::new("account.signup", "Sign-up Mode", "File › Account", signup)
            .params(r#"{} — asks the account server who may create an account. Returns the status with "signup": "invite" (an invite code is needed), "open" or "closed"; in the app it runs in the background ({"started": true})."#)
            .pure()
            .when(available),
        CommandSpec::new("account.invites.create", "Create Invite", "File › Account › Invites and users", invites_create)
            .params(r#"{"uses"?: integer 1–1000 (default 1), "expiresDays"?: integer 1–365 (default: never expires), "label"?: string (up to 100 characters, to remember who it is for)} — administrators: makes an invite code. Returns {"code": "TURA-…", "invite": {"id", "label", "createdBy", "createdAt", "expiresAt", "maxUses", "uses", "status"}}: the code is in this result only and is never shown again. In the app it runs in the background and File › Account shows the code once."#)
            .pure()
            .when(admin_only),
        CommandSpec::new("account.invites.list", "Invites", "File › Account › Invites and users", invites_list)
            .params(r#"{} — administrators: the invites, newest first: {"invites": [{"id", "label", "createdBy", "createdAt" (Unix seconds), "expiresAt"|null, "maxUses", "uses", "status": "active"|"used"|"expired"|"revoked"}]}. Never a code."#)
            .pure()
            .when(admin_only),
        CommandSpec::new("account.invites.revoke", "Revoke Invite", "File › Account › Invites and users", invites_revoke)
            .params(r#"{"id": integer} — administrators: revokes an invite, so its code no longer creates accounts. Returns the invites as account.invites.list."#)
            .pure()
            .when(admin_only),
        CommandSpec::new("account.users.list", "Users", "File › Account › Invites and users", users_list)
            .params(r#"{} — administrators: the server's accounts: {"users": [{"id", "email", "displayName", "isAdmin", "disabled", "createdAt" (Unix seconds)}]}."#)
            .pure()
            .when(admin_only),
        CommandSpec::new("account.users.disable", "Disable User", "File › Account › Invites and users", users_disable)
            .params(r#"{"id": integer} — administrators: disables an account and ends its sessions; it can't sign in until enabled. You can't disable your own account or the last administrator. Returns the accounts as account.users.list."#)
            .pure()
            .when(admin_only),
        CommandSpec::new("account.users.enable", "Enable User", "File › Account › Invites and users", users_enable)
            .params(r#"{"id": integer} — administrators: lets a disabled account sign in again. Returns the accounts as account.users.list."#)
            .pure()
            .when(admin_only),
        CommandSpec::new("account.signOut", "Sign Out", "File › Account", sign_out)
            .params(r#"{} — ends the session on the server and forgets it on this computer (signed out here even when the server can't be reached)."#)
            .pure()
            .when(available),
        CommandSpec::new("account.update", "Account Name", "File › Account", update)
            .params(r#"{"displayName": string} — changes the account's display name (signed in)."#)
            .pure()
            .when(available),
        CommandSpec::new("account.changePassword", "Change Password", "File › Account", change_password)
            .params(r#"{"oldPassword": string, "newPassword": string (8 characters or more)} — changes the password and signs out the account's other sessions (signed in). Neither password is returned."#)
            .pure()
            .when(available),
        CommandSpec::new("account.server", "Account Server", "File › Options › General", set_server)
            .params(r#"{"url"?: string (https://…, or http:// to this computer; "" for the default https://turaoffice.turacoz.com)} — without `url` returns {"server", "setting", "override"}; with it, saves the setting. TURAWORD_ACCOUNT_SERVER (or the former WORDCRAFT_ACCOUNT_SERVER) overrides the setting."#)
            .pure(),
    ]
}

fn available(_: &Session) -> Option<&'static str> {
    if cfg!(target_arch = "wasm32") { Some("Accounts aren't available in the browser") } else { None }
}

/// Signed in as an administrator of the account server.
fn admin_only(s: &Session) -> Option<&'static str> {
    if let Some(why) = available(s) {
        return Some(why);
    }
    let Ok(server) = account::server(s) else { return Some("The account server address is not valid") };
    match account::user(&server) {
        None => Some("Sign in first"),
        Some(u) if !u.is_admin => Some("Only an administrator of the account server can do this"),
        Some(_) => None,
    }
}

fn server(s: &Session) -> Result<String, CmdError> {
    account::server(s).map_err(CmdError::Failed)
}

/// Runs `op`; the status afterwards, or `{"started": true}` plus the status while it runs on a thread.
fn run(s: &mut Session, op: Op) -> CmdResult {
    let server = server(s)?;
    let running = account::start(op, &server).map_err(CmdError::Failed)?;
    account::sync_author(s);
    let mut st = account::status(&server);
    if running && let Some(o) = st.as_object_mut() {
        o.insert("started".into(), json!(true));
    }
    Ok(st)
}

fn secret(v: &Value, k: &str) -> Result<Zeroizing<String>, CmdError> {
    match v.get(k) {
        Some(Value::String(x)) if !x.is_empty() => Ok(Zeroizing::new(x.clone())),
        _ => Err(CmdError::Params(format!("`{k}` (string) is required"))),
    }
}

fn status(s: &mut Session, _: &Value) -> CmdResult {
    let server = server(s)?;
    if available(s).is_none() {
        account::restore_once(&server);
    }
    account::sync_author(s);
    Ok(account::status(&server))
}

fn sign_in(s: &mut Session, v: &Value) -> CmdResult {
    let email = p::req_str(v, "email")?.trim().to_string();
    let password = secret(v, "password")?;
    turaword_account::check_email(&email).map_err(|e| CmdError::Params(e.to_string()))?;
    run(s, Op::SignIn { email, password })
}

fn register(s: &mut Session, v: &Value) -> CmdResult {
    let email = p::req_str(v, "email")?.trim().to_string();
    let password = secret(v, "password")?;
    let display_name = p::req_str(v, "displayName")?.trim().to_string();
    let invite_code = match v.get("inviteCode") {
        None | Some(Value::Null) => None,
        Some(Value::String(c)) => Some(c.trim().to_string()).filter(|c| !c.is_empty()).map(Zeroizing::new),
        Some(_) => return Err(CmdError::Params("`inviteCode` must be a string".into())),
    };
    turaword_account::check_email(&email).map_err(|e| CmdError::Params(e.to_string()))?;
    turaword_account::check_new_password(&password).map_err(|e| CmdError::Params(e.to_string()))?;
    turaword_account::check_display_name(&display_name).map_err(|e| CmdError::Params(e.to_string()))?;
    run(s, Op::Register { email, password, display_name, invite_code })
}

fn signup(s: &mut Session, _: &Value) -> CmdResult {
    run(s, Op::Signup)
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

fn id_param(v: &Value) -> Result<i64, CmdError> {
    v.get("id").and_then(Value::as_i64).ok_or_else(|| CmdError::Params("`id` (integer) is required".into()))
}

fn invites_create(s: &mut Session, v: &Value) -> CmdResult {
    let uses = match v.get("uses") {
        None | Some(Value::Null) => 1,
        Some(u) => u.as_i64().and_then(|u| i32::try_from(u).ok()).ok_or_else(|| CmdError::Params("`uses` must be an integer".into()))?,
    };
    let expires_days = match v.get("expiresDays") {
        None | Some(Value::Null) => None,
        Some(d) => Some(
            d.as_u64().and_then(|d| u32::try_from(d).ok()).ok_or_else(|| CmdError::Params("`expiresDays` must be a whole number of days".into()))?,
        ),
    };
    let label = match v.get("label") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(l)) => l.trim().to_string(),
        Some(_) => return Err(CmdError::Params("`label` must be a string".into())),
    };
    let new = turaword_account::NewInvite { uses, expires_days, label };
    turaword_account::check_new_invite(&new).map_err(|e| CmdError::Params(e.to_string()))?;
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

fn invites_list(s: &mut Session, _: &Value) -> CmdResult {
    let server = server(s)?;
    Ok(with_invites(run(s, Op::ListInvites)?, &server))
}

fn invites_revoke(s: &mut Session, v: &Value) -> CmdResult {
    let id = id_param(v)?;
    let server = server(s)?;
    Ok(with_invites(run(s, Op::RevokeInvite(id))?, &server))
}

fn users_list(s: &mut Session, _: &Value) -> CmdResult {
    let server = server(s)?;
    Ok(with_users(run(s, Op::ListUsers)?, &server))
}

fn set_disabled(s: &mut Session, v: &Value, disabled: bool) -> CmdResult {
    let id = id_param(v)?;
    let server = server(s)?;
    if disabled && account::user(&server).is_some_and(|u| u.id == id) {
        return Err(CmdError::Params("You can't disable your own account.".into()));
    }
    Ok(with_users(run(s, Op::SetDisabled { id, disabled })?, &server))
}

fn users_disable(s: &mut Session, v: &Value) -> CmdResult {
    set_disabled(s, v, true)
}

fn users_enable(s: &mut Session, v: &Value) -> CmdResult {
    set_disabled(s, v, false)
}

fn sign_out(s: &mut Session, _: &Value) -> CmdResult {
    run(s, Op::SignOut)
}

fn update(s: &mut Session, v: &Value) -> CmdResult {
    let display_name = p::req_str(v, "displayName")?.trim().to_string();
    turaword_account::check_display_name(&display_name).map_err(|e| CmdError::Params(e.to_string()))?;
    if account::user(&server(s)?).is_none() {
        return Err(CmdError::Disabled("account.update: you are not signed in".into()));
    }
    run(s, Op::Update { display_name })
}

fn change_password(s: &mut Session, v: &Value) -> CmdResult {
    let old = secret(v, "oldPassword")?;
    let new = secret(v, "newPassword")?;
    turaword_account::check_new_password(&new).map_err(|e| CmdError::Params(e.to_string()))?;
    if account::user(&server(s)?).is_none() {
        return Err(CmdError::Disabled("account.changePassword: you are not signed in".into()));
    }
    run(s, Op::ChangePassword { old, new })
}

fn set_server(s: &mut Session, v: &Value) -> CmdResult {
    match v.get("url") {
        None | Some(Value::Null) => {}
        Some(Value::String(u)) => {
            s.prefs.account_server = if u.trim().is_empty() { String::new() } else { turaword_account::check_server(u).map_err(CmdError::Params)? };
        }
        Some(_) => return Err(CmdError::Params("`url` must be a string".into())),
    }
    let over = turaword_account::server_env();
    Ok(json!({"server": account::server(s).ok(), "setting": s.prefs.account_server, "override": over}))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    use serde_json::json;
    use turaword_account::fake::FakeApi;
    use turaword_account::{Api as _, MemoryVault};

    use crate::Session;
    use crate::account;

    /// The account is app-wide state: one test at a time.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    fn setup() -> (MutexGuard<'static, ()>, FakeApi, Arc<MemoryVault>) {
        let guard = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        account::isolate_this_thread();
        let api = FakeApi::new();
        let vault = Arc::new(MemoryVault::new());
        let a = api.clone();
        account::set_api(Some(Arc::new(move |_: &str| Box::new(a.clone()) as Box<dyn turaword_account::Api>)));
        account::set_vault(vault.clone());
        account::set_background(None);
        account::reset();
        (guard, api, vault)
    }

    fn session() -> Session {
        let mut s = Session::new(crate::doc::Document::from_text("x"));
        s.prefs.account_server = "http://127.0.0.1:8787".into();
        s
    }

    #[test]
    fn register_sign_in_and_sign_out_follow_the_author_and_keep_no_secret() {
        let (_g, api, vault) = setup();
        let mut s = session();
        s.author = "Default Name".into();
        let st = s.run("account.status", &json!({})).unwrap();
        assert_eq!(st["signedIn"], false);

        let r = s.run("account.register", &json!({"email": "Ada@Example.com", "password": "correct horse", "displayName": "Ada Lovelace"})).unwrap();
        assert_eq!(r["signedIn"], true);
        assert_eq!(r["user"]["email"], "ada@example.com");
        let text = r.to_string();
        assert!(!text.contains("correct horse") && !text.contains("fake-token"), "a secret leaked: {text}");
        // The author follows the account, and the session stays for the next run.
        assert_eq!(s.author, "Ada Lovelace");
        assert_eq!(s.user_initials(), "AL");
        assert_eq!(vault.len(), 1);

        s.run("account.update", &json!({"displayName": "Ada King"})).unwrap();
        assert_eq!(s.author, "Ada King");

        let out = s.run("account.signOut", &json!({})).unwrap();
        assert_eq!(out["signedIn"], false);
        assert!(vault.is_empty());
        assert_eq!(api.sessions(), 0);
        // The name stays as it was.
        assert_eq!(s.author, "Ada King");
    }

    #[test]
    fn a_name_typed_in_options_wins_over_the_account() {
        let (_g, api, _) = setup();
        api.register("bob@example.com", "long enough", "Bob Builder", None).unwrap();
        let mut s = session();
        s.run("file.setAuthor", &json!({"name": "Robert"})).unwrap();
        s.run("account.signIn", &json!({"email": "bob@example.com", "password": "long enough"})).unwrap();
        assert_eq!(s.author, "Robert");
    }

    /// The text and parent of each comment, with its author and initials, by id.
    fn comments_of(doc: &crate::doc::Document) -> Vec<(String, Option<u32>, String, String)> {
        doc.comments.values().map(|c| (doc.plain_text(crate::doc::StoryRef::Part(c.part)), c.parent, c.author.clone(), c.initials.clone())).collect()
    }

    /// A comment and a reply made after signing in carry the account's name and initials, and
    /// two people's comments in one file keep their own names through a save and reopen.
    #[test]
    fn comments_after_sign_in_carry_the_accounts_name_through_a_save() {
        let (_g, api, _) = setup();
        api.register("ada@example.com", "correct horse", "Ada Lovelace", None).unwrap();
        api.register("bob@example.com", "long enough", "Bob Builder", None).unwrap();
        let mut s = session();
        s.author = "Default Name".into();
        s.run("document.setText", &json!({"text": "one two"})).unwrap();
        s.run("account.signIn", &json!({"email": "ada@example.com", "password": "correct horse"})).unwrap();
        s.run("select.text", &json!({"text": "one"})).unwrap();
        let first = s.run("review.newComment", &json!({"text": "Ada's comment"})).unwrap()["id"].as_u64().unwrap();
        s.run("review.reply", &json!({"id": first, "text": "Ada's reply"})).unwrap();
        // Someone else signs in on the same copy and comments on the same file.
        s.run("account.signOut", &json!({})).unwrap();
        s.run("account.signIn", &json!({"email": "bob@example.com", "password": "long enough"})).unwrap();
        s.run("select.text", &json!({"text": "two"})).unwrap();
        s.run("review.newComment", &json!({"text": "Bob's comment"})).unwrap();
        s.run("review.reply", &json!({"id": first, "text": "Bob's reply"})).unwrap();

        let saved = turaword_docx::write(&s.doc).unwrap();
        let reopened = turaword_docx::read(&saved).unwrap();
        let mut got = comments_of(&reopened);
        got.sort();
        let first = reopened
            .comments
            .iter()
            .find(|(_, c)| c.parent.is_none() && reopened.plain_text(crate::doc::StoryRef::Part(c.part)) == "Ada's comment")
            .map(|(k, _)| *k);
        let ada = |text: &str, parent| (text.to_owned(), parent, "Ada Lovelace".to_owned(), "AL".to_owned());
        let bob = |text: &str, parent| (text.to_owned(), parent, "Bob Builder".to_owned(), "BB".to_owned());
        let mut want = vec![ada("Ada's comment", None), ada("Ada's reply", first), bob("Bob's comment", None), bob("Bob's reply", first)];
        want.sort();
        assert_eq!(got, want, "each comment and reply keeps its own author and its thread");
    }

    /// The browser version's account names comments by the same rule as the desktop sign-in: a
    /// name typed in Options wins, and a protected document keeps the name it was opened with.
    #[test]
    fn the_browser_account_name_follows_the_same_rule() {
        let mut s = session();
        s.author = "Default Name".into();
        account::follow_name(&mut s, " Ada Lovelace ", "AL");
        assert_eq!((s.author.as_str(), s.user_initials()), ("Ada Lovelace", "AL".to_owned()));
        account::follow_name(&mut s, "  ", "X");
        assert_eq!(s.author, "Ada Lovelace", "a blank name changes nothing");

        let mut protected = session();
        protected.author = "Default Name".into();
        protected.doc.settings.protection = Some("comments".into());
        account::follow_name(&mut protected, "Ada Lovelace", "AL");
        assert_eq!(protected.author, "Default Name", "a protected document keeps its user name");

        let mut own = session();
        own.run("file.setAuthor", &json!({"name": "Robert"})).unwrap();
        account::follow_name(&mut own, "Bob Builder", "BB");
        assert_eq!(own.author, "Robert", "the name typed in Options wins");
    }

    #[test]
    fn failures_are_reported_and_leave_the_app_signed_out() {
        let (_g, api, _) = setup();
        let mut s = session();
        api.register("eve@example.com", "long enough", "Eve", None).unwrap();
        let e = s.run("account.signIn", &json!({"email": "eve@example.com", "password": "nope nope"})).unwrap_err();
        assert!(e.to_string().contains("email or password is wrong"), "{e}");
        api.set_down(true);
        let e = s.run("account.signIn", &json!({"email": "eve@example.com", "password": "long enough"})).unwrap_err();
        assert!(e.to_string().contains("Can't reach"), "{e}");
        let st = s.run("account.status", &json!({})).unwrap();
        assert_eq!(st["signedIn"], false);
        assert!(st["error"].is_string());
        // Bad input is refused before anything is sent.
        assert!(s.run("account.register", &json!({"email": "x@y.z", "password": "short", "displayName": "X"})).is_err());
        assert!(s.run("account.update", &json!({"displayName": "X"})).is_err());
    }

    #[test]
    fn a_saved_sign_in_is_picked_up_and_an_ended_one_forgotten() {
        let (_g, api, vault) = setup();
        api.register("ada@example.com", "correct horse", "Ada", None).unwrap();
        let mut s = session();
        s.run("account.signIn", &json!({"email": "ada@example.com", "password": "correct horse"})).unwrap();
        // A new run: memory forgotten, the vault kept.
        account::reset();
        let st = s.run("account.status", &json!({})).unwrap();
        assert_eq!(st["signedIn"], true);
        // The password changes elsewhere and this session ends there.
        account::reset();
        let other = api.login("ada@example.com", "correct horse").unwrap().0;
        api.change_password(&other, "correct horse", "battery staple").unwrap();
        let st = s.run("account.status", &json!({})).unwrap();
        assert_eq!(st["signedIn"], false);
        assert!(vault.is_empty());
    }

    #[test]
    fn invite_codes_and_admin_commands() {
        let (_g, api, _) = setup();
        api.set_signup(turaword_account::SignupMode::Invite);
        api.add_user("root@example.com", "root password", "Root Admin", true);
        let mut s = session();
        let st = s.run("account.signup", &json!({})).unwrap();
        assert_eq!(st["signup"], "invite");
        // Without a code, or with a wrong one: the one message, marked as an invite problem.
        let e = s.run("account.register", &json!({"email": "ada@example.com", "password": "correct horse", "displayName": "Ada"})).unwrap_err();
        assert!(e.to_string().contains("invite code"), "{e}");
        assert_eq!(s.run("account.status", &json!({})).unwrap()["errorKind"], "badInvite");
        // Not signed in, and signed in without the role: the admin commands are refused.
        assert!(s.run("account.invites.create", &json!({})).is_err());

        s.run("account.signIn", &json!({"email": "root@example.com", "password": "root password"})).unwrap();
        assert_eq!(s.run("account.status", &json!({})).unwrap()["user"]["isAdmin"], true);
        let made = s.run("account.invites.create", &json!({"uses": 2, "expiresDays": 7, "label": "Ada"})).unwrap();
        let code = made["code"].as_str().unwrap().to_string();
        assert_eq!(made["invite"]["maxUses"], 2);
        assert_eq!(made["invite"]["label"], "Ada");
        // The code is in that result only.
        assert!(account::take_fresh_code().is_none());
        let list = s.run("account.invites.list", &json!({})).unwrap();
        assert!(!list.to_string().contains(&code));
        assert_eq!(list["invites"].as_array().unwrap().len(), 1);
        assert!(s.run("account.invites.create", &json!({"uses": 0})).is_err());
        assert!(s.run("account.invites.create", &json!({"expiresDays": 400})).is_err());

        s.run("account.signOut", &json!({})).unwrap();
        s.run("account.register", &json!({"email": "ada@example.com", "password": "correct horse", "displayName": "Ada", "inviteCode": code}))
            .unwrap();
        assert_eq!(s.run("account.status", &json!({})).unwrap()["user"]["isAdmin"], false);
        let e = s.run("account.invites.list", &json!({})).unwrap_err();
        assert!(e.to_string().contains("administrator"), "{e}");

        s.run("account.signOut", &json!({})).unwrap();
        s.run("account.signIn", &json!({"email": "root@example.com", "password": "root password"})).unwrap();
        let users = s.run("account.users.list", &json!({})).unwrap();
        let ada = users["users"].as_array().unwrap().iter().find(|u| u["email"] == "ada@example.com").unwrap()["id"].as_i64().unwrap();
        let me = s.run("account.status", &json!({})).unwrap()["user"]["id"].as_i64().unwrap();
        assert!(s.run("account.users.disable", &json!({"id": me})).is_err());
        let after = s.run("account.users.disable", &json!({"id": ada})).unwrap();
        assert!(after["users"].as_array().unwrap().iter().any(|u| u["id"] == ada && u["disabled"] == true));
        let after = s.run("account.users.enable", &json!({"id": ada})).unwrap();
        assert!(after["users"].as_array().unwrap().iter().any(|u| u["id"] == ada && u["disabled"] == false));
        let id = made["invite"]["id"].as_i64().unwrap();
        let r = s.run("account.invites.revoke", &json!({"id": id})).unwrap();
        assert_eq!(r["invites"][0]["status"], "revoked");
        // Signing out forgets what the administrator saw.
        s.run("account.signOut", &json!({})).unwrap();
        assert!(account::invites("http://127.0.0.1:8787").is_none());
    }

    #[test]
    fn the_server_setting_refuses_plain_http_to_another_computer() {
        let (_g, _, _) = setup();
        let mut s = session();
        assert!(s.run("account.server", &json!({"url": "http://accounts.example.com"})).is_err());
        let r = s.run("account.server", &json!({"url": "https://accounts.example.com/"})).unwrap();
        assert_eq!(r["setting"], "https://accounts.example.com");
        let r = s.run("account.server", &json!({"url": ""})).unwrap();
        assert_eq!(r["setting"], "");
    }

    /// A session kept from an earlier run, confirmed `ago` before now.
    fn kept_session(api: &FakeApi, vault: &MemoryVault, ago: chrono::TimeDelta) {
        api.register("ada@example.com", "correct horse", "Ada", None).unwrap();
        let (token, user) = api.login("ada@example.com", "correct horse").unwrap();
        let at = chrono::DateTime::from_timestamp(i64::try_from(crate::cmd::now_unix()).unwrap(), 0).unwrap() - ago;
        turaword_account::Vault::put(vault, "http://127.0.0.1:8787", &turaword_account::SessionRecord::verified(token, &user, at)).unwrap();
    }

    #[test]
    fn the_status_reports_the_sign_in_rule() {
        let (_g, api, vault) = setup();
        let mut s = session();
        // Nobody signed in: blocked.
        let st = s.run("account.status", &json!({})).unwrap();
        assert_eq!(st["access"]["state"], "blocked");
        assert_eq!(st["access"]["reasonKind"], "noSession");
        // Signing in lifts it.
        api.register("bob@example.com", "long enough", "Bob", None).unwrap();
        let st = s.run("account.signIn", &json!({"email": "bob@example.com", "password": "long enough"})).unwrap();
        assert_eq!(st["access"]["state"], "granted");
        // The check time is kept with the token, for the offline days.
        let kept = turaword_account::Vault::get(vault.as_ref(), "http://127.0.0.1:8787").unwrap().unwrap();
        assert!(kept.last_verified.is_some() && kept.email.as_deref() == Some("bob@example.com"));
        let st = s.run("account.signOut", &json!({})).unwrap();
        assert_eq!(st["access"]["reasonKind"], "noSession");
    }

    #[test]
    fn offline_a_recent_check_keeps_the_app_open() {
        let (_g, api, vault) = setup();
        kept_session(&api, &vault, chrono::TimeDelta::days(2));
        api.set_down(true);
        let mut s = session();
        let st = s.run("account.status", &json!({})).unwrap();
        assert_eq!(st["access"]["state"], "offline");
        assert_eq!(st["access"]["daysLeft"], 5);
        assert_eq!(st["access"]["email"], "ada@example.com");
        assert_eq!(vault.len(), 1, "a session that can't be checked is kept");
    }

    #[test]
    fn offline_after_seven_days_the_server_must_be_reached() {
        let (_g, api, vault) = setup();
        let mut s = session();
        kept_session(&api, &vault, chrono::TimeDelta::days(8));
        api.set_down(true);
        let st = s.run("account.status", &json!({})).unwrap();
        assert_eq!(st["access"]["reasonKind"], "offlineTooLong");
        // Back online, the same session works again and its time is renewed.
        api.set_down(false);
        account::recheck("http://127.0.0.1:8787");
        assert_eq!(account::access("http://127.0.0.1:8787"), Some(turaword_account::Access::Granted));
    }

    #[test]
    fn a_refusal_blocks_and_forgets_the_session() {
        let (_g, api, vault) = setup();
        kept_session(&api, &vault, chrono::TimeDelta::hours(1));
        let mut s = session();
        assert_eq!(s.run("account.status", &json!({})).unwrap()["access"]["state"], "granted");
        api.set_apps("ada@example.com", &["turappt"]);
        account::recheck("http://127.0.0.1:8787");
        let st = s.run("account.status", &json!({})).unwrap();
        assert_eq!(st["access"]["reasonKind"], "noAccess");
        assert_eq!(st["signedIn"], false);
        assert!(vault.is_empty());
        // Signing in again is refused too, and keeps nothing.
        let e = s.run("account.signIn", &json!({"email": "ada@example.com", "password": "correct horse"})).unwrap_err();
        assert!(e.to_string().contains("can't use TuraWord"), "{e}");
        assert!(vault.is_empty());
        // A disabled account.
        api.set_apps("ada@example.com", &["turaword"]);
        s.run("account.signIn", &json!({"email": "ada@example.com", "password": "correct horse"})).unwrap();
        api.set_disabled("ada@example.com", true);
        account::recheck("http://127.0.0.1:8787");
        assert_eq!(s.run("account.status", &json!({})).unwrap()["access"]["reasonKind"], "sessionEnded");
        let e = s.run("account.signIn", &json!({"email": "ada@example.com", "password": "correct horse"})).unwrap_err();
        assert!(e.to_string().contains("disabled"), "{e}");
    }

    #[test]
    fn in_the_background_a_request_returns_at_once_and_finishes_later() {
        let (_g, api, _) = setup();
        api.register("ada@example.com", "correct horse", "Ada", None).unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let tx = Mutex::new(tx);
        account::set_background(Some(Arc::new(move || {
            let _ = tx.lock().unwrap_or_else(PoisonError::into_inner).send(());
        })));
        let mut s = session();
        let r = s.run("account.signIn", &json!({"email": "ada@example.com", "password": "correct horse"})).unwrap();
        assert_eq!(r["started"], true);
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        account::set_background(None);
        account::sync_author(&mut s);
        assert_eq!(s.author, "Ada");
    }
}
