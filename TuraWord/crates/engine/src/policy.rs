//! The organisation's policy for TuraWord on a computer: one JSON file an administrator installs
//! ([`system_path`], a folder only administrators can write), or, where none is installed, the file
//! `TURAWORD_POLICY` names to try a policy out (it never replaces the system's). The same file
//! layout as TuraPPT's: locked settings go under `settings`.
//!
//! TuraWord reads one key so far: `settings.grammarServer = false` turns off grammar checking with
//! the organisation's server (`docs/grammar-check.md` in TuraOffice). A file that can't be read or
//! parsed changes nothing. The browser versions have no policy file.

use std::path::PathBuf;

use serde_json::Value;

/// The environment variable that names a policy file where the system has none.
pub const POLICY_ENV: &str = "TURAWORD_POLICY";

/// Where an administrator installs the policy file.
pub fn system_path() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        Some(PathBuf::from("/Library/Application Support/TuraWord/policy.json"))
    } else if cfg!(windows) {
        std::env::var_os("ProgramData").map(|data| PathBuf::from(data).join("TuraWord").join("policy.json"))
    } else {
        Some(PathBuf::from("/etc/turaword/policy.json"))
    }
}

/// `grammarServer` in a policy file's text: `Some(false)` when the policy turns the server's
/// grammar checking off, `Some(true)` when it says it stays on, `None` when it says nothing (or
/// the text isn't a policy).
pub fn grammar_server_in(text: &str) -> Option<bool> {
    let v: Value = serde_json::from_str(text).ok()?;
    v.get("settings").and_then(|s| s.get("grammarServer")).or_else(|| v.get("grammarServer")).and_then(Value::as_bool)
}

/// The policy file in force: the system's when installed, else the one `TURAWORD_POLICY` names.
#[cfg(not(target_arch = "wasm32"))]
fn chosen_path() -> Option<PathBuf> {
    system_path().filter(|p| p.is_file()).or_else(|| std::env::var_os(POLICY_ENV).filter(|p| !p.is_empty()).map(PathBuf::from))
}

/// Whether the policy lets TuraWord check grammar with the organisation's server (read once).
pub fn grammar_server_allowed() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        static ALLOWED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ALLOWED.get_or_init(|| {
            let Some(path) = chosen_path() else { return true };
            // A policy file is small; a huge one (or anything but a regular file) is not a policy.
            let bytes = crate::io::read_regular_file_within(&path, 1 << 20).unwrap_or_default();
            grammar_server_in(&String::from_utf8_lossy(&bytes)) != Some(false)
        })
    }
    #[cfg(target_arch = "wasm32")]
    true
}

#[cfg(test)]
mod tests {
    use super::grammar_server_in;

    #[test]
    fn the_grammar_server_key_is_read_under_settings_or_on_its_own() {
        assert_eq!(grammar_server_in(r#"{"settings": {"grammarServer": false}}"#), Some(false));
        assert_eq!(grammar_server_in(r#"{"grammarServer": false}"#), Some(false));
        assert_eq!(grammar_server_in(r#"{"settings": {"grammarServer": true}}"#), Some(true));
        assert_eq!(grammar_server_in(r#"{"organization": "Example"}"#), None);
        assert_eq!(grammar_server_in("not json"), None);
        assert_eq!(grammar_server_in(r#"{"settings": {"grammarServer": "no"}}"#), None, "only true or false counts");
    }
}
