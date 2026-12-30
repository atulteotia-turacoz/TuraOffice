//! The organization policy: what an administrator fixes for everyone who uses TuraPPT on a
//! computer, without a server. The desktop app reads one JSON file at start ([`load`]): the
//! system's ([`system_path`]), in a folder only administrators can write. Without one,
//! `TURAPPT_POLICY` may name a file to try a policy out; it never replaces the system's, so a
//! user can't step around the organization's.
//!
//! - `organization`: the name shown on Home, in About and beside every locked setting.
//! - `logo`: a PNG or JPEG file, shown with the name on Home and in About.
//! - `templates`: a folder whose presentations and templates (`.pptx`, `.potx`, `.turappt`) File ›
//!   New and Home offer first; each opens as a new, untitled presentation.
//! - `settings`: Preferences values the user can't change ([`LOCKABLE`]); Preferences shows them
//!   greyed, and the app puts them back if anything else changes them.
//! - `disable`: commands the app greys and refuses, by id (`file.print`) or prefix (`insert.*`).
//! - `updateChecks: false`: no update checks; `agents: false`: no AI agents in the window.
//!
//! Paths in the file are relative to the file's folder. A file that can't be read or parsed is
//! reported ([`Policy::problems`]) and applies nothing it couldn't read.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Map, Value, json};

/// The environment variable that names a policy file in place of the system's.
pub const POLICY_ENV: &str = "TURAPPT_POLICY";

/// The Preferences settings a policy can fix, with the values each takes.
pub const LOCKABLE: &[(&str, &str)] = &[
    ("dark", "true or false"),
    ("uiScale", "0.75 to 1.75"),
    ("language", "auto, en, de, es, fr, it, pt-br or hi"),
    ("units", "inches, centimeters, points or pixels"),
    ("smartGuides", "true or false"),
    ("snapToGrid", "true or false"),
    ("smartQuotes", "true or false"),
    ("autocorrect", "true or false"),
    ("author", "text"),
    ("accountServer", "an https:// address, or http:// to this computer"),
    ("acTwoInitials", "true or false"),
    ("acSentenceCaps", "true or false"),
    ("acDays", "true or false"),
    ("acCapsLock", "true or false"),
    ("acFractions", "true or false"),
    ("acOrdinals", "true or false"),
    ("acLists", "true or false"),
    ("grammarServer", "true or false"),
    ("onlineResources", "true or false"),
];

/// The file extensions a templates folder lists.
const TEMPLATE_EXTENSIONS: &[&str] = &["pptx", "potx", "turappt"];

/// The most templates a folder lists, so a wrong folder can't flood File › New.
const MAX_TEMPLATES: usize = 200;

/// The largest logo file read, in bytes.
const MAX_LOGO_BYTES: u64 = 8 << 20;

/// The policy in effect.
#[derive(Clone, Debug, Default)]
pub struct Policy {
    /// The organization's name; empty when the file gives none.
    pub organization: String,
    /// The file it came from.
    pub source: Option<PathBuf>,
    /// The locked Preferences values, by key ([`LOCKABLE`]).
    pub settings: Map<String, Value>,
    /// Command ids, or prefixes ending in `.*`, the app refuses.
    pub disable: Vec<String>,
    /// Whether the app may check for updates.
    pub update_checks: bool,
    /// Whether AI agents may use the window.
    pub agents: bool,
    /// The templates folder, as given.
    pub templates_dir: Option<PathBuf>,
    /// The templates it holds, sorted by name.
    pub templates: Vec<PathBuf>,
    /// The logo, decoded.
    pub logo: Option<Arc<egui::ColorImage>>,
    /// What could not be applied, for the administrator (`app.policy`) and the log.
    pub problems: Vec<String>,
}

/// The file as written.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PolicyFile {
    #[serde(default)]
    organization: String,
    logo: Option<String>,
    templates: Option<String>,
    #[serde(default)]
    settings: Map<String, Value>,
    #[serde(default)]
    disable: Vec<String>,
    update_checks: Option<bool>,
    agents: Option<bool>,
    #[serde(flatten)]
    other: Map<String, Value>,
}

impl Policy {
    /// No policy: nothing locked, nothing turned off.
    pub fn none() -> Policy {
        Policy { update_checks: true, agents: true, ..Policy::default() }
    }

