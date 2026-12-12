//! Where users, sessions and invites live: PostgreSQL ([`crate::pg::PgStore`]) or, for tests,
//! memory ([`MemoryStore`]).

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::crypto::{CodeHash, TokenHash};

/// A user as the API shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    pub id: i64,
    pub email: String,
    pub display_name: String,
    pub is_admin: bool,
}

/// What signing in needs to know about an account.
#[derive(Clone, Debug)]
pub struct Login {
    pub user: User,
    pub password_hash: String,
    pub disabled: bool,
}

/// An account as administrators see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub user: User,
    pub disabled: bool,
    /// Seconds since 1970 (UTC).
    pub created_at: i64,
}

/// An invite as administrators see it. The code itself is never stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    pub id: i64,
    pub label: String,
    /// The administrator who made it; `None` for the server's command line.
    pub created_by: Option<i64>,
    /// Seconds since 1970 (UTC).
    pub created_at: i64,
    pub expires_at: Option<i64>,
    pub max_uses: i32,
    pub uses: i32,
    pub revoked: bool,
    /// Its expiry has passed (as the store's clock says).
    pub expired: bool,
}

impl Invite {
    /// `active`, `revoked`, `expired` or `used`.
    pub fn status(&self) -> &'static str {
        if self.revoked {
            "revoked"
        } else if self.expired {
            "expired"
        } else if self.uses >= self.max_uses {
            "used"
        } else {
            "active"
        }
    }
}

/// An invite to make.
#[derive(Clone, Debug)]
pub struct NewInvite {
    pub code_hash: CodeHash,
    pub label: String,
    pub created_by: Option<i64>,
    pub expires_in: Option<Duration>,
    pub max_uses: i32,
}

#[derive(Debug)]
pub enum StoreError {
    /// The email belongs to another account.
    Taken,
    /// The invite code is unknown, revoked, expired or used up.
    BadInvite,
    /// The change would leave the server without an administrator who can sign in.
    LastAdmin,
    /// The database could not be reached or failed; the message is for the server's log only.
    Unavailable(String),
}

/// The storage the API needs. Every future is `Send`, so handlers can run on any worker.
pub trait Store: Send + Sync + 'static {
    /// Whether the store answers.
    fn ping(&self) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// Creates an account. With `invite`, one use of that invite is taken in the same step, so an
    /// invite is never used more often than it allows, however many people register at once.
    fn create_user(
        &self,
        email: &str,
        display_name: &str,
        password_hash: &str,
        invite: Option<CodeHash>,
        is_admin: bool,
    ) -> impl Future<Output = Result<User, StoreError>> + Send;
    /// Whether an invite with this code could be used now (a quick look before the slow password hash).
    fn invite_usable(&self, code: CodeHash) -> impl Future<Output = Result<bool, StoreError>> + Send;
    /// The account with `email`, its password hash and whether it is disabled.
    fn find_login(&self, email: &str) -> impl Future<Output = Result<Option<Login>, StoreError>> + Send;
    /// The account with `email`.
    fn find_account(&self, email: &str) -> impl Future<Output = Result<Option<Account>, StoreError>> + Send;
    fn create_session(&self, token: TokenHash, user_id: i64, ttl: Duration) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// The user of an unexpired session of an account that is not disabled; seeing it moves its
    /// expiry to `ttl` from now.
    fn session_user(&self, token: TokenHash, ttl: Duration) -> impl Future<Output = Result<Option<User>, StoreError>> + Send;
    fn delete_session(&self, token: TokenHash) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn set_display_name(&self, user_id: i64, display_name: &str) -> impl Future<Output = Result<Option<User>, StoreError>> + Send;
    fn password_hash(&self, user_id: i64) -> impl Future<Output = Result<Option<String>, StoreError>> + Send;
    /// Replaces the password hash and ends every other session of the user (`keep` stays; `None`
    /// ends them all). `false` when there is no such user.
    fn set_password(&self, user_id: i64, password_hash: &str, keep: Option<TokenHash>) -> impl Future<Output = Result<bool, StoreError>> + Send;
    /// Drops expired sessions; returns how many.
    fn purge_expired(&self) -> impl Future<Output = Result<u64, StoreError>> + Send;
    fn create_invite(&self, invite: NewInvite) -> impl Future<Output = Result<Invite, StoreError>> + Send;
    /// Every invite, newest first.
    fn list_invites(&self) -> impl Future<Output = Result<Vec<Invite>, StoreError>> + Send;
    /// Revokes an invite (again is fine); `None` when there is none with that id.
    fn revoke_invite(&self, id: i64) -> impl Future<Output = Result<Option<Invite>, StoreError>> + Send;
    /// Every account, oldest first.
    fn list_accounts(&self) -> impl Future<Output = Result<Vec<Account>, StoreError>> + Send;
    /// Disables an account and ends its sessions, or enables it again; `None` when there is no such
    /// account. Disabling the last administrator who can sign in is [`StoreError::LastAdmin`].
    fn set_disabled(&self, user_id: i64, disabled: bool) -> impl Future<Output = Result<Option<Account>, StoreError>> + Send;
    /// Makes an account an administrator or not. Taking it from the last administrator who can
    /// sign in is [`StoreError::LastAdmin`].
    fn set_admin(&self, user_id: i64, is_admin: bool) -> impl Future<Output = Result<Option<Account>, StoreError>> + Send;
}

