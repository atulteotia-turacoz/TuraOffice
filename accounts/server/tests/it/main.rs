//! The whole path: an in-process server and the app's own client (`turaword-account`'s
//! `HttpApi`) over real HTTP on this computer. The same scenario runs against memory always and
//! against PostgreSQL when `TURAOFFICE_TEST_DATABASE_URL` (or the old `TURAWORD_TEST_DATABASE_URL`)
//! is set, in a schema of its own that is dropped afterwards.

mod assist;
mod canva;
mod connector;
mod documents;
mod grammar;
mod links;
mod roles_site;
mod templates;
mod web_apps;

use std::time::Duration;

use turaoffice_server::pg::PgStore;
use turaoffice_server::{
    AssistOrg, Limits, MemoryStore, NewInvite, NewUser, OrgSettings, Role, Running, Signup, Store, StoreError, all_apps, cli, crypto,
    start_configured, start_in_background,
};
use turaword_account::{Api, Error, HttpApi, SignupMode, Token};

fn memory_server(limits: Limits) -> Running {
    start_in_background(|| async { Ok(MemoryStore::new()) }, limits, Signup::Open).unwrap()
}

/// Limits no test here reaches by accident.
fn roomy() -> Limits {
    let quarter = Duration::from_secs(900);
    Limits { per_email: (100, quarter), per_address: (1000, quarter), registrations: (1000, quarter) }
}

const ROOT: &str = "root@example.com";
const ROOT_PASSWORD: &str = "root password";
/// An invite whose expiry has passed, made straight in the store.
const EXPIRED_CODE: &str = "TURA-2345-6789-ABCD-EFGH";

/// The first superadmin and an expired invite, as the command line would make them.
async fn seed<S: Store>(store: S) -> Result<S, String> {
    let h = crypto::hash_password(ROOT_PASSWORD)?;
    let root =
        NewUser { email: ROOT.into(), display_name: "Root Admin".into(), password_hash: h, invite: None, role: Role::Superadmin, apps: all_apps() };
    store.create_user(root).await.map_err(|e| format!("{e:?}"))?;
    let code_hash = crypto::typed_invite_hash(EXPIRED_CODE).ok_or("bad code")?;
    store
        .create_invite(NewInvite {
            code_hash,
            label: "old".into(),
            created_by: None,
            expires_in: Some(Duration::ZERO),
            max_uses: 5,
            apps: all_apps(),
        })
        .await
        .map_err(|e| format!("{e:?}"))?;
    Ok(store)
}