    /// The policy `text` describes. `base` is the file's folder, for relative paths; `read`
    /// reads a file's bytes and `list` a folder's entries (the disk in the app, a map in tests).
    pub fn parse(
        text: &str,
        base: &Path,
        read: &dyn Fn(&Path) -> Result<Vec<u8>, String>,
        list: &dyn Fn(&Path) -> Result<Vec<PathBuf>, String>,
    ) -> Policy {
        let mut policy = Policy::none();
        let file: PolicyFile = match serde_json::from_str(text) {
            Ok(file) => file,
            Err(error) => {
                policy.problems.push(format!("the policy file is not valid JSON: {error}"));
                return policy;
            }
        };
        policy.organization = file.organization.trim().to_owned();
        for key in file.other.keys() {
            policy.problems.push(format!("unknown key `{key}`"));
        }
        for (key, value) in file.settings {
            match check_setting(&key, &value) {
                Ok(()) => {
                    policy.settings.insert(key, value);
                }
                Err(problem) => policy.problems.push(problem),
            }
        }
        for id in file.disable {
            let id = id.trim().to_owned();
            if id.is_empty() || id.contains(char::is_whitespace) {
                policy.problems.push(format!("`disable` entry `{id}` is not a command id"));
            } else {
                policy.disable.push(id);
            }
        }
        policy.update_checks = file.update_checks.unwrap_or(true);
        policy.agents = file.agents.unwrap_or(true);
        if let Some(logo) = file.logo.filter(|logo| !logo.trim().is_empty()) {
            let path = base.join(logo.trim());
            match read(&path).and_then(|bytes| decode_logo(&bytes)) {
                Ok(image) => policy.logo = Some(Arc::new(image)),
                Err(error) => policy.problems.push(format!("logo {}: {error}", path.display())),
            }
        }
        if let Some(dir) = file.templates.filter(|dir| !dir.trim().is_empty()) {
            let dir = base.join(dir.trim());
            match list(&dir) {
                Ok(mut entries) => {
                    entries.retain(|path| {
                        path.extension().and_then(|e| e.to_str()).is_some_and(|e| TEMPLATE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
                    });
                    entries.sort_by_key(|path| template_name(path).to_lowercase());
                    if entries.len() > MAX_TEMPLATES {
                        policy.problems.push(format!("templates: only the first {MAX_TEMPLATES} of {} files are listed", entries.len()));
                        entries.truncate(MAX_TEMPLATES);
                    }
                    policy.templates = entries;
                }
                Err(error) => policy.problems.push(format!("templates {}: {error}", dir.display())),
            }
            policy.templates_dir = Some(dir);
        }
        policy
    }

    /// Whether a policy is in effect: a file was found.
    pub fn active(&self) -> bool {
        self.source.is_some()
    }

    /// Whether the policy leaves command `id` on.
    pub fn allows(&self, id: &str) -> bool {
        if !self.update_checks && id == "app.checkUpdates" {
            return false;
        }
        !self.disable.iter().any(|rule| match rule.strip_suffix('*') {
            Some(prefix) => id.starts_with(prefix),
            None => rule == id,
        })
    }

    /// Whether the policy fixes Preferences setting `key`.
    pub fn locks(&self, key: &str) -> bool {
        self.settings.contains_key(key)
    }

    /// Who set what the policy fixes, as a locked setting and a refused command say it.
    pub fn owner(&self) -> String {
        if self.organization.is_empty() { tl!("your organization").to_owned() } else { self.organization.clone() }
    }

    /// What `app.policy` answers.
    pub fn describe(&self) -> Value {
        json!({
            "active": self.active(),
            "source": self.source.as_ref().map(|path| path.display().to_string()),
            "organization": self.organization,
            "settings": self.settings,
            "disable": self.disable,
            "updateChecks": self.update_checks,
            "agents": self.agents,
            "logo": self.logo.is_some(),
            "templatesFolder": self.templates_dir.as_ref().map(|path| path.display().to_string()),
            "templates": self.templates.iter().map(|path| path.display().to_string()).collect::<Vec<_>>(),
            "problems": self.problems,
        })
    }
}

/// The name a template shows: its file name without the extension.
pub fn template_name(path: &Path) -> String {
    path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Whether `value` is a value Preferences takes for `key`.
fn check_setting(key: &str, value: &Value) -> Result<(), String> {
    let wrong = |expected: &str| Err(format!("setting `{key}` must be {expected}, not {value}"));
    match key {
        "uiScale" => match value.as_f64() {
            Some(scale) if (0.75..=1.75).contains(&scale) => Ok(()),
            _ => wrong("a number from 0.75 to 1.75"),
        },
        "language" => match value.as_str() {
            Some(code) if code == crate::i18n::AUTO || crate::i18n::Lang::from_code(code).is_some() => Ok(()),
            _ => wrong("auto or a language this build has"),
        },
        "units" => match value.as_str() {
            Some("inches" | "centimeters" | "points" | "pixels") => Ok(()),
            _ => wrong("inches, centimeters, points or pixels"),
        },
        "accountServer" => match value.as_str() {
            Some(address) if address.trim().is_empty() || turappt_account::check_server(address).is_ok() => Ok(()),
            _ => wrong("an https:// address, or http:// to this computer"),
        },
        "author" => match value.as_str() {
            Some(name) if name.chars().count() <= 256 => Ok(()),
            _ => wrong("a name of at most 256 characters"),
        },
        key if LOCKABLE.iter().any(|(lockable, _)| *lockable == key) => {
            if value.is_boolean() {
                Ok(())
            } else {
                wrong("true or false")
            }
        }
        _ => Err(format!("setting `{key}` can't be locked; these can: {}", LOCKABLE.iter().map(|(key, _)| *key).collect::<Vec<_>>().join(", "))),
    }
}

fn decode_logo(bytes: &[u8]) -> Result<egui::ColorImage, String> {
    let image = turappt_render::decode_image(bytes).ok_or("not a PNG or JPEG picture")?;
    let size = [image.width() as usize, image.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
}

/// Where the system keeps the policy file: `/Library/Application Support/TuraPPT/policy.json` on
/// macOS, `%ProgramData%\TuraPPT\policy.json` on Windows and `/etc/turappt/policy.json`
/// elsewhere.
pub fn system_path() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        Some(PathBuf::from("/Library/Application Support/TuraPPT/policy.json"))
    } else if cfg!(windows) {
        std::env::var_os("ProgramData").map(|data| PathBuf::from(data).join("TuraPPT").join("policy.json"))
    } else {
        Some(PathBuf::from("/etc/turappt/policy.json"))
    }
}

/// The system's policy file ([`system_path`]), else the one `TURAPPT_POLICY` names: `None` when
/// there is neither. A file that can't be read still answers, with the problem.
#[cfg(not(target_arch = "wasm32"))]
pub fn load() -> Option<Policy> {
    let path = chosen_path(system_path().filter(|path| path.is_file()), std::env::var_os(POLICY_ENV))?;
    Some(load_from(&path))
}

/// The system's file when there is one: the variable only names a file where none is installed.
#[cfg(not(target_arch = "wasm32"))]
fn chosen_path(system: Option<PathBuf>, named: Option<std::ffi::OsString>) -> Option<PathBuf> {
    system.or_else(|| named.filter(|path| !path.is_empty()).map(PathBuf::from))
}

/// The policy in the file at `path`.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_from(path: &Path) -> Policy {
    let mut policy = match std::fs::read_to_string(path) {
        Ok(text) => {
            let base = path.parent().map(Path::to_path_buf).unwrap_or_default();
            Policy::parse(&text, &base, &read_logo, &list_folder)
        }
        Err(error) => {
            let mut policy = Policy::none();
            policy.problems.push(format!("{}: {error}", path.display()));
            policy
        }
    };
    policy.source = Some(path.to_path_buf());
    policy
}

#[cfg(not(target_arch = "wasm32"))]
fn read_logo(path: &Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_LOGO_BYTES {
        return Err(format!("{size} bytes; a logo may have at most {MAX_LOGO_BYTES}"));
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

#[cfg(not(target_arch = "wasm32"))]
fn list_folder(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    Ok(entries.filter_map(Result::ok).map(|entry| entry.path()).filter(|path| path.is_file()).collect())
}

#[cfg(test)]
#[path = "policy_tests.rs"]
mod tests;
