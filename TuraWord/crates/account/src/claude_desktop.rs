//! Use with Claude Desktop: TuraWord's entry in Claude Desktop's configuration file.
//!
//! Claude Desktop starts the local MCP servers its `claude_desktop_config.json` names under
//! `mcpServers` (Anthropic's guide, <https://modelcontextprotocol.io/docs/develop/connect-local-servers>):
//! `{"mcpServers": {"<name>": {"command": "<absolute path>", "args": [...]}}}`, read when Claude
//! Desktop starts. TuraWord adds one entry, `turaword`, that runs `turaword-cli mcp --claude-desktop`
//! with the Claude folder as both automation roots, and removes only that entry again.
//!
//! The file is the person's: every other key and every other server is kept as it is (the key order
//! may change), a file that isn't a JSON object is refused rather than replaced, the old file is kept
//! as `claude_desktop_config.json.bak`, and the new one replaces it in one step (a temporary file in
//! the same folder, then a rename). Claude's own folder is never created: without it Claude Desktop
//! isn't installed (or has never run) and connecting is refused.
//!
//! Only the desktop app asks for the real path ([`config_path`]); tests give their own.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// The server name TuraWord's entry has under `mcpServers` (the app id).
pub const SERVER_NAME: &str = "turaword";
/// The configuration file's name in Claude's folder.
pub const CONFIG_FILE: &str = "claude_desktop_config.json";
/// The largest configuration file read; a real one is a few kilobytes.
const MAX_CONFIG_BYTES: u64 = 4 << 20;
/// The flag that makes `turaword-cli mcp` serve the open window for Claude Desktop.
pub const CLI_FLAG: &str = "--claude-desktop";

/// Why the configuration could not be read or changed. Nothing was written when one is returned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// Claude's folder (the file's parent) does not exist: Claude Desktop isn't installed here.
    NoClaude(PathBuf),
    /// The file isn't JSON; it is left as it is.
    Invalid(String),
    /// The file is JSON but not an object, or `mcpServers` isn't one; it is left as it is.
    Shape(&'static str),
    /// Reading or writing failed.
    Io(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoClaude(dir) => {
                write!(f, "Claude Desktop not found: there is no folder {}. Install Claude Desktop and open it once.", dir.display())
            }
            Self::Invalid(e) => write!(
                f,
                "Claude Desktop's configuration file isn't valid JSON ({e}); it was left as it is. Fix it in Claude Desktop (Settings › Developer › Edit Config) first."
            ),
            Self::Shape(what) => write!(f, "Claude Desktop's configuration file has an unexpected shape ({what}); it was left as it is."),
            Self::Io(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for ConfigError {}

/// Where the entry stands in the configuration file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// No path, or Claude's folder does not exist.
    NoClaude,
    /// Claude Desktop is there; the file has no `turaword` entry.
    NotConnected,
    /// The file has a `turaword` entry; `current` when it runs this install's CLI with the expected
    /// arguments.
    Connected { current: bool },
    /// The file can't be read or isn't a JSON object.
    Unreadable(String),
}

impl Status {
    /// The code scripts see: `noClaude`, `notConnected`, `connected`, `outdated` or `unreadable`.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoClaude => "noClaude",
            Self::NotConnected => "notConnected",
            Self::Connected { current: true } => "connected",
            Self::Connected { current: false } => "outdated",
            Self::Unreadable(_) => "unreadable",
        }
    }
}

/// Claude Desktop's configuration file for the platform `platform` (`std::env::consts::OS`), with
/// environment variables from `env`: `~/Library/Application Support/Claude/…` on macOS,
/// `%APPDATA%\Claude\…` on Windows, else `$XDG_CONFIG_HOME/Claude/…` (`~/.config/Claude/…`).
pub fn config_path_for(platform: &str, env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |key: &str| env(key).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = match platform {
        "macos" => set("HOME")?.join("Library").join("Application Support").join("Claude"),
        "windows" => set("APPDATA")?.join("Claude"),
        _ => set("XDG_CONFIG_HOME").or_else(|| set("HOME").map(|h| h.join(".config")))?.join("Claude"),
    };
    Some(dir.join(CONFIG_FILE))
}

