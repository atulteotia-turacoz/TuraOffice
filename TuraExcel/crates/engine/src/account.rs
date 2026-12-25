//! Who is signed in to TuraExcel, for the whole app (`account.*` commands, `cmd::account`).
//!
//! Requests go to the Tura account server ([`turaexcel_account`]); the app never talks to a
//! database. The token is kept in memory and in a [`Vault`]: the keychain when the app or the CLI
//! calls [`use_keychain`], memory otherwise. Neither the token nor a password is ever in a
//! command's result, the status, the journal or a log line.
//!
//! In the window, requests run on a thread ([`set_background`]) so drawing never waits for the
//! server; the commands return `{"started": true}` and the window follows [`status`]. Elsewhere
//! (the CLI, MCP, tests) they finish before returning. Each request gives up after
//! [`turaexcel_account::TIMEOUT`].
//!
//! Access ([`turaexcel_account::access`]): each check of the saved sign-in (at start, every few
//! hours in the window, `account.check`) decides whether TuraExcel may be used: granted, offline for
//! up to seven days after the last confirmation, or blocked. The confirmation time is kept with the
//! token in the vault. Only when an embedder asks for it ([`require_sign_in`], the desktop app) does
//! a closed gate refuse commands ([`gate_refusal`]); elsewhere (the CLI, MCP, tests, the browser)
//! nothing else in the app changes.

use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};
use turaexcel_account::{
    Access, AdminUser, Api, Blocked, Check, Error, Invite, MemoryVault, NewInvite, Refusal, Role, SignupMode, StoredSession, Token, User, Vault,
    Verified,
};
use zeroize::Zeroizing;

use crate::Session;

/// Called on each change when requests run on a thread (the window repaints).
pub type Notify = Arc<dyn Fn() + Send + Sync>;
/// Makes the API for a server address.
pub type ApiFactory = Arc<dyn Fn(&str) -> Box<dyn Api> + Send + Sync>;
/// The time now, in seconds since 1970 UTC (tests set their own).
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

struct State {
    factory: Option<ApiFactory>,
    /// The address an organization policy fixes; it wins over the setting and the environment.
    locked_server: Option<String>,
    vault: Arc<dyn Vault>,
    background: Option<Notify>,
    /// The server the token and the user below belong to.
    server: Option<String>,
    user: Option<User>,
    token: Option<Token>,
    /// The request running now, by command name.
    busy: Option<&'static str>,
    /// How the last request failed, until the next one starts.
    error: Option<String>,
    /// Something to know about a request that worked (a sign-out the server didn't hear of).
    notice: Option<String>,
    /// The embedder requires a sign-in before anything else works ([`require_sign_in`]).
    require: bool,
    /// Whether TuraExcel may be used, as last decided; `None` before the first decision.
    access: Option<Access>,
    /// The last confirmation of the signed-in session (kept in the vault too).
    verified: Option<Verified>,
    /// The gate was open since the last sign-in: a later refusal is a revocation.
    admitted: bool,
    /// Why access ended while the app was in use (the window offers Save all and quit).
    revoked: Option<String>,
    /// The clock (`None`: the system's).
    clock: Option<Clock>,
    /// The vault was read for `server` (a saved sign-in is tried once).
    restored: Option<String>,
    /// Bumped whenever the signed-in user changes.
    generation: u64,
    /// What kind of failure the last one was: `badInvite`, `noAppAccess` or `other`.
    error_kind: Option<&'static str>,
    /// Who may sign up on the server, as it last said: (server, mode).
    signup: Option<(String, SignupMode)>,
    /// Administrators: the invites and accounts as last fetched.
    invites: Option<Vec<Invite>>,
    users: Option<Vec<AdminUser>>,
    /// A new invite's code, until [`take_fresh_code`] (the window shows it once).
    fresh_code: Option<Zeroizing<String>>,
}

