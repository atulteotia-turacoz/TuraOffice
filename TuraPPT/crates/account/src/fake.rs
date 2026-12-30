//! An account server in memory, for tests in the engine and the window (feature `test-support`).
//! It follows the real server's rules closely enough for the callers' tests: emails are lowercased,
//! passwords need 8 characters, a sign-in failure is generic, sign-up is open unless
//! [`FakeApi::set_signup`] says otherwise, a sign-in to TuraPPT needs the `turappt` app, only
//! administrators reach the admin calls, an admin changes the apps of regular users only, and only
//! a superadmin changes roles (never leaving none).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use zeroize::Zeroizing;

use crate::{APP, APPS, AdminUser, Api, CreatedInvite, Error, Invite, NewInvite, Role, SignupMode, Token, User};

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

/// Every app: what a new account may use.
fn all_apps() -> Vec<String> {
    APPS.iter().map(|(id, _)| (*id).to_string()).collect()
}

fn admin_user(u: &FakeUser) -> AdminUser {
    AdminUser {
        id: u.user.id,
        email: u.user.email.clone(),
        display_name: u.user.display_name.clone(),
        is_admin: u.user.is_admin,
        role: u.user.role,
        apps: u.user.apps.clone(),
        disabled: u.disabled,
        created_at: 0,
    }
}

