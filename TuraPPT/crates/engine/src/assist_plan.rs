//! The assistant's ChatGPT side on the desktop ("Continue with ChatGPT", `docs/ai-assistant.md`):
//! the person's own ChatGPT sign-in (`crate::chatgpt`), its models, and requests that the
//! TuraOffice server prepares (`POST /v1/assist/prepare`: the administrator's switches, consent,
//! limits, the prompt) and this computer sends to OpenAI with the person's token. The tokens stay
//! on this computer; the server never sees them or the answer.
//!
//! Sign-in waits for the system browser, so in the window it runs on a thread of its own and its
//! result arrives in the assistant's inbox; elsewhere it finishes before the command returns.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};

use crate::chatgpt::{self, Account, Error, Model, Plan, SignInKind, SignedOut};
use serde_json::{Value, json};
use turappt_account::assist::{Assist as Api, AssistError, AssistReply, AssistRequest, CHATGPT};
use turappt_account::docs::{self, Transport};

use crate::Session;
use crate::assist::{Done, Inbox};

/// What arrives from a ChatGPT call made off the UI thread.
pub(crate) enum PlanDone {
    SignIn(Result<Account, Error>),
    SignOut(Result<SignedOut, Error>),
    Models(Result<Vec<Model>, Error>),
}

/// The session's ChatGPT side.
#[derive(Default)]
pub struct Hub {
    plan: Option<Arc<dyn Plan>>,
    account: Option<Account>,
    signing_in: Option<Arc<AtomicBool>>,
    error: Option<AssistError>,
    /// The last sign-out: whether OpenAI confirmed the session ended.
    signed_out: Option<bool>,
    models: Vec<Model>,
    asking_models: bool,
}

impl Hub {
    /// ChatGPT sign-in through `plan` (`None`: not available, as in the CLI).
    pub fn set(&mut self, plan: Option<Arc<dyn Plan>>) {
        self.account = plan.as_ref().and_then(|p| p.account());
        self.plan = plan;
        self.models.clear();
    }

    /// Whether this program can sign in with ChatGPT.
    pub fn available(&self) -> bool {
        self.plan.is_some()
    }

    /// The signed-in ChatGPT account.
    pub fn account(&self) -> Option<&Account> {
        self.account.as_ref()
    }

    /// Whether the browser sign-in is under way.
    pub fn signing_in(&self) -> bool {
        self.signing_in.is_some()
    }

    /// Why the last sign-in, sign-out or model list failed.
    pub fn error(&self) -> Option<&AssistError> {
        self.error.as_ref()
    }

    /// The models the account may use, in OpenAI's order.
    pub fn models(&self) -> &[Model] {
        &self.models
    }

    /// Whether a ChatGPT account is signed in.
    pub fn signed_in(&self) -> bool {
        self.account.is_some()
    }

    /// The signed-in account's email.
    pub fn email(&self) -> Option<String> {
        self.account.as_ref().map(|a| a.email.clone())
    }

    /// Whether the signed-in account allowed using its ChatGPT plan here.
    pub fn plan_usage(&self) -> bool {
        self.account.as_ref().is_some_and(|a| a.plan_usage)
    }

    /// The models as (slug, name shown).
    pub fn model_entries(&self) -> Vec<(String, String)> {
        self.models.iter().map(|m| (m.slug.clone(), m.display_name.clone())).collect()
    }

    /// The last sign-out: whether OpenAI confirmed it.
    pub fn signed_out_revoked(&self) -> Option<bool> {
        self.signed_out
    }

    /// Reads the account from the token file again (after a request found the session ended).
    pub(crate) fn reload_account(&mut self) {
        self.account = self.plan.as_ref().and_then(|p| p.account());
    }

