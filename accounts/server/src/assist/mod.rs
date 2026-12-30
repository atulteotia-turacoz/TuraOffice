//! The AI writing assistant (`docs/ai-assistant.md`) for TuraWord, TuraPPT and TuraExcel.
//!
//! Company policy: a person's text goes to an AI provider only after they agreed to the notice
//! ([`NOTICE`], version [`NOTICE_VERSION`]); every AI request is refused with 428
//! `consent_required` until then, and again when the notice changes. Who may use it: the server's
//! hard limit (`TURAOFFICE_ASSIST`), the organisation-wide switch in the database (the Admin page,
//! `turaoffice-admin assist`) with the ways allowed ([`MODE_CHATGPT`], [`MODE_API_KEY`]), and each
//! account's own switch.
//!
//! - `GET /v1/assist`: whether it can be used, how, and the person's consent.
//! - `POST /v1/assist/consent`: agree to the current notice, or withdraw.
//! - `POST /v1/assist/prepare`: the checks and the prompt, for a desktop app that sends it to OpenAI
//!   itself with the person's own ChatGPT sign-in; the server never sees that sign-in or the answer.
//! - `POST /v1/assist`: the server asks Claude (Anthropic) or OpenAI with the person's own API key
//!   (when API keys are allowed) or the organisation's (`TURAOFFICE_ASSIST=all`).
//!
//! Keys are saved on the website's account page, sealed with the server's secret ([`secret`]); a
//! key is never shown again (only its last four characters), never logged and never returned by any
//! API. The text and the answers never reach the log: only the account, app, action, provider,
//! sizes, time taken and outcome.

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
use crate::store::{APPS, ASSIST_PROVIDERS, AssistOrg, AssistRecord, Store, User};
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

/// The version of [`NOTICE`]. Raise it whenever the notice's meaning changes: everyone is then
/// asked to agree again before the assistant works for them.
pub const NOTICE_VERSION: i32 = 2;

/// What a person agrees to before their text goes to an AI provider (plain text, paragraphs
/// separated by blank lines). `GET /v1/assist` returns it; the apps and the website show it.
pub const NOTICE: &str = "Before you use the AI assistant in TuraWord, TuraPPT or TuraExcel, please read this. Your organisation \
allows medical document text to go to an AI provider only with your explicit consent.

What is sent: only what you ask the assistant to work on, each time you ask: the text you selected (or the transcript \
you chose), your instruction, and the earlier turns of that conversation. With the Claude connector (below), also the \
TuraOffice documents Claude lists, opens or searches while it answers you in a Claude conversation. Nothing is sent in \
the background, and nothing is sent before you agree.

To whom, under whose account: to the AI provider you connect. With \"Continue with ChatGPT\" in a desktop app, the text \
goes from your computer straight to OpenAI and is processed under your own ChatGPT plan and OpenAI's terms; your \
ChatGPT sign-in stays on your computer and never reaches the TuraOffice server. If your administrator allows API keys, \
the TuraOffice server sends the text to Anthropic (Claude) or OpenAI (ChatGPT) with your own API key, or with your \
organisation's key where one is set up, under that account's terms. These providers are outside TuraOffice.

Claude in the browser: if your administrator allows it, you can add TuraOffice as a connector in Claude (claude.ai) and \
allow it on the TuraOffice website with your TuraOffice sign-in. Claude can then list, read and search the TuraOffice \
documents you own or that are shared with you, and create documents in your name, whenever it decides that helps with \
what you ask it in a conversation. What it reads goes to Anthropic and is processed under your own Claude plan and \
Anthropic's terms. You can disconnect Claude at any time on the TuraOffice website (Your account > AI assistant).

What TuraOffice keeps: the TuraOffice server does not store your text or the answers. It records only that a request \
was made (your account, the app, the action, the sizes and the time) and when you agreed to this notice or withdrew.

Your responsibility: medical documents can contain patient data and confidential sponsor or study information. Do not \
send patient-identifiable information or confidential data unless your organisation and the study's agreements allow \
it; remove or anonymise it first. AI answers can be wrong or incomplete: check every answer against the source before \
you use it.

Your choice: using the assistant is voluntary. You can withdraw your consent at any time on the TuraOffice website \
(Your account > AI assistant) or in the app; the assistant then stops working for you until you agree again. \
Withdrawing does not recall text that was already sent to a provider.";