fn fresh() -> Mutex<State> {
    // The engine's own tests never reach a real server: a command they don't point at a fake
    // answers "not available".
    #[cfg(test)]
    let factory: Option<ApiFactory> = Some(Arc::new(|_: &str| Box::new(turaexcel_account::NoApi) as Box<dyn Api>));
    #[cfg(not(test))]
    let factory: Option<ApiFactory> = None;
    Mutex::new(State {
        factory,
        locked_server: None,
        vault: Arc::new(MemoryVault::new()),
        background: None,
        server: None,
        user: None,
        token: None,
        busy: None,
        error: None,
        notice: None,
        require: false,
        access: None,
        verified: None,
        admitted: false,
        revoked: None,
        clock: None,
        restored: None,
        generation: 1,
        error_kind: None,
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
    set_vault(Arc::new(turaexcel_account::KeychainVault));
}

/// Where the token is kept (tests give a [`MemoryVault`]).
pub fn set_vault(vault: Arc<dyn Vault>) {
    state().vault = vault;
}

/// The API maker; `None` is HTTP (tests give a fake server).
pub fn set_api(factory: Option<ApiFactory>) {
    state().factory = factory;
}

/// Run requests on a thread (`Some`: the window) or in the caller (`None`).
pub fn set_background(notify: Option<Notify>) {
    state().background = if cfg!(target_arch = "wasm32") { None } else { notify };
}

/// Whether requests run on a thread.
pub fn in_background() -> bool {
    state().background.is_some()
}

/// Forgets who is signed in, in memory only (tests start each case from here).
pub fn reset() {
    let mut s = state();
    s.server = None;
    s.user = None;
    s.token = None;
    s.busy = None;
    s.error = None;
    s.notice = None;
    s.restored = None;
    s.error_kind = None;
    s.signup = None;
    s.invites = None;
    s.users = None;
    s.fresh_code = None;
    s.access = None;
    s.verified = None;
    s.admitted = false;
    s.revoked = None;
    s.generation += 1;
}

/// Requires a signed-in account (or the seven offline days) before any command but `account.*`
/// works ([`gate_refusal`]). The desktop app turns this on; nothing turns it off there.
pub fn require_sign_in(on: bool) {
    state().require = on;
}

/// Whether a sign-in is required ([`require_sign_in`]).
pub fn sign_in_required() -> bool {
    state().require
}

/// Uses `clock` for the time (tests); `None` is the system clock.
#[cfg(any(test, feature = "test-support"))]
pub fn set_clock(clock: Option<Clock>) {
    state().clock = clock;
}

/// Seconds since 1970 UTC by the system clock (0 in the browser, where accounts aren't used).
fn system_now() -> i64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::UNIX_EPOCH.elapsed().map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
    }
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
}

fn now_of(s: &State) -> i64 {
    s.clock.as_ref().map_or_else(system_now, |c| c())
}

/// Whether TuraExcel may be used, as last decided (`None`: not decided yet).
pub fn access() -> Option<Access> {
    state().access.clone()
}

/// Whether the gate is open: no sign-in required, or access granted or offline within the seven days.
pub fn gate_open() -> bool {
    let s = state();
    !s.require || s.access.as_ref().is_some_and(Access::is_open)
}

/// Why access ended while TuraExcel was in use, until the next sign-in.
pub fn revoked() -> Option<String> {
    state().revoked.clone()
}

/// What may still run after access ended while workbooks were open: saving them and closing.
const WHILE_REVOKED: &[&str] = &[
    "file.save",
    "file.saveAs",
    "file.saveBytes",
    "file.close",
    "window.activate",
    "window.close",
    "window.list",
    "share.save",
    "share.saveCopy",
    "share.status",
    "share.tick",
    "share.release",
];

/// Why command `id` may not run now, or `None` when it may. With a sign-in required and the gate
/// closed, only `account.*` runs (and, after access ended in use, saving and closing).
pub fn gate_refusal(id: &str) -> Option<String> {
    let s = state();
    if !s.require || s.access.as_ref().is_some_and(Access::is_open) || id.starts_with("account.") {
        return None;
    }
    if s.revoked.is_some() && WHILE_REVOKED.contains(&id) {
        return None;
    }
    Some(match &s.access {
        Some(Access::Blocked(b)) => b.message(),
        _ => "Sign in to use TuraExcel.".into(),
    })
}

