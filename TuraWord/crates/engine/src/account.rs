//! Who is signed in to TuraWord, for the whole app (`account.*` commands, `cmd::account`).
//!
//! Requests go to the account server ([`turaword_account`]); the app never talks to a database.
//! The token is kept in memory and in a [`Vault`]: the keychain when the app or the CLI calls
//! [`use_keychain`], memory otherwise. Neither the token nor a password is ever in a command's
//! result, the status or a log line.
//!
//! In the window, requests run on a thread ([`set_background`]) so drawing never waits for the
//! server; the commands return `{"started": true}` and the window follows [`status`]. Elsewhere
//! (the CLI, MCP, tests) they finish before returning. Each request gives up after
//! [`turaword_account::TIMEOUT`].
//!
//! Every check of a kept session applies TuraWord's sign-in rule ([`turaword_account::access`]):
//! the server's answer, or the last time it confirmed the account when it can't be reached (7 days
//! offline), decides [`access`]. The desktop app opens only while it allows; the CLI, MCP and the
//! browser build don't ask.
//!
//! The session's user name and initials follow the account's display name ([`sync_author`]) unless
//! the person typed their own in File › Options ([`crate::Prefs::own_user_name`]).

use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};
use turaword_account::{Access, AdminUser, Api, Blocked, Check, Error, Invite, MemoryVault, NewInvite, SessionRecord, SignupMode, User, Vault};
use zeroize::Zeroizing;

use crate::Session;

/// Called on each change when requests run on a thread (the window repaints).
pub type Notify = Arc<dyn Fn() + Send + Sync>;
/// Makes the API for a server address.
pub type ApiFactory = Arc<dyn Fn(&str) -> Box<dyn Api> + Send + Sync>;

struct State {
    factory: Option<ApiFactory>,
    vault: Arc<dyn Vault>,
    background: Option<Notify>,
    /// The server the token and the user below belong to.
    server: Option<String>,
    user: Option<User>,
    /// The session: its token, whose it is and when the server last confirmed it.
    record: Option<SessionRecord>,
    /// The sign-in rule's last answer, for this server.
    access: Option<(String, Access)>,
    /// The request running now, by command name.
    busy: Option<&'static str>,
    /// How the last request failed, until the next one starts.
    error: Option<String>,
    /// Something to know about a request that worked (a sign-out the server didn't hear of).
    notice: Option<String>,
    /// The vault was read for `server` (a saved sign-in is tried once).
    restored: Option<String>,
    /// Bumped whenever the signed-in user changes.
    generation: u64,
    /// Whether the last failure was a bad invite code (the dialog puts it by the code field).
    bad_invite: bool,
    /// Who may sign up on the server, as it last said: (server, mode).
    signup: Option<(String, SignupMode)>,
    /// Administrators: the invites and accounts as last fetched.
    invites: Option<Vec<Invite>>,
    users: Option<Vec<AdminUser>>,
    /// A new invite's code, until [`take_fresh_code`] (the window shows it once).
    fresh_code: Option<Zeroizing<String>>,
}

fn fresh() -> Mutex<State> {
    Mutex::new(State {
        factory: None,
        vault: Arc::new(MemoryVault::new()),
        background: None,
        server: None,
        user: None,
        record: None,
        access: None,
        busy: None,
        error: None,
        notice: None,
        restored: None,
        generation: 1,
        bad_invite: false,
        signup: None,
        invites: None,
        users: None,
        fresh_code: None,
    })
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(fresh);

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// A thread's own account ([`isolate_this_thread`]), so tests running side by side don't see
    /// each other's sign-ins.
    static OWN: std::cell::Cell<Option<&'static Mutex<State>>> = const { std::cell::Cell::new(None) };
}

/// The account this thread works with: the app's, or a test thread's own.
fn home() -> &'static Mutex<State> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(own) = OWN.with(std::cell::Cell::get) {
        return own;
    }
    &STATE
}

