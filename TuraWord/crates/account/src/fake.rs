//! An account server in memory, for tests in the engine and the window (feature `test-support`).
//! It follows the real server's rules closely enough for the callers' tests: emails are lowercased,
//! passwords need 8 characters, a sign-in failure is generic, sign-up is open unless
//! [`FakeApi::set_signup`] says otherwise, and only administrators reach the admin calls.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use zeroize::Zeroizing;

use crate::{AdminUser, Api, CreatedInvite, Error, Invite, NewInvite, SignupMode, Token, User};

struct FakeUser {
    user: User,
    password: String,
    disabled: bool,
}

#[derive(Default)]
struct State {
    users: Vec<FakeUser>,
    /// (token, user id)
    sessions: Vec<(String, i64)>,
    /// (invite, canonical code)
    invites: Vec<(Invite, String)>,
    next: i64,
    /// `None`: open.
    signup: Option<SignupMode>,
}

/// A shared in-memory server: clones see the same users.
#[derive(Clone, Default)]
pub struct FakeApi {
    state: Arc<Mutex<State>>,
    down: Arc<AtomicBool>,
}

fn initials(name: &str) -> String {
    let w: Vec<&str> = name.split_whitespace().collect();
    let mut s: String = w.first().and_then(|w| w.chars().next()).into_iter().flat_map(char::to_uppercase).collect();
    if w.len() > 1 {
        s.extend(w.last().and_then(|w| w.chars().next()).into_iter().flat_map(char::to_uppercase));
    }
    s
}

/// A code as typed, without case, spaces or dashes.
fn canonical(code: &str) -> String {
    code.chars().filter(|c| !c.is_whitespace() && *c != '-').flat_map(char::to_uppercase).collect()
}

fn admin_user(u: &FakeUser) -> AdminUser {
    AdminUser {
        id: u.user.id,
        email: u.user.email.clone(),
        display_name: u.user.display_name.clone(),
        is_admin: u.user.is_admin,
        disabled: u.disabled,
        created_at: 0,
        role: u.user.role.clone(),
        apps: u.user.apps.clone(),
    }
}

impl FakeApi {
    pub fn new() -> FakeApi {
        FakeApi::default()
    }

    /// Makes every call fail as though the server were off (`true`) or answers again (`false`).
    pub fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    /// Who may sign up (open by default).
    pub fn set_signup(&self, mode: SignupMode) {
        self.lock().signup = Some(mode);
    }

    /// Adds an account whatever the sign-up mode (as the server's command line does).
    pub fn add_user(&self, email: &str, password: &str, display_name: &str, is_admin: bool) {
        let mut s = self.lock();
        s.next += 1;
        let user = User {
            id: s.next,
            email: email.to_string(),
            display_name: display_name.to_string(),
            initials: initials(display_name),
            is_admin,
            role: if is_admin { "admin" } else { "user" }.into(),
            apps: vec!["turaword".into(), "turappt".into()],
            disabled: false,
        };
        s.users.push(FakeUser { user, password: password.to_string(), disabled: false });
    }

    /// Sets the apps the account with `email` may use (as an administrator does on the website).
    pub fn set_apps(&self, email: &str, apps: &[&str]) {
        let mut s = self.lock();
        if let Some(u) = s.users.iter_mut().find(|u| u.user.email == email) {
            u.user.apps = apps.iter().map(|a| a.to_string()).collect();
        }
    }

    /// Disables (ending its sessions) or enables the account with `email`.
    pub fn set_disabled(&self, email: &str, disabled: bool) {
        let mut s = self.lock();
        let Some(id) = s.users.iter_mut().find(|u| u.user.email == email).map(|u| {
            u.disabled = disabled;
            u.user.id
        }) else {
            return;
        };
        if disabled {
            s.sessions.retain(|(_, uid)| *uid != id);
        }
    }

    /// Makes the account with `email` an administrator.
    pub fn make_admin(&self, email: &str) {
        let mut s = self.lock();
        if let Some(u) = s.users.iter_mut().find(|u| u.user.email == email) {
            u.user.is_admin = true;
        }
    }