/// Sign-up by invite, the admin API and disabled accounts: the scenario every store must pass.
fn invites_and_admins(api: &HttpApi) {
    assert_eq!(api.signup_mode().unwrap(), SignupMode::Invite);
    let (root, me) = api.login(ROOT, ROOT_PASSWORD).unwrap();
    assert!(me.is_admin);
    assert!(api.me(&root).unwrap().is_admin);

    // No code, a made-up code, a malformed one and an expired one all get the same answer.
    for code in [None, Some("TURA-ZZZZ-ZZZZ-ZZZZ-ZZZZ"), Some("hello"), Some(EXPIRED_CODE)] {
        assert_eq!(api.register("eve@example.com", "long enough", "Eve", code).unwrap_err(), Error::BadInvite, "{code:?}");
    }

    // A single-use code works once, however it is typed.
    let made = api.create_invite(&root, &turaword_account::NewInvite { uses: 1, expires_days: Some(7), label: "Ada".into() }).unwrap();
    assert!(made.code.starts_with("TURA-"));
    assert_eq!(made.invite.status, "active");
    assert!(made.invite.expires_at.is_some());
    let typed = made.code.to_lowercase().replace('-', " ");
    let ada = api.register("ada@example.com", "correct horse", "Ada", Some(&typed)).unwrap();
    assert!(!ada.is_admin);
    assert_eq!(api.register("bob@example.com", "long enough", "Bob", Some(&made.code)).unwrap_err(), Error::BadInvite);
    // The list shows it used, and never a code.
    let list = api.list_invites(&root).unwrap();
    let row = list.iter().find(|i| i.id == made.invite.id).unwrap();
    assert_eq!((row.uses, row.status.as_str()), (1, "used"));
    assert!(list.iter().any(|i| i.status == "expired"));

    // A taken email doesn't use up the code.
    let again = api.create_invite(&root, &turaword_account::NewInvite { uses: 1, expires_days: None, label: String::new() }).unwrap();
    assert!(matches!(api.register("ada@example.com", "correct horse", "Ada", Some(&again.code)), Err(Error::Rejected(_))));
    api.register("bob@example.com", "long enough", "Bob", Some(&again.code)).unwrap();

    // A revoked code is refused.
    let revoked = api.create_invite(&root, &turaword_account::NewInvite { uses: 5, expires_days: None, label: "r".into() }).unwrap();
    assert_eq!(api.revoke_invite(&root, revoked.invite.id).unwrap().status, "revoked");
    assert_eq!(api.register("carol@example.com", "long enough", "Carol", Some(&revoked.code)).unwrap_err(), Error::BadInvite);

    // Many people at once with a single-use code: exactly one account is made.
    let race = api.create_invite(&root, &turaword_account::NewInvite { uses: 1, expires_days: None, label: "race".into() }).unwrap();
    let code = race.code.to_string();
    let results: Vec<Result<turaword_account::User, Error>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..8)
            .map(|n| {
                let code = code.clone();
                scope.spawn(move || api.register(&format!("racer{n}@example.com"), "long enough", "Racer", Some(&code)))
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1, "{results:?}");
    assert!(results.iter().filter(|r| r.is_err()).all(|r| r.as_ref().unwrap_err() == &Error::BadInvite));
    let users = api.list_users(&root).unwrap();
    assert_eq!(users.iter().filter(|u| u.email.starts_with("racer")).count(), 1);

    // Someone who isn't an administrator can't reach the admin API.
    let (ada_token, _) = api.login("ada@example.com", "correct horse").unwrap();
    let forbidden = |r: Result<(), Error>| assert!(matches!(r, Err(Error::Rejected(_))), "{r:?}");
    forbidden(api.list_invites(&ada_token).map(|_| ()));
    forbidden(api.list_users(&ada_token).map(|_| ()));
    forbidden(api.create_invite(&ada_token, &turaword_account::NewInvite { uses: 1, expires_days: None, label: String::new() }).map(|_| ()));
    forbidden(api.revoke_invite(&ada_token, race.invite.id).map(|_| ()));
    forbidden(api.set_user_disabled(&ada_token, me.id, true).map(|_| ()));

    // Disabling ends the account's sessions and keeps it out; enabling lets it back in.
    let off = api.set_user_disabled(&root, ada.id, true).unwrap();
    assert!(off.disabled);
    assert_eq!(api.me(&ada_token).unwrap_err(), Error::NotSignedIn);
    assert!(matches!(api.login("ada@example.com", "correct horse"), Err(Error::Disabled(_))));
    // A wrong password still says only that, so disabled accounts can't be found out.
    assert_eq!(api.login("ada@example.com", "wrong horse").unwrap_err(), Error::WrongLogin);
    assert!(!api.set_user_disabled(&root, ada.id, false).unwrap().disabled);
    let (back, _) = api.login("ada@example.com", "correct horse").unwrap();
    assert!(api.me(&back).is_ok());

    // An administrator can't lock themself out.
    assert!(matches!(api.set_user_disabled(&root, me.id, true), Err(Error::Rejected(_))));
    assert!(api.me(&root).is_ok());
}

/// The server's command line, straight against a store.
async fn command_line<S: Store>(store: &S) {
    command_line_admins(store).await;
    command_line_apps(store).await;
    command_line_invites(store).await;
    command_line_accounts(store).await;
    command_line_settings(store).await;
}