/// From now on this thread (and the requests it starts) has an account of its own, signed out:
/// tests that sign in use it so tests running beside them see no change.
#[cfg(any(test, feature = "test-support"))]
pub fn isolate_this_thread() {
    OWN.with(|c| c.set(Some(Box::leak(Box::new(fresh())))));
}

fn lock(m: &'static Mutex<State>) -> MutexGuard<'static, State> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn state() -> MutexGuard<'static, State> {
    lock(home())
}

/// Keep the token in the operating system's keychain from now on (the app and the CLI).
pub fn use_keychain() {
    #[cfg(not(target_arch = "wasm32"))]
    set_vault(Arc::new(turaword_account::KeychainVault));
}

/// Where the token is kept (tests give a [`MemoryVault`]).
pub fn set_vault(vault: Arc<dyn Vault>) {
    state().vault = vault;
}

/// The API maker; `None` is HTTP (tests give a fake server).
pub fn set_api(factory: Option<ApiFactory>) {
    state().factory = factory;
}

/// Whether the API is a stand-in ([`set_api`], tests): no real server stands behind the session,
/// so background work (grammar checking) sends it nothing.
pub(crate) fn stand_in() -> bool {
    state().factory.is_some()
}

/// Run requests on a thread (`Some`: the window) or in the caller (`None`).
pub fn set_background(notify: Option<Notify>) {
    state().background = if cfg!(target_arch = "wasm32") { None } else { notify };
}

/// Forgets who is signed in, in memory only (tests start each case from here).
pub fn reset() {
    let mut s = state();
    s.server = None;
    s.user = None;
    s.record = None;
    s.access = None;
    s.busy = None;
    s.error = None;
    s.notice = None;
    s.restored = None;
    s.bad_invite = false;
    s.signup = None;
    s.invites = None;
    s.users = None;
    s.fresh_code = None;
    s.generation += 1;
}

/// Bumped whenever the signed-in user changes, so the window knows to follow.
pub fn generation() -> u64 {
    state().generation
}

/// The signed-in user of `server`, if any.
pub fn user(server: &str) -> Option<User> {
    let s = state();
    s.user.clone().filter(|_| s.server.as_deref() == Some(server))
}

/// The account server to use for `session`: `TURAWORD_ACCOUNT_SERVER` (or the former
/// `WORDCRAFT_ACCOUNT_SERVER`, or the shared `TURA_ACCOUNT_SERVER`), else the setting, else [`turaword_account::DEFAULT_SERVER`].
pub fn server(session: &Session) -> Result<String, String> {
    turaword_account::resolve_server(&session.prefs.account_server, turaword_account::server_env())
}

/// The sign-in rule's last answer for `server`: `None` until a kept session was checked or someone
/// signed in or out. Only the desktop app acts on it.
pub fn access(server: &str) -> Option<Access> {
    let s = state();
    s.access.as_ref().filter(|(at, _)| at == server).map(|(_, a)| *a)
}

/// The email of the kept session (also while it works offline, when [`user`] is `None`).
pub fn session_email(server: &str) -> Option<String> {
    let s = state();
    s.record.as_ref().filter(|_| s.server.as_deref() == Some(server)).and_then(|r| r.email.clone())
}

/// The session token of the account signed in to `server` (also while it works offline), for the
/// documents API ([`crate::server_docs`]). Never logged or put in a result.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn token(server: &str) -> Option<turaword_account::Token> {
    let s = state();
    s.record.as_ref().filter(|_| s.server.as_deref() == Some(server)).map(|r| r.token.clone())
}

/// Now, for the sign-in rule.
fn now() -> chrono::DateTime<chrono::Utc> {
    let secs = i64::try_from(crate::cmd::now_unix()).unwrap_or(i64::MAX);
    chrono::DateTime::from_timestamp(secs, 0).unwrap_or_default()
}

