//! The AI writing assistant (`docs/ai-assistant.md`): TuraWord, TuraPPT and TuraExcel (desktop and
//! browser) ask the server, the server asks Claude (Anthropic) or ChatGPT (OpenAI) with the
//! person's own API key, or the organisation's when the server allows it.
//!
//! `GET /v1/assist` says whether the assistant can be used and with which providers;
//! `POST /v1/assist` runs one action. Keys are saved on the website's account page, sealed with the
//! server's secret ([`secret`]); a key is never shown again (only its last four characters), never
//! logged and never returned by any API. The text and the answers never reach the log: only the
//! account, app, action, provider, sizes, time taken and outcome.

pub mod prompts;
pub mod providers;
pub mod secret;

use std::fmt::Write as _;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Form, Path, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use crate::limiter::Limiter;
use crate::site::{self, Fields, Visitor, esc, field};
use crate::store::{APPS, ASSIST_PROVIDERS, AssistRecord, Store, User};
use crate::{App, documents};
use prompts::Action;
use providers::{Failure, Prompt, Speaker};
use secret::SecretKey;

/// The most text one request may carry (the selection, the instruction and the conversation), in
/// bytes of UTF-8.
pub const MAX_TEXT_BYTES: usize = 400_000;
/// The largest request body read: room for [`MAX_TEXT_BYTES`] with JSON's escapes, under the
/// reverse proxy's 1 MB limit.
pub const MAX_BODY: usize = 960 * 1024;
/// The most earlier turns a follow-up may send.
pub const MAX_HISTORY: usize = 40;
/// Requests one account may make in [`WINDOW`].
pub const PER_WINDOW: u32 = 20;
/// The window [`PER_WINDOW`] counts in.
pub const WINDOW: Duration = Duration::from_secs(60);
/// The longest API key accepted, in characters.
pub const MAX_KEY_CHARS: usize = 400;

pub const DEFAULT_CLAUDE_MODEL: &str = "claude-opus-5-6";
pub const DEFAULT_CLAUDE_EFFORT: &str = "medium";
pub const DEFAULT_OPENAI_MODEL: &str = "gpt-6.3-astra";

/// What `GET /v1/assist` tells the apps to show near the assistant.
pub const NOTICE: &str = "Your text goes from TuraOffice to the AI provider you choose (Anthropic for Claude, OpenAI for ChatGPT), \
under your own API account or your organisation's. Check that sending it is allowed: leave out patient-identifiable data unless your \
organisation permits it, and check every answer before you use it.";

/// Who may use the assistant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Nobody.
    Off,
    /// People with their own key (the default).
    OwnKeys,
    /// Also everyone else, with the organisation's key.
    All,
}

impl Mode {
    pub fn parse(s: &str) -> Result<Mode, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" => Ok(Mode::Off),
            "own-keys" | "own_keys" | "own" => Ok(Mode::OwnKeys),
            "all" => Ok(Mode::All),
            other => Err(format!("TURAOFFICE_ASSIST must be off, own-keys or all, not `{other}`")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::OwnKeys => "own-keys",
            Mode::All => "all",
        }
    }
}

/// The assistant's settings (`TURAOFFICE_ASSIST`, `TURAOFFICE_SECRET_KEY`, the organisation keys and
/// the models). `Debug` hides the keys and the secret.
#[derive(Clone)]
pub struct Settings {
    pub mode: Mode,
    /// Seals people's keys; without it nobody can save one.
    pub secret: Option<SecretKey>,
    /// The organisation's Anthropic key, used for everyone without their own when `mode` is `all`.
    pub claude_org_key: Option<String>,
    pub openai_org_key: Option<String>,
    pub claude_model: String,
    /// `low`, `medium`, `high`, `xhigh` or `max`.
    pub claude_effort: String,
    pub openai_model: String,
    /// Anthropic's address; `None` for the SDK's default (tests point it elsewhere).
    pub anthropic_url: Option<String>,
    /// OpenAI's address.
    pub openai_url: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            mode: Mode::OwnKeys,
            secret: None,
            claude_org_key: None,
            openai_org_key: None,
            claude_model: DEFAULT_CLAUDE_MODEL.into(),
            claude_effort: DEFAULT_CLAUDE_EFFORT.into(),
            openai_model: DEFAULT_OPENAI_MODEL.into(),
            anthropic_url: None,
            openai_url: providers::OPENAI_URL.into(),
        }
    }
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let set = |v: bool| if v { "<set>" } else { "<not set>" };
        f.debug_struct("Settings")
            .field("mode", &self.mode)
            .field("secret", &set(self.secret.is_some()))
            .field("claude_org_key", &set(self.claude_org_key.is_some()))
            .field("openai_org_key", &set(self.openai_org_key.is_some()))
            .field("claude_model", &self.claude_model)
            .field("claude_effort", &self.claude_effort)
            .field("openai_model", &self.openai_model)
            .field("anthropic_url", &self.anthropic_url)
            .field("openai_url", &self.openai_url)
            .finish()
    }
}

