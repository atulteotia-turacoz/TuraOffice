//! The app's entry in Claude Desktop's configuration file, so that Claude Desktop, signed in with
//! the person's own Claude plan, can work on the open presentation through `turappt-cli mcp
//! --claude-desktop` (`docs/ai-assistant.md`, "Claude Desktop").
//!
//! The file and its format are Anthropic's (modelcontextprotocol.io, "Connect to local MCP
//! servers"): `{"mcpServers": {"<name>": {"command": "<absolute path>", "args": [...]}}}` in
//! `claude_desktop_config.json` in Claude's settings folder. Claude Desktop reads it when it
//! starts, so a change applies after Claude Desktop is restarted.
//!
//! Only this app's own server entry is ever added, replaced or removed: every other key and every
//! other server stay as they were (their order may change). A file that isn't a JSON object, or
//! whose `mcpServers` isn't one, is refused and left alone. Before a change the old file is copied
//! to `claude_desktop_config.json.bak`, and the new one is written beside it and renamed over it in
//! one step, so Claude Desktop never reads half a file. Claude's own folder is never created: no
//! folder means Claude Desktop isn't installed (or has never run).

use std::ffi::OsString;
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// The file's name in Claude's settings folder.
pub const CONFIG_FILE: &str = "claude_desktop_config.json";
/// The key that holds the servers.
pub const SERVERS: &str = "mcpServers";
/// The largest configuration file read; a real one is a few kilobytes.
pub const MAX_CONFIG_BYTES: u64 = 4 * 1024 * 1024;
/// The folder under Documents that holds the folders Claude Desktop may open and save in.
pub const FOLDER_PARENTS: [&str; 2] = ["TuraOffice", "Claude"];

/// Claude Desktop's configuration file for the platform `platform` (`std::env::consts::OS`), with
/// the environment variables `env`: `~/Library/Application Support/Claude/…` on macOS,
/// `%APPDATA%\Claude\…` on Windows, else `$XDG_CONFIG_HOME/Claude/…` (`~/.config/Claude/…`).
pub fn config_path_for(platform: &str, env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let present = |key: &str| env(key).filter(|v| !v.is_empty()).map(PathBuf::from).filter(|p| p.is_absolute());
    let dir = match platform {
        "macos" => present("HOME")?.join("Library").join("Application Support").join("Claude"),
        "windows" => present("APPDATA")?.join("Claude"),
        _ => present("XDG_CONFIG_HOME").or_else(|| present("HOME").map(|h| h.join(".config")))?.join("Claude"),
    };
    Some(dir.join(CONFIG_FILE))
}

/// [`config_path_for`] this system. Only the desktop app's start-up asks for it; tests give their
/// own path.
pub fn config_path() -> Option<PathBuf> {
    config_path_for(std::env::consts::OS, &|key| std::env::var_os(key))
}

/// The folder Claude Desktop may open and save in for `app_name`:
/// `<Documents>/TuraOffice/Claude/<app_name>` (`<home>/Documents` without a Documents folder).
/// `None` for a relative folder or an app name that isn't one plain path component.
pub fn folder_in(documents: Option<PathBuf>, home: Option<PathBuf>, app_name: &str) -> Option<PathBuf> {
    let plain = !app_name.is_empty() && app_name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !plain {
        return None;
    }
    let documents = documents.filter(|d| d.is_absolute()).or_else(|| home.filter(|h| h.is_absolute()).map(|h| h.join("Documents")))?;
    Some(FOLDER_PARENTS.iter().fold(documents, |path, part| path.join(part)).join(app_name))
}

/// [`folder_in`] this system's folders. Doesn't touch the disk.
pub fn folder(app_name: &str) -> Option<PathBuf> {
    folder_in(dirs::document_dir(), dirs::home_dir(), app_name)
}

/// The server entry: `cli mcp --claude-desktop` with `folder` as its read and write root.
pub fn entry(cli: &Path, folder: &Path) -> Value {
    let folder = folder.to_string_lossy();
    json!({
        "command": cli.to_string_lossy(),
        "args": ["mcp", "--claude-desktop", "--automation-read-root", folder, "--automation-write-root", folder],
    })
}