/// Bumped whenever the signed-in user changes, so the window knows to follow.
pub fn generation() -> u64 {
    state().generation
}

/// Whether accounts work here (not in the browser).
pub fn available() -> bool {
    !cfg!(target_arch = "wasm32")
}

/// The signed-in user of `server`, if any.
pub fn user(server: &str) -> Option<User> {
    let s = state();
    s.user.clone().filter(|_| s.server.as_deref() == Some(server))
}

/// The session token of the account signed in to `server`, for the documents API
/// ([`crate::cloud`]). Never in a command's result or a log line.
pub(crate) fn token(server: &str) -> Option<Token> {
    let s = state();
    s.token.clone().filter(|_| s.server.as_deref() == Some(server) && s.user.is_some())
}

/// Whether a request is running.
pub fn busy() -> bool {
    state().busy.is_some()
}

/// The account server to use for `session`: the address an organization policy locks, else
/// `TURAEXCEL_ACCOUNT_SERVER` or `TURA_ACCOUNT_SERVER`, else the setting, else the default.
pub fn server(session: &Session) -> Result<String, String> {
    let locked = state().locked_server.clone();
    choose_server(locked, &session.prefs.account_server, turaexcel_account::env_server())
}

pub(crate) fn choose_server(locked: Option<String>, setting: &str, env: Option<String>) -> Result<String, String> {
    match locked {
        Some(address) => turaexcel_account::check_server(&address),
        None => turaexcel_account::resolve_server(setting, env),
    }
}

/// The organization's policy file of this computer, for the account server it fixes
/// ([`turaexcel_account::policy`]); `None` when there is none.
#[cfg(not(target_arch = "wasm32"))]
pub fn organization_policy() -> Option<turaexcel_account::policy::AccountPolicy> {
    turaexcel_account::policy::load()
}

/// Fixes the account server to `address` (an organization policy's `accountServer`), so neither
/// the setting nor an environment variable can point sign-ins elsewhere; `None` or an empty text
/// lifts it.
pub fn lock_server(address: Option<String>) {
    state().locked_server = address.filter(|a| !a.trim().is_empty());
}

/// A request, with what it needs. Passwords are wiped from memory when it is dropped.
pub enum Op {
    Restore,
    /// Asks the server again whether the signed-in account may still use TuraExcel.
    Check,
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
    SetApps {
        id: i64,
        apps: Vec<String>,
    },
    SetRole {
        id: i64,
        role: Role,
    },
}

impl Op {
    /// The command's name, for `busy`.
    fn name(&self) -> &'static str {
        match self {
            Op::Restore => "restore",
            Op::Check => "check",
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
            Op::SetApps { .. } => "users.apps",
            Op::SetRole { .. } => "users.role",
        }
    }
}

/// What a request found.
enum Outcome {
    SignedIn(Token, User, Verified, Option<String>),
    /// A check of the saved (or the current) session: what was decided, the session it was about
    /// and who it is (the server's answer, or who was confirmed when offline).
    Checked {
        access: Access,
        session: Option<StoredSession>,
        user: Option<User>,
        cleared: bool,
    },
    SignedOut(Option<String>),
    Updated(User),
    PasswordChanged,
    Signup(SignupMode),
    Invites(Vec<Invite>, Option<Zeroizing<String>>),
    /// The accounts, and who is signed in now when an administrator changed their own account.
    Users(Vec<AdminUser>, Option<User>),
}

/// The accounts again after an administrator changed one, with the signed-in user as the server
/// now sees them (their own role or apps may be what changed).
fn users_after(api: &dyn Api, t: &Token) -> Result<Outcome, Error> {
    let me = api.me(t).ok().map(User::settled);
    if me.as_ref().is_some_and(|u| !u.is_admin) {
        // A superadmin who made themselves a regular user sees no list any more.
        return Ok(Outcome::Users(Vec::new(), me));
    }
    Ok(Outcome::Users(api.list_users(t)?, me))
}