impl Settings {
    /// The settings from the configuration's lookup `get` (file, then environment).
    pub fn from_lookup(get: &dyn Fn(&str) -> Option<String>) -> Result<Settings, String> {
        let mut s = Settings::default();
        if let Some(m) = get("TURAOFFICE_ASSIST") {
            s.mode = Mode::parse(&m)?;
        }
        s.secret = get("TURAOFFICE_SECRET_KEY").map(|v| SecretKey::from_setting(&v)).transpose()?;
        s.claude_org_key = get("TURAOFFICE_ANTHROPIC_API_KEY").map(|k| k.trim().to_string());
        s.openai_org_key = get("TURAOFFICE_OPENAI_API_KEY").map(|k| k.trim().to_string());
        if let Some(m) = get("TURAOFFICE_CLAUDE_MODEL") {
            s.claude_model = model_name(&m, "TURAOFFICE_CLAUDE_MODEL")?;
        }
        if let Some(e) = get("TURAOFFICE_CLAUDE_EFFORT") {
            let e = e.trim().to_ascii_lowercase();
            if providers::effort(&e).is_none() {
                return Err(format!("TURAOFFICE_CLAUDE_EFFORT must be low, medium, high, xhigh or max, not `{e}`"));
            }
            s.claude_effort = e;
        }
        if let Some(m) = get("TURAOFFICE_OPENAI_MODEL") {
            s.openai_model = model_name(&m, "TURAOFFICE_OPENAI_MODEL")?;
        }
        Ok(s)
    }

    fn org_key(&self, provider: &str) -> Option<&str> {
        if self.mode != Mode::All {
            return None;
        }
        match provider {
            "claude" => self.claude_org_key.as_deref(),
            "openai" => self.openai_org_key.as_deref(),
            _ => None,
        }
    }
}

fn model_name(s: &str, setting: &str) -> Result<String, String> {
    let s = s.trim();
    let ok = !s.is_empty() && s.len() <= 100 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b':' | b'@'));
    if ok { Ok(s.to_string()) } else { Err(format!("{setting} is not a model name: `{s}`")) }
}

/// The assistant as the server runs it: its settings, the per-account limit and OpenAI's client.
pub struct Assist {
    pub settings: Settings,
    pub(crate) limiter: Limiter,
    http: OnceLock<Result<reqwest::Client, String>>,
}

impl Assist {
    pub fn new(settings: Settings) -> Assist {
        Assist { settings, limiter: Limiter::new(PER_WINDOW, WINDOW), http: OnceLock::new() }
    }

    fn http(&self) -> Result<&reqwest::Client, Failure> {
        self.http.get_or_init(providers::openai_client).as_ref().map_err(|e| Failure::Provider(e.clone()))
    }
}

/// The name of a provider id.
pub fn provider_name(id: &str) -> &str {
    ASSIST_PROVIDERS.iter().find(|(p, _)| *p == id).map_or(id, |(_, n)| n)
}

fn known_provider(s: &str) -> Option<&'static str> {
    ASSIST_PROVIDERS.iter().map(|(p, _)| *p).find(|p| *p == s.trim().to_ascii_lowercase())
}

/// What one account may use.
struct View {
    enabled: bool,
    providers: Vec<&'static str>,
    preferred: Option<String>,
    own: [bool; 2],
    org_key: bool,
}