/// Signing in with one's own ChatGPT account in the desktop apps (`POST /v1/assist/prepare`).
pub const MODE_CHATGPT: &str = "chatgpt_signin";
/// One's own API keys saved on the website (`POST /v1/assist`).
pub const MODE_API_KEY: &str = "api_key";
/// Claude in the browser (claude.ai) reading and writing one's documents through the TuraOffice
/// connector (`/mcp`, [`crate::connector`]).
pub const MODE_CLAUDE_CONNECTOR: &str = "claude_connector";
/// The desktop apps' local MCP bridge to the Claude Desktop app: the app checks `GET /v1/assist`
/// (this mode in `modes`, and consent) before it acts for Claude Desktop.
pub const MODE_CLAUDE_DESKTOP: &str = "claude_desktop";
/// The ways of using the assistant an administrator can allow, with their names.
pub const MODES: [(&str, &str); 4] = [
    (MODE_CHATGPT, "ChatGPT sign-in in the desktop apps"),
    (MODE_API_KEY, "Own API keys (Claude or OpenAI)"),
    (MODE_CLAUDE_CONNECTOR, "Claude in the browser (claude.ai connector)"),
    (MODE_CLAUDE_DESKTOP, "Claude Desktop app (local bridge in the desktop apps)"),
];

/// The server's hard limit on the assistant (`TURAOFFICE_ASSIST`); within it, the organisation's
/// switch in the database decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Nobody, whatever the database says.
    Off,
    /// As the organisation's switch allows (the default; the name is from before the switch).
    OwnKeys,
    /// Also the organisation's API keys, for everyone without their own.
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

/// Why the assistant can't be used by an account, if it can't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Off {
    /// `TURAOFFICE_ASSIST=off`.
    Server,
    /// The organisation-wide switch.
    Organisation,
    /// An administrator turned it off for the account.
    Account,
    /// The account may use no app.
    NoApps,
}

impl Off {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Off::Server => "server",
            Off::Organisation => "organisation",
            Off::Account => "account",
            Off::NoApps => "no_apps",
        }
    }

    pub(crate) fn message(self) -> &'static str {
        match self {
            Off::Server => "The AI assistant is turned off on this TuraOffice server.",
            Off::Organisation => "The AI assistant is turned off for everyone in your organisation. Ask your TuraOffice administrator.",
            Off::Account => "The AI assistant is turned off for your account. Ask your TuraOffice administrator.",
            Off::NoApps => "Your account may not use any TuraOffice app.",
        }
    }
}

/// What one account may use.
pub(crate) struct View {
    pub(crate) off: Option<Off>,
    /// The ways allowed ([`MODES`]), none when the assistant is off.
    modes: Vec<&'static str>,
    /// The providers `POST /v1/assist` can use now.
    providers: Vec<&'static str>,
    preferred: Option<String>,
    own: [bool; 2],
    org_key: bool,
    /// Consent to the current notice.
    pub(crate) consented: bool,
    /// The Claude connector is allowed for the account (the assistant on and the mode allowed).
    pub(crate) connector: bool,
}

impl View {
    fn enabled(&self) -> bool {
        self.off.is_none()
    }

    /// Whether `POST /v1/assist` (the server asks the provider) is allowed at all.
    fn server_calls(&self) -> bool {
        self.modes.contains(&MODE_API_KEY) || (self.enabled() && self.org_key)
    }
}

