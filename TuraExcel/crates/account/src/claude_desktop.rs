//! "Use with Claude Desktop": TuraExcel's entry in Claude Desktop's configuration file.
//!
//! Claude Desktop starts the local MCP servers listed under `mcpServers` in
//! `claude_desktop_config.json` (macOS `~/Library/Application Support/Claude/`, Windows
//! `%APPDATA%\Claude\`, Linux `~/.config/Claude/`; Anthropic's "Connect to local MCP servers"
//! guide on modelcontextprotocol.io). Connecting adds one entry, `turaexcel`, that runs the
//! installed `turaexcel-cli mcp --claude-desktop` with the Claude folder as its automation roots;
//! disconnecting removes only that entry. Every other key and server in the file is kept, the old
//! file is copied to `claude_desktop_config.json.bak` first, and the new one replaces it in one
//! step (a temporary file in the same folder, then a rename). A file that isn't a JSON object is
//! refused and left as it is.
//!
//! Nothing here finds the real file on its own except [`config_path`], which only the desktop
//! app's `main` calls; everything else takes the path, so tests use temporary folders.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// The entry's name under `mcpServers`.
pub const SERVER_NAME: &str = "turaexcel";
/// The configuration file's name in Claude Desktop's folder.
pub const CONFIG_FILE: &str = "claude_desktop_config.json";
/// The largest configuration file read.
const MAX_CONFIG: u64 = 4 * 1024 * 1024;

/// Why the configuration file can't be changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// Claude Desktop's folder doesn't exist: it isn't installed (or never ran) for this user.
    NoClaude(PathBuf),
    /// The file isn't JSON, or not the shape Claude Desktop reads; it was left as it is.
    Invalid(String),
    /// Reading or writing failed.
    Io(String),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoClaude(dir) => {
                write!(f, "Claude Desktop not found: there is no {} folder. Install Claude Desktop and open it once.", dir.display())
            }
            Self::Invalid(why) => write!(f, "Claude Desktop's configuration file can't be read ({why}); it was left unchanged."),
            Self::Io(why) => f.write_str(why),
        }
    }
}

/// Where the entry stands in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Claude Desktop's folder doesn't exist.
    NoClaude,
    /// No `turaexcel` entry.
    NotConnected,
    /// The entry is there; `current` when it is exactly the entry this install would write.
    Connected { current: bool },
    /// The file couldn't be read or isn't valid.
    Unreadable(String),
}

/// Claude Desktop's configuration file for `platform` (`std::env::consts::OS`), with environment
/// variables from `env`.
pub fn config_path_for(platform: &str, env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |key: &str| env(key).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = match platform {
        "macos" => set("HOME")?.join("Library/Application Support/Claude"),
        "windows" => set("APPDATA")?.join("Claude"),
        _ => set("XDG_CONFIG_HOME").or_else(|| set("HOME").map(|h| h.join(".config")))?.join("Claude"),
    };
    Some(dir.join(CONFIG_FILE))
}

/// [`config_path_for`] this system. Only the desktop app's `main` calls it.
pub fn config_path() -> Option<PathBuf> {
    config_path_for(std::env::consts::OS, &|key| std::env::var_os(key))
}

/// The folder Claude Desktop may open files from and save to: `Documents/TuraOffice/Claude/TuraExcel`
/// in the home folder of `env`.
pub fn agent_folder_for(platform: &str, env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let home = if platform == "windows" { env("USERPROFILE").or_else(|| env("HOME")) } else { env("HOME") };
    home.filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join("Documents").join("TuraOffice").join("Claude").join("TuraExcel"))
}

/// [`agent_folder_for`] this system.
pub fn agent_folder() -> Option<PathBuf> {
    agent_folder_for(std::env::consts::OS, &|key| std::env::var_os(key))
}

/// The `turaexcel-cli` beside the running app's executable, if it is there.
pub fn installed_cli() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let cli = exe.parent()?.join(if cfg!(windows) { "turaexcel-cli.exe" } else { "turaexcel-cli" });
    cli.is_file().then_some(cli)
}

/// The entry for `cli` (absolute) with `folder` as both automation roots.
pub fn entry(cli: &Path, folder: &Path) -> Value {
    let folder = folder.display().to_string();
    json!({
        "command": cli.display().to_string(),
        "args": ["mcp", "--claude-desktop", "--automation-read-root", folder, "--automation-write-root", folder],
    })
}