/// The organisation's sharing and online resources settings (migration 10) on the command line.
async fn command_line_settings<S: Store>(store: &S) {
    assert_eq!(store.org_settings().await.unwrap(), OrgSettings { anyone_links: false, online_resources: true });
    let out = run(store, "settings").await.unwrap();
    assert!(out.contains("Links for anyone (no sign-in): not allowed; online resources in the apps: allowed."), "{out}");
    let out = run(store, "settings --anyone-links yes --online-resources no").await.unwrap();
    assert!(out.contains("Links for anyone (no sign-in): allowed; online resources in the apps: not allowed."), "{out}");
    assert_eq!(store.org_settings().await.unwrap(), OrgSettings { anyone_links: true, online_resources: false });
    run(store, "settings --online-resources yes").await.unwrap();
    assert_eq!(store.org_settings().await.unwrap(), OrgSettings { anyone_links: true, online_resources: true });
    assert!(run(store, "settings --anyone-links maybe").await.is_err());
    assert!(run(store, "settings --frobnicate").await.is_err());
    run(store, "settings --anyone-links no").await.unwrap();
    assert_eq!(store.org_settings().await.unwrap(), OrgSettings::default());
}

/// Runs a command line (words split at spaces); every password asked is "typed password".
async fn run<S: Store>(store: &S, args: &str) -> Result<String, String> {
    let args: Vec<String> = args.split(' ').map(str::to_string).collect();
    let mut out = Vec::new();
    let mut ask = |_: &str, _: bool| Ok("typed password".to_string());
    cli::run(store, &args, &mut ask, &mut out).await?;
    Ok(String::from_utf8(out).unwrap())
}

async fn command_line_admins<S: Store>(store: &S) {
    run(store, "superadmin create --email first@example.com --name First").await.unwrap();
    assert!(run(store, "superadmin create --email first@example.com").await.unwrap_err().contains("already exists"));
    // The only superadmin stays one, and stays able to sign in.
    let last = "at least one superadmin";
    assert!(run(store, "user role --email first@example.com --role admin").await.unwrap_err().contains(last));
    assert!(run(store, "user disable --email first@example.com").await.unwrap_err().contains(last));
    assert!(run(store, "user delete --email first@example.com").await.unwrap_err().contains(last));
    run(store, "admin create --email second@example.com").await.unwrap();
    assert_eq!(store.find_account("second@example.com").await.unwrap().unwrap().user.role, Role::Admin);
    run(store, "admin revoke --email second@example.com").await.unwrap();
    assert_eq!(store.find_account("second@example.com").await.unwrap().unwrap().user.role, Role::User);
    run(store, "superadmin grant --email second@example.com").await.unwrap();
    run(store, "user role --email first@example.com --role admin").await.unwrap();
    assert!(run(store, "user disable --email second@example.com").await.unwrap_err().contains(last));
    run(store, "superadmin grant --email first@example.com").await.unwrap();
    run(store, "user disable --email second@example.com").await.unwrap();
    // A disabled superadmin doesn't count: the other is now the last.
    assert!(run(store, "user role --email first@example.com --role user").await.is_err());
    run(store, "user enable --email second@example.com").await.unwrap();
    assert!(run(store, "user role --email first@example.com --role owner").await.is_err());
}