/// Asks the server about `stored` and decides ([`turaexcel_account::decide`]); keeps the
/// confirmation in the vault, or forgets a refused session there.
fn check(api: &dyn Api, vault: &dyn Vault, server: &str, stored: Option<StoredSession>, expected: Option<i64>, now: i64) -> Outcome {
    let answer = match &stored {
        Some(st) => Check::of(api.me(&st.token).map(User::settled)),
        None => Check::Unreachable,
    };
    let decision = turaexcel_account::decide(stored.as_ref(), expected, now, &answer);
    let mut session = stored;
    if decision.clear_session {
        let _ = vault.remove(server);
        session = None;
    }
    if let (Some(record), Some(st)) = (decision.record.clone(), session.as_mut()) {
        st.verified = Some(record);
        let _ = vault.put(server, st);
    }
    let user = match (&decision.access, answer) {
        (Access::Granted, Check::Answered(u)) => Some(u),
        (Access::OfflineGrace { .. }, _) => session.as_ref().and_then(|s| s.verified.as_ref()).map(Verified::offline_user),
        _ => None,
    };
    Outcome::Checked { access: decision.access, session, user, cleared: decision.clear_session }
}

/// Runs `op` against `server` without holding the state's lock. `current` is the session in
/// memory and whose it is; `now` the time.
fn perform(
    op: &Op,
    api: &dyn Api,
    vault: &dyn Vault,
    server: &str,
    current: Option<(StoredSession, Option<i64>)>,
    now: i64,
) -> Result<Outcome, Error> {
    let token = current.as_ref().map(|(st, _)| st.token.clone());
    let keep = |token: &Token, user: &User| {
        let verified = Verified::of(user, now);
        let notice = vault
            .put(server, &StoredSession::new(token.clone(), Some(verified.clone())))
            .err()
            .map(|_| "You are signed in for this session only: the keychain couldn't keep the sign-in.".to_string());
        (verified, notice)
    };
    match op {
        Op::Restore | Op::Check => {
            let (stored, expected) = match current {
                Some((st, id)) => (Some(st), id),
                None => (vault.get(server).unwrap_or_default(), None),
            };
            Ok(check(api, vault, server, stored, expected, now))
        }
        Op::SignIn { email, password } => {
            let (token, user) = api.login(email, password)?;
            let user = user.settled();
            let (verified, notice) = keep(&token, &user);
            Ok(Outcome::SignedIn(token, user, verified, notice))
        }
        Op::Register { email, password, display_name, invite_code } => {
            api.register(email, password, display_name, invite_code.as_ref().map(|c| c.as_str()))?;
            let (token, user) = api.login(email, password)?;
            let user = user.settled();
            let (verified, notice) = keep(&token, &user);
            Ok(Outcome::SignedIn(token, user, verified, notice))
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
            api.update(&t, display_name).map(|u| Outcome::Updated(u.settled()))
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
            api.list_users(&t).map(|l| Outcome::Users(l, None))
        }
        Op::SetDisabled { id, disabled } => {
            let t = token.ok_or(Error::NotSignedIn)?;
            api.set_user_disabled(&t, *id, *disabled)?;
            users_after(api, &t)
        }
        Op::SetApps { id, apps } => {
            let t = token.ok_or(Error::NotSignedIn)?;
            api.set_user_apps(&t, *id, apps)?;
            users_after(api, &t)
        }
        Op::SetRole { id, role } => {
            let t = token.ok_or(Error::NotSignedIn)?;
            api.set_user_role(&t, *id, *role)?;
            users_after(api, &t)
        }
    }
}

