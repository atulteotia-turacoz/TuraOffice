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
            .params(r#"{} — who is signed in. The first call tries the sign-in saved in the keychain. Returns {"signedIn": bool, "user": {"id", "email", "displayName", "initials"}|null, "server": string, "busy": string|null (the request running), "error": string|null (how the last request failed), "notice": string|null, "available": bool}; never the token."#)
            .pure(),
        CommandSpec::new("account.signIn", "Sign In", "File › Account", sign_in)
            .params(r#"{"email": string, "password": string} — signs in to the account server and keeps the session in the keychain; the user name and initials follow the account's display name unless you typed your own in File › Options. The password is never returned. In the app it runs in the background and returns {"started": true}: follow it with account.status. Elsewhere it returns the status, or fails with the server's reason."#)
            .pure()
            .when(available),
        CommandSpec::new("account.register", "Create Account", "File › Account", register)
            .params(r#"{"email": string, "password": string (8 characters or more), "displayName": string} — creates an account and signs in to it. As account.signIn."#)
            .pure()
            .when(available),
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
            .params(r#"{"url"?: string (https://…, or http:// to this computer; "" for the default http://127.0.0.1:8787)} — without `url` returns {"server", "setting", "override"}; with it, saves the setting. TURAWORD_ACCOUNT_SERVER overrides the setting."#)
            .pure(),
    ]
}

fn available(_: &Session) -> Option<&'static str> {
    if cfg!(target_arch = "wasm32") { Some("Accounts aren't available in the browser") } else { None }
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
    wordcraft_account::check_email(&email).map_err(|e| CmdError::Params(e.to_string()))?;
    run(s, Op::SignIn { email, password })
}

fn register(s: &mut Session, v: &Value) -> CmdResult {
    let email = p::req_str(v, "email")?.trim().to_string();
    let password = secret(v, "password")?;
    let display_name = p::req_str(v, "displayName")?.trim().to_string();
    wordcraft_account::check_email(&email).map_err(|e| CmdError::Params(e.to_string()))?;
    wordcraft_account::check_new_password(&password).map_err(|e| CmdError::Params(e.to_string()))?;
    wordcraft_account::check_display_name(&display_name).map_err(|e| CmdError::Params(e.to_string()))?;
    run(s, Op::Register { email, password, display_name })
}

fn sign_out(s: &mut Session, _: &Value) -> CmdResult {
    run(s, Op::SignOut)
}

fn update(s: &mut Session, v: &Value) -> CmdResult {
    let display_name = p::req_str(v, "displayName")?.trim().to_string();
    wordcraft_account::check_display_name(&display_name).map_err(|e| CmdError::Params(e.to_string()))?;
    if account::user(&server(s)?).is_none() {
        return Err(CmdError::Disabled("account.update: you are not signed in".into()));
    }
    run(s, Op::Update { display_name })
}

fn change_password(s: &mut Session, v: &Value) -> CmdResult {
    let old = secret(v, "oldPassword")?;
    let new = secret(v, "newPassword")?;
    wordcraft_account::check_new_password(&new).map_err(|e| CmdError::Params(e.to_string()))?;
    if account::user(&server(s)?).is_none() {
        return Err(CmdError::Disabled("account.changePassword: you are not signed in".into()));
    }
    run(s, Op::ChangePassword { old, new })
}

fn set_server(s: &mut Session, v: &Value) -> CmdResult {
    match v.get("url") {
        None | Some(Value::Null) => {}
        Some(Value::String(u)) => {
            s.prefs.account_server =
                if u.trim().is_empty() { String::new() } else { wordcraft_account::check_server(u).map_err(CmdError::Params)? };
        }
        Some(_) => return Err(CmdError::Params("`url` must be a string".into())),
    }
    #[cfg(not(target_arch = "wasm32"))]
    let over = std::env::var(wordcraft_account::SERVER_ENV).ok().filter(|e| !e.trim().is_empty());
    #[cfg(target_arch = "wasm32")]
    let over: Option<String> = None;
    Ok(json!({"server": account::server(s).ok(), "setting": s.prefs.account_server, "override": over}))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    use serde_json::json;
    use wordcraft_account::fake::FakeApi;
    use wordcraft_account::{Api as _, MemoryVault};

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
        account::set_api(Some(Arc::new(move |_: &str| Box::new(a.clone()) as Box<dyn wordcraft_account::Api>)));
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
        api.register("bob@example.com", "long enough", "Bob Builder").unwrap();
        let mut s = session();
        s.run("file.setAuthor", &json!({"name": "Robert"})).unwrap();
        s.run("account.signIn", &json!({"email": "bob@example.com", "password": "long enough"})).unwrap();
        assert_eq!(s.author, "Robert");
    }

    #[test]
    fn failures_are_reported_and_leave_the_app_signed_out() {
        let (_g, api, _) = setup();
        let mut s = session();
        api.register("eve@example.com", "long enough", "Eve").unwrap();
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
        api.register("ada@example.com", "correct horse", "Ada").unwrap();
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
    fn the_server_setting_refuses_plain_http_to_another_computer() {
        let (_g, _, _) = setup();
        let mut s = session();
        assert!(s.run("account.server", &json!({"url": "http://accounts.example.com"})).is_err());
        let r = s.run("account.server", &json!({"url": "https://accounts.example.com/"})).unwrap();
        assert_eq!(r["setting"], "https://accounts.example.com");
        let r = s.run("account.server", &json!({"url": ""})).unwrap();
        assert_eq!(r["setting"], "");
    }

    #[test]
    fn in_the_background_a_request_returns_at_once_and_finishes_later() {
        let (_g, api, _) = setup();
        api.register("ada@example.com", "correct horse", "Ada").unwrap();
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