    /// The account with `email` (any case), if there is one and it isn't disabled.
    pub(crate) fn user_by_email(&self, email: &str) -> Option<User> {
        let email = email.trim().to_lowercase();
        self.lock().users.iter().find(|u| u.user.email == email && !u.disabled).map(|u| u.user.clone())
    }

    /// The account `id`, if there is one and it isn't disabled.
    pub(crate) fn user_by_id(&self, id: i64) -> Option<User> {
        self.lock().users.iter().find(|u| u.user.id == id && !u.disabled).map(|u| u.user.clone())
    }

    /// Whether every call fails as though the server were off.
    pub(crate) fn is_down(&self) -> bool {
        self.down.load(Ordering::SeqCst)
    }

    /// Sessions open now.
    pub fn sessions(&self) -> usize {
        self.lock().sessions.len()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn up(&self) -> Result<(), Error> {
        if self.down.load(Ordering::SeqCst) { Err(Error::Unreachable("connection refused".into())) } else { Ok(()) }
    }

    fn user_of(&self, token: &Token) -> Result<i64, Error> {
        self.up()?;
        let s = self.lock();
        let id = s.sessions.iter().find(|(t, _)| t == token.expose()).map(|(_, id)| *id).ok_or(Error::NotSignedIn)?;
        if s.users.iter().any(|u| u.user.id == id && !u.disabled) { Ok(id) } else { Err(Error::NotSignedIn) }
    }

    fn admin_of(&self, token: &Token) -> Result<i64, Error> {
        let id = self.user_of(token)?;
        if self.lock().users.iter().any(|u| u.user.id == id && u.user.is_admin) {
            Ok(id)
        } else {
            Err(Error::Rejected("This needs an administrator of the account server.".into()))
        }
    }
}

impl Api for FakeApi {
    fn signup_mode(&self) -> Result<SignupMode, Error> {
        self.up()?;
        Ok(self.lock().signup.unwrap_or(SignupMode::Open))
    }

    fn register(&self, email: &str, password: &str, display_name: &str, invite_code: Option<&str>) -> Result<User, Error> {
        self.up()?;
        crate::check_email(email).map_err(|e| Error::Rejected(e.to_string()))?;
        crate::check_new_password(password).map_err(|e| Error::Rejected(e.to_string()))?;
        crate::check_display_name(display_name).map_err(|e| Error::Rejected(e.to_string()))?;
        let email = email.trim().to_lowercase();
        let mut s = self.lock();
        let invite = match s.signup.unwrap_or(SignupMode::Open) {
            SignupMode::Closed => return Err(Error::Rejected("This account server isn't accepting new accounts.".into())),
            SignupMode::Open => None,
            SignupMode::Invite => {
                let code = canonical(invite_code.unwrap_or(""));
                Some(s.invites.iter().position(|(i, c)| *c == code && i.status == "active").ok_or(Error::BadInvite)?)
            }
        };
        if s.users.iter().any(|u| u.user.email == email) {
            return Err(Error::Rejected("An account with this email already exists.".into()));
        }
        if let Some(at) = invite {
            let i = &mut s.invites[at].0;
            i.uses += 1;
            if i.uses >= i.max_uses {
                i.status = "used".into();
            }
        }
        s.next += 1;
        let name = display_name.trim().to_string();
        let user = User {
            id: s.next,
            email,
            initials: initials(&name),
            display_name: name,
            is_admin: false,
            role: "user".into(),
            apps: vec!["turaword".into(), "turappt".into()],
            disabled: false,
        };
        s.users.push(FakeUser { user: user.clone(), password: password.to_string(), disabled: false });
        Ok(user)
    }

    fn login(&self, email: &str, password: &str) -> Result<(Token, User), Error> {
        self.up()?;
        let email = email.trim().to_lowercase();
        let mut s = self.lock();
        let found = s.users.iter().find(|u| u.user.email == email && u.password == password).ok_or(Error::WrongLogin)?;
        if found.disabled {
            return Err(Error::Disabled("This account is disabled. Ask the account server's administrator.".into()));
        }
        if !found.user.may_use(crate::APP_ID) {
            return Err(Error::NoAccess("Your account can't use TuraWord. Ask an administrator for access.".into()));
        }
        let user = found.user.clone();
        s.next += 1;
        let token = format!("fake-token-{}", s.next);
        s.sessions.push((token.clone(), user.id));
        Ok((Token::new(token), user))
    }