fn view(settings: &Settings, me: &User, rec: &AssistRecord) -> View {
    let enabled = settings.mode != Mode::Off && !rec.disabled && !me.usable_apps().is_empty();
    let has_own = |p: &str| rec.keys.iter().any(|k| k.provider == p);
    let mut providers = Vec::new();
    if enabled {
        for (p, _) in ASSIST_PROVIDERS {
            if (has_own(p) && settings.secret.is_some()) || settings.org_key(p).is_some() {
                providers.push(*p);
            }
        }
    }
    let org_key = settings.org_key("claude").is_some() || settings.org_key("openai").is_some();
    View { enabled, providers, preferred: rec.preferred.clone(), own: [has_own("claude"), has_own("openai")], org_key }
}

/// An error answer: `{"error": code, "code": code, "message": …}`.
fn err(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "error": code, "code": code, "message": message }))).into_response()
}

/// The caller, with the assistant's error shape for "not signed in" and a missing form token.
async fn caller<S: Store>(app: &App<S>, method: &Method, headers: &HeaderMap) -> Result<User, crate::Early> {
    documents::caller(app, method, headers).await.map_err(|r| match r.status() {
        StatusCode::UNAUTHORIZED => Box::new(err(StatusCode::UNAUTHORIZED, "not_signed_in", "You are not signed in, or the session has ended.")),
        StatusCode::FORBIDDEN => {
            Box::new(err(StatusCode::FORBIDDEN, "forbidden", "The request is missing this page's X-CSRF-Token. Reload the page and try again."))
        }
        _ => r,
    })
}