/// A request, with what it needs. Passwords are wiped from memory when it is dropped.
pub enum Op {
    Restore,
    SignIn {
        email: String,
        password: Zeroizing<String>,
    },
    Register {
        email: String,
        password: Zeroizing<String>,
        display_name: String,
        invite_code: Option<Zeroizing<String>>,
    },
    SignOut,
    Update {
        display_name: String,
    },
    ChangePassword {
        old: Zeroizing<String>,
        new: Zeroizing<String>,
    },
    /// Asks the server who may sign up.
    Signup,
    /// Administrators.
    CreateInvite(NewInvite),
    ListInvites,
    RevokeInvite(i64),
    ListUsers,
    SetDisabled {
        id: i64,
        disabled: bool,
    },
}

impl Op {
    /// The command's name, for `busy`.
    fn name(&self) -> &'static str {
        match self {
            Op::Restore => "restore",
            Op::SignIn { .. } => "signIn",
            Op::Register { .. } => "register",
            Op::SignOut => "signOut",
            Op::Update { .. } => "update",
            Op::ChangePassword { .. } => "changePassword",
            Op::Signup => "signup",
            Op::CreateInvite(_) => "invites.create",
            Op::ListInvites => "invites.list",
            Op::RevokeInvite(_) => "invites.revoke",
            Op::ListUsers => "users.list",
            Op::SetDisabled { disabled: true, .. } => "users.disable",
            Op::SetDisabled { disabled: false, .. } => "users.enable",
        }
    }
}

/// What a request found.
enum Outcome {
    SignedIn(SessionRecord, User, Option<String>),
    /// A kept session checked: the rule's answer, the session to keep in memory (none when
    /// refused) and the user when the server confirmed it.
    Checked(Access, Option<SessionRecord>, Option<User>),
    SignedOut(Option<String>),
    Updated(User),
    PasswordChanged,
    Signup(SignupMode),
    Invites(Vec<Invite>, Option<Zeroizing<String>>),
    Users(Vec<AdminUser>),
}

/// Runs `op` against `server` without holding the state's lock.
fn perform(op: &Op, api: &dyn Api, vault: &dyn Vault, server: &str, record: Option<SessionRecord>) -> Result<Outcome, Error> {
    let keep = |record: &SessionRecord| {
        vault.put(server, record).err().map(|_| "You are signed in for this session only: the keychain couldn't keep the sign-in.".to_string())
    };
    // A new sign-in counts only for an account that may use TuraWord.
    let signed_in = |token: turaword_account::Token, user: User| {
        let fresh = SessionRecord::unverified(token);
        let decision = turaword_account::decide(Some(&fresh), now(), &Check::from_answer(Ok(user.clone())));
        match decision.access {
            Access::Blocked(why) => {
                let _ = api.logout(&fresh.token);
                Err(match why {
                    Blocked::Disabled => Error::Disabled(why.message().into()),
                    _ => Error::NoAccess(why.message().into()),
                })
            }
            _ => {
                let record = SessionRecord::verified(fresh.token, &user, decision.verified_at.unwrap_or_else(now));
                let notice = keep(&record);
                Ok(Outcome::SignedIn(record, user, notice))
            }
        }
    };
    let token = record.as_ref().map(|r| r.token.clone());
    match op {
        Op::Restore => {
            let stored = match record {
                Some(r) => Some(r),
                None => vault.get(server).unwrap_or_default(),
            };
            let Some(stored) = stored else {
                return Ok(Outcome::Checked(Access::Blocked(Blocked::NoSession), None, None));
            };
            let check = Check::from_answer(api.me(&stored.token));
            let decision = turaword_account::decide(Some(&stored), now(), &check);
            if decision.clear_session {
                let _ = vault.remove(server);
                return Ok(Outcome::Checked(decision.access, None, None));
            }
            match (decision.verified_at, check) {
                (Some(at), Check::Verified(user)) => {
                    let fresh = SessionRecord::verified(stored.token, &user, at);
                    let _ = keep(&fresh);
                    Ok(Outcome::Checked(decision.access, Some(fresh), Some(user)))
                }
                _ => Ok(Outcome::Checked(decision.access, Some(stored), None)),
            }
        }
        Op::SignIn { email, password } => {
            let (token, user) = api.login(email, password)?;
            signed_in(token, user)
        }
        Op::Register { email, password, display_name, invite_code } => {
            api.register(email, password, display_name, invite_code.as_ref().map(|c| c.as_str()))?;
            let (token, user) = api.login(email, password)?;
            signed_in(token, user)
        }
        Op::SignOut => {
            // Signed out here whatever the server says; it is told when it can be.
            let told = match &token {
                Some(t) => match api.logout(t) {
                    Ok(()) | Err(Error::NotSignedIn) => None,
                    Err(_) => {
                        Some("Signed out on this computer. The account server couldn't be told, so the session there ends on its own.".to_string())
                    }
                },
                None => None,
            };
            let _ = vault.remove(server);
            Ok(Outcome::SignedOut(told))
        }
        Op::Update { display_name } => {
            let t = token.ok_or(Error::NotSignedIn)?;
            api.update(&t, display_name).map(Outcome::Updated)
        }
        Op::ChangePassword { old, new } => {
            let t = token.ok_or(Error::NotSignedIn)?;
            api.change_password(&t, old, new).map(|()| Outcome::PasswordChanged)
        }
        Op::Signup => api.signup_mode().map(Outcome::Signup),
        Op::CreateInvite(new) => {
            let t = token.ok_or(Error::NotSignedIn)?;
            let made = api.create_invite(&t, new)?;
            // The list again, so it shows the new invite; a failure there leaves it to the next look.
            let list = api.list_invites(&t).unwrap_or_else(|_| vec![made.invite.clone()]);
            Ok(Outcome::Invites(list, Some(made.code)))
        }
        Op::ListInvites => {
            let t = token.ok_or(Error::NotSignedIn)?;
            api.list_invites(&t).map(|l| Outcome::Invites(l, None))
        }
        Op::RevokeInvite(id) => {
            let t = token.ok_or(Error::NotSignedIn)?;
            api.revoke_invite(&t, *id)?;
            api.list_invites(&t).map(|l| Outcome::Invites(l, None))
        }
        Op::ListUsers => {
            let t = token.ok_or(Error::NotSignedIn)?;
            api.list_users(&t).map(Outcome::Users)
        }
        Op::SetDisabled { id, disabled } => {
            let t = token.ok_or(Error::NotSignedIn)?;
            api.set_user_disabled(&t, *id, *disabled)?;
            api.list_users(&t).map(Outcome::Users)
        }
    }
}

