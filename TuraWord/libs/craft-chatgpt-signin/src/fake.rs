//! An in-memory [`Plan`] for the apps' tests (feature `fake`): no browser, no network.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::{Account, Answer, Error, Model, Plan, ResponseRequest, SignInKind, SignedOut};

#[derive(Default)]
struct State {
    account: Option<Account>,
    /// What the next sign-ins give (`None`: a signed-in account with plan usage).
    sign_in_error: Option<Error>,
    plan_usage: bool,
    models: Vec<Model>,
    reply: Option<String>,
    fail: Option<Error>,
    requests: Vec<ResponseRequest>,
    sign_ins: u32,
    sign_outs: u32,
}

/// A shared fake: clones see the same state.
#[derive(Clone)]
pub struct FakePlan {
    state: Arc<Mutex<State>>,
}

impl Default for FakePlan {
    fn default() -> FakePlan {
        FakePlan::new()
    }
}

impl FakePlan {
    /// Signed out; signing in succeeds with plan usage; two models.
    pub fn new() -> FakePlan {
        FakePlan {
            state: Arc::new(Mutex::new(State {
                plan_usage: true,
                models: vec![
                    Model { slug: "fake-flagship".into(), display_name: "Fake Flagship".into() },
                    Model { slug: "fake-mini".into(), display_name: "Fake Mini".into() },
                ],
                ..State::default()
            })),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn make_account(plan_usage: bool) -> Account {
        Account { email: "writer@example.com".into(), subject: "fake-subject".into(), client_id: "oaiapp_fake".into(), plan_usage }
    }

    /// Already signed in.
    pub fn signed_in(self) -> FakePlan {
        self.state().account = Some(Self::make_account(true));
        self
    }

    /// Sign-ins grant (or not) ChatGPT plan usage.
    pub fn with_plan_usage(self, yes: bool) -> FakePlan {
        self.state().plan_usage = yes;
        self
    }

    /// Answers every request with `text`.
    pub fn reply(self, text: &str) -> FakePlan {
        self.state().reply = Some(text.into());
        self
    }

    /// Sign-ins fail with `e` (`None`: they succeed again).
    pub fn set_sign_in_error(&self, e: Option<Error>) {
        self.state().sign_in_error = e;
    }

    /// Requests fail with `e` (`None`: they answer again).
    pub fn set_fail(&self, e: Option<Error>) {
        self.state().fail = e;
    }

    /// Every request sent so far.
    pub fn requests(&self) -> Vec<ResponseRequest> {
        self.state().requests.clone()
    }

    /// How many sign-ins and sign-outs were made.
    pub fn counts(&self) -> (u32, u32) {
        let s = self.state();
        (s.sign_ins, s.sign_outs)
    }
}

impl Plan for FakePlan {
    fn account(&self) -> Option<Account> {
        self.state().account.clone()
    }

    fn sign_in(&self, _kind: SignInKind, cancel: &AtomicBool) -> Result<Account, Error> {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let mut s = self.state();
        s.sign_ins += 1;
        if let Some(e) = s.sign_in_error.clone() {
            return Err(e);
        }
        let a = Self::make_account(s.plan_usage);
        s.account = Some(a.clone());
        Ok(a)
    }

    fn sign_out(&self) -> Result<SignedOut, Error> {
        let mut s = self.state();
        s.sign_outs += 1;
        s.account = None;
        Ok(SignedOut { revoked: true })
    }

    fn models(&self) -> Result<Vec<Model>, Error> {
        let s = self.state();
        if s.account.is_none() {
            return Err(Error::NotSignedIn);
        }
        Ok(s.models.clone())
    }

    fn respond(&self, request: &ResponseRequest, cancel: &AtomicBool, on_text: &mut dyn FnMut(&str)) -> Result<Answer, Error> {
        let mut s = self.state();
        match &s.account {
            None => return Err(Error::NotSignedIn),
            Some(a) if !a.plan_usage => return Err(Error::NoPlanScope),
            Some(_) => {}
        }
        s.requests.push(request.clone());
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        if let Some(e) = s.fail.clone() {
            return Err(e);
        }
        let text = s.reply.clone().unwrap_or_else(|| format!("reply: {}", request.input));
        on_text(&text);
        Ok(Answer { text, model: request.model.clone() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fake_follows_the_real_rules() {
        let f = FakePlan::new();
        let req = ResponseRequest { model: "m".into(), input: "x".into(), ..ResponseRequest::default() };
        assert_eq!(f.respond(&req, &AtomicBool::new(false), &mut |_| {}), Err(Error::NotSignedIn));
        f.sign_in(SignInKind::Continue, &AtomicBool::new(false)).unwrap();
        assert_eq!(f.respond(&req, &AtomicBool::new(false), &mut |_| {}).unwrap().text, "reply: x");
        f.set_fail(Some(Error::UsageLimit));
        assert_eq!(f.respond(&req, &AtomicBool::new(false), &mut |_| {}), Err(Error::UsageLimit));
        f.sign_out().unwrap();
        assert_eq!(f.account(), None);
        assert_eq!(f.counts(), (1, 1));
    }
}