    pub(crate) fn apply(&mut self, done: PlanDone) {
        match done {
            PlanDone::SignIn(r) => {
                self.signing_in = None;
                match r {
                    Ok(a) => {
                        self.account = Some(a);
                        self.error = None;
                        self.signed_out = None;
                        self.models.clear();
                    }
                    Err(e) => self.error = Some(chatgpt::error(&e)),
                }
            }
            PlanDone::SignOut(r) => {
                self.models.clear();
                match r {
                    Ok(out) => {
                        self.signed_out = Some(out.revoked);
                        self.error = None;
                    }
                    Err(e) => self.error = Some(chatgpt::error(&e)),
                }
                self.reload_account();
            }
            PlanDone::Models(r) => {
                self.asking_models = false;
                match r {
                    Ok(m) => self.models = m,
                    Err(e) => {
                        if e.needs_sign_in() {
                            self.reload_account();
                        }
                        self.error = Some(chatgpt::error(&e));
                    }
                }
            }
        }
    }

    /// `assist.status`'s `chatgpt` part.
    pub(crate) fn json(&self, chosen_model: &str, welcomed: bool) -> Value {
        let models: Vec<Value> = self.models.iter().map(|m| json!({"slug": m.slug, "displayName": m.display_name})).collect();
        let mut v = json!({
            "available": self.available(),
            "signedIn": self.account.is_some(),
            "email": self.account.as_ref().map(|a| a.email.clone()),
            "planUsage": self.account.as_ref().is_some_and(|a| a.plan_usage),
            "models": models,
            "model": self.model(chosen_model),
            "welcomePending": self.account.as_ref().is_some_and(|a| a.plan_usage) && !welcomed,
            "signingIn": self.signing_in(),
        });
        if let Some(revoked) = self.signed_out {
            v["signedOutRevoked"] = json!(revoked);
        }
        if let Some(e) = &self.error {
            v["error"] = crate::assist::error_json(e);
        }
        v
    }

    /// The model to use: the chosen one while the account lists it, else the first listed.
    pub fn model(&self, chosen: &str) -> Option<String> {
        if !chosen.is_empty() && (self.models.is_empty() || self.models.iter().any(|m| m.slug == chosen)) {
            return Some(chosen.to_string());
        }
        self.models.first().map(|m| m.slug.clone())
    }
}

fn unavailable() -> AssistError {
    AssistError::Plan { code: "chatgpt_unavailable".into(), message: "Signing in with ChatGPT works only in the TuraPPT desktop app.".into() }
}

fn not_signed_in() -> AssistError {
    chatgpt::error(&Error::NotSignedIn)
}

fn push(inbox: &Inbox, notify: Option<&crate::cloud::Notify>, done: Done) {
    inbox.lock().unwrap_or_else(PoisonError::into_inner).push(done);
    if let Some(n) = notify {
        n();
    }
}

/// Runs `work` on a thread of its own in the window, else now; its result goes to the inbox.
fn run_plan(s: &mut Session, work: impl FnOnce() -> PlanDone + Send + 'static) -> Result<(), AssistError> {
    let inbox = s.assist.inbox();
    match s.assist.background() {
        Some(notify) => {
            std::thread::Builder::new()
                .name("chatgpt".into())
                .spawn(move || push(&inbox, Some(&notify), Done::Plan(work())))
                .map(|_| ())
                .map_err(|e| AssistError::Server(format!("Couldn't start the request: {e}")))?;
        }
        None => {
            push(&inbox, None, Done::Plan(work()));
            s.assist.take_inbox();
        }
    }
    Ok(())
}

/// `assist.signIn`: opens the system browser for "Continue with ChatGPT".
pub fn sign_in(s: &mut Session, new_account: bool) -> Result<(), AssistError> {
    let plan = s.assist.plan.plan.clone().ok_or_else(unavailable)?;
    if s.assist.plan.signing_in.is_some() {
        return Err(AssistError::Rejected("The browser is already open to sign in with ChatGPT.".into()));
    }
    let cancel = Arc::new(AtomicBool::new(false));
    s.assist.plan.signing_in = Some(cancel.clone());
    s.assist.plan.error = None;
    let kind = if new_account { SignInKind::NewRegistration } else { SignInKind::Continue };
    let started = run_plan(s, move || PlanDone::SignIn(plan.sign_in(kind, &cancel)));
    if started.is_err() {
        s.assist.plan.signing_in = None;
    }
    started
}

