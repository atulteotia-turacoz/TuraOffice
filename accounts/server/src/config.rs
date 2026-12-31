//! Settings from the environment, a `KEY=VALUE` file given with `--config`, and flags.
//!
//! The database URL holds a password: it is never printed, and [`Config`]'s `Debug` hides it.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;

/// Where the server listens when nothing says otherwise.
pub const DEFAULT_LISTEN: &str = "127.0.0.1:8787";

/// Where the browser versions live when nothing says otherwise: `<this>/<app id>/index.html`.
pub const DEFAULT_WEB_DIR: &str = "/var/lib/turaoffice/web";

/// Where shared documents' versions are kept when nothing says otherwise.
pub const DEFAULT_DOCUMENTS_DIR: &str = "/var/lib/turaoffice/documents";
/// The folder of the organisation's templates inside the documents folder, when
/// `TURAOFFICE_TEMPLATES_DIR` doesn't say otherwise: the service may already write there and the
/// backups already archive it (the documents' hourly sweep leaves it alone: it isn't a document id).
pub const TEMPLATES_SUBDIR: &str = "templates";
/// The largest `TURAOFFICE_MAX_TEMPLATE_MB` accepted.
pub const MAX_TEMPLATE_MB_LIMIT: u64 = 1024;

/// The largest `TURAOFFICE_MAX_DOCUMENT_MB` accepted.
pub const MAX_DOCUMENT_MB_LIMIT: u64 = 4096;

pub const USAGE: &str = "usage: turaoffice-server [--config FILE] [--listen ADDR] [--allow-public-http] [--signup MODE]
                         [--downloads DIR] [--web DIR] [--documents DIR]
       turaoffice-server [--config FILE] COMMAND ...

  --config FILE        read the TURAOFFICE_* settings below from a KEY=VALUE file (its values win
                       over the environment)
  --listen ADDR        the address to listen on (default 127.0.0.1:8787, or TURAOFFICE_LISTEN)
  --allow-public-http  allow listening on an address other than loopback; put the server behind
                       HTTPS (a reverse proxy) when you do
  --signup MODE        who may create an account: invite (the default: with an invite code), open
                       (anyone) or closed (nobody); or TURAOFFICE_SIGNUP
  --downloads DIR      the folder of installers the website offers to signed-in users
                       (turaword-*, turappt-* .dmg/.msi/.zip …); or TURAOFFICE_DOWNLOADS_DIR
  --web DIR            the folder of browser versions, DIR/<app id>/index.html, served at
                       /app/<app id>/ to signed-in users (default /var/lib/turaoffice/web); or
                       TURAOFFICE_WEB_DIR
  --documents DIR      the folder where shared documents' versions are kept (default
                       /var/lib/turaoffice/documents); or TURAOFFICE_DOCUMENTS_DIR