/// Puts what `op` found into the state.
fn apply(s: &mut State, server: &str, op: &'static str, result: Result<Outcome, Error>) {
    s.busy = None;
    if op == "restore" {
        // Tried once, whether or not the server answered.
        s.restored = Some(server.to_string());
    }
    let signed_in_before = s.user.is_some();
    let user_before = s.user.as_ref().map(|u| u.id);
    match result {
        Ok(Outcome::SignedIn(record, user, notice)) => {
            s.server = Some(server.to_string());
            s.record = Some(record);
            s.user = Some(user);
            s.notice = notice;
            s.restored = Some(server.to_string());
            s.access = Some((server.to_string(), Access::Granted));
        }
        Ok(Outcome::Checked(access, record, user)) => {
            s.server = Some(server.to_string());
            s.record = record;
            // Offline the server hasn't said who it is now: the kept email stands in (`session_email`).
            s.user = user;
            s.access = Some((server.to_string(), access));
        }
        Ok(Outcome::SignedOut(notice)) => {
            s.record = None;
            s.user = None;
            s.notice = notice;
            s.access = Some((server.to_string(), Access::Blocked(Blocked::NoSession)));
        }
        Ok(Outcome::Updated(user)) => s.user = Some(user),
        Ok(Outcome::PasswordChanged) => s.notice = Some("Your password is changed. Your other sessions are signed out.".into()),
        Ok(Outcome::Signup(mode)) => s.signup = Some((server.to_string(), mode)),
        Ok(Outcome::Invites(list, code)) => {
            s.invites = Some(list);
            if code.is_some() {
                s.fresh_code = code;
            }
        }
        Ok(Outcome::Users(list)) => s.users = Some(list),
        Err(e) => {
            if e == Error::NotSignedIn && op != "restore" {
                // The session ended on the server: signed out here too.
                s.record = None;
                s.user = None;
                let _ = s.vault.remove(server);
                s.access = Some((server.to_string(), Access::Blocked(Blocked::SessionEnded)));
            }
            s.bad_invite = e == Error::BadInvite;
            s.error = Some(e.to_string());
            if !matches!(e, Error::Unreachable(_) | Error::Timeout) || op != "restore" {
                log::info!("account: {op} failed: {e}");
            }
        }
    }
    if s.user.as_ref().map(|u| u.id) != user_before {
        // Another account (or none): what the last one could see as an administrator goes.
        s.invites = None;
        s.users = None;
        s.fresh_code = None;
    }
    if signed_in_before || s.user.is_some() {
        s.generation += 1;
    }
}

