//! ChatGPT with the person's own sign-in (desktop only): "Continue with ChatGPT" (`assist.signIn`),
//! the connected account, its models and the chosen one, Disconnect (`assist.signOut`), and the
//! requests: checked and built by the TuraOffice server (`POST /v1/assist/prepare`), then sent from
//! this computer to OpenAI with the person's own token ([`turaword_account::chatgpt`]). The sign-in
//! is kept only on this computer and never reaches the TuraOffice server.

#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};
use turaword_account::assist::AssistError;
#[cfg(not(target_arch = "wasm32"))]
use turaword_account::assist::{Ask, AssistClient, CHATGPT, Reply};
#[cfg(not(target_arch = "wasm32"))]
use turaword_account::chatgpt::{self, Plan, SignInKind};

use crate::{CmdError, CmdResult, Session, p};

/// Why the browser version has no ChatGPT sign-in.
pub const DESKTOP_ONLY: &str = "Signing in with ChatGPT works only in the TuraWord desktop app: OpenAI allows it for apps that run on your computer, and a hosted web version needs OpenAI's approval.";

/// Whether this process may build the real ChatGPT client (open the system browser, keep a sign-in
/// in the settings folder, reach OpenAI). Off unless the desktop app turns it on at start
/// ([`allow_real_sign_in`]): the CLI, the MCP server and tests get [`DESKTOP_ONLY`] instead.
#[cfg(not(target_arch = "wasm32"))]
static REAL_SIGN_IN: AtomicBool = AtomicBool::new(false);

/// Turns on the real ChatGPT sign-in for this process. Only the desktop app calls it.
#[cfg(not(target_arch = "wasm32"))]
pub fn allow_real_sign_in() {
    REAL_SIGN_IN.store(true, Ordering::Relaxed);
}

/// Whether the real client may be built: the desktop app turned it on and a real server stands behind the session.
#[cfg(not(target_arch = "wasm32"))]
fn real_allowed(s: &Session) -> bool {
    REAL_SIGN_IN.load(Ordering::Relaxed) && super::real_server(s)
}

/// The ChatGPT account signed in on this computer, as the pane shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatGptAccount {
    pub email: String,
    /// The person allowed TuraWord to use their ChatGPT plan.
    pub plan_usage: bool,
}

/// A model the account may use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelChoice {
    pub slug: String,
    pub name: String,
}

/// What a background sign-in, sign-out or model list brings back (desktop only).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) enum Arrival {
    SignedIn(u64, Result<ChatGptAccount, AssistError>),
    /// Whether OpenAI confirmed the session was ended.
    SignedOut(Result<bool, AssistError>),
    Models(Result<Vec<ModelChoice>, AssistError>),
    Failed(AssistError),
}

/// The session's side of ChatGPT.
#[derive(Default)]
pub(crate) struct PlanHub {
    #[cfg(not(target_arch = "wasm32"))]
    plan: Option<Arc<dyn Plan>>,
    account: Option<ChatGptAccount>,
    #[cfg(not(target_arch = "wasm32"))]
    signing_in: Option<(u64, Arc<AtomicBool>)>,
    #[cfg(not(target_arch = "wasm32"))]
    next: u64,
    signing_out: bool,
    /// The last sign-in's failure.
    error: Option<AssistError>,
    /// The last Disconnect: `Some(false)` when OpenAI didn't confirm it.
    signed_out: Option<bool>,
    models: Vec<ModelChoice>,
    models_error: Option<AssistError>,
    loading_models: bool,
    welcome_pending: bool,
}

/// How a ChatGPT request is sent.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct Route {
    plan: Arc<dyn Plan>,
    /// Empty: the first model listed.
    model: String,
    cancel: Arc<AtomicBool>,
}

/// Uses `plan` for ChatGPT (`None`: the real sign-in on this computer when a real server stands
/// behind the session; nothing with a test transport). Tests give `turaword_account`'s fake.
#[cfg(not(target_arch = "wasm32"))]
pub fn set_plan(s: &mut Session, plan: Option<Arc<dyn Plan>>) {
    s.assist_hub.plan.plan = plan;
    s.assist_hub.plan.account = None;
}

#[cfg(not(target_arch = "wasm32"))]
fn plan(s: &mut Session) -> Option<Arc<dyn Plan>> {
    if s.assist_hub.plan.plan.is_none() && real_allowed(s) {
        s.assist_hub.plan.plan = chatgpt::plan();
    }
    s.assist_hub.plan.plan.clone()
}

/// Whether ChatGPT can be used here: the desktop app (with a real server, or a plan given by a test).
pub(crate) fn usable_here(s: &Session) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        s.assist_hub.plan.plan.is_some() || real_allowed(s)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = s;
        false
    }
}