/// The snippet to paste by hand: `{"mcpServers": {name: entry}}`, pretty-printed.
pub fn snippet(name: &str, entry: &Value) -> String {
    let mut servers = Map::new();
    servers.insert(name.into(), entry.clone());
    serde_json::to_string_pretty(&json!({"mcpServers": servers})).unwrap_or_default()
}

/// The file's top-level object; anything else is refused.
fn parse(text: &str) -> Result<Map<String, Value>, ConfigError> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(o)) => Ok(o),
        Ok(_) => Err(ConfigError::Invalid("it is not a JSON object".into())),
        Err(e) => Err(ConfigError::Invalid(format!("not valid JSON: {e}"))),
    }
}

fn render(root: &Map<String, Value>) -> Result<String, ConfigError> {
    let mut text = serde_json::to_string_pretty(root).map_err(|e| ConfigError::Invalid(e.to_string()))?;
    text.push('\n');
    Ok(text)
}

/// The file's text with `name` set to `entry` under `mcpServers`, from `existing` (`None`: no
/// file yet). Every other key and server is kept.
pub fn plan_connect(existing: Option<&str>, name: &str, entry: &Value) -> Result<String, ConfigError> {
    let mut root = parse(existing.unwrap_or(""))?;
    let servers = root.entry("mcpServers").or_insert_with(|| Value::Object(Map::new()));
    let Value::Object(servers) = servers else {
        return Err(ConfigError::Invalid("`mcpServers` is not an object".into()));
    };
    servers.insert(name.into(), entry.clone());
    render(&root)
}

/// The file's text without `name` under `mcpServers`; `None` when there is no such entry (nothing
/// to change).
pub fn plan_disconnect(existing: &str, name: &str) -> Result<Option<String>, ConfigError> {
    let mut root = parse(existing)?;
    match root.get_mut("mcpServers") {
        None => Ok(None),
        Some(Value::Object(servers)) => {
            if servers.remove(name).is_none() {
                return Ok(None);
            }
            render(&root).map(Some)
        }
        Some(_) => Err(ConfigError::Invalid("`mcpServers` is not an object".into())),
    }
}

/// The file's text, `None` when it doesn't exist; Claude's folder must exist.
fn read(path: &Path) -> Result<Option<String>, ConfigError> {
    let dir = path.parent().unwrap_or(Path::new("."));
    if !dir.is_dir() {
        return Err(ConfigError::NoClaude(dir.to_path_buf()));
    }
    match std::fs::metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ConfigError::Io(format!("couldn't read {} ({e})", path.display()))),
        Ok(m) if m.len() > MAX_CONFIG => return Err(ConfigError::Invalid("the file is larger than 4 MiB".into())),
        Ok(_) => {}
    }
    std::fs::read_to_string(path).map(Some).map_err(|e| ConfigError::Invalid(format!("couldn't read {} ({e})", path.display())))
}

/// The backup's path: `claude_desktop_config.json.bak`.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(OsString::from).unwrap_or_default();
    name.push(".bak");
    path.with_file_name(name)
}

/// Copies the old file to the backup, then replaces it with `text` in one step.
fn replace(path: &Path, old: Option<&str>, text: &str) -> Result<(), ConfigError> {
    if let Some(old) = old {
        std::fs::write(backup_path(path), old)
            .map_err(|e| ConfigError::Io(format!("couldn't save the backup {} ({e})", backup_path(path).display())))?;
    }
    let mut tmp_name = path.file_name().map(OsString::from).unwrap_or_default();
    tmp_name.push(format!(".turaexcel-{}.tmp", std::process::id()));
    let tmp = path.with_file_name(tmp_name);
    std::fs::write(&tmp, text).map_err(|e| ConfigError::Io(format!("couldn't write {} ({e})", tmp.display())))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        ConfigError::Io(format!("couldn't replace {} ({e})", path.display()))
    })
}

/// Adds or updates `name` with `entry` in the file at `path`.
pub fn connect(path: &Path, name: &str, entry: &Value) -> Result<(), ConfigError> {
    let old = read(path)?;
    let text = plan_connect(old.as_deref(), name, entry)?;
    replace(path, old.as_deref(), &text)
}