async fn status<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(me) => me,
        Err(r) => return *r,
    };
    let rec = match app.store.assist_of(me.id).await {
        Ok(r) => r,
        Err(e) => return crate::store_error(e),
    };
    let v = view(&app.assist.settings, &me, &rec);
    Json(json!({
        "enabled": v.enabled,
        "providers": v.providers,
        "preferred": v.preferred,
        "own_keys": { "claude": v.own[0], "openai": v.own[1] },
        "org_key": v.org_key,
        "notice": NOTICE,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct Turn {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct AskReq {
    app: String,
    action: String,
    #[serde(default)]
    instruction: Option<String>,
    #[serde(default)]
    text: String,
    #[serde(default)]
    history: Vec<Turn>,
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    language: Option<String>,
}

/// A request that passed the checks.
struct Checked {
    app: &'static str,
    action: Action,
    instruction: String,
    text: String,
    turns: Vec<(Speaker, String)>,
    provider: Option<&'static str>,
    language: Option<String>,
}

fn bad(message: &str) -> crate::Early {
    Box::new(err(StatusCode::BAD_REQUEST, "bad_request", message))
}

fn too_large() -> crate::Early {
    Box::new(err(
        StatusCode::PAYLOAD_TOO_LARGE,
        "too_large",
        "The text is too long for the assistant at once (about 400,000 characters at most). Select less.",
    ))
}

/// Checks a request's fields; the answer to give instead when they don't pass.
fn check_request(req: AskReq) -> Result<Checked, crate::Early> {
    let size = req.text.len() + req.instruction.as_deref().map_or(0, str::len) + req.history.iter().map(|t| t.content.len()).sum::<usize>();
    if size > MAX_TEXT_BYTES {
        return Err(too_large());
    }
    let app = APPS
        .iter()
        .map(|(a, _)| *a)
        .find(|a| *a == req.app.trim().to_ascii_lowercase())
        .ok_or_else(|| bad("`app` must be turaword, turappt or turaexcel."))?;
    let action = Action::parse(&req.action).ok_or_else(|| bad("That isn't an action the assistant knows."))?;
    let provider = match req.provider.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => Some(known_provider(p).ok_or_else(|| bad("`provider` must be claude or openai."))?),
        None => None,
    };
    let language = match req.language.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
        Some(l) if l != "auto" && crate::grammar::valid_language(l) => Some(l.to_string()),
        Some(_) => return Err(bad("`language` must be a language code such as en-GB or de.")),
        None => None,
    };
    if req.history.len() > MAX_HISTORY {
        return Err(bad("The conversation is too long; start a new one."));
    }
    // Earlier turns alternate, starting with the person and ending with the assistant, so the
    // new message continues them.
    let mut turns = Vec::with_capacity(req.history.len() + 1);
    for (i, t) in req.history.into_iter().enumerate() {
        let who = match t.role.as_str() {
            "user" => Speaker::User,
            "assistant" => Speaker::Assistant,
            _ => return Err(bad("A history turn's role must be user or assistant.")),
        };
        let expected = if i % 2 == 0 { Speaker::User } else { Speaker::Assistant };
        if who != expected || t.content.trim().is_empty() {
            return Err(bad("The history must alternate user and assistant turns, start with user, end with assistant, and have no empty turns."));
        }
        turns.push((who, t.content));
    }
    if turns.last().is_some_and(|(w, _)| *w == Speaker::User) {
        return Err(bad("The history must end with an assistant turn."));
    }
    let instruction = req.instruction.unwrap_or_default();
    // A follow-up may carry just the instruction: the selection was sent with the first turn.
    if turns.is_empty()
        && let Some(m) = action.missing(&instruction, &req.text, language.as_deref())
    {
        return Err(bad(m));
    }
    if !turns.is_empty() && instruction.trim().is_empty() && req.text.trim().is_empty() {
        return Err(bad("Type a follow-up question."));
    }
    Ok(Checked { app, action, instruction, text: req.text, turns, provider, language })
}

/// The provider and key to use: the one asked for (or preferred, or the first usable), with the
/// person's own key, or the organisation's when allowed.
fn choose(settings: &Settings, me: &User, rec: &AssistRecord, asked: Option<&'static str>) -> Result<(&'static str, String, bool), crate::Early> {
    let v = view(settings, me, rec);
    let no_key = |m: &str| Box::new(err(StatusCode::PRECONDITION_FAILED, "no_key", m));
    let provider = match asked {
        Some(p) if v.providers.contains(&p) => p,
        Some(p) => {
            return Err(no_key(&format!(
                "There is no {} API key to use. Add yours on the TuraOffice website under Your account > AI assistant.",
                provider_name(p)
            )));
        }
        None => {
            let preferred = v.preferred.as_deref().and_then(|p| v.providers.iter().copied().find(|q| *q == p));
            match preferred.or_else(|| v.providers.first().copied()) {
                Some(p) => p,
                None => {
                    return Err(no_key(
                        "No AI API key is set up for your account. Add your Claude or OpenAI API key on the TuraOffice website under Your account > AI assistant.",
                    ));
                }
            }
        }
    };
    if let (Some(k), Some(secret)) = (rec.keys.iter().find(|k| k.provider == provider), settings.secret.as_ref()) {
        match secret.open(me.id, provider, &k.sealed) {
            Some(key) => return Ok((provider, key, true)),
            None => {
                log::warn!("assist: account {}'s {provider} key can't be opened (has TURAOFFICE_SECRET_KEY changed?)", me.id);
                if settings.org_key(provider).is_none() {
                    return Err(no_key(&format!(
                        "Your saved {} key can't be read any more. Save it again on the TuraOffice website under Your account > AI assistant.",
                        provider_name(provider)
                    )));
                }
            }
        }
    }
    match settings.org_key(provider) {
        Some(k) => Ok((provider, k.to_string(), false)),
        None => Err(no_key("No usable API key.")),
    }
}

async fn ask<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, body: Result<Json<AskReq>, JsonRejection>) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(me) => me,
        Err(r) => return *r,
    };
    let req = match body {
        Ok(Json(req)) => req,
        Err(r) if r.status() == StatusCode::PAYLOAD_TOO_LARGE => return *too_large(),
        Err(_) => return *bad("The request is not valid JSON of the expected shape."),
    };
    let c = match check_request(req) {
        Ok(c) => c,
        Err(r) => return *r,
    };
    if !me.may_use(c.app) {
        return err(StatusCode::FORBIDDEN, crate::NO_APP_ACCESS_CODE, "This account may not use that app.");
    }
    let rec = match app.store.assist_of(me.id).await {
        Ok(r) => r,
        Err(e) => return crate::store_error(e),
    };
    let settings = &app.assist.settings;
    if !view(settings, &me, &rec).enabled {
        let m = if settings.mode == Mode::Off {
            "The AI assistant is turned off on this TuraOffice server."
        } else {
            "The AI assistant is turned off for your account. Ask your TuraOffice administrator."
        };
        return err(StatusCode::FORBIDDEN, "assist_disabled", m);
    }
    let (key_id, now) = (format!("a:{}", me.id), Instant::now());
    if app.assist.limiter.blocked(&key_id, now) {
        return err(StatusCode::TOO_MANY_REQUESTS, "rate_limited", "Too many assistant requests. Wait a minute and try again.");
    }
    let (provider, key, own) = match choose(settings, &me, &rec, c.provider) {
        Ok(x) => x,
        Err(r) => return *r,
    };
    app.assist.limiter.failed(&key_id, now);
    let size_in = c.text.len() + c.instruction.len() + c.turns.iter().map(|(_, t)| t.len()).sum::<usize>();
    let mut turns = c.turns;
    turns.push((Speaker::User, prompts::user_message(c.action, &c.instruction, &c.text)));
    let system = prompts::system(c.action, c.app, c.language.as_deref());
    let started = Instant::now();
    let result = match provider {
        "claude" => {
            let prompt = Prompt { system, turns, model: settings.claude_model.clone() };
            providers::claude(&key, settings.anthropic_url.as_deref(), &settings.claude_effort, prompt).await
        }
        _ => match app.assist.http() {
            Ok(http) => providers::openai(http, &key, &settings.openai_url, Prompt { system, turns, model: settings.openai_model.clone() }).await,
            Err(e) => Err(e),
        },
    };
    let ms = started.elapsed().as_millis();
    let whose = if own { "own" } else { "organisation" };
    match result {
        Ok(reply) => {
            log::info!(
                "assist: account {} app {} action {} provider {provider} ({whose} key) in {size_in} B out {} B {ms} ms ok{}",
                me.id,
                c.app,
                c.action.name(),
                reply.text.len(),
                if reply.truncated { " (truncated)" } else { "" }
            );
            Json(json!({ "text": reply.text, "provider": provider, "model": reply.model, "truncated": reply.truncated })).into_response()
        }
        Err(f) => {
            let kind = if matches!(f, Failure::Refused(_)) { "refused" } else { "failed" };
            log::warn!(
                "assist: account {} app {} action {} provider {provider} ({whose} key) in {size_in} B {ms} ms {kind}: {}",
                me.id,
                c.app,
                c.action.name(),
                f.message()
            );
            err(StatusCode::BAD_GATEWAY, "provider_error", f.message())
        }
    }
}