/// [`config_path_for`] this system. Only the desktop app calls it.
pub fn config_path() -> Option<PathBuf> {
    config_path_for(std::env::consts::OS, &|key| std::env::var_os(key))
}

/// The Claude folder for `platform`: `Documents/TuraOffice/Claude/TuraWord` in the home folder
/// (`USERPROFILE` on Windows). Claude Desktop's requests open and save files only there.
pub fn folder_for(platform: &str, env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let home = if platform == "windows" { env("USERPROFILE").or_else(|| env("HOME")) } else { env("HOME") };
    let home = home.filter(|v| !v.is_empty()).map(PathBuf::from)?;
    Some(home.join("Documents").join("TuraOffice").join("Claude").join("TuraWord"))
}

/// [`folder_for`] this system.
pub fn folder() -> Option<PathBuf> {
    folder_for(std::env::consts::OS, &|key| std::env::var_os(key))
}

/// The CLI's file name for `platform`.
pub fn cli_name(platform: &str) -> &'static str {
    if platform == "windows" { "turaword-cli.exe" } else { "turaword-cli" }
}

/// The CLI installed beside the running app (`TuraWord.app/Contents/MacOS/turaword-cli`, the MSI's
/// folder), when it is there.
pub fn installed_cli() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let cli = exe.parent()?.join(cli_name(std::env::consts::OS));
    cli.is_file().then_some(cli)
}

/// TuraWord's entry: the CLI at `cli` with `--claude-desktop` and `folder` as both automation roots.
pub fn entry(cli: &Path, folder: &Path) -> Value {
    let folder = folder.to_string_lossy();
    json!({
        "command": cli.to_string_lossy(),
        "args": ["mcp", CLI_FLAG, "--automation-read-root", folder, "--automation-write-root", folder],
    })
}

/// The JSON to paste into the configuration file by hand.
pub fn snippet(name: &str, entry: &Value) -> String {
    let v = json!({"mcpServers": {name: entry}});
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

fn parse(text: &str) -> Result<Map<String, Value>, ConfigError> {
    // An empty file is what "Edit Config" may leave: it reads as no settings.
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(root)) => Ok(root),
        Ok(_) => Err(ConfigError::Shape("the file is not a JSON object")),
        Err(e) => Err(ConfigError::Invalid(e.to_string())),
    }
}

fn render(root: Map<String, Value>) -> String {
    let mut text = serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default();
    text.push('\n');
    text
}

/// The file's new text with `name` set to `entry` (`existing`: the file's text, `None` when there is
/// no file). Everything else stays as it was.
pub fn plan_connect(existing: Option<&str>, name: &str, entry: &Value) -> Result<String, ConfigError> {
    let mut root = parse(existing.unwrap_or(""))?;
    let servers = root.entry("mcpServers").or_insert_with(|| Value::Object(Map::new()));
    let Value::Object(servers) = servers else { return Err(ConfigError::Shape("`mcpServers` is not an object")) };
    servers.insert(name.to_owned(), entry.clone());
    Ok(render(root))
}

/// The file's new text without `name`; `None` when it has no such entry (nothing to change).
pub fn plan_disconnect(existing: &str, name: &str) -> Result<Option<String>, ConfigError> {
    let mut root = parse(existing)?;
    let Some(servers) = root.get_mut("mcpServers") else { return Ok(None) };
    let Value::Object(servers) = servers else { return Err(ConfigError::Shape("`mcpServers` is not an object")) };
    if servers.remove(name).is_none() {
        return Ok(None);
    }
    Ok(Some(render(root)))
}

