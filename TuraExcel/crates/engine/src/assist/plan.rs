//! One's own ChatGPT plan ("Continue with ChatGPT", desktop only): the sign-in kept on this computer
//! (`turaexcel_account::chatgpt`), the account it is for, the models it may use, and the sign-in on
//! its way. The requests themselves go through the TuraOffice server's checks first
//! (`POST /v1/assist/prepare`), then from this computer to OpenAI (`super::perform`).
//!
//! The browser build has none of it: OpenAI requires partner approval for hosted web apps.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

#[cfg(not(target_arch = "wasm32"))]
use turaexcel_account::chatgpt::Plan;

use turaexcel_account::assist::AssistError;

/// The ChatGPT account signed in on this computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Connected {
    pub email: String,
    /// The sign-in allows using the ChatGPT plan in TuraExcel.
    pub plan_usage: bool,
}

/// A model the picker offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelChoice {
    pub slug: String,
    pub name: String,
}

/// The session's side of the ChatGPT sign-in.
#[derive(Default)]
pub struct PlanState {
    #[cfg(not(target_arch = "wasm32"))]
    plan: Option<Arc<dyn Plan>>,
    /// The settings folder the sign-in lives in (`chatgpt/` inside it); `None`: the platform's.
    #[cfg(not(target_arch = "wasm32"))]
    dir: Option<std::path::PathBuf>,
    /// The desktop app turned on the real sign-in (`use_real_sign_in`). Off everywhere else (the
    /// CLI, MCP and tests), so nothing opens a browser or reads the tokens by accident.
    #[cfg(not(target_arch = "wasm32"))]
    real_allowed: bool,
    pub(super) account: Option<Connected>,
    pub(super) account_read: bool,
    pub(super) models: Vec<ModelChoice>,
    pub(super) models_busy: bool,
    /// The sign-in on its way and its cancel switch.
    pub(super) signing_in: Option<Arc<AtomicBool>>,
    pub(super) signing_out: bool,
    /// Why the last sign-in, sign-out or model list failed.
    pub(super) error: Option<AssistError>,
    /// Show "You're using your ChatGPT plan" (the first sign-in on this computer).
    pub(super) welcome_pending: bool,
    /// The last sign-out cleared the tokens here without OpenAI confirming the session ended.
    pub(super) revoke_unconfirmed: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl PlanState {
    /// Uses `plan` (tests: `craft_chatgpt_signin::fake::FakePlan`); `None` forgets it.
    pub fn set_plan(&mut self, plan: Option<Arc<dyn Plan>>) {
        self.plan = plan;
        self.account_read = false;
        self.account = None;
        self.models.clear();
    }

    /// Turns on the real ChatGPT sign-in (the desktop app only), kept in `chatgpt/` of the settings
    /// folder `dir` (`None`: the platform's).
    pub fn use_real_sign_in(&mut self, dir: Option<std::path::PathBuf>) {
        self.dir = dir;
        self.real_allowed = true;
    }

    /// The plan to use; the real one is made on first use when the app turned it on and `real`
    /// (not with a test transport).
    pub(super) fn handle(&mut self, real: bool) -> Option<Arc<dyn Plan>> {
        if self.plan.is_none() && real && self.real_allowed {
            let dir = turaexcel_account::chatgpt::dir(self.dir.clone())?;
            self.plan = Some(turaexcel_account::chatgpt::plan_in(dir));
        }
        self.plan.clone()
    }

    /// Reads the saved sign-in once (a local file; nothing goes over the network).
    pub(super) fn read_account(&mut self, real: bool) {
        if self.account_read {
            return;
        }
        if let Some(p) = self.handle(real) {
            self.account = p.account().map(|a| Connected { email: a.email, plan_usage: a.plan_usage });
            self.account_read = true;
        }
    }
}