pub(crate) fn view(settings: &Settings, org: &AssistOrg, me: &User, rec: &AssistRecord) -> View {
    let off = if settings.mode == Mode::Off {
        Some(Off::Server)
    } else if !org.enabled {
        Some(Off::Organisation)
    } else if rec.disabled {
        Some(Off::Account)
    } else if me.usable_apps().is_empty() {
        Some(Off::NoApps)
    } else {
        None
    };
    let mut modes = Vec::new();
    if off.is_none() {
        if org.chatgpt_signin {
            modes.push(MODE_CHATGPT);
        }
        if org.api_key {
            modes.push(MODE_API_KEY);
        }
        if org.claude_connector {
            modes.push(MODE_CLAUDE_CONNECTOR);
        }
        if org.claude_desktop {
            modes.push(MODE_CLAUDE_DESKTOP);
        }
    }
    let has_own = |p: &str| rec.keys.iter().any(|k| k.provider == p);
    let mut providers = Vec::new();
    if off.is_none() {
        for (p, _) in ASSIST_PROVIDERS {
            if (org.api_key && has_own(p) && settings.secret.is_some()) || settings.org_key(p).is_some() {
                providers.push(*p);
            }
        }
    }
    let org_key = settings.org_key("claude").is_some() || settings.org_key("openai").is_some();
    let consented = rec.consent.is_some_and(|c| c.version == NOTICE_VERSION);
    let connector = off.is_none() && org.claude_connector;
    View { off, modes, providers, preferred: rec.preferred.clone(), own: [has_own("claude"), has_own("openai")], org_key, consented, connector }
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

/// The person's assistant settings and the organisation's switch.
pub(crate) async fn records<S: Store>(app: &App<S>, me: &User) -> Result<(AssistRecord, AssistOrg), crate::Early> {
    let rec = app.store.assist_of(me.id).await.map_err(|e| Box::new(crate::store_error(e)))?;
    let org = app.store.assist_org().await.map_err(|e| Box::new(crate::store_error(e)))?;
    Ok((rec, org))
}

/// What `GET /v1/assist` (and `POST /v1/assist/consent`) answer.
fn status_json(settings: &Settings, org: &AssistOrg, me: &User, rec: &AssistRecord) -> serde_json::Value {
    let v = view(settings, org, me, rec);
    json!({
        "enabled": v.enabled(),
        "disabled_reason": v.off.map(Off::code),
        "modes": v.modes,
        "providers": v.providers,
        "preferred": v.preferred,
        "own_keys": { "claude": v.own[0], "openai": v.own[1] },
        "org_key": v.org_key,
        "claude_connector": v.connector,
        "consent": {
            "given": v.consented,
            "version": rec.consent.map(|c| c.version),
            "at": rec.consent.map(|c| c.at),
        },
        "notice_version": NOTICE_VERSION,
        "notice": NOTICE,
    })
}

async fn status<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(me) => me,
        Err(r) => return *r,
    };
    match records(&app, &me).await {
        Ok((rec, org)) => {
            let mut v = status_json(&app.assist.settings, &org, &me, &rec);
            // The organisation's other settings the apps follow, also at `GET /v1/org`.
            match app.store.org_settings().await {
                Ok(o) => v["org"] = documents::org_json(&o),
                Err(e) => return crate::store_error(e),
            }
            Json(v).into_response()
        }
        Err(r) => *r,
    }
}

#[derive(Deserialize)]
struct ConsentReq {
    accept: bool,
    #[serde(default)]
    version: Option<i32>,
}

/// `POST /v1/assist/consent`: agree to the notice (the version shown must be the current one) or
/// withdraw. Answers like `GET /v1/assist`.
async fn consent<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    body: Result<Json<ConsentReq>, JsonRejection>,
) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(me) => me,
        Err(r) => return *r,
    };
    let Ok(Json(req)) = body else {
        return *bad("Send {\"accept\": true, \"version\": <notice_version>} to agree, or {\"accept\": false} to withdraw.");
    };
    let version = if req.accept {
        match req.version {
            Some(NOTICE_VERSION) => Some(NOTICE_VERSION),
            Some(_) => {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({ "error": "notice_changed", "code": "notice_changed", "notice_version": NOTICE_VERSION,
                        "message": "The notice has changed since it was shown. Read the current notice and agree again." })),
                )
                    .into_response();
            }
            None => return *bad("`version` must be the notice_version that was shown."),
        }
    } else {
        None
    };
    if let Err(e) = record_consent(&app, me.id, version).await {
        return crate::store_error(e);
    }
    match records(&app, &me).await {
        Ok((rec, org)) => Json(status_json(&app.assist.settings, &org, &me, &rec)).into_response(),
        Err(r) => *r,
    }
}