/// Signed in with ChatGPT plan usage allowed.
pub(crate) fn ready(s: &Session) -> bool {
    s.assist_hub.plan.account.as_ref().is_some_and(|a| a.plan_usage)
}

/// The account signed in, if any.
pub fn account(s: &Session) -> Option<&ChatGptAccount> {
    s.assist_hub.plan.account.as_ref()
}

/// The models listed for the account (empty until asked).
pub fn models(s: &Session) -> &[ModelChoice] {
    &s.assist_hub.plan.models
}

/// The model requests use: the one picked while the account lists it, else the first listed
/// (empty when the list hasn't come: the request then asks for it).
pub fn model(s: &Session) -> String {
    let m = &s.assist_hub.plan.models;
    let picked = &s.prefs.assist_model;
    if !picked.is_empty() && (m.is_empty() || m.iter().any(|x| &x.slug == picked)) {
        return picked.clone();
    }
    m.first().map(|x| x.slug.clone()).unwrap_or_default()
}

/// Whether a Disconnect is under way.
pub fn signing_out(s: &Session) -> bool {
    s.assist_hub.plan.signing_out
}

/// Whether a sign-in is waiting for the browser.
pub fn signing_in(s: &Session) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        s.assist_hub.plan.signing_in.is_some()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = s;
        false
    }
}

/// The last sign-in's failure.
pub fn sign_in_error(s: &Session) -> Option<&AssistError> {
    s.assist_hub.plan.error.as_ref()
}

/// The last Disconnect's result: `Some(false)` when OpenAI didn't confirm it.
pub fn signed_out(s: &Session) -> Option<bool> {
    s.assist_hub.plan.signed_out
}

/// Whether the one-time "You're using your ChatGPT plan" message is due.
pub fn welcome_pending(s: &Session) -> bool {
    s.assist_hub.plan.welcome_pending
}