TURAOFFICE_MAX_DOCUMENT_MB (200 by default) is the largest shared document accepted, in MB.
TURAOFFICE_TEMPLATES_DIR (the documents folder's `templates` folder by default) is the folder of the
organisation's templates; TURAOFFICE_MAX_TEMPLATE_MB (100 by default) the largest template accepted.
TURAOFFICE_LANGUAGETOOL_URL is the organisation's LanguageTool server for grammar checks, plain
HTTP on this machine (http://127.0.0.1:8010); without it grammar checking is off.
The AI writing assistant (docs/ai-assistant.md): TURAOFFICE_ASSIST is the server's hard limit: off
(nobody, whatever the Admin page says), own-keys (the default: as the Admin page or `assist` allows)
or all (also the organisation's API keys); TURAOFFICE_SECRET_KEY (32
characters or more) encrypts the keys people save; TURAOFFICE_ANTHROPIC_API_KEY and
TURAOFFICE_OPENAI_API_KEY are the organisation's keys; TURAOFFICE_CLAUDE_MODEL (claude-opus-5-6),
TURAOFFICE_CLAUDE_EFFORT (medium) and TURAOFFICE_OPENAI_MODEL (gpt-6.3-astra) choose the models.
TURAOFFICE_PUBLIC_URL (https://turaoffice.example.com) is the site's public address: the Claude
connector's OAuth issuer and MCP address (docs/claude-connector.md); without it each request's
proxy headers say.
Canva (docs/canva.md): a superadmin enters the integration's credentials from canva.dev on the
Admin page (or `canva credentials`); TURAOFFICE_CANVA_CLIENT_ID and TURAOFFICE_CANVA_CLIENT_SECRET,
when set (both or neither), win over them. Canva also needs TURAOFFICE_SECRET_KEY and is off until
the Admin page or `canva --enabled yes` turns it on; the redirect URL to register
is TURAOFFICE_PUBLIC_URL + /oauth/canva/callback. TURAOFFICE_CANVA_MAX_UPLOAD_MB (100 by default)
is the largest file sent to Canva.
TURAOFFICE_DEFAULT_APPS (turaword,turappt,turaexcel by default) lists the apps an account made
without an invite may use. Each setting is also read under its old TuraWord name
(TURAWORD_DATABASE_URL, TURAWORD_ACCOUNT_LISTEN, TURAWORD_SIGNUP, TURAWORD_DEFAULT_APPS,
TURAWORD_DOWNLOADS_DIR) when the new one is not set.

Without a COMMAND the server serves the API and the website. Commands (they apply the migrations,
change the database and exit; passwords are read from standard input, never from the command line):

  superadmin create --email E [--name N]
                                      create a superadmin account (controls everything)
  superadmin grant --email E          make an account a superadmin
  admin create --email E [--name N]   create an administrator account
  admin grant --email E               make an account an administrator
  admin revoke --email E              make an administrator a user again
  invite create [--uses N] [--expires 7d|12h] [--label L] [--apps turaword,turappt,turaexcel]
                                      make an invite code (printed once)
  invite list                         list the invites
  invite revoke ID                    revoke an invite
  user list                           list the accounts
  user disable --email E              disable an account and end its sessions
  user enable --email E               enable it again
  user reset-password --email E       set a new password and end the account's sessions
  user apps --email E --apps LIST     set the apps an account may use (turaword,turappt,turaexcel;
                                      none)
  user role --email E --role R        set the role: user, admin or superadmin
  user delete --email E               delete an account and its sessions
  user assist --email E --enabled yes|no
                                      turn the AI assistant on or off for an account
  user canva --email E --enabled yes|no
                                      turn Canva on or off for an account
  canva [--enabled yes|no]            show or set Canva for everyone
  canva credentials [--client-id ID | --clear]
                                      show, save or remove Canva's client ID and secret
                                      (the secret is asked for, or read from standard input)
  assist [--enabled yes|no] [--modes chatgpt_signin,api_key,claude_connector,claude_desktop|none]
                                      show or set the AI assistant for everyone and the
                                      ways allowed (ChatGPT sign-in, own API keys, Claude in
                                      the browser, the Claude Desktop app)
  settings [--anyone-links yes|no] [--online-resources yes|no]
                                      show or set whether document links may work without
                                      signing in, and whether the apps may offer online
                                      pictures, icons and diagrams
  template list [--app A]             list the organisation's templates
  template add --app A --file PATH --name N [--client C] [--category C] [--description D]
               [--people EMAILS] [--thumbnail PNG]
                                      add a template (.potx/.pptx, .dotx/.docx, .xltx/.xlsx);
                                      with --people only those accounts see it
  template replace ID --file PATH     replace a template's file
  template delete ID                  delete a template
  template manager grant|revoke --email E
                                      let an account manage templates, or stop it
  template managers                   list the accounts that manage templates
  template settings [--allow-macros yes|no]
                                      show or set whether macro-enabled templates are allowed

TURAOFFICE_DATABASE_URL (required) is the PostgreSQL URL, postgres://USER:PASSWORD@HOST:5432/DATABASE.";

/// The settings, by their TuraOffice name and the TuraWord name they had before (still read when
/// the new one is not set).
pub const SETTINGS: &[(&str, &str)] = &[
    ("TURAOFFICE_DATABASE_URL", "TURAWORD_DATABASE_URL"),
    ("TURAOFFICE_LISTEN", "TURAWORD_ACCOUNT_LISTEN"),
    ("TURAOFFICE_SIGNUP", "TURAWORD_SIGNUP"),
    ("TURAOFFICE_DEFAULT_APPS", "TURAWORD_DEFAULT_APPS"),
    ("TURAOFFICE_DOWNLOADS_DIR", "TURAWORD_DOWNLOADS_DIR"),
];

/// Who may create an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signup {
    /// With an invite code an administrator made (the default).
    Invite,
    /// Anyone.
    Open,
    /// Nobody: accounts are made with the command line only.
    Closed,
}

impl Signup {
    pub fn parse(s: &str) -> Result<Signup, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "invite" => Ok(Signup::Invite),
            "open" => Ok(Signup::Open),
            "closed" => Ok(Signup::Closed),
            other => Err(format!("`{other}` is not a sign-up mode: use invite, open or closed")),
        }
    }

    /// `invite`, `open` or `closed`, as `GET /v1/signup` says it.
    pub fn name(self) -> &'static str {
        match self {
            Signup::Invite => "invite",
            Signup::Open => "open",
            Signup::Closed => "closed",
        }
    }
}

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub listen: SocketAddr,
    pub allow_public_http: bool,
    pub signup: Signup,
    /// The apps an account made without an invite may use.
    pub default_apps: Vec<String>,
    /// The folder of installers the website offers.
    pub downloads: Option<std::path::PathBuf>,
    /// The folder of browser versions, one folder per app id.
    pub web: std::path::PathBuf,
    /// The folder of shared documents' versions.
    pub documents: std::path::PathBuf,
    /// The largest shared document accepted, in bytes.
    pub max_document: u64,
    /// The folder of the organisation's templates.
    pub templates: std::path::PathBuf,
    /// The largest template accepted, in bytes.
    pub max_template: u64,
    /// The LanguageTool server grammar checks go to, when there is one.
    pub languagetool: Option<String>,
    /// Canva's settings.
    pub canva: crate::canva::Settings,
    /// The AI writing assistant's settings.
    pub assist: crate::assist::Settings,
    /// The site's public address (`TURAOFFICE_PUBLIC_URL`), for the Claude connector.
    pub public_url: Option<String>,
    /// A command and its arguments; empty to serve.
    pub command: Vec<String>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("database_url", &"<hidden>")
            .field("listen", &self.listen)
            .field("allow_public_http", &self.allow_public_http)
            .field("signup", &self.signup)
            .field("default_apps", &self.default_apps)
            .field("downloads", &self.downloads)
            .field("web", &self.web)
            .field("documents", &self.documents)
            .field("max_document", &self.max_document)
            .field("templates", &self.templates)
            .field("max_template", &self.max_template)
            .field("languagetool", &self.languagetool)
            .field("assist", &self.assist)
            .field("canva", &self.canva)
            .field("public_url", &self.public_url)
            .field("command", &self.command)
            .finish()
    }
}