/// Records a consent or a withdrawal, and logs it (that is all the log says).
pub(crate) async fn record_consent<S: Store>(app: &App<S>, user_id: i64, version: Option<i32>) -> Result<(), crate::store::StoreError> {
    app.store.set_assist_consent(user_id, version).await?;
    match version {
        Some(v) => log::info!("assist: account {user_id} agreed to notice version {v}"),
        None => {
            log::info!("assist: account {user_id} withdrew consent");
            crate::connector::disconnect_all(app, user_id, "consent withdrawn").await;
        }
    }
    Ok(())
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
fn choose(
    settings: &Settings,
    org: &AssistOrg,
    me: &User,
    rec: &AssistRecord,
    asked: Option<&'static str>,
) -> Result<(&'static str, String, bool), crate::Early> {
    let v = view(settings, org, me, rec);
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
    if let (true, Some(k), Some(secret)) = (org.api_key, rec.keys.iter().find(|k| k.provider == provider), settings.secret.as_ref()) {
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

/// The body of an AI request: the checked request, or the answer to give instead.
fn parse_body(body: Result<Json<AskReq>, JsonRejection>) -> Result<Checked, crate::Early> {
    let req = match body {
        Ok(Json(req)) => req,
        Err(r) if r.status() == StatusCode::PAYLOAD_TOO_LARGE => return Err(too_large()),
        Err(_) => return Err(bad("The request is not valid JSON of the expected shape.")),
    };
    check_request(req)
}

/// The checks every AI request passes, in order: the app, the assistant on for the account, the
/// way of using it (`allowed` on the account's view, else `mode_not_allowed` with `refusal`),
/// consent to the current notice, and the rate limit. The person's records on success.
async fn gate<S: Store>(
    app: &App<S>,
    me: &User,
    c: &Checked,
    allowed: fn(&View) -> bool,
    refusal: &str,
) -> Result<(AssistRecord, AssistOrg), crate::Early> {
    if !me.may_use(c.app) {
        return Err(Box::new(err(StatusCode::FORBIDDEN, crate::NO_APP_ACCESS_CODE, "This account may not use that app.")));
    }
    let (rec, org) = records(app, me).await?;
    let v = view(&app.assist.settings, &org, me, &rec);
    if let Some(off) = v.off {
        return Err(Box::new(err(StatusCode::FORBIDDEN, "assist_disabled", off.message())));
    }
    if !allowed(&v) {
        return Err(Box::new(err(StatusCode::FORBIDDEN, "mode_not_allowed", refusal)));
    }
    if !v.consented {
        let message = if rec.consent.is_some() {
            "The AI assistant's notice has changed. Read it and agree again before using the assistant."
        } else {
            "Read the AI assistant's notice and agree to it before using the assistant."
        };
        return Err(Box::new(
            (
                StatusCode::PRECONDITION_REQUIRED,
                Json(json!({ "error": "consent_required", "code": "consent_required", "notice_version": NOTICE_VERSION, "message": message })),
            )
                .into_response(),
        ));
    }
    if app.assist.limiter.blocked(&format!("a:{}", me.id), Instant::now()) {
        return Err(Box::new(err(StatusCode::TOO_MANY_REQUESTS, "rate_limited", "Too many assistant requests. Wait a minute and try again.")));
    }
    Ok((rec, org))
}

/// Counts one request against the account's limit.
fn count<S: Store>(app: &App<S>, me: &User) {
    app.assist.limiter.failed(&format!("a:{}", me.id), Instant::now());
}

/// The size of a request's text, for the log.
fn size_in(c: &Checked) -> usize {
    c.text.len() + c.instruction.len() + c.turns.iter().map(|(_, t)| t.len()).sum::<usize>()
}

/// `POST /v1/assist/prepare`: the checks of an AI request, then the prompt for a desktop app to
/// send to OpenAI's Responses API itself with the person's own ChatGPT sign-in.
async fn prepare<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    body: Result<Json<AskReq>, JsonRejection>,
) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(me) => me,
        Err(r) => return *r,
    };
    let c = match parse_body(body) {
        Ok(c) => c,
        Err(r) => return *r,
    };
    let refusal = "Signing in with ChatGPT is turned off by your TuraOffice administrator.";
    if let Err(r) = gate(&app, &me, &c, |v| v.modes.contains(&MODE_CHATGPT), refusal).await {
        return *r;
    }
    count(&app, &me);
    let history: Vec<serde_json::Value> = c
        .turns
        .iter()
        .map(|(who, content)| json!({ "role": if *who == Speaker::User { "user" } else { "assistant" }, "content": content }))
        .collect();
    let instructions = prompts::system(c.action, c.app, c.language.as_deref());
    let input = prompts::user_message(c.action, &c.instruction, &c.text);
    log::info!("assist: account {} app {} action {} prepare (chatgpt sign-in) in {} B", me.id, c.app, c.action.name(), size_in(&c));
    Json(json!({
        "instructions": instructions,
        "input": input,
        "history": history,
        "notice_version": NOTICE_VERSION,
        "max_chars": MAX_TEXT_BYTES,
    }))
    .into_response()
}

/// `POST /v1/assist`: the server asks the provider with the person's own API key (when API keys are
/// allowed) or the organisation's.
async fn ask<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, body: Result<Json<AskReq>, JsonRejection>) -> Response {
    let me = match caller(&app, &method, &headers).await {
        Ok(me) => me,
        Err(r) => return *r,
    };
    let c = match parse_body(body) {
        Ok(c) => c,
        Err(r) => return *r,
    };
    let refusal = "Using API keys is turned off by your TuraOffice administrator. In a desktop app, sign in with ChatGPT instead.";
    let (rec, org) = match gate(&app, &me, &c, View::server_calls, refusal).await {
        Ok(x) => x,
        Err(r) => return *r,
    };
    let settings = &app.assist.settings;
    let (provider, key, own) = match choose(settings, &org, &me, &rec, c.provider) {
        Ok(x) => x,
        Err(r) => return *r,
    };
    count(&app, &me);
    let size_in = size_in(&c);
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
        .route("/v1/assist/prepare", post(prepare::<S>).layer(DefaultBodyLimit::max(MAX_BODY)))
        .route("/v1/assist/consent", post(consent::<S>))
        .route("/account/assist/{action}", post(account_action::<S>))
        .route("/admin/assist", post(admin_action::<S>))
}