/// Removes `name` from the file at `path`; `Ok(false)` when there was no such entry.
pub fn disconnect(path: &Path, name: &str) -> Result<bool, ConfigError> {
    let Some(old) = read(path)? else { return Ok(false) };
    let Some(text) = plan_disconnect(&old, name)? else { return Ok(false) };
    replace(path, Some(&old), &text)?;
    Ok(true)
}

/// Where `name` stands in the file at `path`, compared with `entry` (what this install writes).
pub fn status(path: &Path, name: &str, entry: Option<&Value>) -> Status {
    let text = match read(path) {
        Err(ConfigError::NoClaude(_)) => return Status::NoClaude,
        Err(e) => return Status::Unreadable(e.to_string()),
        Ok(None) => return Status::NotConnected,
        Ok(Some(text)) => text,
    };
    match parse(&text) {
        Err(e) => Status::Unreadable(e.to_string()),
        Ok(root) => match root.get("mcpServers").and_then(|s| s.get(name)) {
            None => Status::NotConnected,
            Some(found) => Status::Connected { current: entry.is_some_and(|e| e == found) },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v))
    }

    fn sample_entry() -> Value {
        entry(Path::new("/Apps/TuraExcel.app/Contents/MacOS/turaexcel-cli"), Path::new("/home/a/Documents/TuraOffice/Claude/TuraExcel"))
    }

    #[test]
    fn config_path_follows_each_platform() {
        let e = env(&[("HOME", "/Users/a"), ("APPDATA", r"C:\Users\a\AppData\Roaming"), ("XDG_CONFIG_HOME", "/x")]);
        assert_eq!(config_path_for("macos", &e), Some(PathBuf::from("/Users/a/Library/Application Support/Claude/claude_desktop_config.json")));
        assert_eq!(config_path_for("windows", &e), Some(PathBuf::from(r"C:\Users\a\AppData\Roaming").join("Claude").join(CONFIG_FILE)));
        assert_eq!(config_path_for("linux", &e), Some(PathBuf::from("/x/Claude/claude_desktop_config.json")));
        let home_only = env(&[("HOME", "/home/a"), ("XDG_CONFIG_HOME", "")]);
        assert_eq!(config_path_for("linux", &home_only), Some(PathBuf::from("/home/a/.config/Claude/claude_desktop_config.json")));
        assert_eq!(config_path_for("macos", &env(&[])), None);
        assert_eq!(config_path_for("windows", &env(&[("HOME", "/h")])), None, "Windows needs APPDATA");
    }

    #[test]
    fn the_entry_runs_the_cli_for_claude_desktop_inside_the_folder() {
        let e = sample_entry();
        let args: Vec<&str> = e["args"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert_eq!(args[..2], ["mcp", "--claude-desktop"]);
        let read = args.iter().position(|a| *a == "--automation-read-root").unwrap();
        let write = args.iter().position(|a| *a == "--automation-write-root").unwrap();
        assert_eq!(args[read + 1], args[write + 1], "Claude reads and saves in the same folder");
        assert!(snippet(SERVER_NAME, &e).contains("\"turaexcel\""));
    }

    #[test]
    fn connecting_keeps_every_other_server_and_key() {
        let old = r#"{"globalShortcut": "Ctrl+Space", "mcpServers": {"filesystem": {"command": "npx", "args": ["-y", "x"]}}}"#;
        let new: Value = serde_json::from_str(&plan_connect(Some(old), SERVER_NAME, &sample_entry()).unwrap()).unwrap();
        assert_eq!(new["globalShortcut"], "Ctrl+Space");
        assert_eq!(new["mcpServers"]["filesystem"]["command"], "npx");
        assert_eq!(new["mcpServers"][SERVER_NAME], sample_entry());
        // A stale entry of ours is replaced, not doubled.
        let stale = r#"{"mcpServers": {"turaexcel": {"command": "/old/turaexcel-cli", "args": ["mcp"]}}}"#;
        let new: Value = serde_json::from_str(&plan_connect(Some(stale), SERVER_NAME, &sample_entry()).unwrap()).unwrap();
        assert_eq!(new["mcpServers"].as_object().unwrap().len(), 1);
        assert_eq!(new["mcpServers"][SERVER_NAME], sample_entry());
        // No file yet, or an empty one.
        for existing in [None, Some(""), Some("{}")] {
            let new: Value = serde_json::from_str(&plan_connect(existing, SERVER_NAME, &sample_entry()).unwrap()).unwrap();
            assert_eq!(new, json!({"mcpServers": {SERVER_NAME: sample_entry()}}));
        }
    }

    #[test]
    fn a_file_of_another_shape_is_refused() {
        for bad in ["{not json", "[1, 2]", "\"text\"", r#"{"mcpServers": []}"#, r#"{"mcpServers": 3}"#] {
            assert!(matches!(plan_connect(Some(bad), SERVER_NAME, &sample_entry()), Err(ConfigError::Invalid(_))), "{bad}");
        }
        assert!(matches!(plan_disconnect(r#"{"mcpServers": "x"}"#, SERVER_NAME), Err(ConfigError::Invalid(_))));
    }

    #[test]
    fn disconnecting_removes_only_our_entry() {
        let old = r#"{"theme": "dark", "mcpServers": {"filesystem": {"command": "npx"}, "turaexcel": {"command": "/a/turaexcel-cli"}, "turaword": {"command": "/b"}}}"#;
        let new: Value = serde_json::from_str(&plan_disconnect(old, SERVER_NAME).unwrap().unwrap()).unwrap();
        assert_eq!(new, json!({"theme": "dark", "mcpServers": {"filesystem": {"command": "npx"}, "turaword": {"command": "/b"}}}));
        assert_eq!(plan_disconnect(r#"{"mcpServers": {"filesystem": {}}}"#, SERVER_NAME).unwrap(), None);
        assert_eq!(plan_disconnect("{}", SERVER_NAME).unwrap(), None);
    }

    #[test]
    fn writing_keeps_a_backup_and_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CONFIG_FILE);
        assert_eq!(status(&path, SERVER_NAME, Some(&sample_entry())), Status::NotConnected);
        // First connect: no file before, so no backup.
        connect(&path, SERVER_NAME, &sample_entry()).unwrap();
        assert!(!backup_path(&path).exists());
        assert_eq!(status(&path, SERVER_NAME, Some(&sample_entry())), Status::Connected { current: true });
        let other = entry(Path::new("/elsewhere/turaexcel-cli"), Path::new("/f"));
        assert_eq!(status(&path, SERVER_NAME, Some(&other)), Status::Connected { current: false });

        let before = r#"{"mcpServers": {"filesystem": {"command": "npx"}}, "x": 1}"#;
        std::fs::write(&path, before).unwrap();
        connect(&path, SERVER_NAME, &sample_entry()).unwrap();
        assert_eq!(std::fs::read_to_string(backup_path(&path)).unwrap(), before, "the backup holds the old bytes");
        let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");

        let connected = std::fs::read_to_string(&path).unwrap();
        assert!(disconnect(&path, SERVER_NAME).unwrap());
        assert_eq!(std::fs::read_to_string(backup_path(&path)).unwrap(), connected);
        let after: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(after, json!({"mcpServers": {"filesystem": {"command": "npx"}}, "x": 1}));
        assert!(!disconnect(&path, SERVER_NAME).unwrap(), "nothing left to remove");
    }

    #[test]
    fn an_invalid_file_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CONFIG_FILE);
        std::fs::write(&path, "{ broken").unwrap();
        assert!(matches!(connect(&path, SERVER_NAME, &sample_entry()), Err(ConfigError::Invalid(_))));
        assert!(matches!(disconnect(&path, SERVER_NAME), Err(ConfigError::Invalid(_))));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ broken");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "no backup or temporary file");
        assert!(matches!(status(&path, SERVER_NAME, None), Status::Unreadable(_)));
    }

    #[test]
    fn without_claude_desktop_nothing_is_created() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Claude").join(CONFIG_FILE);
        assert!(matches!(connect(&path, SERVER_NAME, &sample_entry()), Err(ConfigError::NoClaude(_))));
        assert!(!dir.path().join("Claude").exists());
        assert_eq!(status(&path, SERVER_NAME, None), Status::NoClaude);
    }

    #[test]
    fn the_agent_folder_is_under_documents() {
        let f = agent_folder_for("macos", &env(&[("HOME", "/Users/a")])).unwrap();
        assert_eq!(f, PathBuf::from("/Users/a/Documents/TuraOffice/Claude/TuraExcel"));
        assert_eq!(agent_folder_for("windows", &env(&[("USERPROFILE", r"C:\Users\a")])).unwrap().parent().unwrap().file_name().unwrap(), "Claude");
        assert_eq!(agent_folder_for("linux", &env(&[])), None);
    }
}
