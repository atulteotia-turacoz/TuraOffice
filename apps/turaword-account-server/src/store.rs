//! Where users and sessions live: PostgreSQL ([`crate::pg::PgStore`]) or, for tests, memory
//! ([`MemoryStore`]).

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::crypto::TokenHash;

/// A user as the API shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    pub id: i64,
    pub email: String,
    pub display_name: String,
}

#[derive(Debug)]
pub enum StoreError {
    /// The email belongs to another account.
    Taken,
    /// The database could not be reached or failed; the message is for the server's log only.
    Unavailable(String),
}

/// The storage the API needs. Every future is `Send`, so handlers can run on any worker.
pub trait Store: Send + Sync + 'static {
    /// Whether the store answers.
    fn ping(&self) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn create_user(&self, email: &str, display_name: &str, password_hash: &str) -> impl Future<Output = Result<User, StoreError>> + Send;
    /// The user with `email` and their password hash.
    fn find_login(&self, email: &str) -> impl Future<Output = Result<Option<(User, String)>, StoreError>> + Send;
    fn create_session(&self, token: TokenHash, user_id: i64, ttl: Duration) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// The user of an unexpired session; seeing it moves its expiry to `ttl` from now.
    fn session_user(&self, token: TokenHash, ttl: Duration) -> impl Future<Output = Result<Option<User>, StoreError>> + Send;
    fn delete_session(&self, token: TokenHash) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn set_display_name(&self, user_id: i64, display_name: &str) -> impl Future<Output = Result<Option<User>, StoreError>> + Send;
    fn password_hash(&self, user_id: i64) -> impl Future<Output = Result<Option<String>, StoreError>> + Send;
    /// Replaces the password hash and ends every other session of the user (`keep` stays).
    fn set_password(&self, user_id: i64, password_hash: &str, keep: TokenHash) -> impl Future<Output = Result<(), StoreError>> + Send;
    /// Drops expired sessions; returns how many.
    fn purge_expired(&self) -> impl Future<Output = Result<u64, StoreError>> + Send;
}

struct MemUser {
    user: User,
    hash: String,
}

#[derive(Default)]
struct Mem {
    next_id: i64,
    users: Vec<MemUser>,
    sessions: HashMap<TokenHash, (i64, Instant)>,
}

/// Users and sessions in memory: for tests and trying the API without a database.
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
}

impl Store for MemoryStore {
    async fn ping(&self) -> Result<(), StoreError> {
        Ok(())
    }

    async fn create_user(&self, email: &str, display_name: &str, password_hash: &str) -> Result<User, StoreError> {
        let mut m = self.lock();
        if m.users.iter().any(|u| u.user.email == email) {
            return Err(StoreError::Taken);
        }
        m.next_id += 1;
        let user = User { id: m.next_id, email: email.to_string(), display_name: display_name.to_string() };
        m.users.push(MemUser { user: user.clone(), hash: password_hash.to_string() });
        Ok(user)
    }

    async fn find_login(&self, email: &str) -> Result<Option<(User, String)>, StoreError> {
        Ok(self.lock().users.iter().find(|u| u.user.email == email).map(|u| (u.user.clone(), u.hash.clone())))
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
        Ok(m.users.iter().find(|u| u.user.id == id).map(|u| u.user.clone()))
    }

    async fn delete_session(&self, token: TokenHash) -> Result<(), StoreError> {
        self.lock().sessions.remove(&token);
        Ok(())
    }

    async fn set_display_name(&self, user_id: i64, display_name: &str) -> Result<Option<User>, StoreError> {
        let mut m = self.lock();
        Ok(m.users.iter_mut().find(|u| u.user.id == user_id).map(|u| {
            u.user.display_name = display_name.to_string();
            u.user.clone()
        }))
    }

    async fn password_hash(&self, user_id: i64) -> Result<Option<String>, StoreError> {
        Ok(self.lock().users.iter().find(|u| u.user.id == user_id).map(|u| u.hash.clone()))
    }

    async fn set_password(&self, user_id: i64, password_hash: &str, keep: TokenHash) -> Result<(), StoreError> {
        let mut m = self.lock();
        if let Some(u) = m.users.iter_mut().find(|u| u.user.id == user_id) {
            u.hash = password_hash.to_string();
        }
        m.sessions.retain(|t, (id, _)| *id != user_id || *t == keep);
        Ok(())
    }

    async fn purge_expired(&self) -> Result<u64, StoreError> {
        let mut m = self.lock();
        let before = m.sessions.len();
        let now = Instant::now();
        m.sessions.retain(|_, (_, e)| *e > now);
        Ok((before - m.sessions.len()) as u64)
    }
}