/// Reads the sign-in kept on this computer again.
pub(crate) fn refresh_account(s: &mut Session) {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(p) = plan(s) {
        let acc = p.account().map(|a| ChatGptAccount { email: a.email, plan_usage: a.plan_usage });
        let new = acc.is_some() && s.assist_hub.plan.account.is_none();
        s.assist_hub.plan.account = acc;
        if new && s.assist_hub.plan.models.is_empty() {
            load_models(s);
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = s;
}

/// A ChatGPT request failed with `code`: the sign-in may have ended.
pub(crate) fn after_failure(hub: &mut PlanHub, code: &str) {
    match code {
        "invalid_grant" | "chatgpt_not_signed_in" | "invalid_client" => hub.account = None,
        "plan_not_allowed" => {
            if let Some(a) = &mut hub.account {
                a.plan_usage = false;
            }
        }
        _ => {}
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn arrived(s: &mut Session, a: Arrival) {
    if apply(s, a) {
        load_models(s);
    }
}

/// Applies `a`; whether the models should be asked for (a new sign-in).
#[cfg(not(target_arch = "wasm32"))]
fn apply(s: &mut Session, a: Arrival) -> bool {
    let hub = &mut s.assist_hub.plan;
    match a {
        Arrival::SignedIn(id, r) => {
            if hub.signing_in.as_ref().is_none_or(|(i, _)| *i != id) {
                return false;
            }
            hub.signing_in = None;
            match r {
                Ok(acc) => {
                    hub.welcome_pending = acc.plan_usage && !s.prefs.assist_chatgpt_welcomed;
                    hub.account = Some(acc);
                    hub.error = None;
                    hub.signed_out = None;
                    hub.models.clear();
                    return true;
                }
                Err(AssistError::Plan { code, .. }) if code == "cancelled" => hub.error = None,
                Err(e) => hub.error = Some(e),
            }
        }
        Arrival::SignedOut(r) => {
            hub.signing_out = false;
            hub.account = None;
            hub.models.clear();
            hub.welcome_pending = false;
            match r {
                Ok(revoked) => hub.signed_out = Some(revoked),
                Err(e) => {
                    hub.signed_out = Some(false);
                    hub.error = Some(e);
                }
            }
        }
        Arrival::Models(r) => {
            hub.loading_models = false;
            match r {
                Ok(m) => {
                    hub.models = m;
                    hub.models_error = None;
                }
                Err(e) => hub.models_error = Some(e),
            }
        }
        Arrival::Failed(e) => {
            hub.signing_in = None;
            hub.signing_out = false;
            hub.loading_models = false;
            hub.error = Some(e);
        }
    }
    false
}

/// Asks for the account's models (in the background in the window).
fn load_models(s: &mut Session) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(p) = plan(s) else { return };
        if s.assist_hub.plan.loading_models {
            return;
        }
        s.assist_hub.plan.loading_models = true;
        super::start_blocking(s, move || {
            let r =
                p.models().map(|m| m.into_iter().map(|m| ModelChoice { slug: m.slug, name: m.display_name }).collect()).map_err(AssistError::from);
            super::Arrival::Plan(Arrival::Models(r))
        });
    }
    #[cfg(target_arch = "wasm32")]
    let _ = s;
}

/// How a ChatGPT request goes: refused here, before anything is sent, when there is no sign-in or
/// it doesn't allow plan usage.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn route(s: &mut Session, cancel: Arc<AtomicBool>) -> Result<Route, CmdError> {
    let p = plan(s).ok_or_else(|| CmdError::Disabled(DESKTOP_ONLY.into()))?;
    match p.account() {
        None => {
            s.assist_hub.plan.account = None;
            Err(CmdError::Failed(chatgpt::Error::NotSignedIn.to_string()))
        }
        Some(a) if !a.plan_usage => Err(CmdError::Failed(chatgpt::Error::NoPlanScope.to_string())),
        Some(_) => Ok(Route { plan: p, model: model(s), cancel }),
    }
}

/// The server's checks and prompt, then the answer from ChatGPT with the person's own sign-in.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn ask(c: &AssistClient<'_>, ask: &Ask, route: &Route) -> Result<Reply, AssistError> {
    let prepared = c.prepare(ask).await?;
    if route.cancel.load(Ordering::Relaxed) {
        return Err(chatgpt::Error::Cancelled.into());
    }
    let model = if route.model.is_empty() {
        let first = route.plan.models()?.into_iter().next();
        first.map(|m| m.slug).ok_or_else(|| AssistError::from(chatgpt::Error::Protocol("ChatGPT lists no models for this account".into())))?
    } else {
        route.model.clone()
    };
    let request = chatgpt::request(&prepared, &model);
    let answer = route.plan.respond(&request, &route.cancel, &mut |_| {})?;
    let mut text = answer.text;
    let limit = turaword_account::assist::MAX_REPLY_BYTES;
    let truncated = text.len() > limit;
    if truncated {
        let mut end = limit;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    let model = if answer.model.is_empty() { model } else { answer.model };
    Ok(Reply { text, provider: CHATGPT.into(), model, truncated })
}

/// What `assist.status` says about ChatGPT.
pub(crate) fn status_json(s: &Session) -> Value {
    let h = &s.assist_hub.plan;
    let err = |e: &Option<AssistError>| e.as_ref().map(|e| json!({"error": e.code(), "message": e.to_string()}));
    json!({
        "available": usable_here(s),
        "signedIn": h.account.is_some(),
        "email": h.account.as_ref().map(|a| a.email.clone()),
        "planUsage": h.account.as_ref().is_some_and(|a| a.plan_usage),
        "models": h.models.iter().map(|m| json!({"slug": m.slug, "name": m.name})).collect::<Vec<_>>(),
        "model": model(s),
        "welcomePending": h.welcome_pending,
        "signingIn": signing_in(s),
        "signingOut": h.signing_out,
        "signedOut": h.signed_out.map(|revoked| json!({"revoked": revoked})),
        "error": err(&h.error),
        "modelsError": err(&h.models_error),
        "manageUsage": MANAGE_USAGE_URL,
    })
}

/// Where people review and manage their ChatGPT plan usage.
pub const MANAGE_USAGE_URL: &str = "https://chatgpt.com/settings/usage";

/// `assist.signIn {"newAccount"?: bool}`: "Continue with ChatGPT" in the system browser. In the
/// window it waits in the background (`assist.signInCancel` stops it).
pub(crate) fn sign_in(s: &mut Session, v: &Value) -> CmdResult {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (s, v);
        Err(CmdError::Disabled(DESKTOP_ONLY.into()))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Before anything else: outside the desktop app nothing is built, asked or opened.
        if !usable_here(s) {
            return Err(CmdError::Disabled(DESKTOP_ONLY.into()));
        }
        super::poll(s);
        if super::status(s).is_none() && super::finishes_now(s) {
            super::refresh(s);
        }
        if let Some(Ok(st)) = super::status(s)
            && !st.chatgpt_allowed()
        {
            return Err(CmdError::Disabled("Signing in with ChatGPT is turned off by your TuraOffice administrator.".into()));
        }
        if s.assist_hub.plan.signing_in.is_some() {
            return Ok(json!({"signingIn": true}));
        }
        let p = plan(s).ok_or_else(|| CmdError::Disabled(DESKTOP_ONLY.into()))?;
        let kind = if p::bool(v, "newAccount").unwrap_or(false) { SignInKind::NewRegistration } else { SignInKind::Continue };
        let hub = &mut s.assist_hub.plan;
        hub.next += 1;
        let id = hub.next;
        let cancel = Arc::new(AtomicBool::new(false));
        hub.signing_in = Some((id, cancel.clone()));
        hub.error = None;
        super::start_blocking(s, move || {
            let r = p.sign_in(kind, &cancel).map(|a| ChatGptAccount { email: a.email, plan_usage: a.plan_usage }).map_err(AssistError::from);
            super::Arrival::Plan(Arrival::SignedIn(id, r))
        });
        if !super::finishes_now(s) {
            return Ok(json!({"started": true}));
        }
        match (&s.assist_hub.plan.account, &s.assist_hub.plan.error) {
            (_, Some(e)) => Err(CmdError::Failed(e.to_string())),
            (Some(a), None) => Ok(json!({"signedIn": true, "email": a.email, "planUsage": a.plan_usage})),
            (None, None) => Err(CmdError::Failed(chatgpt::Error::Cancelled.to_string())),
        }
    }
}