/// The JSON to add by hand: `{"mcpServers": {name: entry}}`.
pub fn snippet(name: &str, entry: &Value) -> String {
    let mut servers = Map::new();
    servers.insert(name.to_string(), entry.clone());
    let mut root = Map::new();
    root.insert(SERVERS.to_string(), Value::Object(servers));
    serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default()
}

/// Why the file wasn't changed. The messages are English keys the UI translates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// Claude's settings folder doesn't exist.
    NoClaude(PathBuf),
    /// The file isn't JSON.
    Invalid(String),
    /// The file is JSON but not an object.
    NotAnObject,
    /// `mcpServers` is there but isn't an object.
    ServersNotAnObject,
    /// The file is larger than [`MAX_CONFIG_BYTES`].
    TooLarge,
    /// Reading or writing failed.
    Io(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::NoClaude(dir) => {
                write!(f, "Claude Desktop not found: there is no folder {}. Install Claude Desktop and open it once.", dir.display())
            }
            ConfigError::Invalid(e) => write!(
                f,
                "Claude Desktop's configuration file isn't valid JSON ({e}); it was left unchanged. Fix it in Claude Desktop (Settings › Developer › Edit Config)."
            ),
            ConfigError::NotAnObject => f.write_str("Claude Desktop's configuration file isn't a JSON object; it was left unchanged."),
            ConfigError::ServersNotAnObject => {
                f.write_str("\"mcpServers\" in Claude Desktop's configuration file isn't a JSON object; the file was left unchanged.")
            }
            ConfigError::TooLarge => f.write_str("Claude Desktop's configuration file is too large to read; it was left unchanged."),
            ConfigError::Io(e) => write!(f, "Couldn't change Claude Desktop's configuration file: {e}"),
        }
    }
}

impl std::error::Error for ConfigError {}

/// The file's object; whitespace or nothing is an empty one.
fn parse(text: Option<&str>) -> Result<Map<String, Value>, ConfigError> {
    let Some(text) = text.filter(|t| !t.trim().is_empty()) else { return Ok(Map::new()) };
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(root)) => Ok(root),
        Ok(_) => Err(ConfigError::NotAnObject),
        Err(e) => Err(ConfigError::Invalid(e.to_string())),
    }
}

fn servers(root: &Map<String, Value>) -> Result<Option<&Map<String, Value>>, ConfigError> {
    match root.get(SERVERS) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(s)) => Ok(Some(s)),
        Some(_) => Err(ConfigError::ServersNotAnObject),
    }
}

fn render(root: Map<String, Value>) -> String {
    let mut text = serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default();
    text.push('\n');
    text
}

/// The file's new text with `entry` as server `name`, from its text now (`None`: no file). Every
/// other key and server is kept.
pub fn plan_connect(existing: Option<&str>, name: &str, entry: &Value) -> Result<String, ConfigError> {
    let mut root = parse(existing)?;
    let mut list = servers(&root)?.cloned().unwrap_or_default();
    list.insert(name.to_string(), entry.clone());
    root.insert(SERVERS.to_string(), Value::Object(list));
    Ok(render(root))
}

/// The file's new text without server `name`; `None` when it has no such server (nothing to
/// change). Every other key and server is kept.
pub fn plan_disconnect(existing: &str, name: &str) -> Result<Option<String>, ConfigError> {
    let mut root = parse(Some(existing))?;
    let Some(list) = servers(&root)? else { return Ok(None) };
    if !list.contains_key(name) {
        return Ok(None);
    }
    let mut list = list.clone();
    list.remove(name);
    root.insert(SERVERS.to_string(), Value::Object(list));
    Ok(Some(render(root)))
}

/// What a change did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The copy of the file as it was, when there was one.
    pub backup: Option<PathBuf>,
}

/// The backup's path: the file's name with `.bak`.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(OsString::from).unwrap_or_else(|| OsString::from(CONFIG_FILE));
    name.push(".bak");
    path.with_file_name(name)
}