/// The assistant's API routes. A request's body may be up to [`MAX_BODY`].
pub fn routes<S: Store>() -> Router<Arc<App<S>>> {
    Router::new()
        .route("/v1/assist", get(status::<S>).post(ask::<S>).layer(DefaultBodyLimit::max(MAX_BODY)))
        .route("/account/assist/{action}", post(account_action::<S>))
}

// The website: the "AI assistant" section of the account page and its forms.

/// The "AI assistant" section of `v`'s account page.
pub(crate) async fn account_section<S: Store>(app: &App<S>, v: &Visitor) -> Result<String, crate::Early> {
    let rec = app.store.assist_of(v.user.id).await.map_err(|e| Box::new(site::unavailable(e)))?;
    let settings = &app.assist.settings;
    let csrf = esc(&v.csrf);
    let mut s = String::from(
        "<h2 id=\"ai\">AI assistant</h2><p>TuraWord, TuraPPT and TuraExcel can rewrite, summarise, translate and answer questions with \
         Claude (Anthropic) or ChatGPT (OpenAI), using your own API key. A key is stored encrypted, is never shown again (only its last \
         four characters) and is used only for your own requests. A claude.ai or ChatGPT chat subscription alone is not an API key: \
         create a key in the Anthropic Console (platform.claude.com) or on platform.openai.com.</p>",
    );
    let _ = write!(s, "<p class=\"hint\">{}</p>", esc(NOTICE));
    if settings.mode == Mode::Off {
        s.push_str(&site::notice("error", "The AI assistant is turned off on this server."));
    } else if rec.disabled {
        s.push_str(&site::notice("error", "An administrator turned the AI assistant off for your account."));
    }
    let org = settings.org_key("claude").is_some() || settings.org_key("openai").is_some();
    if org {
        s.push_str("<p>Your organisation provides a key for people who have none of their own; your own key is used first when you add one.</p>");
    }
    if settings.secret.is_none() {
        s.push_str(&site::notice(
            "error",
            "Saving your own API keys isn't set up on this server yet (its administrator needs to set TURAOFFICE_SECRET_KEY).",
        ));
    }
    s.push_str("<ul class=\"apps-list\">");
    for (p, name) in ASSIST_PROVIDERS {
        let saved = rec.keys.iter().find(|k| k.provider == *p);
        let state = match saved {
            Some(k) => format!("Key saved, ending in …{}", esc(&k.last4)),
            None => "No key saved".to_string(),
        };
        let _ = write!(s, "<li class=\"{}\">{}<span class=\"tag\">{state}</span></li>", if saved.is_some() { "yes" } else { "no" }, esc(name));
    }
    s.push_str("</ul>");
    if settings.secret.is_some() {
        for (p, name) in ASSIST_PROVIDERS {
            let saved = rec.keys.iter().any(|k| k.provider == *p);
            let placeholder = if *p == "claude" { "sk-ant-…" } else { "sk-…" };
            let _ = write!(
                s,
                "<form method=\"post\" action=\"/account/assist/key\" class=\"stack\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
                 <input type=\"hidden\" name=\"provider\" value=\"{p}\">\
                 <label for=\"key-{p}\">{} API key</label>\
                 <input id=\"key-{p}\" name=\"key\" type=\"password\" autocomplete=\"off\" spellcheck=\"false\" required maxlength=\"{MAX_KEY_CHARS}\" placeholder=\"{placeholder}\">\
                 <button class=\"button\" type=\"submit\">{} key</button></form>",
                esc(name),
                if saved { "Replace" } else { "Save" }
            );
            if saved {
                let _ = write!(
                    s,
                    "<form method=\"post\" action=\"/account/assist/remove\" class=\"inline\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
                     <input type=\"hidden\" name=\"provider\" value=\"{p}\"><button class=\"button small danger\" type=\"submit\">Remove the {} key</button></form>",
                    esc(name)
                );
            }
        }
    }
    let mut opts = format!("<option value=\"\"{}>No preference</option>", if rec.preferred.is_none() { " selected" } else { "" });
    for (p, name) in ASSIST_PROVIDERS {
        let _ = write!(opts, "<option value=\"{p}\"{}>{}</option>", if rec.preferred.as_deref() == Some(*p) { " selected" } else { "" }, esc(name));
    }
    let _ = write!(
        s,
        "<form method=\"post\" action=\"/account/assist/preferred\" class=\"stack\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
         <label for=\"preferred\">Preferred provider</label><select id=\"preferred\" name=\"preferred\">{opts}</select>\
         <button class=\"button\" type=\"submit\">Save preference</button></form>"
    );
    Ok(s)
}

