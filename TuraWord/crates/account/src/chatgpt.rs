//! ChatGPT plan usage from this computer (desktop only): "Continue with ChatGPT" signs the person in
//! with their own ChatGPT account through the system browser, and AI requests prepared by the
//! TuraOffice server (`POST /v1/assist/prepare`) go from here straight to OpenAI's Responses API
//! with their own token. See [`craft_chatgpt_signin`] for the flow and its rules.
//!
//! The sign-in is kept only on this computer, in `chatgpt/chatgpt-signin.json` inside TuraWord's
//! settings folder (owner-only: `0600` in a `0700` folder on Unix; on Windows inside the person's
//! profile). It never reaches the TuraOffice server and is never logged.

use std::path::PathBuf;
use std::sync::Arc;

pub use craft_chatgpt_signin as signin;
pub use craft_chatgpt_signin::{Account, Answer, ChatGpt, Error, MANAGE_USAGE_URL, Model, Plan, ResponseRequest, SignInKind, SignedOut, Turn};

/// The name OpenAI shows for the app on the first sign-in (`agent_name_hint`).
pub const APP_NAME: &str = "TuraWord";

/// Where the sign-in file lives: `<settings folder>/chatgpt`. `None` without a settings folder
/// (no home folder): the sign-in is never kept in a shared place such as the temporary folder.
pub fn folder() -> Option<PathBuf> {
    turaword_control_key::settings_dir().map(|d| d.join("chatgpt"))
}

/// The real sign-in and requests, kept in [`folder`], opening the system browser. `None` when there
/// is no settings folder to keep the sign-in in.
pub fn plan() -> Option<Arc<dyn Plan>> {
    let dir = folder()?;
    let opener: craft_chatgpt_signin::BrowserOpener = Box::new(|url: &str| open::that_detached(url).map_err(|e| e.kind().to_string()));
    Some(Arc::new(ChatGpt::new(craft_chatgpt_signin::Config::new(APP_NAME, dir), opener)))
}

/// The request to OpenAI for a prepared prompt: the server's instructions, its history turns in
/// order, then its input as the new user turn.
pub fn request(prepared: &crate::assist::Prepared, model: &str) -> ResponseRequest {
    ResponseRequest {
        model: model.to_string(),
        instructions: prepared.instructions.clone(),
        history: prepared.history.iter().map(|t| Turn { role: t.role.clone(), content: t.content.clone() }).collect(),
        input: prepared.input.clone(),
    }
}
