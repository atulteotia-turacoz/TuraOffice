//! [`ChatGpt`]: the sign-in, the tokens on this computer and the requests, behind [`Plan`].

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use crate::authorize::{self, Attempt, Hints};
use crate::http::Http;
use crate::loopback::{Listener, PREFERRED_PORT};
use crate::store::{Data, Record, Store};
use crate::token::{self, TokenResponse};
use crate::{Account, Answer, Endpoints, Error, Model, Plan, ResponseRequest, SignInKind, SignedOut, callback, idtoken, now, responses};

/// Opens a URL in the system browser. The URL may carry an ID token hint: don't log it.
pub type BrowserOpener = Box<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// Access tokens are refreshed when they have less than this left.
const REFRESH_MARGIN: u64 = 5 * 60;

/// How an app uses ChatGPT sign-in.
#[derive(Clone, Debug)]
pub struct Config {
    /// The app's actual name, sent as `agent_name_hint` on the first sign-in (`TuraWord`).
    pub app_name: String,
    /// The app's own folder for the token file.
    pub dir: PathBuf,
    pub endpoints: Endpoints,
    /// How long the browser may take.
    pub callback_timeout: Duration,
    /// The loopback port tried first (any free port otherwise).
    pub preferred_port: u16,
}

impl Config {
    /// OpenAI's addresses, a ten-minute sign-in, port 1455 first.
    pub fn new(app_name: &str, dir: impl Into<PathBuf>) -> Config {
        Config {
            app_name: app_name.into(),
            dir: dir.into(),
            endpoints: Endpoints::default(),
            callback_timeout: Duration::from_secs(600),
            preferred_port: PREFERRED_PORT,
        }
    }
}

/// ChatGPT plan usage from this computer.
pub struct ChatGpt {
    config: Config,
    store: Store,
    http: Http,
    opener: BrowserOpener,
    /// Serialises refreshes inside this process (the store's lock does it across processes).
    refreshing: Mutex<()>,
}

fn account(r: &Record) -> Account {
    Account { email: r.email.clone(), subject: r.subject.clone(), client_id: r.client_id.clone(), plan_usage: r.plan_usage() }
}

/// Puts a token answer into `r`: the access token, expiry, scopes and the rotated refresh token
/// together.
fn apply(r: &mut Record, t: TokenResponse) {
    let now = now();
    r.access_token = Some(t.access_token);
    if let Some(rt) = t.refresh_token.filter(|x| !x.is_empty()) {
        r.refresh_token = Some(rt);
    }
    if let Some(id) = t.id_token.filter(|x| !x.is_empty()) {
        r.id_token = Some(id);
    }
    if !t.scope.trim().is_empty() {
        r.scopes = t.scope.split_whitespace().map(str::to_string).collect();
    }
    r.token_type = if t.token_type.is_empty() { "Bearer".into() } else { t.token_type };
    r.expires_at = now + t.expires_in.unwrap_or(3600);
    r.saved_at = now;
}

impl ChatGpt {
    pub fn new(config: Config, opener: BrowserOpener) -> ChatGpt {
        let store = Store::new(config.dir.clone());
        ChatGpt { config, store, http: Http::new(), opener, refreshing: Mutex::new(()) }
    }

    /// The token file's path (for the app's documentation and tests).
    pub fn store(&self) -> &Store {
        &self.store
    }

    fn sign_in_now(&self, kind: SignInKind, cancel: &AtomicBool) -> Result<Account, Error> {
        let host_id = self.store.host_id()?;
        let data = self.store.load()?;
        let saved = match kind {
            SignInKind::Continue => data.active().or_else(|| data.accounts.last()).cloned(),
            SignInKind::NewRegistration => None,
        };
        let listener = Listener::bind(self.config.preferred_port)?;
        let attempt = Attempt::new(authorize::redirect_uri(listener.port()), saved.as_ref().map(|r| r.client_id.clone()))?;
        let hints = Hints {
            agent_name: &self.config.app_name,
            host_id: &host_id,
            id_token: saved.as_ref().and_then(|r| r.id_token.as_deref()),
            login_hint: saved.as_ref().map(|r| r.email.as_str()),
        };
        let url = authorize::url(&self.config.endpoints, &attempt, &hints);
        (self.opener)(&url).map_err(|_| Error::Network("the browser couldn't be opened".into()))?;
        let query = listener.wait(&self.config.app_name, cancel, self.config.callback_timeout)?;
        let cb = callback::check(&query, &attempt, &self.config.endpoints.issuer)?;
        let tokens = token::exchange(&self.http, &self.config.endpoints, &cb.client_id, &cb.code, &attempt.pkce.verifier, &attempt.redirect_uri)?;
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let id_token = tokens.id_token.clone().filter(|t| !t.is_empty()).ok_or_else(|| Error::IdToken("there is none".into()))?;
        let jwks = idtoken::fetch_jwks(&self.http, &self.config.endpoints)?;
        let claims = idtoken::validate(&id_token, &jwks, &self.config.endpoints.issuer, &cb.client_id, &attempt.nonce, now())?;
        if let Some(s) = saved.as_ref().filter(|s| !s.subject.is_empty())
            && s.subject != claims.subject
        {
            return Err(Error::IdToken("it is for another account than the one saved".into()));
        }
        let mut record = Record {
            email: claims.email,
            issuer: self.config.endpoints.issuer.clone(),
            subject: claims.subject,
            client_id: cb.client_id,
            ..Record::default()
        };
        apply(&mut record, tokens);
        let _lock = self.store.lock(Duration::from_secs(10))?;
        let mut data: Data = self.store.load()?;
        data.ext_agent_host_id = host_id;
        let acc = account(&record);
        data.upsert_active(record);
        self.store.save(&data)?;
        Ok(acc)
    }

