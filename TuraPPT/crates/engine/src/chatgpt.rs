//! ChatGPT with the person's own sign-in ("Continue with ChatGPT"), desktop only: the
//! `craft-chatgpt-signin` crate (`third_party/craft-chatgpt-signin`) with TuraPPT's name and token
//! folder. The tokens stay in `<folder>/chatgpt-signin.json` on this computer (owner-only file);
//! they never go to the TuraOffice server.

use std::path::PathBuf;
use std::sync::Arc;

/// The whole crate, for the rest of its API.
pub use craft_chatgpt_signin as signin;
pub use craft_chatgpt_signin::{
    Account, Answer, ChatGpt, Config, Error, MANAGE_USAGE_URL, Model, Plan, ResponseRequest, SignInKind, SignedOut, Turn,
};

use turappt_account::assist::{AssistError, Prepared};

/// The app's name as ChatGPT shows it on the first sign-in (`agent_name_hint`).
pub const APP_NAME: &str = "TuraPPT";

/// The real ChatGPT sign-in, keeping its tokens in `dir`, opening the system browser.
pub fn plan(dir: PathBuf) -> Arc<dyn Plan> {
    let opener: craft_chatgpt_signin::BrowserOpener = Box::new(|url: &str| open::that_detached(url).map_err(|e| e.kind().to_string()));
    Arc::new(ChatGpt::new(Config::new(APP_NAME, dir), opener))
}

/// The Responses request for what the server prepared: its instructions, the earlier turns, then
/// the new input.
pub fn request(prepared: &Prepared, model: &str) -> ResponseRequest {
    ResponseRequest {
        model: model.to_string(),
        instructions: prepared.instructions.clone(),
        history: prepared.history.iter().map(|t| Turn { role: t.role.clone(), content: t.content.clone() }).collect(),
        input: prepared.input.clone(),
    }
}

/// A sign-in error as the assistant reports it.
pub fn error(e: &Error) -> AssistError {
    AssistError::Plan { code: e.code().to_string(), message: e.to_string() }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use turappt_account::assist::Turn as AssistTurn;

    #[test]
    fn the_request_keeps_history_before_the_input() {
        let p = Prepared {
            instructions: "Be brief.".into(),
            input: "now".into(),
            history: vec![AssistTurn { role: "user".into(), content: "q".into() }, AssistTurn { role: "assistant".into(), content: "a".into() }],
            notice_version: 1,
            max_chars: 10,
        };
        let r = request(&p, "m");
        assert_eq!(r.model, "m");
        assert_eq!(r.instructions, "Be brief.");
        assert_eq!(r.history.len(), 2);
        assert_eq!(r.history[1].role, "assistant");
        assert_eq!(r.input, "now");
        let body = craft_chatgpt_signin::responses::body(&r);
        assert_eq!(body["input"][2]["content"], "now");
        assert_eq!(body["store"], false);
    }

    #[test]
    fn errors_keep_their_codes() {
        let e = error(&Error::UsageLimit);
        assert_eq!(e.kind(), "subscription_sharing_usage_limit_exceeded");
        assert!(e.to_string().contains("Usage limit reached"));
    }
}