/// App access, and the list shows it.
async fn command_line_apps<S: Store>(store: &S) {
    run(store, "admin create --email third@example.com").await.unwrap();
    run(store, "user apps --email third@example.com --apps turappt").await.unwrap();
    assert_eq!(store.find_account("third@example.com").await.unwrap().unwrap().user.apps, vec!["turappt".to_string()]);
    assert!(run(store, "user apps --email third@example.com --apps excel").await.is_err());
    run(store, "user apps --email third@example.com --apps turaexcel,turaword").await.unwrap();
    assert_eq!(store.find_account("third@example.com").await.unwrap().unwrap().user.apps, vec!["turaword".to_string(), "turaexcel".to_string()]);
    run(store, "user apps --email third@example.com --apps none").await.unwrap();
    assert!(store.find_account("third@example.com").await.unwrap().unwrap().user.apps.is_empty());
    let list = run(store, "user list").await.unwrap();
    assert!(list.contains("superadmin") && list.contains("third@example.com"), "{list}");
    // The AI assistant, off and on for one account.
    run(store, "user assist --email third@example.com --enabled no").await.unwrap();
    assert!(store.find_account("third@example.com").await.unwrap().unwrap().assist_disabled);
    assert!(store.assist_of(store.find_account("third@example.com").await.unwrap().unwrap().user.id).await.unwrap().disabled);
    run(store, "user assist --email third@example.com --enabled yes").await.unwrap();
    assert!(!store.find_account("third@example.com").await.unwrap().unwrap().assist_disabled);
    assert!(run(store, "user assist --email third@example.com --enabled maybe").await.is_err());
    command_line_assist(store).await;
    run(store, "user delete --email third@example.com").await.unwrap();
    assert!(store.find_account("third@example.com").await.unwrap().is_none());
}

/// The AI assistant's consent in the store and the organisation-wide switch (migration 8).
async fn command_line_assist<S: Store>(store: &S) {
    // Consent: recorded with the notice version and its time, withdrawn, and on the account.
    let third = store.find_account("third@example.com").await.unwrap().unwrap().user.id;
    assert!(store.assist_of(third).await.unwrap().consent.is_none());
    let c = store.set_assist_consent(third, Some(7)).await.unwrap().unwrap();
    assert_eq!(c.version, 7);
    assert!(c.at > 1_700_000_000, "{c:?}");
    assert_eq!(store.assist_of(third).await.unwrap().consent, Some(c));
    assert_eq!(store.find_account("third@example.com").await.unwrap().unwrap().assist_consent, Some(c));
    assert_eq!(store.set_assist_consent(third, None).await.unwrap(), None);
    assert!(store.assist_of(third).await.unwrap().consent.is_none());
    assert!(store.find_account("third@example.com").await.unwrap().unwrap().assist_consent.is_none());
    assert_eq!(store.set_assist_consent(-1, Some(1)).await.unwrap(), None);
    command_line_assist_switch(store).await;
}

/// The organisation-wide switch in the store and `assist` on the command line.
async fn command_line_assist_switch<S: Store>(store: &S) {
    // The organisation-wide switch: ChatGPT sign-in and both Claude ways by default (migration 9);
    // set and shown by `assist`.
    let all_but_keys = AssistOrg { enabled: true, chatgpt_signin: true, api_key: false, claude_connector: true, claude_desktop: true };
    assert_eq!(store.assist_org().await.unwrap(), all_but_keys);
    let out = run(store, "assist").await.unwrap();
    assert!(out.contains("on for everyone; allowed modes: chatgpt_signin,claude_connector,claude_desktop."), "{out}");
    let out = run(store, "assist --enabled no --modes chatgpt_signin,api_key").await.unwrap();
    assert!(out.contains("off for everyone; allowed modes: chatgpt_signin,api_key."), "{out}");
    let keys = AssistOrg { enabled: false, chatgpt_signin: true, api_key: true, claude_connector: false, claude_desktop: false };
    assert_eq!(store.assist_org().await.unwrap(), keys);
    run(store, "assist --enabled yes").await.unwrap();
    assert_eq!(store.assist_org().await.unwrap(), AssistOrg { enabled: true, ..keys });
    let out = run(store, "assist --modes claude_connector,claude-desktop").await.unwrap();
    assert!(out.contains("allowed modes: claude_connector,claude_desktop."), "{out}");
    assert!(run(store, "assist --modes none").await.unwrap().contains("allowed modes: none."));
    assert!(run(store, "assist --enabled maybe").await.is_err());
    assert!(run(store, "assist --modes gemini").await.is_err());
    assert!(run(store, "assist --frobnicate").await.is_err());
    run(store, "assist --modes chatgpt_signin,claude_connector,claude_desktop").await.unwrap();
    assert_eq!(store.assist_org().await.unwrap(), AssistOrg::default());
    // The hourly purge of the connector's codes, tokens, connections and registrations runs.
    store.purge_oauth().await.unwrap();
}