/// The file's text, `None` when there is none. Claude's folder must exist.
fn read(path: &Path) -> Result<Option<String>, ConfigError> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    if !dir.is_dir() {
        return Err(ConfigError::NoClaude(dir.to_path_buf()));
    }
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ConfigError::Io(format!("{}: {e}", path.display()))),
    };
    let mut bytes = Vec::new();
    file.take(MAX_CONFIG_BYTES + 1).read_to_end(&mut bytes).map_err(|e| ConfigError::Io(format!("{}: {e}", path.display())))?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err(ConfigError::TooLarge);
    }
    String::from_utf8(bytes).map(Some).map_err(|e| ConfigError::Invalid(e.to_string()))
}

/// Copies the old file to the backup, then writes `text` beside the file and renames it over it.
fn write(path: &Path, old: Option<&str>, text: &str) -> Result<Change, ConfigError> {
    let io = |e: std::io::Error, p: &Path| ConfigError::Io(format!("{}: {e}", p.display()));
    let backup = match old {
        Some(old) => {
            let bak = backup_path(path);
            std::fs::write(&bak, old).map_err(|e| io(e, &bak))?;
            Some(bak)
        }
        None => None,
    };
    let mut tmp_name = OsString::from(".");
    tmp_name.push(path.file_name().unwrap_or_default());
    tmp_name.push(format!(".{}.tmp", std::process::id()));
    let tmp = path.with_file_name(tmp_name);
    std::fs::write(&tmp, text).map_err(|e| io(e, &tmp))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        io(e, path)
    })?;
    Ok(Change { backup })
}

/// Adds or replaces server `name` with `entry` in the file at `path`.
pub fn connect(path: &Path, name: &str, entry: &Value) -> Result<Change, ConfigError> {
    let old = read(path)?;
    let text = plan_connect(old.as_deref(), name, entry)?;
    write(path, old.as_deref(), &text)
}

/// Removes server `name` from the file at `path`; `None` when it had none (nothing is written).
pub fn disconnect(path: &Path, name: &str) -> Result<Option<Change>, ConfigError> {
    let Some(old) = read(path)? else { return Ok(None) };
    let Some(text) = plan_disconnect(&old, name)? else { return Ok(None) };
    write(path, Some(&old), &text).map(Some)
}

/// Where the app stands in Claude Desktop's configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Claude's settings folder doesn't exist.
    NoClaude,
    /// No entry for the app.
    NotConnected,
    /// The app's entry is there; `current` when it is the entry the app would write now (another
    /// install's path, or other arguments, are outdated).
    Connected { current: bool },
    /// The file can't be read or isn't a valid configuration.
    Unreadable(String),
}