/// `assist.signInCancel`: stops waiting for the browser.
pub(crate) fn sign_in_cancel(s: &mut Session, _: &Value) -> CmdResult {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let was = s.assist_hub.plan.signing_in.take();
        if let Some((_, cancel)) = &was {
            cancel.store(true, Ordering::Relaxed);
        }
        Ok(json!({"cancelled": was.is_some()}))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = s;
        Ok(json!({"cancelled": false}))
    }
}

/// `assist.signOut`: Disconnect. Ends the session at OpenAI, then clears the sign-in on this computer
/// (kept: the app's registration and this computer's id). The result says when OpenAI didn't confirm.
pub(crate) fn sign_out(s: &mut Session, _: &Value) -> CmdResult {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = s;
        Err(CmdError::Disabled(DESKTOP_ONLY.into()))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        super::poll(s);
        let p = plan(s).ok_or_else(|| CmdError::Disabled(DESKTOP_ONLY.into()))?;
        s.assist_hub.plan.signing_out = true;
        super::start_blocking(s, move || super::Arrival::Plan(Arrival::SignedOut(p.sign_out().map(|o| o.revoked).map_err(AssistError::from))));
        if !super::finishes_now(s) {
            return Ok(json!({"started": true}));
        }
        Ok(json!({"signedIn": false, "revoked": s.assist_hub.plan.signed_out.unwrap_or(false)}))
    }
}

/// `assist.models {"refresh"?: bool}`: the models the ChatGPT account may use, and the one in use.
pub(crate) fn models_cmd(s: &mut Session, v: &Value) -> CmdResult {
    super::poll(s);
    if p::bool(v, "refresh").unwrap_or(false) || (s.assist_hub.plan.models.is_empty() && s.assist_hub.plan.account.is_some()) {
        load_models(s);
    }
    if let Some(e) = &s.assist_hub.plan.models_error
        && super::finishes_now(s)
    {
        return Err(CmdError::Failed(e.to_string()));
    }
    Ok(json!({
        "models": s.assist_hub.plan.models.iter().map(|m| json!({"slug": m.slug, "name": m.name})).collect::<Vec<_>>(),
        "model": model(s),
        "loading": s.assist_hub.plan.loading_models,
    }))
}

/// `assist.setModel {"model": slug}`: the ChatGPT model to use (one the account lists; empty: the first).
pub(crate) fn set_model(s: &mut Session, v: &Value) -> CmdResult {
    let m = p::str(v, "model").unwrap_or_default().trim().to_string();
    let listed = &s.assist_hub.plan.models;
    if !m.is_empty() && !listed.is_empty() && !listed.iter().any(|x| x.slug == m) {
        return Err(CmdError::Params(format!("“{m}” isn't a model this ChatGPT account lists")));
    }
    s.prefs.assist_model = m;
    Ok(json!({"model": model(s)}))
}

/// `assist.setProvider {"provider": "chatgpt"|"claude"|"openai"|""}`: where requests go.
pub(crate) fn set_provider(s: &mut Session, v: &Value) -> CmdResult {
    let pr = p::str(v, "provider").unwrap_or_default().trim().to_string();
    if !pr.is_empty() && pr != turaword_account::assist::CHATGPT && !turaword_account::assist::PROVIDERS.contains(&pr.as_str()) {
        return Err(CmdError::Params("`provider`: chatgpt, claude or openai".into()));
    }
    s.prefs.assist_provider = pr;
    Ok(json!({"provider": super::provider(s), "picked": s.prefs.assist_provider}))
}

/// `assist.dismissWelcome`: the one-time "You're using your ChatGPT plan" message was read.
pub(crate) fn dismiss_welcome(s: &mut Session, _: &Value) -> CmdResult {
    s.prefs.assist_chatgpt_welcomed = true;
    s.assist_hub.plan.welcome_pending = false;
    Ok(json!({"welcomePending": false}))
}