/// Seconds since 1970 now.
fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

struct MemUser {
    account: Account,
    hash: String,
}

struct MemInvite {
    invite: Invite,
    code: CodeHash,
}

#[derive(Default)]
struct Mem {
    next_id: i64,
    users: Vec<MemUser>,
    sessions: HashMap<TokenHash, (i64, Instant)>,
    invites: Vec<MemInvite>,
}

impl Mem {
    fn refresh(&mut self) {
        let now = unix_now();
        for i in &mut self.invites {
            i.invite.expired = i.invite.expires_at.is_some_and(|e| e <= now);
        }
    }

    fn active_admins(&self) -> usize {
        self.users.iter().filter(|u| u.account.user.is_admin && !u.account.disabled).count()
    }

    /// Whether `id` is the only administrator who can sign in.
    fn last_admin(&self, id: i64) -> bool {
        self.users.iter().any(|u| u.account.user.id == id && u.account.user.is_admin && !u.account.disabled) && self.active_admins() <= 1
    }
}

/// Users, sessions and invites in memory: for tests and trying the API without a database.
#[derive(Default)]
pub struct MemoryStore {
    mem: Mutex<Mem>,
}

impl MemoryStore {
    pub fn new() -> MemoryStore {
        MemoryStore::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Mem> {
        self.mem.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sessions held now (tests check a sign-out removed one).
    pub fn session_count(&self) -> usize {
        self.lock().sessions.len()
    }

    /// Moves an invite's expiry into the past (tests).
    pub fn expire_invite(&self, id: i64) {
        let mut m = self.lock();
        if let Some(i) = m.invites.iter_mut().find(|i| i.invite.id == id) {
            i.invite.expires_at = Some(unix_now() - 1);
        }
    }
}

impl Store for MemoryStore {
    async fn ping(&self) -> Result<(), StoreError> {
        Ok(())
    }

    async fn create_user(
        &self,
        email: &str,
        display_name: &str,
        password_hash: &str,
        invite: Option<CodeHash>,
        is_admin: bool,
    ) -> Result<User, StoreError> {
        let mut m = self.lock();
        m.refresh();
        let at = match invite {
            Some(code) => Some(m.invites.iter().position(|i| i.code == code && i.invite.status() == "active").ok_or(StoreError::BadInvite)?),
            None => None,
        };
        if m.users.iter().any(|u| u.account.user.email == email) {
            return Err(StoreError::Taken);
        }
        if let Some(at) = at {
            m.invites[at].invite.uses += 1;
        }
        m.next_id += 1;
        let user = User { id: m.next_id, email: email.to_string(), display_name: display_name.to_string(), is_admin };
        m.users.push(MemUser { account: Account { user: user.clone(), disabled: false, created_at: unix_now() }, hash: password_hash.to_string() });
        Ok(user)
    }

    async fn invite_usable(&self, code: CodeHash) -> Result<bool, StoreError> {
        let mut m = self.lock();
        m.refresh();
        Ok(m.invites.iter().any(|i| i.code == code && i.invite.status() == "active"))
    }

    async fn find_login(&self, email: &str) -> Result<Option<Login>, StoreError> {
        Ok(self.lock().users.iter().find(|u| u.account.user.email == email).map(|u| Login {
            user: u.account.user.clone(),
            password_hash: u.hash.clone(),
            disabled: u.account.disabled,
        }))
    }

    async fn find_account(&self, email: &str) -> Result<Option<Account>, StoreError> {
        Ok(self.lock().users.iter().find(|u| u.account.user.email == email).map(|u| u.account.clone()))
    }

    async fn create_session(&self, token: TokenHash, user_id: i64, ttl: Duration) -> Result<(), StoreError> {
        self.lock().sessions.insert(token, (user_id, Instant::now() + ttl));
        Ok(())
    }

    async fn session_user(&self, token: TokenHash, ttl: Duration) -> Result<Option<User>, StoreError> {
        let mut m = self.lock();
        let now = Instant::now();
        let Some((id, expires)) = m.sessions.get_mut(&token) else { return Ok(None) };
        if *expires <= now {
            return Ok(None);
        }
        *expires = now + ttl;
        let id = *id;
        Ok(m.users.iter().find(|u| u.account.user.id == id && !u.account.disabled).map(|u| u.account.user.clone()))
    }

    async fn delete_session(&self, token: TokenHash) -> Result<(), StoreError> {
        self.lock().sessions.remove(&token);
        Ok(())
    }

    async fn set_display_name(&self, user_id: i64, display_name: &str) -> Result<Option<User>, StoreError> {
        let mut m = self.lock();
        Ok(m.users.iter_mut().find(|u| u.account.user.id == user_id).map(|u| {
            u.account.user.display_name = display_name.to_string();
            u.account.user.clone()
        }))
    }

    async fn password_hash(&self, user_id: i64) -> Result<Option<String>, StoreError> {
        Ok(self.lock().users.iter().find(|u| u.account.user.id == user_id).map(|u| u.hash.clone()))
    }

    async fn set_password(&self, user_id: i64, password_hash: &str, keep: Option<TokenHash>) -> Result<bool, StoreError> {
        let mut m = self.lock();
        let Some(u) = m.users.iter_mut().find(|u| u.account.user.id == user_id) else { return Ok(false) };
        u.hash = password_hash.to_string();
        m.sessions.retain(|t, (id, _)| *id != user_id || Some(*t) == keep);
        Ok(true)
    }

    async fn purge_expired(&self) -> Result<u64, StoreError> {
        let mut m = self.lock();
        let before = m.sessions.len();
        let now = Instant::now();
        m.sessions.retain(|_, (_, e)| *e > now);
        Ok((before - m.sessions.len()) as u64)
    }

    async fn create_invite(&self, new: NewInvite) -> Result<Invite, StoreError> {
        let mut m = self.lock();
        m.next_id += 1;
        let now = unix_now();
        let invite = Invite {
            id: m.next_id,
            label: new.label,
            created_by: new.created_by,
            created_at: now,
            expires_at: new.expires_in.map(|d| now.saturating_add(i64::try_from(d.as_secs()).unwrap_or(i64::MAX))),
            max_uses: new.max_uses,
            uses: 0,
            revoked: false,
            expired: false,
        };
        m.invites.push(MemInvite { invite: invite.clone(), code: new.code_hash });
        Ok(invite)
    }

    async fn list_invites(&self) -> Result<Vec<Invite>, StoreError> {
        let mut m = self.lock();
        m.refresh();
        Ok(m.invites.iter().rev().map(|i| i.invite.clone()).collect())
    }

    async fn revoke_invite(&self, id: i64) -> Result<Option<Invite>, StoreError> {
        let mut m = self.lock();
        m.refresh();
        Ok(m.invites.iter_mut().find(|i| i.invite.id == id).map(|i| {
            i.invite.revoked = true;
            i.invite.clone()
        }))
    }

    async fn list_accounts(&self) -> Result<Vec<Account>, StoreError> {
        Ok(self.lock().users.iter().map(|u| u.account.clone()).collect())
    }

    async fn set_disabled(&self, user_id: i64, disabled: bool) -> Result<Option<Account>, StoreError> {
        let mut m = self.lock();
        if disabled && m.last_admin(user_id) {
            return Err(StoreError::LastAdmin);
        }
        let Some(u) = m.users.iter_mut().find(|u| u.account.user.id == user_id) else { return Ok(None) };
        u.account.disabled = disabled;
        let account = u.account.clone();
        if disabled {
            m.sessions.retain(|_, (id, _)| *id != user_id);
        }
        Ok(Some(account))
    }

    async fn set_admin(&self, user_id: i64, is_admin: bool) -> Result<Option<Account>, StoreError> {
        let mut m = self.lock();
        if !is_admin && m.last_admin(user_id) {
            return Err(StoreError::LastAdmin);
        }
        Ok(m.users.iter_mut().find(|u| u.account.user.id == user_id).map(|u| {
            u.account.user.is_admin = is_admin;
            u.account.clone()
        }))
    }
}
