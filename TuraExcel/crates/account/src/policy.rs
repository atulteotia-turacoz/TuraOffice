//! The organization's account server: an administrator can fix the account server for everyone
//! who uses TuraExcel on a computer, as TuraPPT's organization policy does. The desktop app reads
//! one JSON file at start ([`load`]): the system's ([`system_path`]), in a folder only
//! administrators can write. Without one, `TURAEXCEL_POLICY` may name a file to try a policy out;
//! it never replaces the system's, so a user can't step around the organization's.
//!
//! TuraExcel reads two keys of TuraPPT's policy format and nothing else:
//!
//! ```json
//! {"organization": "Example Ltd", "settings": {"accountServer": "https://accounts.example.com"}}
//! ```
//!
//! A file that can't be read or parsed, or an address [`check_server`] refuses, is reported
//! ([`AccountPolicy::problem`]) and locks nothing.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::check_server;

/// The environment variable that names a policy file in place of the system's.
pub const POLICY_ENV: &str = "TURAEXCEL_POLICY";

/// The largest policy file read, in bytes.
const MAX_POLICY_BYTES: u64 = 1 << 20;

/// What the policy file fixes of the account.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountPolicy {
    /// The organization's name; empty when the file gives none.
    pub organization: String,
    /// The account server everyone must use (normalised by [`check_server`]).
    pub server: Option<String>,
    /// The file it came from.
    pub source: Option<PathBuf>,
    /// Why the file could not be applied, in English.
    pub problem: Option<String>,
}

impl AccountPolicy {
    /// Who set the server, for "Set by {owner}": the organization, else "your organization".
    pub fn owner(&self) -> &str {
        if self.organization.trim().is_empty() { "your organization" } else { self.organization.trim() }
    }
}

/// The system's policy file for TuraExcel.
pub fn system_path() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        Some(PathBuf::from("/Library/Application Support/TuraExcel/policy.json"))
    } else if cfg!(windows) {
        std::env::var_os("ProgramData").map(|data| PathBuf::from(data).join("TuraExcel").join("policy.json"))
    } else {
        Some(PathBuf::from("/etc/turaexcel/policy.json"))
    }
}

/// The system's file when there is one: the variable only names a file where none is installed.
fn chosen_path(system: Option<PathBuf>, named: Option<std::ffi::OsString>) -> Option<PathBuf> {
    system.or_else(|| named.filter(|path| !path.is_empty()).map(PathBuf::from))
}

/// The policy of this computer ([`system_path`], else `TURAEXCEL_POLICY`): `None` when there is
/// neither. A file that can't be read still answers, with the problem.
pub fn load() -> Option<AccountPolicy> {
    let path = chosen_path(system_path().filter(|p| p.is_file()), std::env::var_os(POLICY_ENV))?;
    Some(load_from(&path))
}

/// The policy in the file at `path`.
pub fn load_from(path: &Path) -> AccountPolicy {
    let mut policy = AccountPolicy { source: Some(path.to_path_buf()), ..AccountPolicy::default() };
    let text = match std::fs::metadata(path) {
        Ok(m) if m.len() > MAX_POLICY_BYTES => Err("the policy file is too large".to_string()),
        Ok(_) => std::fs::read_to_string(path).map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    };
    match text {
        Ok(text) => apply(&mut policy, &text),
        Err(e) => policy.problem = Some(format!("Can't read the policy file: {e}")),
    }
    policy
}

/// Reads the two keys TuraExcel uses from the policy text.
fn apply(policy: &mut AccountPolicy, text: &str) {
    let value: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => {
            policy.problem = Some(format!("The policy file isn't valid JSON: {e}"));
            return;
        }
    };
    policy.organization = value["organization"].as_str().unwrap_or_default().trim().to_string();
    match &value["settings"]["accountServer"] {
        Value::Null => {}
        Value::String(s) => match check_server(s) {
            Ok(server) => policy.server = Some(server),
            Err(e) => policy.problem = Some(format!("accountServer: {e}")),
        },
        _ => policy.problem = Some("accountServer: an https:// address, or http:// to this computer".into()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn parsed(text: &str) -> AccountPolicy {
        let mut p = AccountPolicy::default();
        apply(&mut p, text);
        p
    }

    #[test]
    fn the_policy_fixes_the_account_server_and_names_the_organization() {
        let p = parsed(r#"{"organization": " Example Ltd ", "settings": {"accountServer": "HTTPS://Accounts.Example.com/"}}"#);
        assert_eq!(p.server.as_deref(), Some("https://accounts.example.com"));
        assert_eq!(p.owner(), "Example Ltd");
        assert_eq!(p.problem, None);
    }

    #[test]
    fn a_bad_address_or_file_locks_nothing_and_says_why() {
        let p = parsed(r#"{"settings": {"accountServer": "http://accounts.example.com"}}"#);
        assert_eq!(p.server, None);
        assert!(p.problem.unwrap().starts_with("accountServer:"));
        let p = parsed("{not json");
        assert_eq!(p.server, None);
        assert!(p.problem.is_some());
        let p = parsed(r#"{"settings": {"accountServer": 7}}"#);
        assert!(p.server.is_none() && p.problem.is_some());
        // Other keys of TuraPPT's format are left alone.
        let p = parsed(r#"{"settings": {"dark": true}, "disable": ["file.print"]}"#);
        assert_eq!(p, AccountPolicy::default());
        assert_eq!(p.owner(), "your organization");
    }

    #[test]
    fn the_variable_never_replaces_the_systems_file() {
        let system = Some(PathBuf::from("/sys/policy.json"));
        assert_eq!(chosen_path(system.clone(), Some("/tmp/mine.json".into())), system);
        assert_eq!(chosen_path(None, Some("/tmp/mine.json".into())), Some(PathBuf::from("/tmp/mine.json")));
        assert_eq!(chosen_path(None, Some("".into())), None);
    }

    #[test]
    fn a_missing_file_is_a_problem_not_a_panic() {
        let p = load_from(Path::new("/nonexistent/turaexcel/policy.json"));
        assert!(p.problem.is_some() && p.server.is_none());
    }
}