fn rejected(e: Error) -> Error {
    Error::Rejected(e.to_string())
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

    /// Adds an account whatever the sign-up mode (as the server's command line does), allowed every
    /// app; `is_admin` makes it an admin.
    pub fn add_user(&self, email: &str, password: &str, display_name: &str, is_admin: bool) {
        let role = if is_admin { Role::Admin } else { Role::User };
        self.add_user_as(email, password, display_name, role, &["turaword", "turappt"]);
    }

    /// Adds an account with a role and the apps it may use.
    pub fn add_user_as(&self, email: &str, password: &str, display_name: &str, role: Role, apps: &[&str]) {
        let mut s = self.lock();
        s.next += 1;
        let user = User {
            id: s.next,
            email: email.to_string(),
            display_name: display_name.to_string(),
            initials: initials(display_name),
            is_admin: role.is_admin(),
            role,
            apps: apps.iter().map(|a| (*a).to_string()).collect(),
            disabled: false,
            online_resources: None,
        };
        s.users.push(FakeUser { user, password: password.to_string(), disabled: false });
    }

    /// Makes the account with `email` an admin.
    pub fn make_admin(&self, email: &str) {
        let mut s = self.lock();
        if let Some(u) = s.users.iter_mut().find(|u| u.user.email == email) {
            u.user.role = Role::Admin;
            u.user.is_admin = true;
        }
    }

    /// Changes the apps the account with `email` may use, as an administrator elsewhere would.
    pub fn set_apps(&self, email: &str, apps: &[&str]) {
        let mut s = self.lock();
        if let Some(u) = s.users.iter_mut().find(|u| u.user.email == email) {
            u.user.apps = apps.iter().map(|a| (*a).to_string()).collect();
        }
    }

    /// Disables (or enables) the account with `email`, as an administrator elsewhere would; like
    /// the real server, its sessions then answer 401.
    pub fn set_disabled(&self, email: &str, disabled: bool) {
        let mut s = self.lock();
        if let Some(u) = s.users.iter_mut().find(|u| u.user.email == email) {
            u.disabled = disabled;
        }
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

    /// The signed-in administrator: (id, role).
    fn admin_of(&self, token: &Token) -> Result<(i64, Role), Error> {
        let id = self.user_of(token)?;
        match self.lock().users.iter().find(|u| u.user.id == id).map(|u| u.user.role) {
            Some(role) if role.is_admin() => Ok((id, role)),
            _ => Err(Error::Rejected("This needs an administrator of the account server.".into())),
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
        crate::check_email(email).map_err(rejected)?;
        crate::check_new_password(password).map_err(rejected)?;
        crate::check_display_name(display_name).map_err(rejected)?;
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
        if let Some(at) = invite
            && let Some((i, _)) = s.invites.get_mut(at)
        {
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
            role: Role::User,
            apps: all_apps(),
            disabled: false,
            online_resources: None,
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
            return Err(Error::Rejected("This account is disabled. Ask the account server's administrator.".into()));
        }
        if !found.user.apps.iter().any(|a| a == APP) {
            return Err(Error::NoAppAccess);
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
        crate::check_display_name(display_name).map_err(rejected)?;
        let mut s = self.lock();
        let u = s.users.iter_mut().find(|u| u.user.id == id).ok_or(Error::NotSignedIn)?;
        u.user.display_name = display_name.trim().to_string();
        u.user.initials = initials(&u.user.display_name);
        Ok(u.user.clone())
    }

    fn change_password(&self, token: &Token, old: &str, new: &str) -> Result<(), Error> {
        let id = self.user_of(token)?;
        crate::check_new_password(new).map_err(rejected)?;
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
        let (by, _) = self.admin_of(token)?;
        crate::check_new_invite(invite).map_err(rejected)?;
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

    fn set_user_disabled(&self, token: &Token, id: i64, disabled: bool) -> Result<(), Error> {
        let (me, my_role) = self.admin_of(token)?;
        if disabled && id == me {
            return Err(Error::Rejected("You can't disable your own account.".into()));
        }
        let mut s = self.lock();
        let u = s.users.iter_mut().find(|u| u.user.id == id).ok_or_else(|| Error::Rejected("There is no such account.".into()))?;
        if my_role != Role::Superadmin && u.user.role == Role::Superadmin {
            return Err(Error::Rejected("Only a superadmin can change a superadmin's account.".into()));
        }
        u.disabled = disabled;
        if disabled {
            s.sessions.retain(|(_, uid)| *uid != id);
        }
        Ok(())
    }

    fn set_user_apps(&self, token: &Token, id: i64, apps: &[String]) -> Result<(), Error> {
        let (_, my_role) = self.admin_of(token)?;
        let apps = crate::check_apps(apps).map_err(rejected)?;
        let mut s = self.lock();
        let u = s.users.iter_mut().find(|u| u.user.id == id).ok_or_else(|| Error::Rejected("There is no such account.".into()))?;
        if my_role != Role::Superadmin && u.user.role != Role::User {
            return Err(Error::Rejected("Only a superadmin can change an administrator's apps.".into()));
        }
        u.user.apps = apps;
        Ok(())
    }

    fn set_user_role(&self, token: &Token, id: i64, role: Role) -> Result<(), Error> {
        let (_, my_role) = self.admin_of(token)?;
        if my_role != Role::Superadmin {
            return Err(Error::Rejected("Only a superadmin can change roles.".into()));
        }
        let mut s = self.lock();
        let supers = s.users.iter().filter(|u| u.user.role == Role::Superadmin).count();
        let u = s.users.iter_mut().find(|u| u.user.id == id).ok_or_else(|| Error::Rejected("There is no such account.".into()))?;
        if u.user.role == Role::Superadmin && role != Role::Superadmin && supers <= 1 {
            return Err(Error::Rejected("There must always be at least one superadmin.".into()));
        }
        u.user.role = role;
        u.user.is_admin = role.is_admin();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn sign_in_needs_the_turappt_app() {
        let api = FakeApi::new();
        api.add_user_as("w@example.com", "long enough", "Word Only", Role::User, &["turaword"]);
        assert_eq!(api.login("w@example.com", "long enough").unwrap_err(), Error::NoAppAccess);
        assert_eq!(api.login("w@example.com", "wrong one!").unwrap_err(), Error::WrongLogin);
        api.add_user("p@example.com", "long enough", "Both Apps", false);
        let (t, u) = api.login("P@Example.com", "long enough").unwrap();
        assert_eq!(u.role, Role::User);
        assert_eq!(api.me(&t).unwrap().apps, ["turaword", "turappt"]);
        api.set_down(true);
        assert!(matches!(api.me(&t), Err(Error::Unreachable(_))));
    }

    #[test]
    fn admins_change_users_apps_and_only_superadmins_change_roles() {
        let api = FakeApi::new();
        api.add_user_as("root@example.com", "root password", "Root", Role::Superadmin, &["turaword", "turappt"]);
        api.add_user("admin@example.com", "admin password", "Admin", true);
        api.add_user("user@example.com", "user password", "User", false);
        let (admin, _) = api.login("admin@example.com", "admin password").unwrap();
        let users = api.list_users(&admin).unwrap();
        let id = |email: &str| users.iter().find(|u| u.email == email).unwrap().id;
        // An admin: a regular user's apps, yes; another admin's or a role, no.
        api.set_user_apps(&admin, id("user@example.com"), &["turaword".into()]).unwrap();
        assert!(api.set_user_apps(&admin, id("root@example.com"), &[]).is_err());
        assert!(api.set_user_role(&admin, id("user@example.com"), Role::Admin).is_err());
        assert!(api.set_user_disabled(&admin, id("root@example.com"), true).is_err());
        assert_eq!(api.login("user@example.com", "user password").unwrap_err(), Error::NoAppAccess);
        // The superadmin: anyone's apps and roles, but never the last superadmin away.
        let (root, _) = api.login("root@example.com", "root password").unwrap();
        api.set_user_role(&root, id("user@example.com"), Role::Admin).unwrap();
        assert!(api.list_users(&root).unwrap().iter().any(|u| u.email == "user@example.com" && u.is_admin));
        assert!(api.set_user_role(&root, id("root@example.com"), Role::User).is_err());
        api.set_user_role(&root, id("admin@example.com"), Role::Superadmin).unwrap();
        api.set_user_role(&root, id("root@example.com"), Role::Admin).unwrap();
        assert!(api.set_user_apps(&root, id("user@example.com"), &["nothing".into()]).is_err());
    }
}