async fn command_line_invites<S: Store>(store: &S) {
    // An invite is printed once; the list shows its settings, never the code.
    let made = run(store, "invite create --uses 2 --expires 7d --label Team --apps turappt").await.unwrap();
    let code = made.lines().next().unwrap().to_string();
    assert!(crypto::typed_invite_hash(&code).is_some(), "{made}");
    let list = run(store, "invite list").await.unwrap();
    assert!(list.contains("active") && list.contains("0/2") && list.contains("Team"), "{list}");
    assert_eq!(store.list_invites().await.unwrap()[0].apps, vec!["turappt".to_string()]);
    assert!(run(store, "invite create --apps none").await.is_err());
    let excel = run(store, "invite create --apps turaexcel").await.unwrap();
    assert!(crypto::typed_invite_hash(excel.lines().next().unwrap()).is_some(), "{excel}");
    assert!(!list.contains(&code));
    let id = made.split("Invite ").nth(1).unwrap().split(':').next().unwrap().to_string();
    run(store, &format!("invite revoke {id}")).await.unwrap();
    assert!(run(store, "invite list").await.unwrap().contains("revoked"));
    assert!(run(store, "invite revoke 999999").await.is_err());
}

async fn command_line_accounts<S: Store>(store: &S) {
    // A reset password ends every session.
    let account = store.find_account("second@example.com").await.unwrap().unwrap();
    let (_, th) = crypto::new_token().unwrap();
    store.create_session(th, account.user.id, Duration::from_secs(60)).await.unwrap();
    assert!(store.session_user(th, Duration::from_secs(60)).await.unwrap().is_some());
    run(store, "user reset-password --email second@example.com").await.unwrap();
    assert!(store.session_user(th, Duration::from_secs(60)).await.unwrap().is_none());
    let login = store.find_login("second@example.com").await.unwrap().unwrap();
    assert!(crypto::verify_password("typed password", &login.password_hash));

    // A disabled account's sessions end with it.
    store.create_session(th, account.user.id, Duration::from_secs(60)).await.unwrap();
    assert!(matches!(store.set_disabled(account.user.id, true).await, Ok(Some(_))));
    assert!(store.session_user(th, Duration::from_secs(60)).await.unwrap().is_none());
    assert!(matches!(store.set_disabled(-1, true).await, Ok(None)));
    assert!(matches!(
        store.set_role(store.find_account("first@example.com").await.unwrap().unwrap().user.id, Role::User).await,
        Err(StoreError::LastSuperadmin)
    ));

    let users = run(store, "user list").await.unwrap();
    assert!(users.contains("first@example.com") && users.contains("disabled"), "{users}");
    assert!(run(store, "user frobnicate").await.is_err());
    assert!(run(store, "invite create --usess 2").await.is_err());
}

#[test]
fn invites_and_admins_in_memory() {
    let server = start_in_background(|| async { seed(MemoryStore::new()).await }, roomy(), Signup::Invite).unwrap();
    invites_and_admins(&HttpApi::new(&server.url()));
}

#[test]
fn the_command_line_in_memory() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(command_line(&MemoryStore::new()));
}