/// Reads `KEY=VALUE` lines: blank lines and `#` comments are skipped, an optional `export ` and
/// surrounding quotes are dropped.
pub fn parse_env_file(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        if let Some((k, v)) = line.split_once('=') {
            let v = v.trim();
            let v = v
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .or_else(|| v.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
                .unwrap_or(v);
            out.insert(k.trim().to_string(), v.to_string());
        }
    }
    out
}

/// Reads a listen address; `localhost:PORT` is taken as `127.0.0.1:PORT`.
pub fn parse_listen(s: &str) -> Result<SocketAddr, String> {
    let s = s.trim();
    let s2 = s.strip_prefix("localhost:").map(|p| format!("127.0.0.1:{p}"));
    s2.as_deref().unwrap_or(s).parse().map_err(|_| format!("`{s}` is not an address like 127.0.0.1:8787"))
}

/// Reads LanguageTool's address: `http://HOST[:PORT]`, without a path, query or credentials
/// (plain HTTP: it is meant to run on this machine). A trailing `/` is dropped.
pub fn parse_languagetool(s: &str) -> Result<String, String> {
    let s = s.trim().trim_end_matches('/');
    let bad = || format!("TURAOFFICE_LANGUAGETOOL_URL must be like http://127.0.0.1:8010 (plain HTTP, no path), not `{s}`");
    let host = s.strip_prefix("http://").ok_or_else(bad)?;
    let plain = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'));
    if plain { Ok(s.to_string()) } else { Err(bad()) }
}

fn loopback(ip: IpAddr) -> bool {
    ip.is_loopback()
}

