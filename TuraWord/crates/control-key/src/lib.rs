//! The control channel's token file, one rule for the app (which writes it) and the MCP bridge
//! (which reads it): `<settings>/control-key.<instance>`. See `docs/control-protocol.md`, Token.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use std::path::{Path, PathBuf};

/// The folder the desktop app chose before any of its state was read: a Launcher-selected
/// Nightly profile (`launch_profile`). Set once, at startup, before the first [`settings_dir`]
/// call; tests and the CLI leave it unset.
static CHOSEN: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Point [`settings_dir`] at `dir` for this process. Fails when a folder was already chosen.
pub fn use_settings_dir(dir: PathBuf) -> Result<(), String> {
    CHOSEN.set(dir).map_err(|_| "the settings folder was already selected".into())
}

/// The app's settings folder (preferences, logs, token files): macOS
/// `~/Library/Application Support/TuraWord`, Windows `%APPDATA%\TuraWord`, otherwise
/// `$XDG_CONFIG_HOME/turaword` or `~/.config/turaword` (or the `wordcraft` folder there, the
/// name before the rename, while that one exists and `turaword` doesn't: see [`LEGACY_DIR_NAME`]).
/// A folder chosen by the app through [`use_settings_dir`] wins: it is a launch decision, not
/// an environment variable a child or a wrapper might have inherited. `TURAWORD_PROFILE_DIR`
/// (or the former `WORDCRAFT_PROFILE_DIR`) overrides the entire folder for isolated runs otherwise.
pub fn settings_dir() -> Option<PathBuf> {
    settings_dir_with(CHOSEN.get(), |k| std::env::var_os(k), Path::is_dir)
}

/// The variables that override the settings folder, the current name first. `WORDCRAFT_PROFILE_DIR`
/// is the name from before the rename to TuraWord, still read so existing scripts keep working.
pub const PROFILE_DIR_VARS: [&str; 2] = ["TURAWORD_PROFILE_DIR", "WORDCRAFT_PROFILE_DIR"];

/// The settings folder's name on Linux and the BSDs before the rename to TuraWord. A user who has
/// it and no `turaword` folder yet keeps using it, so their settings, recovery copies and custom
/// dictionary stay where they are. (macOS and Windows already used `TuraWord`.)
pub const LEGACY_DIR_NAME: &str = "wordcraft";

fn settings_dir_with(
    chosen: Option<&PathBuf>,
    mut env: impl FnMut(&str) -> Option<std::ffi::OsString>,
    is_dir: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if let Some(path) = chosen {
        return Some(path.clone());
    }
    if let Some(path) = PROFILE_DIR_VARS.iter().find_map(|k| env(k).filter(|p| !p.is_empty())) {
        return Some(PathBuf::from(path));
    }
    platform_settings_dir_for(env, is_dir)
}

/// The platform's own folder, when nothing chose one (see [`settings_dir`]).
#[cfg(test)]
fn platform_settings_dir() -> Option<PathBuf> {
    platform_settings_dir_for(|k| std::env::var_os(k), Path::is_dir)
}

fn platform_settings_dir_for(mut env: impl FnMut(&str) -> Option<std::ffi::OsString>, is_dir: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        env("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/TuraWord"))
    } else if cfg!(windows) {
        env("APPDATA").map(|a| PathBuf::from(a).join("TuraWord"))
    } else {
        let base = env("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| env("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(unix_dir_in(&base, is_dir))
    }
}

/// `<base>/turaword`, or `<base>/wordcraft` when only that one exists ([`LEGACY_DIR_NAME`]).
fn unix_dir_in(base: &Path, is_dir: impl Fn(&Path) -> bool) -> PathBuf {
    let current = base.join("turaword");
    let legacy = base.join(LEGACY_DIR_NAME);
    if !is_dir(&current) && is_dir(&legacy) { legacy } else { current }
}

/// The prefix of the control channel's environment variables (`<PREFIX>_CONTROL_PORT`,
/// `_CONTROL_TOKEN`, `_CONTROL_TOKEN_FILE`): `TURAWORD`, or `WORDCRAFT`, the name before the rename,
/// when only variables with that prefix are set, so scripts written for it keep working.
pub fn control_env_prefix() -> &'static str {
    control_env_prefix_with(|k| std::env::var_os(k))
}