/// `assist.signInCancel`: stops waiting for the browser. Whether a sign-in was waiting.
pub fn cancel_sign_in(s: &mut Session) -> bool {
    match &s.assist.plan.signing_in {
        Some(flag) => {
            flag.store(true, Ordering::Relaxed);
            true
        }
        None => false,
    }
}

/// `assist.signOut`: ends the session at OpenAI and clears the tokens on this computer.
pub fn sign_out(s: &mut Session) -> Result<(), AssistError> {
    let plan = s.assist.plan.plan.clone().ok_or_else(unavailable)?;
    run_plan(s, move || PlanDone::SignOut(plan.sign_out()))
}

/// `assist.models {refresh}`: asks OpenAI for the account's models.
pub fn refresh_models(s: &mut Session) -> Result<(), AssistError> {
    let plan = s.assist.plan.plan.clone().ok_or_else(unavailable)?;
    if s.assist.plan.account.is_none() {
        return Err(not_signed_in());
    }
    if s.assist.plan.asking_models {
        return Ok(());
    }
    s.assist.plan.asking_models = true;
    run_plan(s, move || PlanDone::Models(plan.models()))
}

/// Sends `request` the ChatGPT way: the server prepares it, then this computer asks OpenAI. Checks
/// before anything is sent: ChatGPT is available here and signed in with plan usage.
pub(crate) fn start_job(
    s: &mut Session,
    job: u64,
    request: AssistRequest,
    transport: Arc<dyn Transport>,
    cancel: Arc<AtomicBool>,
) -> Result<(), AssistError> {
    let plan = s.assist.plan.plan.clone().ok_or_else(unavailable)?;
    match &s.assist.plan.account {
        None => return Err(not_signed_in()),
        Some(a) if !a.plan_usage => return Err(chatgpt::error(&Error::NoPlanScope)),
        Some(_) => {}
    }
    let model = s.assist.plan.model(&s.prefs.assist_model);
    let inbox = s.assist.inbox();
    let work = move || Done::Reply(job, ask(plan.as_ref(), transport, request, model, &cancel));
    match s.assist.background() {
        Some(notify) => {
            std::thread::Builder::new()
                .name("chatgpt".into())
                .spawn(move || push(&inbox, Some(&notify), work()))
                .map(|_| ())
                .map_err(|e| AssistError::Server(format!("Couldn't start the request: {e}")))?;
        }
        None => push(&inbox, None, work()),
    }
    Ok(())
}

/// Prepare on the server, then the Responses API with the person's token.
fn ask(
    plan: &dyn Plan,
    transport: Arc<dyn Transport>,
    request: AssistRequest,
    model: Option<String>,
    cancel: &AtomicBool,
) -> Result<AssistReply, AssistError> {
    let prepared = docs::block_on(Api::new(transport).prepare(request))?;
    if cancel.load(Ordering::Relaxed) {
        return Err(chatgpt::error(&Error::Cancelled));
    }
    let model = match model {
        Some(m) => m,
        None => plan
            .models()
            .map_err(|e| chatgpt::error(&e))?
            .first()
            .map(|m| m.slug.clone())
            .ok_or_else(|| AssistError::Plan { code: "no_models".into(), message: "ChatGPT lists no models for this account.".into() })?,
    };
    let answer = plan.respond(&chatgpt::request(&prepared, &model), cancel, &mut |_| {}).map_err(|e| chatgpt::error(&e))?;
    let model = if answer.model.is_empty() { model } else { answer.model };
    Ok(AssistReply { text: answer.text, provider: CHATGPT.into(), model, truncated: false })
}