    fn logout(&self, token: &Token) -> Result<(), Error> {
        self.user_of(token)?;
        self.lock().sessions.retain(|(t, _)| t != token.expose());
        Ok(())
    }

    fn me(&self, token: &Token) -> Result<User, Error> {
        let id = self.user_of(token)?;
        self.lock().users.iter().find(|u| u.user.id == id).map(|u| u.user.clone()).ok_or(Error::NotSignedIn)
    }

    fn update(&self, token: &Token, display_name: &str) -> Result<User, Error> {
        let id = self.user_of(token)?;
        crate::check_display_name(display_name).map_err(|e| Error::Rejected(e.to_string()))?;
        let mut s = self.lock();
        let u = s.users.iter_mut().find(|u| u.user.id == id).ok_or(Error::NotSignedIn)?;
        u.user.display_name = display_name.trim().to_string();
        u.user.initials = initials(&u.user.display_name);
        Ok(u.user.clone())
    }

    fn change_password(&self, token: &Token, old: &str, new: &str) -> Result<(), Error> {
        let id = self.user_of(token)?;
        crate::check_new_password(new).map_err(|e| Error::Rejected(e.to_string()))?;
        let mut s = self.lock();
        let u = s.users.iter_mut().find(|u| u.user.id == id).ok_or(Error::NotSignedIn)?;
        if u.password != old {
            return Err(Error::Rejected("The current password is wrong.".into()));
        }
        u.password = new.to_string();
        s.sessions.retain(|(t, uid)| *uid != id || t == token.expose());
        Ok(())
    }

    fn create_invite(&self, token: &Token, invite: &NewInvite) -> Result<CreatedInvite, Error> {
        let by = self.admin_of(token)?;
        crate::check_new_invite(invite).map_err(|e| Error::Rejected(e.to_string()))?;
        let mut s = self.lock();
        s.next += 1;
        let id = s.next;
        let code = format!("TURA-FAKE-CODE-{id:04}-TEST");
        let made = Invite {
            id,
            label: invite.label.trim().to_string(),
            created_by: Some(by),
            created_at: 0,
            expires_at: invite.expires_days.map(|d| i64::from(d) * 86400),
            max_uses: invite.uses,
            uses: 0,
            status: "active".into(),
        };
        s.invites.push((made.clone(), canonical(&code)));
        Ok(CreatedInvite { code: Zeroizing::new(code), invite: made })
    }

    fn list_invites(&self, token: &Token) -> Result<Vec<Invite>, Error> {
        self.admin_of(token)?;
        Ok(self.lock().invites.iter().rev().map(|(i, _)| i.clone()).collect())
    }

    fn revoke_invite(&self, token: &Token, id: i64) -> Result<Invite, Error> {
        self.admin_of(token)?;
        let mut s = self.lock();
        let (i, _) = s.invites.iter_mut().find(|(i, _)| i.id == id).ok_or_else(|| Error::Rejected("There is no such invite.".into()))?;
        i.status = "revoked".into();
        Ok(i.clone())
    }

    fn list_users(&self, token: &Token) -> Result<Vec<AdminUser>, Error> {
        self.admin_of(token)?;
        Ok(self.lock().users.iter().map(admin_user).collect())
    }

    fn set_user_disabled(&self, token: &Token, id: i64, disabled: bool) -> Result<AdminUser, Error> {
        let me = self.admin_of(token)?;
        if disabled && id == me {
            return Err(Error::Rejected("You can't disable your own account.".into()));
        }
        let mut s = self.lock();
        let u = s.users.iter_mut().find(|u| u.user.id == id).ok_or_else(|| Error::Rejected("There is no such account.".into()))?;
        u.disabled = disabled;
        let out = admin_user(u);
        if disabled {
            s.sessions.retain(|(_, uid)| *uid != id);
        }
        Ok(out)
    }
}