/// The API used when no test or host installed one: the real server.
#[cfg(not(test))]
fn default_api(server: &str) -> Box<dyn Api> {
    turaword_account::http_api(server)
}

/// Unit tests never reach a real server: without a fake installed, every request is refused at once
/// (a request to the live server made a sweep test wait on the network).
#[cfg(test)]
fn default_api(_server: &str) -> Box<dyn Api> {
    Box::new(turaword_account::NoApi)
}

/// Starts `op` against `server`: on a thread in the window (returns `Ok(true)`, running), else now
/// (`Ok(false)`, done; its failure is the `Err`). Refused while another request runs.
pub fn start(op: Op, server: &str) -> Result<bool, String> {
    let (api, vault, token, background) = {
        let mut s = state();
        if let Some(b) = s.busy {
            return Err(format!("Another account request ({b}) is still running. Wait for it to finish."));
        }
        let api: Box<dyn Api> = match &s.factory {
            Some(f) => f(server),
            None => default_api(server),
        };
        let token = s.record.clone().filter(|_| s.server.as_deref() == Some(server));
        s.busy = Some(op.name());
        // A look for the saved sign-in or the sign-up mode keeps what the last request said.
        if !matches!(op, Op::Restore | Op::Signup) {
            s.error = None;
            s.bad_invite = false;
            s.notice = None;
        }
        (api, s.vault.clone(), token, s.background.clone())
    };
    let server = server.to_string();
    let name = op.name();
    let Some(notify) = background else {
        let result = perform(&op, api.as_ref(), vault.as_ref(), &server, token);
        let mut s = state();
        apply(&mut s, &server, name, result);
        return match &s.error {
            Some(e) => Err(e.clone()),
            None => Ok(false),
        };
    };
    let place = home();
    let spawned = std::thread::Builder::new().name("account".into()).spawn(move || {
        let result = perform(&op, api.as_ref(), vault.as_ref(), &server, token);
        apply(&mut lock(place), &server, name, result);
        notify();
    });
    if let Err(e) = spawned {
        state().busy = None;
        return Err(format!("Couldn't start the request: {e}"));
    }
    Ok(true)
}

/// Checks the kept session with `server` again (the desktop app every few hours, and when the
/// server changes): the answer lands in [`access`]. Does nothing while another request runs.
pub fn recheck(server: &str) {
    if state().busy.is_none() {
        let _ = start(Op::Restore, server);
    }
}

/// Tries the sign-in saved for `server` once (at start-up, or when the server changes).
pub fn restore_once(server: &str) {
    let tried = {
        let s = state();
        s.restored.as_deref() == Some(server) || s.busy.is_some()
    };
    if !tried {
        let _ = start(Op::Restore, server);
    }
}

