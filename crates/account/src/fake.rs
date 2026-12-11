//! An account server in memory, for tests in the engine and the window (feature `test-support`).
//! It follows the real server's rules closely enough for the callers' tests: emails are lowercased,
//! passwords need 8 characters, a sign-in failure is generic.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::{Api, Error, Token, User};

#[derive(Default)]
struct State {
    /// (user, password)
    users: Vec<(User, String)>,
    /// (token, user id)
    sessions: Vec<(String, i64)>,
    next: i64,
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

impl FakeApi {
    pub fn new() -> FakeApi {
        FakeApi::default()
    }

    /// Makes every call fail as though the server were off (`true`) or answers again (`false`).
    pub fn set_down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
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
        self.lock().sessions.iter().find(|(t, _)| t == token.expose()).map(|(_, id)| *id).ok_or(Error::NotSignedIn)
    }
}

impl Api for FakeApi {
    fn register(&self, email: &str, password: &str, display_name: &str) -> Result<User, Error> {
        self.up()?;
        crate::check_email(email).map_err(|e| Error::Rejected(e.to_string()))?;
        crate::check_new_password(password).map_err(|e| Error::Rejected(e.to_string()))?;
        crate::check_display_name(display_name).map_err(|e| Error::Rejected(e.to_string()))?;
        let email = email.trim().to_lowercase();
        let mut s = self.lock();
        if s.users.iter().any(|(u, _)| u.email == email) {
            return Err(Error::Rejected("An account with this email already exists.".into()));
        }
        s.next += 1;
        let name = display_name.trim().to_string();
        let user = User { id: s.next, email, initials: initials(&name), display_name: name };
        s.users.push((user.clone(), password.to_string()));
        Ok(user)
    }

    fn login(&self, email: &str, password: &str) -> Result<(Token, User), Error> {
        self.up()?;
        let email = email.trim().to_lowercase();
        let mut s = self.lock();
        let user = s.users.iter().find(|(u, p)| u.email == email && p == password).map(|(u, _)| u.clone()).ok_or(Error::WrongLogin)?;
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
        self.lock().users.iter().find(|(u, _)| u.id == id).map(|(u, _)| u.clone()).ok_or(Error::NotSignedIn)
    }

    fn update(&self, token: &Token, display_name: &str) -> Result<User, Error> {
        let id = self.user_of(token)?;
        crate::check_display_name(display_name).map_err(|e| Error::Rejected(e.to_string()))?;
        let mut s = self.lock();
        let (u, _) = s.users.iter_mut().find(|(u, _)| u.id == id).ok_or(Error::NotSignedIn)?;
        u.display_name = display_name.trim().to_string();
        u.initials = initials(&u.display_name);
        Ok(u.clone())
    }

    fn change_password(&self, token: &Token, old: &str, new: &str) -> Result<(), Error> {
        let id = self.user_of(token)?;
        crate::check_new_password(new).map_err(|e| Error::Rejected(e.to_string()))?;
        let mut s = self.lock();
        let (_, p) = s.users.iter_mut().find(|(u, _)| u.id == id).ok_or(Error::NotSignedIn)?;
        if p != old {
            return Err(Error::Rejected("The current password is wrong.".into()));
        }
        *p = new.to_string();
        s.sessions.retain(|(t, uid)| *uid != id || t == token.expose());
        Ok(())
    }
}