/// The app's status in the file at `path`, comparing its entry `name` with `entry`.
pub fn status(path: &Path, name: &str, entry: &Value) -> Status {
    let text = match read(path) {
        Ok(text) => text,
        Err(ConfigError::NoClaude(_)) => return Status::NoClaude,
        Err(e) => return Status::Unreadable(e.to_string()),
    };
    let root = match parse(text.as_deref()) {
        Ok(root) => root,
        Err(e) => return Status::Unreadable(e.to_string()),
    };
    match servers(&root) {
        Ok(Some(list)) => match list.get(name) {
            Some(found) => Status::Connected { current: found == entry },
            None => Status::NotConnected,
        },
        Ok(None) => Status::NotConnected,
        Err(e) => Status::Unreadable(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// A fresh folder standing in for Claude's settings folder.
    fn claude_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("turappt-claude-desktop-{tag}-{}", std::process::id())).join("Claude");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn ours() -> Value {
        entry(Path::new("/Apps/TuraPPT.app/Contents/MacOS/turappt-cli"), Path::new("/Users/x/Documents/TuraOffice/Claude/TuraPPT"))
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    const OTHERS: &str = r#"{"globalShortcut": "Ctrl+Space", "mcpServers": {"filesystem": {"command": "npx", "args": ["-y", "server"], "env": {"A": "1"}}}, "theme": {"dark": true}}"#;

    #[test]
    fn config_paths_follow_each_platform() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v));
        let mac = config_path_for("macos", &env(&[("HOME", "/Users/x")])).unwrap();
        assert_eq!(mac, Path::new("/Users/x/Library/Application Support/Claude/claude_desktop_config.json"));
        let linux = config_path_for("linux", &env(&[("HOME", "/home/x")])).unwrap();
        assert_eq!(linux, Path::new("/home/x/.config/Claude/claude_desktop_config.json"));
        let xdg = config_path_for("linux", &env(&[("HOME", "/home/x"), ("XDG_CONFIG_HOME", "/cfg")])).unwrap();
        assert_eq!(xdg, Path::new("/cfg/Claude/claude_desktop_config.json"));
        assert_eq!(config_path_for("linux", &env(&[("HOME", "/home/x"), ("XDG_CONFIG_HOME", "")])), Some(linux));
        assert_eq!(config_path_for("macos", &env(&[])), None, "no home, no path");
        assert_eq!(config_path_for("macos", &env(&[("HOME", "relative")])), None);
        #[cfg(windows)]
        {
            let win = config_path_for("windows", &env(&[("APPDATA", r"C:\Users\x\AppData\Roaming")])).unwrap();
            assert_eq!(win, Path::new(r"C:\Users\x\AppData\Roaming\Claude\claude_desktop_config.json"));
        }
        #[cfg(not(windows))]
        assert!(config_path_for("windows", &env(&[("APPDATA", "/roaming")])).unwrap().ends_with("Claude/claude_desktop_config.json"));
    }

    #[test]
    fn the_folder_is_under_documents_and_names_must_be_plain() {
        let f = folder_in(Some(PathBuf::from("/Users/x/Documents")), None, "TuraPPT").unwrap();
        assert_eq!(f, Path::new("/Users/x/Documents/TuraOffice/Claude/TuraPPT"));
        assert_eq!(folder_in(None, Some(PathBuf::from("/home/x")), "TuraPPT").unwrap(), Path::new("/home/x/Documents/TuraOffice/Claude/TuraPPT"));
        assert_eq!(folder_in(Some(PathBuf::from("/d")), None, "../x"), None);
        assert_eq!(folder_in(Some(PathBuf::from("rel")), None, "TuraPPT"), None);
    }

    // Connecting adds only our server: the other servers and keys stay, with their values.
    #[test]
    fn connect_keeps_every_other_server_and_key() {
        let text = plan_connect(Some(OTHERS), "turappt", &ours()).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        let before: Value = serde_json::from_str(OTHERS).unwrap();
        assert_eq!(v[SERVERS]["turappt"], ours());
        assert_eq!(v[SERVERS]["filesystem"], before[SERVERS]["filesystem"]);
        assert_eq!(v["globalShortcut"], before["globalShortcut"]);
        assert_eq!(v["theme"], before["theme"]);
        assert_eq!(v.as_object().unwrap().len(), before.as_object().unwrap().len());
        assert!(text.ends_with('\n'));
        // No file, or an empty one: just our server.
        for empty in [None, Some(""), Some("  \n")] {
            let v: Value = serde_json::from_str(&plan_connect(empty, "turappt", &ours()).unwrap()).unwrap();
            assert_eq!(v, json!({"mcpServers": {"turappt": ours()}}));
        }
        // A stale entry of ours is replaced, not doubled.
        let stale = r#"{"mcpServers": {"turappt": {"command": "/old/turappt-cli", "args": ["mcp"]}, "x": {"command": "y"}}}"#;
        let v: Value = serde_json::from_str(&plan_connect(Some(stale), "turappt", &ours()).unwrap()).unwrap();
        assert_eq!(v[SERVERS]["turappt"], ours());
        assert_eq!(v[SERVERS].as_object().unwrap().len(), 2);
    }

    #[test]
    fn what_is_not_a_configuration_is_refused() {
        assert!(matches!(plan_connect(Some("{\"mcpServers\": "), "turappt", &ours()), Err(ConfigError::Invalid(_))));
        assert_eq!(plan_connect(Some("[1]"), "turappt", &ours()), Err(ConfigError::NotAnObject));
        assert_eq!(plan_connect(Some(r#"{"mcpServers": []}"#), "turappt", &ours()), Err(ConfigError::ServersNotAnObject));
        assert_eq!(plan_disconnect(r#"{"mcpServers": 3}"#, "turappt"), Err(ConfigError::ServersNotAnObject));
        assert!(matches!(plan_disconnect("nope", "turappt"), Err(ConfigError::Invalid(_))));
    }

    #[test]
    fn disconnect_removes_only_our_server() {
        let with_ours = plan_connect(Some(OTHERS), "turappt", &ours()).unwrap();
        let v: Value = serde_json::from_str(&plan_disconnect(&with_ours, "turappt").unwrap().unwrap()).unwrap();
        assert_eq!(v, serde_json::from_str::<Value>(OTHERS).unwrap());
        assert_eq!(plan_disconnect(OTHERS, "turappt").unwrap(), None, "nothing of ours: nothing to change");
        assert_eq!(plan_disconnect("{}", "turappt").unwrap(), None);
    }

    // The file on disk: a backup with the old bytes, the new file in place, no temporary file left.
    #[test]
    fn connect_and_disconnect_write_the_file_with_a_backup() {
        let dir = claude_dir("write");
        let path = dir.join(CONFIG_FILE);
        std::fs::write(&path, OTHERS).unwrap();
        assert_eq!(status(&path, "turappt", &ours()), Status::NotConnected);
        let change = connect(&path, "turappt", &ours()).unwrap();
        assert_eq!(change.backup.as_deref(), Some(backup_path(&path).as_path()));
        assert_eq!(std::fs::read_to_string(backup_path(&path)).unwrap(), OTHERS);
        assert_eq!(status(&path, "turappt", &ours()), Status::Connected { current: true });
        let other = entry(Path::new("/elsewhere/turappt-cli"), Path::new("/f"));
        assert_eq!(status(&path, "turappt", &other), Status::Connected { current: false });
        assert_eq!(files_in(&dir), [CONFIG_FILE.to_string(), format!("{CONFIG_FILE}.bak")]);

        let connected = std::fs::read_to_string(&path).unwrap();
        assert!(disconnect(&path, "turappt").unwrap().is_some());
        assert_eq!(std::fs::read_to_string(backup_path(&path)).unwrap(), connected);
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v, serde_json::from_str::<Value>(OTHERS).unwrap());
        assert_eq!(disconnect(&path, "turappt").unwrap(), None, "already gone");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    // No file yet: it is made, and there is nothing to back up.
    #[test]
    fn connect_makes_a_missing_file() {
        let dir = claude_dir("new");
        let path = dir.join(CONFIG_FILE);
        assert_eq!(connect(&path, "turappt", &ours()).unwrap().backup, None);
        assert_eq!(files_in(&dir), [CONFIG_FILE.to_string()]);
        assert_eq!(disconnect(&dir.join("missing.json"), "turappt").unwrap(), None);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    // A file that isn't valid JSON is never overwritten: no backup, no temporary file.
    #[test]
    fn invalid_json_on_disk_is_left_alone() {
        let dir = claude_dir("invalid");
        let path = dir.join(CONFIG_FILE);
        let broken = "{\"mcpServers\": {\"filesystem\": ";
        std::fs::write(&path, broken).unwrap();
        assert!(matches!(connect(&path, "turappt", &ours()), Err(ConfigError::Invalid(_))));
        assert!(matches!(disconnect(&path, "turappt"), Err(ConfigError::Invalid(_))));
        assert!(matches!(status(&path, "turappt", &ours()), Status::Unreadable(_)));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
        assert_eq!(files_in(&dir), [CONFIG_FILE.to_string()]);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    // Without Claude's folder nothing is created: Claude Desktop isn't there.
    #[test]
    fn a_missing_claude_folder_is_refused() {
        let dir = claude_dir("none");
        let gone = dir.join("NotClaude").join(CONFIG_FILE);
        assert!(matches!(connect(&gone, "turappt", &ours()), Err(ConfigError::NoClaude(_))));
        assert_eq!(status(&gone, "turappt", &ours()), Status::NoClaude);
        assert!(!dir.join("NotClaude").exists());
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn the_snippet_is_the_entry_under_mcp_servers() {
        let v: Value = serde_json::from_str(&snippet("turappt", &ours())).unwrap();
        assert_eq!(v, json!({"mcpServers": {"turappt": ours()}}));
        assert_eq!(ours()["args"][0], "mcp");
        assert_eq!(ours()["args"][1], "--claude-desktop");
    }
}