/// Where the entry `name` stands in the file at `path` (`None`: no path known), for the CLI at `cli`
/// and the Claude folder `folder`.
pub fn status(path: Option<&Path>, name: &str, cli: Option<&Path>, folder: Option<&Path>) -> Status {
    let Some(path) = path else { return Status::NoClaude };
    if !path.parent().is_some_and(Path::is_dir) {
        return Status::NoClaude;
    }
    let text = match read(path) {
        Ok(None) => return Status::NotConnected,
        Ok(Some(text)) => text,
        Err(e) => return Status::Unreadable(e.to_string()),
    };
    let root = match parse(&text) {
        Ok(root) => root,
        Err(e) => return Status::Unreadable(e.to_string()),
    };
    match root.get("mcpServers").and_then(|s| s.get(name)) {
        None => Status::NotConnected,
        Some(found) => {
            let current = matches!((cli, folder), (Some(cli), Some(folder)) if *found == entry(cli, folder));
            Status::Connected { current }
        }
    }
}

/// The file's text; `None` when there is none. A file over 4 MiB is refused.
fn read(path: &Path) -> Result<Option<String>, ConfigError> {
    use std::io::Read;
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ConfigError::Io(format!("couldn't read {}: {e}", path.display()))),
    };
    let mut text = String::new();
    file.take(MAX_CONFIG_BYTES + 1).read_to_string(&mut text).map_err(|e| ConfigError::Io(format!("couldn't read {}: {e}", path.display())))?;
    if text.len() as u64 > MAX_CONFIG_BYTES {
        return Err(ConfigError::Io(format!("{} is larger than 4 MiB; it was left as it is", path.display())));
    }
    Ok(Some(text))
}

/// The backup's path: the file's name with `.bak` added.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(OsString::from).unwrap_or_default();
    name.push(".bak");
    path.with_file_name(name)
}

/// Keeps the old file as `.bak`, then puts `text` in place in one step.
fn write(path: &Path, old: Option<&str>, text: &str) -> Result<(), ConfigError> {
    let io = |what: &str, e: std::io::Error| ConfigError::Io(format!("couldn't {what}: {e}"));
    if let Some(old) = old {
        std::fs::write(backup_path(path), old).map_err(|e| io(&format!("save the backup {}", backup_path(path).display()), e))?;
    }
    let mut tmp_name = path.file_name().map(OsString::from).unwrap_or_default();
    tmp_name.push(format!(".turaword-{}.tmp", std::process::id()));
    let tmp = path.with_file_name(tmp_name);
    if let Err(e) = std::fs::write(&tmp, text) {
        let _ = std::fs::remove_file(&tmp);
        return Err(io(&format!("write {}", tmp.display()), e));
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        io(&format!("replace {}", path.display()), e)
    })
}

fn claude_folder(path: &Path) -> Result<(), ConfigError> {
    match path.parent() {
        Some(dir) if dir.is_dir() => Ok(()),
        Some(dir) => Err(ConfigError::NoClaude(dir.to_path_buf())),
        None => Err(ConfigError::NoClaude(path.to_path_buf())),
    }
}

/// Adds or replaces the entry `name` in the file at `path`, keeping everything else.
pub fn connect(path: &Path, name: &str, entry: &Value) -> Result<(), ConfigError> {
    claude_folder(path)?;
    let old = read(path)?;
    let text = plan_connect(old.as_deref(), name, entry)?;
    write(path, old.as_deref(), &text)
}

