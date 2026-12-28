//! The assistant's ChatGPT side in the browser: not available. Signing in with ChatGPT works only
//! in the desktop app (OpenAI requires partner approval for hosted web apps, and a web page can't
//! take the sign-in's answer on this computer). API keys saved on the website still work when the
//! administrator allows them.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};
use turappt_account::assist::{AssistError, AssistRequest};
use turappt_account::docs::Transport;

use crate::Session;

/// Nothing arrives in the browser.
pub(crate) enum PlanDone {}

/// The session's ChatGPT side: empty.
#[derive(Default)]
pub struct Hub;

/// Why: the message the pane and scripts show.
pub const DESKTOP_ONLY: &str = "Signing in with ChatGPT works only in the TuraPPT desktop app: OpenAI requires partner approval for web apps.";

fn unavailable() -> AssistError {
    AssistError::Plan { code: "chatgpt_unavailable".into(), message: DESKTOP_ONLY.into() }
}

impl Hub {
    pub fn available(&self) -> bool {
        false
    }

    pub fn signing_in(&self) -> bool {
        false
    }

    pub fn error(&self) -> Option<&AssistError> {
        None
    }

    pub fn signed_in(&self) -> bool {
        false
    }

    pub fn email(&self) -> Option<String> {
        None
    }

    pub fn plan_usage(&self) -> bool {
        false
    }

    pub fn model_entries(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    pub fn signed_out_revoked(&self) -> Option<bool> {
        None
    }

    pub fn model(&self, _chosen: &str) -> Option<String> {
        None
    }

    pub(crate) fn reload_account(&mut self) {}

    pub(crate) fn apply(&mut self, done: PlanDone) {
        match done {}
    }

    pub(crate) fn json(&self, _chosen_model: &str, _welcomed: bool) -> Value {
        json!({"available": false, "signedIn": false, "planUsage": false, "models": [], "welcomePending": false, "signingIn": false})
    }
}

pub fn sign_in(_: &mut Session, _new_account: bool) -> Result<(), AssistError> {
    Err(unavailable())
}

pub fn cancel_sign_in(_: &mut Session) -> bool {
    false
}

pub fn sign_out(_: &mut Session) -> Result<(), AssistError> {
    Err(unavailable())
}

pub fn refresh_models(_: &mut Session) -> Result<(), AssistError> {
    Err(unavailable())
}

pub(crate) fn start_job(_: &mut Session, _: u64, _: AssistRequest, _: Arc<dyn Transport>, _: Arc<AtomicBool>) -> Result<(), AssistError> {
    Err(unavailable())
}