// The website: the "AI assistant" section of the account page and its forms.

/// [`NOTICE`] as HTML paragraphs.
pub(crate) fn notice_html() -> String {
    let mut s = String::from("<div class=\"notice-text\">");
    for p in NOTICE.split("\n\n") {
        let _ = write!(s, "<p>{}</p>", esc(&p.replace('\n', " ")));
    }
    s.push_str("</div>");
    s
}

/// The "AI assistant" section of `v`'s account page.
pub(crate) async fn account_section<S: Store>(app: &App<S>, v: &Visitor) -> Result<String, crate::Early> {
    let rec = app.store.assist_of(v.user.id).await.map_err(|e| Box::new(site::unavailable(e)))?;
    let org = app.store.assist_org().await.map_err(|e| Box::new(site::unavailable(e)))?;
    let settings = &app.assist.settings;
    let view = view(settings, &org, &v.user, &rec);
    let csrf = esc(&v.csrf);
    let mut s = String::from(
        "<h2 id=\"ai\">AI assistant</h2><p>TuraWord, TuraPPT and TuraExcel can rewrite, summarise, translate, write minutes of \
         meetings and answer questions with an AI model. It works only after you agree to the notice below, and you connect with \
         your own account.</p>",
    );
    if let Some(off) = view.off {
        s.push_str(&site::notice("error", off.message()));
    }

    // Consent.
    s.push_str("<h3>Your consent</h3>");
    s.push_str(&notice_html());
    let consent_form = |accept: bool, label: &str, class: &str| {
        format!(
            "<form method=\"post\" action=\"/account/assist/consent\" class=\"inline\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
             <input type=\"hidden\" name=\"accept\" value=\"{}\"><input type=\"hidden\" name=\"version\" value=\"{NOTICE_VERSION}\">\
             <button class=\"button {class}\" type=\"submit\">{label}</button></form>",
            if accept { "yes" } else { "no" }
        )
    };
    match rec.consent {
        Some(c) if c.version == NOTICE_VERSION => {
            let _ = write!(
                s,
                "<p class=\"hint\">You agreed on {} (notice version {NOTICE_VERSION}).</p>{}",
                esc(&crate::cli::when(c.at)),
                consent_form(false, "Withdraw consent", "small danger")
            );
        }
        Some(c) => {
            let _ = write!(
                s,
                "<p class=\"hint\">The notice has changed since you agreed on {}. Read it and agree again to keep using the assistant.</p>{}{}",
                esc(&crate::cli::when(c.at)),
                consent_form(true, "I agree", "primary"),
                consent_form(false, "Withdraw consent", "small danger")
            );
        }
        None => {
            let _ =
                write!(s, "<p class=\"hint\">You have not agreed (notice version {NOTICE_VERSION}).</p>{}", consent_form(true, "I agree", "primary"));
        }
    }

    // How to connect.
    s.push_str("<h3>How you connect</h3>");
    if org.chatgpt_signin {
        s.push_str(
            "<p><strong>ChatGPT sign-in.</strong> In the TuraWord, TuraPPT or TuraExcel desktop app, open the AI assistant and choose \
             Continue with ChatGPT, then sign in with your own ChatGPT account (a ChatGPT Go, Plus, Pro or Business plan; on Business \
             your workspace must allow using the plan in other apps). Requests then count against your ChatGPT plan. Your sign-in is \
             kept on your computer only and the text goes straight from your computer to OpenAI. This is not available in the browser \
             versions.</p>",
        );
    } else {
        s.push_str("<p class=\"hint\">ChatGPT sign-in is turned off by your administrator.</p>");
    }
    s.push_str(
        "<p class=\"hint\">In the desktop apps, Claude can be used only with an Anthropic API key, where your administrator allows API \
         keys. With a Claude subscription, use Claude in the browser instead: see Claude in the browser below.</p>",
    );
    s.push_str(&crate::connector::account_section(app, v, &view, org.claude_connector).await?);
    if view.org_key && view.enabled() {
        s.push_str(
            "<p>Your organisation provides an API key for people who have none of their own; your own key is used first when you add one.</p>",
        );
    }
    let saved_any = !rec.keys.is_empty();
    if !org.api_key && !saved_any {
        return Ok(s);
    }
    s.push_str("<h3>Your own API keys</h3><p>A key is stored encrypted, is never shown again (only its last four characters) and is used only for your own requests. A claude.ai or ChatGPT chat subscription is not an API key: create a key in the Anthropic Console (platform.claude.com) or on platform.openai.com.</p>");
    if !org.api_key {
        s.push_str(&site::notice("error", "Using your own API keys is turned off by your administrator. You can still remove the keys you saved."));
    } else if settings.secret.is_none() {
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
    for (p, name) in ASSIST_PROVIDERS {
        let saved = rec.keys.iter().any(|k| k.provider == *p);
        if org.api_key && settings.secret.is_some() {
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
        }
        if saved {
            let _ = write!(
                s,
                "<form method=\"post\" action=\"/account/assist/remove\" class=\"inline\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
                 <input type=\"hidden\" name=\"provider\" value=\"{p}\"><button class=\"button small danger\" type=\"submit\">Remove the {} key</button></form>",
                esc(name)
            );
        }
    }
    if org.api_key {
        let mut opts = format!("<option value=\"\"{}>No preference</option>", if rec.preferred.is_none() { " selected" } else { "" });
        for (p, name) in ASSIST_PROVIDERS {
            let _ =
                write!(opts, "<option value=\"{p}\"{}>{}</option>", if rec.preferred.as_deref() == Some(*p) { " selected" } else { "" }, esc(name));
        }
        let _ = write!(
            s,
            "<form method=\"post\" action=\"/account/assist/preferred\" class=\"stack\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
             <label for=\"preferred\">Preferred provider</label><select id=\"preferred\" name=\"preferred\">{opts}</select>\
             <button class=\"button\" type=\"submit\">Save preference</button></form>"
        );
    }
    Ok(s)
}

/// The organisation-wide switch on the Admin page: a form for superadmins, the state for other
/// administrators.
pub(crate) async fn admin_section<S: Store>(app: &App<S>, v: &Visitor) -> Result<String, crate::Early> {
    let org = app.store.assist_org().await.map_err(|e| Box::new(site::unavailable(e)))?;
    let mut s = String::from(
        "<h2 id=\"ai\">AI assistant</h2><p>Whether people may use the AI assistant in TuraWord, TuraPPT and TuraExcel, and how. \
         Each person must also agree to the notice on their account page, and you can turn it off for one account in the list below.</p>",
    );
    if app.assist.settings.mode == Mode::Off {
        s.push_str(&site::notice(
            "error",
            "TURAOFFICE_ASSIST=off in the server's settings: the assistant is off for everyone, whatever is chosen here.",
        ));
    }
    let allowed: Vec<&str> = MODES.iter().filter(|(m, _)| org_allows(&org, m)).map(|(_, n)| *n).collect();
    let state = if org.enabled {
        format!("On for everyone; allowed: {}.", if allowed.is_empty() { "nothing".to_string() } else { allowed.join(", ") })
    } else {
        "Off for everyone.".to_string()
    };
    if !v.user.is_superadmin() {
        let _ = write!(s, "<p><strong>{}</strong></p><p class=\"hint\">A superadmin can change this.</p>", esc(&state));
        return Ok(s);
    }
    let csrf = esc(&v.csrf);
    let checked = |on: bool| if on { " checked" } else { "" };
    let mut modes = String::new();
    for (m, name) in MODES {
        let _ = write!(
            modes,
            "<label class=\"check\"><input type=\"checkbox\" name=\"modes\" value=\"{m}\"{}> {}</label>",
            checked(org_allows(&org, m)),
            esc(name)
        );
    }
    let _ = write!(
        s,
        "<p><strong>{}</strong></p><form method=\"post\" action=\"/admin/assist\" class=\"row-form\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
         <fieldset><legend>For everyone</legend><label class=\"check\"><input type=\"radio\" name=\"enabled\" value=\"yes\"{}> On</label>\
         <label class=\"check\"><input type=\"radio\" name=\"enabled\" value=\"no\"{}> Off</label></fieldset>\
         <fieldset><legend>Allowed</legend>{modes}</fieldset>\
         <button class=\"button primary\" type=\"submit\">Save</button></form>",
        esc(&state),
        checked(org.enabled),
        checked(!org.enabled)
    );
    Ok(s)
}

/// Whether the organisation's switch allows `mode`.
pub fn org_allows(org: &AssistOrg, mode: &str) -> bool {
    match mode {
        MODE_CHATGPT => org.chatgpt_signin,
        MODE_API_KEY => org.api_key,
        MODE_CLAUDE_CONNECTOR => org.claude_connector,
        MODE_CLAUDE_DESKTOP => org.claude_desktop,
        _ => false,
    }
}

/// Reads a list of modes (`chatgpt_signin,api_key,claude_connector,claude_desktop`, or `none`) into `org`: the
/// modes listed are allowed, the others not.
pub fn set_modes(org: &mut AssistOrg, list: &[&str]) -> Result<(), String> {
    let (mut chatgpt, mut api_key, mut connector, mut desktop) = (false, false, false, false);
    for m in list.iter().flat_map(|m| m.split(',')).map(str::trim).filter(|m| !m.is_empty()) {
        match m.to_ascii_lowercase().replace('-', "_").as_str() {
            MODE_CHATGPT => chatgpt = true,
            MODE_API_KEY => api_key = true,
            MODE_CLAUDE_CONNECTOR => connector = true,
            MODE_CLAUDE_DESKTOP => desktop = true,
            "none" => {}
            other => return Err(format!("`{other}` is not a mode: use chatgpt_signin, api_key, claude_connector, claude_desktop or none")),
        }
    }
    org.chatgpt_signin = chatgpt;
    org.api_key = api_key;
    org.claude_connector = connector;
    org.claude_desktop = desktop;
    Ok(())
}

/// `POST /admin/assist`: a superadmin sets the organisation-wide switch.
async fn admin_action<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Form(f): Form<Fields>) -> Response {
    let v = match site::posted(&app, &headers, &f, "/admin").await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if !v.user.is_superadmin() {
        return site::admin_error(&app, &v, StatusCode::FORBIDDEN, "Only a superadmin can change the AI assistant for everyone.").await;
    }
    let enabled = match field(&f, "enabled") {
        "yes" => true,
        "no" => false,
        _ => return site::admin_error(&app, &v, StatusCode::BAD_REQUEST, "Choose on or off.").await,
    };
    let mut org = AssistOrg { enabled, ..AssistOrg::default() };
    let modes: Vec<&str> = f.iter().filter(|(k, _)| k == "modes").map(|(_, v)| v.as_str()).collect();
    if let Err(m) = set_modes(&mut org, &modes) {
        return site::admin_error(&app, &v, StatusCode::BAD_REQUEST, &m).await;
    }
    if let Err(e) = app.store.set_assist_org(org, Some(v.user.id)).await {
        return site::unavailable(e);
    }
    log::info!("assist: organisation switch {org:?} set by account {}", v.user.id);
    site::redirect("/admin?done=assist_org#ai")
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
        "consent" => {
            let version = match field(&f, "accept") {
                "yes" if field(&f, "version") == NOTICE_VERSION.to_string() => Some(NOTICE_VERSION),
                "yes" => return refuse(&app, &v, "The notice has changed since this page was shown. Read it again and agree.").await,
                "no" => None,
                _ => return refuse(&app, &v, "Choose to agree or to withdraw.").await,
            };
            if let Err(e) = record_consent(&app, v.user.id, version).await {
                return site::unavailable(e);
            }
            if version.is_some() { "assist_consent" } else { "assist_withdrawn" }
        }
        "key" => {
            let Some(p) = provider else { return refuse(&app, &v, "Choose Claude or OpenAI.").await };
            match app.store.assist_org().await {
                Ok(org) if org.api_key => {}
                Ok(_) => return refuse(&app, &v, "Using your own API keys is turned off by your administrator.").await,
                Err(e) => return site::unavailable(e),
            }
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
        let org = AssistOrg { api_key: true, ..AssistOrg::default() };
        let me = user();
        let mut rec = AssistRecord::default();
        // Nothing saved: no key.
        assert_eq!(choose(&settings, &org, &me, &rec, None).err().map(|r| r.status()), Some(StatusCode::PRECONDITION_FAILED));
        let sealed = secret.seal(me.id, "openai", "sk-own-openai-key-123456").unwrap();
        rec.keys.push(AssistKey { provider: "openai".into(), sealed, last4: "3456".into() });
        let (p, k, own) = choose(&settings, &org, &me, &rec, None).ok().unwrap();
        assert_eq!((p, k.as_str(), own), ("openai", "sk-own-openai-key-123456", true));
        assert_eq!(choose(&settings, &org, &me, &rec, Some("claude")).err().map(|r| r.status()), Some(StatusCode::PRECONDITION_FAILED));
        // Own keys only while the organisation allows them.
        let no_keys = AssistOrg::default();
        assert!(choose(&settings, &no_keys, &me, &rec, None).is_err());
        assert!(!view(&settings, &no_keys, &me, &rec).server_calls());
        // The organisation's key only when the mode allows it.
        settings.claude_org_key = Some("sk-ant-org-key-000000000".into());
        assert!(choose(&settings, &org, &me, &rec, Some("claude")).is_err());
        settings.mode = Mode::All;
        let (p, _, own) = choose(&settings, &org, &me, &rec, Some("claude")).ok().unwrap();
        assert_eq!((p, own), ("claude", false));
        assert!(view(&settings, &no_keys, &me, &rec).server_calls());
        assert_eq!(view(&settings, &no_keys, &me, &rec).providers, vec!["claude"]);
        // Preference, when usable; otherwise the first usable.
        rec.preferred = Some("openai".into());
        assert_eq!(choose(&settings, &org, &me, &rec, None).ok().unwrap().0, "openai");
        rec.preferred = None;
        assert_eq!(choose(&settings, &org, &me, &rec, None).ok().unwrap().0, "claude");
        // Disabled for the account, the organisation or the server: nothing is usable.
        rec.disabled = true;
        let v = view(&settings, &org, &me, &rec);
        assert!(v.providers.is_empty() && v.modes.is_empty() && v.off == Some(Off::Account));
        rec.disabled = false;
        let org_off = AssistOrg { enabled: false, ..org };
        assert_eq!(view(&settings, &org_off, &me, &rec).off, Some(Off::Organisation));
        assert!(!view(&settings, &org_off, &me, &rec).server_calls());
        settings.mode = Mode::Off;
        assert_eq!(view(&settings, &org, &me, &rec).off, Some(Off::Server));
    }

    #[test]
    fn modes_and_consent() {
        let settings = Settings::default();
        let me = user();
        let mut rec = AssistRecord::default();
        // By default: ChatGPT sign-in and both Claude ways, no API keys.
        let v = view(&settings, &AssistOrg::default(), &me, &rec);
        assert_eq!((v.modes.clone(), v.consented, v.connector), (vec![MODE_CHATGPT, MODE_CLAUDE_CONNECTOR, MODE_CLAUDE_DESKTOP], false, true));
        let both = AssistOrg { api_key: true, claude_connector: false, claude_desktop: false, ..AssistOrg::default() };
        assert_eq!(view(&settings, &both, &me, &rec).modes, vec![MODE_CHATGPT, MODE_API_KEY]);
        assert!(!view(&settings, &both, &me, &rec).connector);
        // Consent counts for the current notice only.
        rec.consent = Some(crate::store::Consent { version: NOTICE_VERSION - 1, at: 1 });
        assert!(!view(&settings, &both, &me, &rec).consented);
        rec.consent = Some(crate::store::Consent { version: NOTICE_VERSION, at: 1 });
        assert!(view(&settings, &both, &me, &rec).consented);
        let j = status_json(&settings, &both, &me, &rec);
        assert_eq!(j["consent"], json!({"given": true, "version": NOTICE_VERSION, "at": 1}));
        assert_eq!(j["notice_version"], NOTICE_VERSION);
        assert_eq!(j["disabled_reason"], serde_json::Value::Null);
        // Mode lists.
        let mut org = AssistOrg::default();
        set_modes(&mut org, &["api_key"]).unwrap();
        assert_eq!((org.chatgpt_signin, org.api_key), (false, true));
        set_modes(&mut org, &["chatgpt_signin, api-key"]).unwrap();
        assert_eq!((org.chatgpt_signin, org.api_key), (true, true));
        set_modes(&mut org, &["claude_desktop"]).unwrap();
        assert_eq!((org.chatgpt_signin, org.claude_connector, org.claude_desktop), (false, false, true));
        set_modes(&mut org, &["none"]).unwrap();
        assert_eq!((org.chatgpt_signin, org.api_key, org.claude_desktop), (false, false, false));
        assert!(set_modes(&mut org, &["gemini"]).is_err());
    }

    #[test]
    fn the_notice_says_what_goes_where() {
        for needle in ["What is sent", "OpenAI", "Anthropic", "patient-identifiable", "withdraw your consent at any time", "own ChatGPT plan"] {
            assert!(NOTICE.contains(needle), "{needle}");
        }
        assert!(notice_html().matches("<p>").count() >= 5);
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