    /// The access token of the account in use, refreshed when it is about to expire. A refresh token
    /// that can't be used clears the tokens: sign in again.
    pub fn access_token(&self) -> Result<String, Error> {
        let _here = self.refreshing.lock().unwrap_or_else(PoisonError::into_inner);
        let fresh = |d: &Data| d.active().filter(|r| r.signed_in() && r.expires_at > now() + REFRESH_MARGIN).and_then(|r| r.access_token.clone());
        let data = self.store.load()?;
        if data.active().is_none_or(|r| !r.signed_in()) {
            return Err(Error::NotSignedIn);
        }
        if let Some(t) = fresh(&data) {
            return Ok(t);
        }
        let _lock = self.store.lock(Duration::from_secs(15))?;
        // Another window may have refreshed meanwhile.
        let mut data = self.store.load()?;
        if let Some(t) = fresh(&data) {
            return Ok(t);
        }
        let rec = data.active_mut().filter(|r| r.signed_in()).ok_or(Error::NotSignedIn)?;
        let Some(rt) = rec.refresh_token.clone().filter(|t| !t.is_empty()) else {
            rec.clear_tokens();
            self.store.save(&data)?;
            return Err(Error::SignInAgain);
        };
        match token::refresh(&self.http, &self.config.endpoints, &rec.client_id, &rt) {
            Ok(t) => {
                apply(rec, t);
                let token = rec.access_token.clone().unwrap_or_default();
                self.store.save(&data)?;
                Ok(token)
            }
            Err(Error::SignInAgain) => {
                rec.clear_tokens();
                self.store.save(&data)?;
                Err(Error::SignInAgain)
            }
            Err(e) => Err(e),
        }
    }

    fn sign_out_now(&self) -> Result<SignedOut, Error> {
        let _lock = self.store.lock(Duration::from_secs(15))?;
        let mut data = self.store.load()?;
        let Some(rec) = data.active_mut() else { return Ok(SignedOut { revoked: true }) };
        let mut revoked = rec.refresh_token.is_none();
        if let Some(rt) = rec.refresh_token.clone() {
            for wait in [0u64, 500, 1500] {
                std::thread::sleep(Duration::from_millis(wait));
                match token::revoke(&self.http, &self.config.endpoints, &rec.client_id, &rt) {
                    Ok(done) => {
                        revoked = done;
                        break;
                    }
                    Err(Error::Network(_) | Error::TemporarilyUnavailable) => continue,
                    Err(_) => break,
                }
            }
        }
        rec.clear_tokens();
        self.store.save(&data)?;
        Ok(SignedOut { revoked })
    }
}

impl Plan for ChatGpt {
    fn account(&self) -> Option<Account> {
        let data = self.store.load().ok()?;
        data.active().filter(|r| r.signed_in()).map(account)
    }

    fn sign_in(&self, kind: SignInKind, cancel: &AtomicBool) -> Result<Account, Error> {
        self.sign_in_now(kind, cancel)
    }

    fn sign_out(&self) -> Result<SignedOut, Error> {
        self.sign_out_now()
    }

    fn models(&self) -> Result<Vec<Model>, Error> {
        let token = self.access_token()?;
        responses::models(&self.http, &self.config.endpoints, &token)
    }

    fn respond(&self, request: &ResponseRequest, cancel: &AtomicBool, on_text: &mut dyn FnMut(&str)) -> Result<Answer, Error> {
        if !self.account().is_some_and(|a| a.plan_usage) {
            return Err(if self.account().is_some() { Error::NoPlanScope } else { Error::NotSignedIn });
        }
        let token = self.access_token()?;
        responses::respond(&self.http, &self.config.endpoints, &token, request, cancel, on_text)
    }
}

#[cfg(test)]
mod tests;