/// Removes only the entry `name` from the file at `path`; `false` when there was none (nothing was
/// written).
pub fn disconnect(path: &Path, name: &str) -> Result<bool, ConfigError> {
    let Some(old) = read(path)? else { return Ok(false) };
    let Some(text) = plan_disconnect(&old, name)? else { return Ok(false) };
    write(path, Some(&old), &text)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A fresh folder in the temporary folder, removed when dropped.
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            static N: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!("turaword-claude-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("Claude")).unwrap();
            Self(dir)
        }
        fn config(&self) -> PathBuf {
            self.0.join("Claude").join(CONFIG_FILE)
        }
        fn files(&self) -> Vec<String> {
            let mut names: Vec<String> =
                std::fs::read_dir(self.0.join("Claude")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn ours() -> Value {
        entry(Path::new("/Apps/TuraWord.app/Contents/MacOS/turaword-cli"), Path::new("/Users/a/Documents/TuraOffice/Claude/TuraWord"))
    }

    const OTHERS: &str =
        r#"{"globalShortcut": "Ctrl+Space", "mcpServers": {"filesystem": {"command": "npx", "args": ["-y", "server"], "env": {"A": "1"}}}}"#;

    #[test]
    fn connecting_keeps_other_servers_and_settings() {
        let text = plan_connect(Some(OTHERS), SERVER_NAME, &ours()).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        let before: Value = serde_json::from_str(OTHERS).unwrap();
        assert_eq!(v["globalShortcut"], before["globalShortcut"]);
        assert_eq!(v["mcpServers"]["filesystem"], before["mcpServers"]["filesystem"]);
        assert_eq!(v["mcpServers"][SERVER_NAME], ours());
        assert_eq!(v["mcpServers"][SERVER_NAME]["args"][1], CLI_FLAG);
        // No file and an empty file both get the one entry.
        for start in [None, Some(""), Some("  \n")] {
            let v: Value = serde_json::from_str(&plan_connect(start, SERVER_NAME, &ours()).unwrap()).unwrap();
            assert_eq!(v, json!({"mcpServers": {SERVER_NAME: ours()}}));
        }
    }

    #[test]
    fn connecting_again_replaces_a_stale_entry_only() {
        let stale = plan_connect(Some(OTHERS), SERVER_NAME, &json!({"command": "/old/turaword-cli", "args": ["mcp"]})).unwrap();
        let v: Value = serde_json::from_str(&plan_connect(Some(&stale), SERVER_NAME, &ours()).unwrap()).unwrap();
        assert_eq!(v["mcpServers"][SERVER_NAME], ours());
        assert_eq!(v["mcpServers"].as_object().unwrap().len(), 2);
    }

    #[test]
    fn files_that_are_not_an_object_are_refused() {
        for bad in ["{not json", "[1, 2]", "\"text\"", r#"{"mcpServers": []}"#, r#"{"mcpServers": "x"}"#] {
            assert!(plan_connect(Some(bad), SERVER_NAME, &ours()).is_err(), "{bad}");
        }
        assert!(matches!(plan_connect(Some("{oops"), SERVER_NAME, &ours()), Err(ConfigError::Invalid(_))));
        assert!(plan_disconnect(r#"{"mcpServers": 3}"#, SERVER_NAME).is_err());
    }

    #[test]
    fn disconnecting_removes_only_ours() {
        let connected = plan_connect(Some(OTHERS), SERVER_NAME, &ours()).unwrap();
        let v: Value = serde_json::from_str(&plan_disconnect(&connected, SERVER_NAME).unwrap().unwrap()).unwrap();
        assert_eq!(v, serde_json::from_str::<Value>(OTHERS).unwrap());
        assert_eq!(plan_disconnect(OTHERS, SERVER_NAME).unwrap(), None, "nothing of ours: nothing to change");
        assert_eq!(plan_disconnect("{}", SERVER_NAME).unwrap(), None);
    }

    #[test]
    fn the_file_is_replaced_with_a_backup_of_the_old_one() {
        let s = Scratch::new();
        let path = s.config();
        std::fs::write(&path, OTHERS).unwrap();
        connect(&path, SERVER_NAME, &ours()).unwrap();
        assert_eq!(std::fs::read_to_string(backup_path(&path)).unwrap(), OTHERS, "the old bytes are kept");
        let cli = Path::new("/Apps/TuraWord.app/Contents/MacOS/turaword-cli");
        let folder = Path::new("/Users/a/Documents/TuraOffice/Claude/TuraWord");
        assert_eq!(status(Some(&path), SERVER_NAME, Some(cli), Some(folder)), Status::Connected { current: true });
        assert_eq!(status(Some(&path), SERVER_NAME, Some(Path::new("/elsewhere/turaword-cli")), Some(folder)), Status::Connected { current: false });
        assert_eq!(s.files(), [CONFIG_FILE.to_string(), format!("{CONFIG_FILE}.bak")], "no temporary file is left");
        let connected = std::fs::read_to_string(&path).unwrap();
        assert!(disconnect(&path, SERVER_NAME).unwrap());
        assert_eq!(std::fs::read_to_string(backup_path(&path)).unwrap(), connected);
        let after: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(after, serde_json::from_str::<Value>(OTHERS).unwrap());
        assert_eq!(status(Some(&path), SERVER_NAME, Some(cli), Some(folder)), Status::NotConnected);
        assert!(!disconnect(&path, SERVER_NAME).unwrap(), "a second disconnect changes nothing");
    }

    #[test]
    fn a_missing_file_is_created_without_a_backup() {
        let s = Scratch::new();
        connect(&s.config(), SERVER_NAME, &ours()).unwrap();
        assert_eq!(s.files(), [CONFIG_FILE.to_string()]);
        assert!(!disconnect(&s.0.join("Claude").join("none.json"), SERVER_NAME).unwrap());
    }

    #[test]
    fn invalid_json_is_left_untouched() {
        let s = Scratch::new();
        let path = s.config();
        std::fs::write(&path, "{\"mcpServers\": {").unwrap();
        assert!(matches!(connect(&path, SERVER_NAME, &ours()), Err(ConfigError::Invalid(_))));
        assert!(disconnect(&path, SERVER_NAME).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"mcpServers\": {");
        assert_eq!(s.files(), [CONFIG_FILE.to_string()], "no backup or temporary file");
        assert!(matches!(status(Some(&path), SERVER_NAME, None, None), Status::Unreadable(_)));
    }

    #[test]
    fn without_claudes_folder_nothing_is_written() {
        let s = Scratch::new();
        let path = s.0.join("NoClaude").join(CONFIG_FILE);
        assert!(matches!(connect(&path, SERVER_NAME, &ours()), Err(ConfigError::NoClaude(_))));
        assert!(!s.0.join("NoClaude").exists(), "Claude's folder is never made");
        assert_eq!(status(Some(&path), SERVER_NAME, None, None), Status::NoClaude);
        assert_eq!(status(None, SERVER_NAME, None, None), Status::NoClaude);
    }

    #[test]
    fn paths_follow_each_platform() {
        let env = |key: &str| -> Option<OsString> {
            match key {
                "HOME" => Some("/home/a".into()),
                "APPDATA" => Some(r"C:\Users\a\AppData\Roaming".into()),
                "USERPROFILE" => Some(r"C:\Users\a".into()),
                _ => None,
            }
        };
        let mac = config_path_for("macos", &env).unwrap();
        assert_eq!(mac, Path::new("/home/a/Library/Application Support/Claude/claude_desktop_config.json"));
        let win = config_path_for("windows", &env).unwrap();
        assert!(win.starts_with(r"C:\Users\a\AppData\Roaming") && win.ends_with(Path::new("Claude").join(CONFIG_FILE)));
        assert_eq!(config_path_for("linux", &env).unwrap(), Path::new("/home/a/.config/Claude/claude_desktop_config.json"));
        let xdg = |key: &str| if key == "XDG_CONFIG_HOME" { Some(OsString::from("/x")) } else { env(key) };
        assert_eq!(config_path_for("freebsd", &xdg).unwrap(), Path::new("/x/Claude/claude_desktop_config.json"));
        assert_eq!(config_path_for("macos", &|_: &str| None), None);
        assert_eq!(folder_for("linux", &env).unwrap(), Path::new("/home/a/Documents/TuraOffice/Claude/TuraWord"));
        assert!(folder_for("windows", &env).unwrap().starts_with(r"C:\Users\a"));
        assert_eq!(cli_name("windows"), "turaword-cli.exe");
    }

    #[test]
    fn the_snippet_is_the_entry_under_mcp_servers() {
        let v: Value = serde_json::from_str(&snippet(SERVER_NAME, &ours())).unwrap();
        assert_eq!(v, json!({"mcpServers": {SERVER_NAME: ours()}}));
    }
}