#[test]
fn wrong_invite_codes_count_as_failures() {
    let quarter = Duration::from_secs(900);
    let server = start_in_background(
        || async { seed(MemoryStore::new()).await },
        Limits { per_email: (100, quarter), per_address: (3, quarter), registrations: (100, quarter) },
        Signup::Invite,
    )
    .unwrap();
    let api = HttpApi::new(&server.url());
    for _ in 0..3 {
        assert_eq!(api.register("eve@example.com", "long enough", "Eve", Some("TURA-ZZZZ-ZZZZ-ZZZZ-ZZZZ")).unwrap_err(), Error::BadInvite);
    }
    assert!(matches!(api.register("eve@example.com", "long enough", "Eve", Some("TURA-ZZZZ-ZZZZ-ZZZZ-ZZZY")), Err(Error::RateLimited(_))));
}

#[test]
fn closed_signup_refuses_everyone() {
    let server = start_in_background(|| async { Ok(MemoryStore::new()) }, roomy(), Signup::Closed).unwrap();
    let api = HttpApi::new(&server.url());
    assert_eq!(api.signup_mode().unwrap(), SignupMode::Closed);
    assert!(matches!(api.register("eve@example.com", "long enough", "Eve", None), Err(Error::Rejected(_))));
}

/// The scenario every store must pass.
fn account_lifecycle(api: &HttpApi) {
    // Register, with the email normalised.
    let u = api.register("  Ada@Example.com ", "correct horse", "Ada Lovelace", None).unwrap();
    assert_eq!(u.email, "ada@example.com");
    assert_eq!(u.initials, "AL");
    // The same email again is refused, whatever its case.
    assert!(matches!(api.register("ADA@example.com", "another one", "Ada", None), Err(Error::Rejected(_))));
    // Validation happens on the server too.
    assert!(matches!(api.register("bob@example.com", "short", "Bob", None), Err(Error::Rejected(_))));
    assert!(matches!(api.register("not-an-email", "long enough", "Bob", None), Err(Error::Rejected(_))));

    // A wrong password and an unknown email fail the same way.
    assert_eq!(api.login("ada@example.com", "wrong horse").unwrap_err(), Error::WrongLogin);
    assert_eq!(api.login("nobody@example.com", "correct horse").unwrap_err(), Error::WrongLogin);

    let (token, user) = api.login("ADA@example.com", "correct horse").unwrap();
    assert_eq!(user, u);
    assert_eq!(api.me(&token).unwrap(), u);

    let renamed = api.update(&token, "  Ada King ").unwrap();
    assert_eq!(renamed.display_name, "Ada King");
    assert_eq!(api.me(&token).unwrap().display_name, "Ada King");
    assert!(matches!(api.update(&token, "   "), Err(Error::Rejected(_))));

    // A second session ends when the password changes from the first; the first stays.
    let (other, _) = api.login("ada@example.com", "correct horse").unwrap();
    assert!(matches!(api.change_password(&token, "wrong horse", "battery staple"), Err(Error::Rejected(_))));
    api.change_password(&token, "correct horse", "battery staple").unwrap();
    assert_eq!(api.me(&other).unwrap_err(), Error::NotSignedIn);
    assert!(api.me(&token).is_ok());
    assert_eq!(api.login("ada@example.com", "correct horse").unwrap_err(), Error::WrongLogin);

    // Signing out ends the session for good.
    api.logout(&token).unwrap();
    assert_eq!(api.me(&token).unwrap_err(), Error::NotSignedIn);
    assert_eq!(api.logout(&token).unwrap_err(), Error::NotSignedIn);
    // A made-up token is no session.
    assert_eq!(api.me(&Token::new("A".repeat(43))).unwrap_err(), Error::NotSignedIn);
    let (again, _) = api.login("ada@example.com", "battery staple").unwrap();
    api.logout(&again).unwrap();
}

#[test]
fn the_client_and_server_agree_in_memory() {
    let server = memory_server(Limits::default());
    account_lifecycle(&HttpApi::new(&server.url()));
}