/// The configuration from `args` (without the program name), the environment `env` and the file
/// `--config` names. Refuses to go on without a database URL, and refuses an address other than
/// loopback without `--allow-public-http`.
pub fn from_args(args: &[String], env: &dyn Fn(&str) -> Option<String>) -> Result<Config, String> {
    let mut file: Option<String> = None;
    let mut listen: Option<String> = None;
    let mut allow_public_http = false;
    let mut signup: Option<String> = None;
    let mut downloads: Option<String> = None;
    let mut web: Option<String> = None;
    let mut documents: Option<String> = None;
    let mut command = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--config" => file = Some(it.next().ok_or("--config needs a file")?.clone()),
            "--listen" => listen = Some(it.next().ok_or("--listen needs an address")?.clone()),
            "--signup" => signup = Some(it.next().ok_or("--signup needs invite, open or closed")?.clone()),
            "--downloads" => downloads = Some(it.next().ok_or("--downloads needs a folder")?.clone()),
            "--web" => web = Some(it.next().ok_or("--web needs a folder")?.clone()),
            "--documents" => documents = Some(it.next().ok_or("--documents needs a folder")?.clone()),
            "--allow-public-http" => allow_public_http = true,
            "-h" | "--help" => return Err(USAGE.to_string()),
            cmd if !cmd.starts_with('-') => {
                // The command and everything after it.
                command.push(cmd.to_string());
                command.extend(it.by_ref().cloned());
            }
            other => return Err(format!("unknown argument `{other}`\n\n{USAGE}")),
        }
    }
    let from_file = match &file {
        Some(path) => {
            warn_if_readable_by_others(Path::new(path));
            parse_env_file(&std::fs::read_to_string(path).map_err(|e| format!("can't read {path}: {e}"))?)
        }
        None => HashMap::new(),
    };
    let one = |k: &str| from_file.get(k).cloned().or_else(|| env(k)).filter(|v| !v.trim().is_empty());
    // The TuraOffice name wins; the old TuraWord name is read when it is not set.
    let get = |k: &str| one(k).or_else(|| SETTINGS.iter().find(|(new, _)| *new == k).and_then(|(_, old)| one(old)));
    let database_url = get("TURAOFFICE_DATABASE_URL").ok_or_else(|| format!("TURAOFFICE_DATABASE_URL is not set\n\n{USAGE}"))?;
    let listen = parse_listen(&listen.or_else(|| get("TURAOFFICE_LISTEN")).unwrap_or_else(|| DEFAULT_LISTEN.to_string()))?;
    let signup = match signup.or_else(|| get("TURAOFFICE_SIGNUP")) {
        Some(m) => Signup::parse(&m)?,
        None => Signup::Invite,
    };
    let default_apps = match get("TURAOFFICE_DEFAULT_APPS") {
        Some(list) => crate::store::normalize_apps(&list.split(',').collect::<Vec<_>>()).map_err(|e| format!("TURAOFFICE_DEFAULT_APPS: {e}"))?,
        None => crate::store::all_apps(),
    };
    let downloads = downloads.or_else(|| get("TURAOFFICE_DOWNLOADS_DIR")).map(std::path::PathBuf::from);
    let web = std::path::PathBuf::from(web.or_else(|| get("TURAOFFICE_WEB_DIR")).unwrap_or_else(|| DEFAULT_WEB_DIR.to_string()));
    let documents =
        std::path::PathBuf::from(documents.or_else(|| get("TURAOFFICE_DOCUMENTS_DIR")).unwrap_or_else(|| DEFAULT_DOCUMENTS_DIR.to_string()));
    let max_document_mb = match get("TURAOFFICE_MAX_DOCUMENT_MB") {
        Some(v) => v
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|n| (1..=MAX_DOCUMENT_MB_LIMIT).contains(n))
            .ok_or_else(|| format!("TURAOFFICE_MAX_DOCUMENT_MB must be a number of MB from 1 to {MAX_DOCUMENT_MB_LIMIT}"))?,
        None => crate::documents::DEFAULT_MAX_DOCUMENT_MB,
    };
    let max_document = max_document_mb * 1024 * 1024;
    let templates = get("TURAOFFICE_TEMPLATES_DIR").map_or_else(|| documents.join(TEMPLATES_SUBDIR), std::path::PathBuf::from);
    let max_template_mb = match get("TURAOFFICE_MAX_TEMPLATE_MB") {
        Some(v) => v
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|n| (1..=MAX_TEMPLATE_MB_LIMIT).contains(n))
            .ok_or_else(|| format!("TURAOFFICE_MAX_TEMPLATE_MB must be a number of MB from 1 to {MAX_TEMPLATE_MB_LIMIT}"))?,
        None => crate::templates::DEFAULT_MAX_TEMPLATE_MB,
    };
    let max_template = max_template_mb * 1024 * 1024;
    let languagetool = get("TURAOFFICE_LANGUAGETOOL_URL").map(|u| parse_languagetool(&u)).transpose()?;
    let assist = crate::assist::Settings::from_lookup(&get)?;
    let canva = crate::canva::Settings::from_lookup(&get)?;
    let public_url = get("TURAOFFICE_PUBLIC_URL").map(|u| crate::connector::parse_public_url(&u)).transpose()?;
    if command.is_empty() && !loopback(listen.ip()) && !allow_public_http {
        return Err(format!(
            "refusing to serve plain HTTP on {listen}, which is not loopback: put the server behind HTTPS (a reverse proxy) and pass --allow-public-http"
        ));
    }
    Ok(Config {
        database_url,
        listen,
        allow_public_http,
        signup,
        default_apps,
        downloads,
        web,
        documents,
        max_document,
        templates,
        max_template,
        languagetool,
        assist,
        canva,
        public_url,
        command,
    })
}