fn control_env_prefix_with(env: impl Fn(&str) -> Option<std::ffi::OsString>) -> &'static str {
    let any_set = |prefix: &str| {
        ["CONTROL_PORT", "CONTROL_TOKEN", "CONTROL_TOKEN_FILE"].iter().any(|name| env(&format!("{prefix}_{name}")).is_some_and(|v| !v.is_empty()))
    };
    if !any_set("TURAWORD") && any_set("WORDCRAFT") { "WORDCRAFT" } else { "TURAWORD" }
}

/// The environment variable `name` (`TURAWORD_…`), or the same variable with the prefix it had
/// before the rename (`WORDCRAFT_…`) when the new one is unset. Empty values count as set.
pub fn env_var_os(name: &str) -> Option<std::ffi::OsString> {
    env_var_os_with(name, |k| std::env::var_os(k))
}

fn env_var_os_with(name: &str, env: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<std::ffi::OsString> {
    env(name).or_else(|| name.strip_prefix("TURAWORD_").and_then(|rest| env(&format!("WORDCRAFT_{rest}"))))
}

/// [`env_var_os`] as a `String`; `None` when unset or not Unicode.
pub fn env_var(name: &str) -> Option<String> {
    env_var_os(name).and_then(|v| v.into_string().ok())
}

/// The `instance-id=` value of a `/.flatpak-info` file, only when it is `[A-Za-z0-9_-]+` (it
/// becomes part of a file name).
pub fn parse_instance_id(info: &str) -> Option<String> {
    let v = info.lines().find_map(|l| l.strip_prefix("instance-id="))?.trim();
    (!v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')).then(|| v.to_string())
}

/// The Flatpak instance id, or `None` outside Flatpak.
pub fn instance_id() -> Option<String> {
    parse_instance_id(&std::fs::read_to_string("/.flatpak-info").ok()?)
}

/// The token file `<settings>/control-key.<instance>`, with `<instance>` the Flatpak instance id
/// or `local-<port>`.
pub fn key_path(settings: &Path, port: u16) -> PathBuf {
    key_path_for(settings, instance_id().as_deref(), port)
}

fn key_path_for(settings: &Path, instance: Option<&str>, port: u16) -> PathBuf {
    match instance {
        Some(id) => settings.join(format!("control-key.{id}")),
        None => settings.join(format!("control-key.local-{port}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn instance_id_only_safe_values() {
        assert_eq!(parse_instance_id("[Instance]\ninstance-id=abc_123-X\n").as_deref(), Some("abc_123-X"));
        assert_eq!(parse_instance_id("instance-id= 42 \n").as_deref(), Some("42"));
        // It ends up in a file name.
        assert_eq!(parse_instance_id("instance-id=../etc\n"), None);
        assert_eq!(parse_instance_id("instance-id=a/b\n"), None);
        assert_eq!(parse_instance_id("instance-id=a b\n"), None);
        assert_eq!(parse_instance_id("instance-id=..\n"), None);
        assert_eq!(parse_instance_id("instance-id=\n"), None);
        assert_eq!(parse_instance_id("app=com.turacoz.turaword\n"), None);
    }

    #[test]
    fn a_chosen_folder_wins_over_the_environment() {
        // The chosen folder is process-wide and set once, so this test only reads the rule when
        // nothing chose one (the crate's own tests and the CLI never do).
        if CHOSEN.get().is_none() {
            assert_eq!(settings_dir(), super::platform_settings_dir());
            assert!(use_settings_dir(PathBuf::from("/chosen/profile")).is_ok());
            assert_eq!(settings_dir().as_deref(), Some(std::path::Path::new("/chosen/profile")));
            assert!(use_settings_dir(PathBuf::from("/other")).is_err(), "the folder is selected once");
        }
    }

    #[test]
    fn key_file_per_instance() {
        let dir = Path::new("/settings/turaword");
        assert_eq!(key_path_for(dir, Some("1234"), 7981), dir.join("control-key.1234"));
        assert_eq!(key_path_for(dir, None, 7981), dir.join("control-key.local-7981"));
        assert_eq!(key_path_for(dir, None, 7982), dir.join("control-key.local-7982"));
        if instance_id().is_none() {
            assert_eq!(key_path(dir, 7981), dir.join("control-key.local-7981"));
        }
    }

    #[test]
    fn settings_dir_is_the_apps_folder() {
        let no_dirs = |_: &Path| false;
        let default_dir = settings_dir_with(
            None,
            |key| match key {
                "HOME" | "APPDATA" | "XDG_CONFIG_HOME" => Some("/tmp/base".into()),
                _ => None,
            },
            no_dirs,
        )
        .expect("settings_dir should return Some when platform env var is set");
        let default_name = default_dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
        assert!(default_name == "turaword" || default_name == "TuraWord", "{}", default_dir.display());
        assert_eq!(settings_dir_with(None, |_| None, no_dirs), None);

        let override_dir = settings_dir_with(None, |key| (key == "TURAWORD_PROFILE_DIR").then(|| "/tmp/profile".into()), no_dirs);
        assert_eq!(override_dir.as_deref(), Some(Path::new("/tmp/profile")));

        let empty_override = settings_dir_with(
            None,
            |key| match key {
                "TURAWORD_PROFILE_DIR" => Some("".into()),
                "HOME" | "APPDATA" | "XDG_CONFIG_HOME" => Some("/tmp/base".into()),
                _ => None,
            },
            no_dirs,
        );
        assert_eq!(empty_override, Some(default_dir));
    }

    #[test]
    fn the_former_profile_variable_still_overrides_and_the_new_one_wins() {
        let no_dirs = |_: &Path| false;
        let old = settings_dir_with(None, |key| (key == "WORDCRAFT_PROFILE_DIR").then(|| "/tmp/old".into()), no_dirs);
        assert_eq!(old.as_deref(), Some(Path::new("/tmp/old")));
        let both = settings_dir_with(
            None,
            |key| match key {
                "TURAWORD_PROFILE_DIR" => Some("/tmp/new".into()),
                "WORDCRAFT_PROFILE_DIR" => Some("/tmp/old".into()),
                _ => None,
            },
            no_dirs,
        );
        assert_eq!(both.as_deref(), Some(Path::new("/tmp/new")));
    }

    #[test]
    fn former_variable_names_are_read_when_the_new_ones_are_unset() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| (*v).into());
        assert_eq!(env_var_os_with("TURAWORD_REGION", env(&[("WORDCRAFT_REGION", "de-DE")])), Some("de-DE".into()));
        assert_eq!(env_var_os_with("TURAWORD_REGION", env(&[("TURAWORD_REGION", "fr-FR"), ("WORDCRAFT_REGION", "de-DE")])), Some("fr-FR".into()));
        assert_eq!(env_var_os_with("TURAWORD_REGION", env(&[])), None);
        assert_eq!(env_var_os_with("LC_ALL", env(&[("WORDCRAFT_LC_ALL", "x")])), None, "only TURAWORD_ names have a former name");

        assert_eq!(control_env_prefix_with(env(&[])), "TURAWORD");
        assert_eq!(control_env_prefix_with(env(&[("WORDCRAFT_CONTROL_PORT", "7981")])), "WORDCRAFT");
        assert_eq!(control_env_prefix_with(env(&[("WORDCRAFT_CONTROL_TOKEN", "t"), ("TURAWORD_CONTROL_PORT", "7981")])), "TURAWORD");
        assert_eq!(control_env_prefix_with(env(&[("WORDCRAFT_CONTROL_PORT", "")])), "TURAWORD");
    }

    #[test]
    fn an_existing_wordcraft_folder_is_kept_until_a_turaword_one_exists() {
        let base = Path::new("/home/u/.config");
        // A new user: the new name.
        assert_eq!(unix_dir_in(base, |_| false), base.join("turaword"));
        // Settings from before the rename and none since: the old folder.
        assert_eq!(unix_dir_in(base, |p| p == base.join("wordcraft")), base.join("wordcraft"));
        // Both: the new one wins.
        assert_eq!(unix_dir_in(base, |_| true), base.join("turaword"));
        // On a real disk too.
        let dir = std::env::temp_dir().join(format!("turaword-settings-legacy-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("wordcraft")).unwrap();
        assert_eq!(unix_dir_in(&dir, Path::is_dir), dir.join("wordcraft"));
        std::fs::create_dir_all(dir.join("turaword")).unwrap();
        assert_eq!(unix_dir_in(&dir, Path::is_dir), dir.join("turaword"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