#[test]
fn repeated_failures_are_slowed_down_per_email() {
    let quarter = Duration::from_secs(900);
    let server = memory_server(Limits { per_email: (3, quarter), per_address: (100, quarter), registrations: (100, quarter) });
    let api = HttpApi::new(&server.url());
    api.register("eve@example.com", "long enough", "Eve", None).unwrap();
    for _ in 0..3 {
        assert_eq!(api.login("eve@example.com", "nope nope").unwrap_err(), Error::WrongLogin);
    }
    // Now even the right password waits for the window.
    assert!(matches!(api.login("eve@example.com", "long enough"), Err(Error::RateLimited(_))));
    // Another email is not affected.
    api.register("bob@example.com", "long enough", "Bob", None).unwrap();
    assert!(api.login("bob@example.com", "long enough").is_ok());
}

#[test]
fn oversized_and_malformed_bodies_are_refused() {
    let server = memory_server(Limits::default());
    let big = "x".repeat(turaoffice_server::MAX_BODY + 10);
    let api = HttpApi::new(&server.url());
    assert!(matches!(api.register("big@example.com", &big, "Big", None), Err(Error::Rejected(_))));
    assert!(matches!(api.login("big@example.com", &big), Err(Error::Rejected(_))));
}

#[test]
fn an_unreachable_server_is_an_error_not_a_hang() {
    // A port nothing listens on: bind one and let it go.
    let addr = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let api = HttpApi::new(&format!("http://{addr}"));
    assert!(matches!(api.login("ada@example.com", "whatever"), Err(Error::Unreachable(_))));
}

