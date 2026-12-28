//! "Continue with ChatGPT" (desktop only): the person signs in with their own ChatGPT account and
//! TuraExcel uses their ChatGPT plan for AI requests, sent from this computer straight to OpenAI.
//! The sign-in, the tokens and the requests are in `craft-chatgpt-signin` (re-exported as
//! [`signin`]); this module gives it TuraExcel's name, folder and browser.
//!
//! The tokens are kept only on this computer, in `chatgpt/chatgpt-signin.json` in TuraExcel's
//! settings folder, readable only by the person (`0600` on macOS and Linux; on Windows the folder is
//! inside their own profile). They never reach the TuraOffice server and are never logged.
//!
//! The browser version can't sign in: OpenAI requires partner approval for hosted web apps.

use std::path::PathBuf;
use std::sync::Arc;

pub use craft_chatgpt_signin as signin;
pub use craft_chatgpt_signin::{Account, Answer, Model, Plan, ResponseRequest, SignInKind, SignedOut, Turn};

/// The app's name as OpenAI shows it when the person approves the sign-in.
pub const AGENT_NAME: &str = "TuraExcel";
/// Where people review and manage their ChatGPT plan usage.
pub const MANAGE_USAGE_URL: &str = craft_chatgpt_signin::MANAGE_USAGE_URL;

/// TuraExcel's settings folder on `platform` (as the desktop app resolves it without a nightly
/// profile): `~/Library/Application Support/TuraExcel`, `%APPDATA%\TuraExcel`, or
/// `$XDG_CONFIG_HOME/turaexcel` (`~/.config/turaexcel`).
pub fn settings_dir_for(platform: &str, env: &impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    match platform {
        "macos" => env("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/TuraExcel")),
        "windows" => env("APPDATA").map(|a| PathBuf::from(a).join("TuraExcel")),
        _ => env("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| env("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|c| c.join("turaexcel")),
    }
}

/// The folder of the ChatGPT sign-in: `chatgpt` in `settings`, else in this system's settings
/// folder.
pub fn dir(settings: Option<PathBuf>) -> Option<PathBuf> {
    settings.or_else(|| settings_dir_for(std::env::consts::OS, &|k| std::env::var_os(k))).map(|d| d.join("chatgpt"))
}

/// Opens `url` in the system browser. The URL is never logged (it can carry an ID token hint).
fn open_browser(url: &str) -> Result<(), String> {
    open::that_detached(url).map_err(|e| e.kind().to_string())
}

/// ChatGPT plan usage with its tokens in `dir`.
pub fn plan_in(dir: PathBuf) -> Arc<dyn Plan> {
    Arc::new(craft_chatgpt_signin::ChatGpt::new(craft_chatgpt_signin::Config::new(AGENT_NAME, dir), Box::new(open_browser)))
}

/// Opens `url` (Manage usage) in the system browser.
pub fn open_url(url: &str) -> Result<(), String> {
    open_browser(url)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn the_sign_in_lives_in_the_settings_folder() {
        let env = |k: &str| match k {
            "HOME" => Some(std::ffi::OsString::from("/home/u")),
            "APPDATA" => Some(std::ffi::OsString::from("C:/Users/u/AppData/Roaming")),
            _ => None,
        };
        assert_eq!(settings_dir_for("macos", &env), Some(PathBuf::from("/home/u/Library/Application Support/TuraExcel")));
        assert_eq!(settings_dir_for("windows", &env), Some(PathBuf::from("C:/Users/u/AppData/Roaming").join("TuraExcel")));
        assert_eq!(settings_dir_for("linux", &env), Some(PathBuf::from("/home/u/.config/turaexcel")));
        assert_eq!(dir(Some(PathBuf::from("/s"))), Some(PathBuf::from("/s/chatgpt")));
    }
}