#[cfg(unix)]
fn warn_if_readable_by_others(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    if let Ok(m) = std::fs::metadata(path)
        && m.permissions().mode() & 0o007 != 0
    {
        // The group may read it (the service's group, as install.sh sets it up); everyone else not.
        log::warn!("{} can be read by every user; it holds the database password (chmod 600 or 640 it)", path.display());
    }
}

#[cfg(not(unix))]
fn warn_if_readable_by_others(_: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_database_url_is_required_and_hidden() {
        let none = |_: &str| None;
        assert!(from_args(&[], &none).unwrap_err().contains("TURAOFFICE_DATABASE_URL"));
        let env = |k: &str| (k == "TURAOFFICE_DATABASE_URL").then(|| "postgres://u:sekrit@localhost/db".to_string());
        let c = from_args(&[], &env).unwrap();
        assert_eq!(c.listen, DEFAULT_LISTEN.parse().unwrap());
        assert!(!format!("{c:?}").contains("sekrit"));
    }

    #[test]
    fn a_public_address_needs_the_flag() {
        let env = |k: &str| (k == "TURAOFFICE_DATABASE_URL").then(|| "postgres://localhost/db".to_string());
        assert!(from_args(&args(&["--listen", "0.0.0.0:8787"]), &env).unwrap_err().contains("--allow-public-http"));
        assert!(from_args(&args(&["--listen", "0.0.0.0:8787", "--allow-public-http"]), &env).is_ok());
        assert!(from_args(&args(&["--listen", "localhost:9000"]), &env).is_ok());
        assert!(from_args(&args(&["--listen", "[::1]:9000"]), &env).is_ok());
    }

    #[test]
    fn signup_defaults_to_invites_and_a_command_takes_the_rest() {
        let env = |k: &str| (k == "TURAOFFICE_DATABASE_URL").then(|| "postgres://localhost/db".to_string());
        let c = from_args(&[], &env).unwrap();
        assert_eq!(c.signup, Signup::Invite);
        assert!(c.command.is_empty());
        assert_eq!(from_args(&args(&["--signup", "OPEN"]), &env).unwrap().signup, Signup::Open);
        assert!(from_args(&args(&["--signup", "maybe"]), &env).is_err());
        let env2 = |k: &str| match k {
            "TURAOFFICE_DATABASE_URL" => Some("postgres://localhost/db".to_string()),
            "TURAOFFICE_SIGNUP" => Some("closed".to_string()),
            _ => None,
        };
        assert_eq!(from_args(&[], &env2).unwrap().signup, Signup::Closed);
        let c = from_args(&args(&["invite", "create", "--uses", "3", "--label", "x"]), &env).unwrap();
        assert_eq!(c.command, args(&["invite", "create", "--uses", "3", "--label", "x"]));
    }

    #[test]
    fn default_apps_and_downloads_come_from_the_settings() {
        let env = |k: &str| match k {
            "TURAOFFICE_DATABASE_URL" => Some("postgres://localhost/db".to_string()),
            "TURAOFFICE_DEFAULT_APPS" => Some(" TuraPPT ".to_string()),
            "TURAOFFICE_DOWNLOADS_DIR" => Some("/srv/downloads".to_string()),
            _ => None,
        };
        let c = from_args(&[], &env).unwrap();
        assert_eq!(c.default_apps, vec!["turappt".to_string()]);
        assert_eq!(c.downloads.as_deref(), Some(std::path::Path::new("/srv/downloads")));
        let none = |k: &str| (k == "TURAOFFICE_DATABASE_URL").then(|| "postgres://localhost/db".to_string());
        assert_eq!(from_args(&[], &none).unwrap().default_apps, vec!["turaword".to_string(), "turappt".to_string(), "turaexcel".to_string()]);
        let bad = |k: &str| match k {
            "TURAOFFICE_DATABASE_URL" => Some("postgres://localhost/db".to_string()),
            "TURAOFFICE_DEFAULT_APPS" => Some("turaword,excel".to_string()),
            _ => None,
        };
        assert!(from_args(&[], &bad).unwrap_err().contains("TURAOFFICE_DEFAULT_APPS"));
        let excel = |k: &str| match k {
            "TURAOFFICE_DATABASE_URL" => Some("postgres://localhost/db".to_string()),
            "TURAOFFICE_DEFAULT_APPS" => Some("turaexcel, turaword".to_string()),
            _ => None,
        };
        assert_eq!(from_args(&[], &excel).unwrap().default_apps, vec!["turaword".to_string(), "turaexcel".to_string()]);
    }

    #[test]
    fn the_old_turaword_names_are_read_when_the_new_ones_are_not_set() {
        let old = |k: &str| match k {
            "TURAWORD_DATABASE_URL" => Some("postgres://localhost/old".to_string()),
            "TURAWORD_ACCOUNT_LISTEN" => Some("127.0.0.1:9100".to_string()),
            "TURAWORD_SIGNUP" => Some("open".to_string()),
            "TURAWORD_DEFAULT_APPS" => Some("turappt".to_string()),
            "TURAWORD_DOWNLOADS_DIR" => Some("/srv/old-downloads".to_string()),
            _ => None,
        };
        let c = from_args(&[], &old).unwrap();
        assert_eq!(c.database_url, "postgres://localhost/old");
        assert_eq!(c.listen, "127.0.0.1:9100".parse().unwrap());
        assert_eq!(c.signup, Signup::Open);
        assert_eq!(c.default_apps, vec!["turappt".to_string()]);
        assert_eq!(c.downloads.as_deref(), Some(std::path::Path::new("/srv/old-downloads")));
        // The new name wins over the old one, wherever each is set.
        let both = |k: &str| match k {
            "TURAOFFICE_DATABASE_URL" => Some("postgres://localhost/new".to_string()),
            "TURAWORD_DATABASE_URL" => Some("postgres://localhost/old".to_string()),
            "TURAOFFICE_SIGNUP" => Some("closed".to_string()),
            "TURAWORD_SIGNUP" => Some("open".to_string()),
            "TURAWORD_ACCOUNT_LISTEN" => Some("127.0.0.1:9100".to_string()),
            _ => None,
        };
        let c = from_args(&[], &both).unwrap();
        assert_eq!((c.database_url.as_str(), c.signup), ("postgres://localhost/new", Signup::Closed));
        assert_eq!(c.listen, "127.0.0.1:9100".parse().unwrap());
        // An empty new value counts as not set.
        let empty = |k: &str| match k {
            "TURAOFFICE_DATABASE_URL" => Some("  ".to_string()),
            "TURAWORD_DATABASE_URL" => Some("postgres://localhost/old".to_string()),
            _ => None,
        };
        assert_eq!(from_args(&[], &empty).unwrap().database_url, "postgres://localhost/old");
    }

    #[test]
    fn a_config_file_holds_the_new_names_and_wins_over_the_environment() {
        let dir = std::env::temp_dir().join(format!("turaoffice-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("server.env");
        std::fs::write(&file, "TURAOFFICE_DATABASE_URL=postgres://localhost/file\nTURAOFFICE_WEB_DIR=/srv/web\n").unwrap();
        let env = |k: &str| (k == "TURAWORD_DATABASE_URL").then(|| "postgres://localhost/env".to_string());
        let c = from_args(&args(&["--config", file.to_str().unwrap()]), &env).unwrap();
        assert_eq!(c.database_url, "postgres://localhost/file");
        assert_eq!(c.web, std::path::PathBuf::from("/srv/web"));
        let c = from_args(&args(&["--config", file.to_str().unwrap(), "--web", "/elsewhere"]), &env).unwrap();
        assert_eq!(c.web, std::path::PathBuf::from("/elsewhere"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_web_folder_has_a_default() {
        let env = |k: &str| (k == "TURAOFFICE_DATABASE_URL").then(|| "postgres://localhost/db".to_string());
        assert_eq!(from_args(&[], &env).unwrap().web, std::path::PathBuf::from(DEFAULT_WEB_DIR));
    }

    #[test]
    fn documents_have_a_folder_and_a_size_limit() {
        let env = |k: &str| (k == "TURAOFFICE_DATABASE_URL").then(|| "postgres://localhost/db".to_string());
        let c = from_args(&[], &env).unwrap();
        assert_eq!(c.documents, std::path::PathBuf::from(DEFAULT_DOCUMENTS_DIR));
        assert_eq!(c.max_document, 200 * 1024 * 1024);
        assert_eq!(c.templates, std::path::PathBuf::from(DEFAULT_DOCUMENTS_DIR).join("templates"));
        assert_eq!(c.max_template, 100 * 1024 * 1024);
        let set = |k: &str| match k {
            "TURAOFFICE_DATABASE_URL" => Some("postgres://localhost/db".to_string()),
            "TURAOFFICE_DOCUMENTS_DIR" => Some("/srv/documents".to_string()),
            "TURAOFFICE_MAX_DOCUMENT_MB" => Some(" 50 ".to_string()),
            _ => None,
        };
        let c = from_args(&[], &set).unwrap();
        assert_eq!((c.documents.as_path(), c.max_document), (std::path::Path::new("/srv/documents"), 50 * 1024 * 1024));
        assert_eq!(from_args(&args(&["--documents", "/elsewhere"]), &set).unwrap().documents, std::path::PathBuf::from("/elsewhere"));
        for bad in ["0", "lots", "-5", "999999"] {
            let env = |k: &str| match k {
                "TURAOFFICE_DATABASE_URL" => Some("postgres://localhost/db".to_string()),
                "TURAOFFICE_MAX_DOCUMENT_MB" => Some(bad.to_string()),
                _ => None,
            };
            assert!(from_args(&[], &env).unwrap_err().contains("TURAOFFICE_MAX_DOCUMENT_MB"), "{bad}");
        }
    }

    #[test]
    fn languagetool_is_optional_and_plain_http() {
        let env = |k: &str| (k == "TURAOFFICE_DATABASE_URL").then(|| "postgres://localhost/db".to_string());
        assert_eq!(from_args(&[], &env).unwrap().languagetool, None);
        let set = |k: &str| match k {
            "TURAOFFICE_DATABASE_URL" => Some("postgres://localhost/db".to_string()),
            "TURAOFFICE_LANGUAGETOOL_URL" => Some(" http://127.0.0.1:8010/ ".to_string()),
            _ => None,
        };
        assert_eq!(from_args(&[], &set).unwrap().languagetool.as_deref(), Some("http://127.0.0.1:8010"));
        assert_eq!(parse_languagetool("http://[::1]:8010").unwrap(), "http://[::1]:8010");
        assert_eq!(parse_languagetool("http://languagetool.internal").unwrap(), "http://languagetool.internal");
        for bad in ["127.0.0.1:8010", "https://lt.example.com", "http://", "http://a/v2", "http://u:p@host", "ftp://host"] {
            assert!(parse_languagetool(bad).unwrap_err().contains("TURAOFFICE_LANGUAGETOOL_URL"), "{bad}");
        }
        let bad = |k: &str| match k {
            "TURAOFFICE_DATABASE_URL" => Some("postgres://localhost/db".to_string()),
            "TURAOFFICE_LANGUAGETOOL_URL" => Some("https://lt.example.com".to_string()),
            _ => None,
        };
        assert!(from_args(&[], &bad).unwrap_err().contains("TURAOFFICE_LANGUAGETOOL_URL"));
    }

    #[test]
    fn env_files_read_like_shell_assignments() {
        let m = parse_env_file("# comment\n\nexport A=\"x y\"\nB='z'\nC = plain \n");
        assert_eq!(m.get("A").map(String::as_str), Some("x y"));
        assert_eq!(m.get("B").map(String::as_str), Some("z"));
        assert_eq!(m.get("C").map(String::as_str), Some("plain"));
    }
}