#[test]
fn postgres_store_when_a_test_database_is_given() {
    let Ok(url) = std::env::var("TURAOFFICE_TEST_DATABASE_URL").or_else(|_| std::env::var("TURAWORD_TEST_DATABASE_URL")) else {
        eprintln!("note: TURAOFFICE_TEST_DATABASE_URL is not set; skipping the PostgreSQL test");
        return;
    };
    let schema = format!("turaoffice_test_{}", std::process::id());
    let (u2, s2) = (url.clone(), schema.clone());
    let server = start_in_background(move || async move { PgStore::open(&u2, Some(&s2)).await }, Limits::default(), Signup::Open).unwrap();
    let base = server.url();
    let mut outcome = std::panic::catch_unwind(|| account_lifecycle(&HttpApi::new(&base)));
    drop(server);
    // The invite scenario and the command line, each in a fresh schema of their own.
    if outcome.is_ok() {
        let (u3, s3) = (url.clone(), format!("{schema}_inv"));
        let server = start_in_background(move || async move { seed(PgStore::open(&u3, Some(&s3)).await?).await }, roomy(), Signup::Invite).unwrap();
        let base = server.url();
        outcome = std::panic::catch_unwind(|| invites_and_admins(&HttpApi::new(&base)));
        drop(server);
    }
    if outcome.is_ok() {
        let (u5, s5) = (url.clone(), format!("{schema}_roles"));
        let server = start_in_background(move || async move { seed(PgStore::open(&u5, Some(&s5)).await?).await }, roomy(), Signup::Open).unwrap();
        let base = server.url();
        outcome = std::panic::catch_unwind(|| roles_site::roles_and_apps(&base));
        drop(server);
    }
    if outcome.is_ok() {
        let (u6, s6) = (url.clone(), format!("{schema}_docs"));
        let server = documents::scenario_server(move || async move { seed(PgStore::open(&u6, Some(&s6)).await?).await });
        let base = server.url();
        outcome = std::panic::catch_unwind(|| documents::shared_documents(&base));
        drop(server);
    }
    if outcome.is_ok() {
        let (u9, s9) = (url.clone(), format!("{schema}_links"));
        let server = documents::scenario_server(move || async move { seed(PgStore::open(&u9, Some(&s9)).await?).await });
        let base = server.url();
        outcome = std::panic::catch_unwind(|| links::link_sharing(&base));
        drop(server);
    }
    if outcome.is_ok() {
        let (u7, s7) = (url.clone(), format!("{schema}_assist"));
        let fake = assist::Fake::start();
        let settings = assist::settings(&fake);
        let server = start_configured(
            move || async move { seed(PgStore::open(&u7, Some(&s7)).await?).await },
            roomy(),
            Signup::Open,
            move |app| app.with_assist(settings),
        )
        .unwrap();
        let base = server.url();
        outcome = std::panic::catch_unwind(|| assist::keys_scenario(&base, &fake));
        drop(server);
    }
    if outcome.is_ok() {
        let (u8, s8) = (url.clone(), format!("{schema}_mcp"));
        let server = documents::scenario_server(move || async move { seed(PgStore::open(&u8, Some(&s8)).await?).await });
        let base = server.url();
        outcome = std::panic::catch_unwind(|| connector::connector_scenario(&base));
        drop(server);
    }
    if outcome.is_ok() {
        let (u10, s10) = (url.clone(), format!("{schema}_tpl"));
        let server = documents::scenario_server(move || async move { seed(PgStore::open(&u10, Some(&s10)).await?).await });
        let base = server.url();
        outcome = std::panic::catch_unwind(|| templates::template_library(&base));
        drop(server);
    }
    if outcome.is_ok() {
        let (u11, s11) = (url.clone(), format!("{schema}_tplcli"));
        outcome = std::panic::catch_unwind(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            rt.block_on(async {
                let store = PgStore::open(&u11, Some(&s11)).await.unwrap();
                templates::command_line_templates(&store).await;
            });
        });
    }
    if outcome.is_ok() {
        let (u12, s12) = (url.clone(), format!("{schema}_canva"));
        let fake = canva::Fake::start();
        let configure = canva::configure::<PgStore>(&fake);
        let server =
            start_configured(move || async move { seed(PgStore::open(&u12, Some(&s12)).await?).await }, roomy(), Signup::Open, configure).unwrap();
        let base = server.url();
        outcome = std::panic::catch_unwind(|| canva::canva_scenario(&base, &fake));
        drop(server);
    }
    if outcome.is_ok() {
        let (u14, s14) = (url.clone(), format!("{schema}_canvacreds"));
        let fake = canva::Fake::start();
        let configure = canva::configure_without_env::<PgStore>(&fake);
        let server =
            start_configured(move || async move { seed(PgStore::open(&u14, Some(&s14)).await?).await }, roomy(), Signup::Open, configure).unwrap();
        let base = server.url();
        outcome = std::panic::catch_unwind(|| canva::credentials_scenario(&base, &fake));
        drop(server);
    }
    if outcome.is_ok() {
        let (u13, s13) = (url.clone(), format!("{schema}_canvastore"));
        outcome = std::panic::catch_unwind(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            rt.block_on(async {
                let store = seed(PgStore::open(&u13, Some(&s13)).await.unwrap()).await.unwrap();
                canva::canva_store(&store).await;
            });
        });
    }
    let cli_schema = format!("{schema}_cli");
    if outcome.is_ok() {
        let (u4, s4) = (url.clone(), cli_schema.clone());
        outcome = std::panic::catch_unwind(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            rt.block_on(async {
                let store = PgStore::open(&u4, Some(&s4)).await.unwrap();
                command_line(&store).await;
            });
        });
    }
    // Clean up in a runtime of its own: the schema and everything in it.
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        for s in [
            schema.clone(),
            format!("{schema}_inv"),
            format!("{schema}_roles"),
            format!("{schema}_docs"),
            format!("{schema}_links"),
            format!("{schema}_assist"),
            format!("{schema}_mcp"),
            format!("{schema}_tpl"),
            format!("{schema}_tplcli"),
            format!("{schema}_canva"),
            format!("{schema}_canvastore"),
            format!("{schema}_canvacreds"),
            cli_schema,
        ] {
            let store = PgStore::open(&url, Some(&s)).await.unwrap();
            store.drop_schema().await.unwrap();
        }
    });
    if let Err(e) = outcome {
        std::panic::resume_unwind(e);
    }
}