/// Whether `key` looks like an API key of `provider`: its prefix, no spaces, a sensible length.
pub fn plausible_key(provider: &str, key: &str) -> Result<(), &'static str> {
    if key.len() < 20 || key.chars().count() > MAX_KEY_CHARS || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("That doesn't look like an API key. Paste the whole key, without spaces.");
    }
    match provider {
        "claude" if !key.starts_with("sk-ant-") => Err("A Claude API key starts with sk-ant-. Create one in the Anthropic Console."),
        "openai" if !key.starts_with("sk-") || key.starts_with("sk-ant-") => {
            Err("An OpenAI API key starts with sk-. Create one on platform.openai.com.")
        }
        _ => Ok(()),
    }
}

/// The account page again, with `m` as an error.
async fn refuse<S: Store>(app: &App<S>, v: &Visitor, m: &str) -> Response {
    site::account_html(app, v, StatusCode::BAD_REQUEST, Some(site::notice("error", m))).await
}

async fn account_action<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(action): Path<String>, Form(f): Form<Fields>) -> Response {
    let v = match site::posted(&app, &headers, &f, "/account").await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let provider = known_provider(field(&f, "provider"));
    let done = match action.as_str() {
        "key" => {
            let Some(p) = provider else { return refuse(&app, &v, "Choose Claude or OpenAI.").await };
            let Some(secret) = &app.assist.settings.secret else {
                return refuse(&app, &v, "Saving your own API keys isn't set up on this server yet.").await;
            };
            let key = field(&f, "key").trim();
            if let Err(m) = plausible_key(p, key) {
                return refuse(&app, &v, m).await;
            }
            let sealed = match secret.seal(v.user.id, p, key) {
                Ok(s) => s,
                Err(e) => return crate::internal(format!("assist: {e}")),
            };
            if let Err(e) = app.store.set_assist_key(v.user.id, p, &sealed, &secret::last4(key)).await {
                return site::unavailable(e);
            }
            log::info!("assist: account {} saved a {p} key", v.user.id);
            "assist_key"
        }
        "remove" => {
            let Some(p) = provider else { return refuse(&app, &v, "Choose Claude or OpenAI.").await };
            if let Err(e) = app.store.remove_assist_key(v.user.id, p).await {
                return site::unavailable(e);
            }
            log::info!("assist: account {} removed its {p} key", v.user.id);
            "assist_removed"
        }
        "preferred" => {
            let chosen = field(&f, "preferred");
            let p = if chosen.trim().is_empty() {
                None
            } else {
                match known_provider(chosen) {
                    Some(p) => Some(p),
                    None => return refuse(&app, &v, "Choose Claude, OpenAI or no preference.").await,
                }
            };
            if let Err(e) = app.store.set_assist_preferred(v.user.id, p).await {
                return site::unavailable(e);
            }
            "assist_preferred"
        }
        _ => return crate::not_found().await,
    };
    site::redirect(&format!("/account?done={done}#ai"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{AssistKey, Role};

    fn user() -> User {
        User { id: 5, email: "a@example.com".into(), display_name: "A".into(), role: Role::User, apps: vec!["turaword".into()] }
    }

    fn req(v: serde_json::Value) -> AskReq {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn settings_come_from_the_environment_and_hide_keys() {
        let get = |k: &str| match k {
            "TURAOFFICE_ASSIST" => Some("all".to_string()),
            "TURAOFFICE_SECRET_KEY" => Some("x".repeat(40)),
            "TURAOFFICE_ANTHROPIC_API_KEY" => Some("sk-ant-ORGKEYORGKEYORGKEY".to_string()),
            "TURAOFFICE_CLAUDE_EFFORT" => Some("High".to_string()),
            "TURAOFFICE_OPENAI_MODEL" => Some("gpt-test".to_string()),
            _ => None,
        };
        let s = Settings::from_lookup(&get).unwrap();
        assert_eq!((s.mode, s.claude_effort.as_str(), s.openai_model.as_str()), (Mode::All, "high", "gpt-test"));
        assert_eq!(s.claude_model, DEFAULT_CLAUDE_MODEL);
        let shown = format!("{s:?}");
        assert!(!shown.contains("ORGKEY") && !shown.contains("xxxx"), "{shown}");
        let d = Settings::from_lookup(&|_| None).unwrap();
        assert_eq!((d.mode, d.secret.is_none(), d.claude_effort.as_str()), (Mode::OwnKeys, true, "medium"));
        for (k, v) in [
            ("TURAOFFICE_ASSIST", "maybe"),
            ("TURAOFFICE_SECRET_KEY", "short"),
            ("TURAOFFICE_CLAUDE_EFFORT", "huge"),
            ("TURAOFFICE_CLAUDE_MODEL", "a b"),
        ] {
            let get = |q: &str| (q == k).then(|| v.to_string());
            assert!(Settings::from_lookup(&get).unwrap_err().contains(k), "{k}");
        }
    }

    #[test]
    fn requests_are_checked_before_anything_is_sent() {
        assert!(check_request(req(json!({"app": "turaword", "action": "improve", "text": "Some text."}))).is_ok());
        let status = |v| check_request(req(v)).err().map(|r| r.status());
        assert_eq!(status(json!({"app": "word", "action": "improve", "text": "x"})), Some(StatusCode::BAD_REQUEST));
        assert_eq!(status(json!({"app": "turaword", "action": "hack", "text": "x"})), Some(StatusCode::BAD_REQUEST));
        assert_eq!(status(json!({"app": "turaword", "action": "improve", "text": ""})), Some(StatusCode::BAD_REQUEST));
        assert_eq!(status(json!({"app": "turaword", "action": "improve", "text": "x", "provider": "gemini"})), Some(StatusCode::BAD_REQUEST));
        assert_eq!(status(json!({"app": "turaword", "action": "translate", "text": "x", "language": "english"})), Some(StatusCode::BAD_REQUEST));
        assert_eq!(status(json!({"app": "turaword", "action": "ask", "text": "x".repeat(MAX_TEXT_BYTES + 1)})), Some(StatusCode::PAYLOAD_TOO_LARGE));
        // History alternates and ends with the assistant.
        let ok = json!({"app": "turappt", "action": "ask", "instruction": "and shorter?", "history": [
            {"role": "user", "content": "q"}, {"role": "assistant", "content": "a"}]});
        assert_eq!(check_request(req(ok)).map(|c| c.turns.len()).ok(), Some(2));
        for h in
            [json!([{"role": "assistant", "content": "a"}]), json!([{"role": "user", "content": "q"}]), json!([{"role": "system", "content": "q"}])]
        {
            assert_eq!(status(json!({"app": "turaword", "action": "ask", "instruction": "x", "history": h})), Some(StatusCode::BAD_REQUEST));
        }
    }

    #[test]
    fn providers_and_keys_are_chosen_in_order() {
        let secret = SecretKey::from_setting(&"s".repeat(40)).unwrap();
        let mut settings = Settings { secret: Some(secret.clone()), ..Settings::default() };
        let me = user();
        let mut rec = AssistRecord::default();
        // Nothing saved: no key.
        assert_eq!(choose(&settings, &me, &rec, None).err().map(|r| r.status()), Some(StatusCode::PRECONDITION_FAILED));
        let sealed = secret.seal(me.id, "openai", "sk-own-openai-key-123456").unwrap();
        rec.keys.push(AssistKey { provider: "openai".into(), sealed, last4: "3456".into() });
        let (p, k, own) = choose(&settings, &me, &rec, None).ok().unwrap();
        assert_eq!((p, k.as_str(), own), ("openai", "sk-own-openai-key-123456", true));
        assert_eq!(choose(&settings, &me, &rec, Some("claude")).err().map(|r| r.status()), Some(StatusCode::PRECONDITION_FAILED));
        // The organisation's key only when the mode allows it.
        settings.claude_org_key = Some("sk-ant-org-key-000000000".into());
        assert!(choose(&settings, &me, &rec, Some("claude")).is_err());
        settings.mode = Mode::All;
        let (p, _, own) = choose(&settings, &me, &rec, Some("claude")).ok().unwrap();
        assert_eq!((p, own), ("claude", false));
        // Preference, when usable; otherwise the first usable.
        rec.preferred = Some("openai".into());
        assert_eq!(choose(&settings, &me, &rec, None).ok().unwrap().0, "openai");
        rec.preferred = None;
        assert_eq!(choose(&settings, &me, &rec, None).ok().unwrap().0, "claude");
        // Disabled for the account or the server: nothing is usable.
        rec.disabled = true;
        assert!(view(&settings, &me, &rec).providers.is_empty());
        rec.disabled = false;
        settings.mode = Mode::Off;
        assert!(!view(&settings, &me, &rec).enabled);
    }

    #[test]
    fn key_shapes() {
        assert!(plausible_key("claude", "sk-ant-api03-abcdefghijklmnop").is_ok());
        assert!(plausible_key("claude", "sk-proj-abcdefghijklmnopqrs").is_err());
        assert!(plausible_key("openai", "sk-proj-abcdefghijklmnopqrs").is_ok());
        assert!(plausible_key("openai", "sk-ant-api03-abcdefghijklmnop").is_err());
        assert!(plausible_key("openai", "sk-proj abcdefghijklmnopqrs").is_err());
        assert!(plausible_key("openai", "sk-short").is_err());
    }
}