/// The account's state for `server` as the commands report it. Never holds the token.
pub fn status(server: &str) -> Value {
    let s = state();
    let user = s.user.as_ref().filter(|_| s.server.as_deref() == Some(server));
    let access = s.access.as_ref().filter(|(at, _)| at == server).map(|(_, a)| *a);
    let email = s.record.as_ref().filter(|_| s.server.as_deref() == Some(server)).and_then(|r| r.email.clone());
    let access = match access {
        None => json!({"state": "checking"}),
        Some(Access::Granted) => json!({"state": "granted"}),
        Some(Access::OfflineGrace { days_left }) => json!({"state": "offline", "daysLeft": days_left, "email": email}),
        Some(Access::Blocked(why)) => json!({"state": "blocked", "reason": why.message(), "reasonKind": why.kind()}),
    };
    json!({
        "access": access,
        "signedIn": user.is_some(),
        "user": user.map(|u| json!({"id": u.id, "email": u.email, "displayName": u.display_name, "initials": u.initials, "isAdmin": u.is_admin})),
        "server": server,
        "busy": s.busy,
        "error": s.error,
        "errorKind": s.error.as_ref().map(|_| if s.bad_invite { "badInvite" } else { "other" }),
        "notice": s.notice,
        "signup": s.signup.as_ref().filter(|(at, _)| at == server).map(|(_, m)| m.name()),
        "available": !cfg!(target_arch = "wasm32"),
    })
}

/// Who may sign up on `server`, as it last said (`None`: not asked yet, or it didn't answer).
pub fn signup_mode(server: &str) -> Option<SignupMode> {
    let s = state();
    s.signup.as_ref().filter(|(at, _)| at == server).map(|(_, m)| *m)
}

/// The invites as last fetched, while an administrator of `server` is signed in.
pub fn invites(server: &str) -> Option<Vec<Invite>> {
    let s = state();
    s.invites.clone().filter(|_| s.server.as_deref() == Some(server) && s.user.as_ref().is_some_and(|u| u.is_admin))
}

/// The accounts as last fetched, while an administrator of `server` is signed in.
pub fn users(server: &str) -> Option<Vec<AdminUser>> {
    let s = state();
    s.users.clone().filter(|_| s.server.as_deref() == Some(server) && s.user.as_ref().is_some_and(|u| u.is_admin))
}

/// The code of the invite made last, once: the next call has nothing. Only the window (which
/// shows it) and `account.invites.create` (which returns it) take it.
pub fn take_fresh_code() -> Option<Zeroizing<String>> {
    state().fresh_code.take()
}

/// An invite as commands report it (never a code: the server doesn't keep them).
pub fn invite_json(i: &Invite) -> Value {
    json!({
        "id": i.id,
        "label": i.label,
        "createdBy": i.created_by,
        "createdAt": i.created_at,
        "expiresAt": i.expires_at,
        "maxUses": i.max_uses,
        "uses": i.uses,
        "status": i.status,
    })
}

/// An account as commands report it to administrators.
pub fn admin_user_json(u: &AdminUser) -> Value {
    json!({
        "id": u.id,
        "email": u.email,
        "displayName": u.display_name,
        "isAdmin": u.is_admin,
        "disabled": u.disabled,
        "createdAt": u.created_at,
    })
}

/// Makes `session`'s user name and initials follow the signed-in account, once per change, unless
/// the person typed their own name in File › Options. Cheap: the window calls it every frame.
pub fn sync_author(session: &mut Session) {
    let (generation, user) = {
        let s = state();
        (s.generation, s.user.clone().filter(|_| s.server.is_some()))
    };
    if session.account_seen == generation {
        return;
    }
    session.account_seen = generation;
    let Some(user) = user else { return };
    follow_name(session, &user.display_name, &user.initials);
}

/// Makes the session's user name and initials `name` and `initials`, which the account gives,
/// unless the person typed their own name in File › Options or the document is protected (its
/// exceptions are checked against the name). A blank name changes nothing. The desktop's sign-in
/// comes through [`sync_author`]; the browser version passes the website's account here.
pub fn follow_name(session: &mut Session, name: &str, initials: &str) {
    if session.prefs.own_user_name || crate::cmd::protect::enforced(&session.doc) {
        return;
    }
    if let Ok(name) = crate::cmd::file::normalize_author(name) {
        let initials: String = initials.chars().filter(|c| !c.is_control()).take(crate::cmd::options::MAX_INITIALS_CHARS).collect();
        if session.author != name || session.initials != initials {
            session.author = name;
            session.initials = initials;
        }
    }
}