/// The kind a failure is reported as (`errorKind`).
fn kind_of(e: &Error) -> &'static str {
    match e {
        Error::BadInvite => "badInvite",
        Error::NoAppAccess => "noAppAccess",
        Error::Unreachable(_) | Error::Timeout => "unreachable",
        _ => "other",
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
    let before = s.user.clone();
    match result {
        Ok(Outcome::SignedIn(token, user, verified, notice)) => {
            s.server = Some(server.to_string());
            s.token = Some(token);
            s.user = Some(user);
            s.notice = notice;
            s.restored = Some(server.to_string());
            s.verified = Some(verified);
            s.access = Some(Access::Granted);
            s.admitted = true;
            s.revoked = None;
        }
        Ok(Outcome::Checked { access, session, user, cleared }) => {
            let was_open = s.admitted && s.access.as_ref().is_some_and(Access::is_open);
            if access.is_open() {
                if let Some(st) = session {
                    s.server = Some(server.to_string());
                    s.token = Some(st.token);
                    s.verified = st.verified;
                    s.user = user;
                    s.admitted = true;
                }
                s.error = None;
                s.error_kind = None;
            } else {
                // Blocked: nobody is signed in; a session the server didn't refuse is kept to try again.
                s.user = None;
                s.token = None;
                if let Some(st) = session {
                    s.server = Some(server.to_string());
                    s.verified = st.verified;
                    s.token = Some(st.token);
                } else if cleared {
                    s.verified = None;
                }
            }
            if let Access::Blocked(b) = &access {
                if *b != Blocked::NoSession {
                    s.error = Some(b.message());
                    s.error_kind = Some(b.kind());
                    log::info!("account: {op}: {}", b.kind());
                }
                if was_open && s.revoked.is_none() {
                    s.revoked = Some(b.message());
                }
            }
            s.access = Some(access);
        }
        Ok(Outcome::SignedOut(notice)) => {
            s.token = None;
            s.user = None;
            s.notice = notice;
            s.verified = None;
            s.access = Some(Access::Blocked(Blocked::NoSession));
            s.admitted = false;
            s.revoked = None;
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
        Ok(Outcome::Users(list, me)) => {
            s.users = Some(list);
            if let Some(me) = me {
                s.user = Some(me);
            }
        }
        Err(e) => {
            if e == Error::NotSignedIn && !matches!(op, "restore" | "check") {
                // The session ended on the server: signed out here too.
                s.token = None;
                s.user = None;
                s.verified = None;
                let _ = s.vault.remove(server);
                let ended = Blocked::Refused(Refusal::SessionEnded);
                if s.admitted && s.access.as_ref().is_some_and(Access::is_open) {
                    s.revoked = Some(ended.message());
                }
                s.access = Some(Access::Blocked(ended));
            }
            s.error_kind = Some(kind_of(&e));
            s.error = Some(e.to_string());
            if !matches!(e, Error::Unreachable(_) | Error::Timeout) || op != "restore" {
                // The reason only: never a parameter, a token or a password.
                log::info!("account: {op} failed: {e}");
            }
        }
    }
    let same_person = s.user.as_ref().map(|u| (u.id, u.role)) == before.as_ref().map(|u| (u.id, u.role));
    if !same_person {
        // Another account, none, or another role: what the last one could see as an administrator goes.
        s.invites = None;
        s.users = None;
        s.fresh_code = None;
    }
    if (signed_in_before || s.user.is_some()) && s.user != before {
        s.generation += 1;
    }
}

/// Starts `op` against `server`: on a thread in the window (returns `Ok(true)`, running), else now
/// (`Ok(false)`, done; its failure is the `Err`). Refused while another request runs.
pub fn start(op: Op, server: &str) -> Result<bool, String> {
    let (api, vault, current, now, background) = {
        let mut s = state();
        if let Some(b) = s.busy {
            return Err(format!("Another account request ({b}) is still running. Wait for it to finish."));
        }
        let api: Box<dyn Api> = match &s.factory {
            Some(f) => f(server),
            None => turaexcel_account::http_api(server),
        };
        let expected = s.user.as_ref().map(|u| u.id).or(s.verified.as_ref().map(|v| v.user_id));
        let current = s.token.clone().filter(|_| s.server.as_deref() == Some(server)).map(|t| (StoredSession::new(t, s.verified.clone()), expected));
        s.busy = Some(op.name());
        // A look for the saved sign-in or the sign-up mode keeps what the last request said.
        if !matches!(op, Op::Restore | Op::Check | Op::Signup) {
            s.error = None;
            s.error_kind = None;
            s.notice = None;
        }
        let now = now_of(&s);
        (api, s.vault.clone(), current, now, s.background.clone())
    };
    let server = server.to_string();
    let name = op.name();
    let Some(notify) = background else {
        let result = perform(&op, api.as_ref(), vault.as_ref(), &server, current, now);
        let mut s = state();
        apply(&mut s, &server, name, result);
        return match &s.error {
            // A check that ends blocked has worked: the status says so.
            Some(_) if matches!(name, "restore" | "check") => Ok(false),
            Some(e) => Err(e.clone()),
            None => Ok(false),
        };
    };
    let place = home();
    let spawned = std::thread::Builder::new().name("account".into()).spawn(move || {
        let result = perform(&op, api.as_ref(), vault.as_ref(), &server, current, now);
        apply(&mut lock(place), &server, name, result);
        notify();
    });
    if let Err(e) = spawned {
        state().busy = None;
        return Err(format!("Couldn't start the request: {e}"));
    }
    Ok(true)
}

/// Tries the sign-in saved for `server` once (at start-up, or when the server changes).
pub fn restore_once(server: &str) {
    if !available() {
        return;
    }
    let tried = {
        let s = state();
        s.restored.as_deref() == Some(server) || s.busy.is_some()
    };
    if !tried {
        let _ = start(Op::Restore, server);
    }
}

/// A user as the commands report it. Never the token.
pub fn user_json(u: &User) -> Value {
    json!({
        "id": u.id,
        "email": u.email,
        "displayName": u.display_name,
        "initials": u.initials,
        "isAdmin": u.is_admin,
        "role": u.role.name(),
        "apps": u.apps,
    })
}

/// The account's state for `server` as the commands report it. Never holds the token.
pub fn status(server: &str) -> Value {
    let s = state();
    let user = s.user.as_ref().filter(|_| s.server.as_deref() == Some(server));
    json!({
        "signedIn": user.is_some(),
        "user": user.map(user_json),
        "server": server,
        "busy": s.busy,
        "error": s.error,
        "errorKind": s.error.as_ref().and(s.error_kind),
        "notice": s.notice,
        "signup": s.signup.as_ref().filter(|(at, _)| at == server).map(|(_, m)| m.name()),
        "available": available(),
        "signInRequired": s.require,
        "access": access_json(&s),
        "revoked": s.revoked,
    })
}

/// The gate's state for automation: `{state: granted|offline|blocked|checking, daysLeft, reason,
/// reasonKind, lastVerified, open}`.
fn access_json(s: &State) -> Value {
    let (state, days, reason, kind) = match &s.access {
        None => ("checking", None, None, None),
        Some(Access::Granted) => ("granted", None, None, None),
        Some(Access::OfflineGrace { days_left }) => ("offline", Some(*days_left), None, None),
        Some(Access::Blocked(b)) => ("blocked", None, Some(b.message()), Some(b.kind())),
    };
    json!({
        "state": state,
        "daysLeft": days,
        "reason": reason,
        "reasonKind": kind,
        "lastVerified": s.verified.as_ref().map(|v| v.at),
        "open": !s.require || s.access.as_ref().is_some_and(Access::is_open),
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
        "role": u.role.name(),
        "apps": u.apps,
        "disabled": u.disabled,
        "createdAt": u.created_at,
    })
}

/// Whether the signed-in `me` may change `target`'s apps, enable it or disable it: an admin
/// changes regular users, a superadmin anyone (the server has the last word).
pub fn may_manage(me: &User, target: &AdminUser) -> bool {
    match me.role {
        Role::Superadmin => true,
        Role::Admin => target.role == Role::User,
        Role::User => false,
    }
}
