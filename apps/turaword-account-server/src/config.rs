//! Settings from the environment, a `KEY=VALUE` file given with `--config`, and flags.
//!
//! The database URL holds a password: it is never printed, and [`Config`]'s `Debug` hides it.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;

/// Where the server listens when nothing says otherwise.
pub const DEFAULT_LISTEN: &str = "127.0.0.1:8787";

pub const USAGE: &str = "usage: turaword-account-server [--config FILE] [--listen ADDR] [--allow-public-http] [--signup MODE]
       turaword-account-server [--config FILE] COMMAND ...

  --config FILE        read TURAWORD_DATABASE_URL, TURAWORD_ACCOUNT_LISTEN and TURAWORD_SIGNUP from a
                       KEY=VALUE file (its values win over the environment)
  --listen ADDR        the address to listen on (default 127.0.0.1:8787, or TURAWORD_ACCOUNT_LISTEN)
  --allow-public-http  allow listening on an address other than loopback; put the server behind
                       HTTPS (a reverse proxy) when you do
  --signup MODE        who may create an account: invite (the default: with an invite code), open
                       (anyone) or closed (nobody); or TURAWORD_SIGNUP

Without a COMMAND the server serves the API. Commands (they apply the migrations, change the
database and exit; passwords are read from standard input, never from the command line):

  admin create --email E [--name N]   create an administrator account
  admin grant --email E               make an account an administrator
  admin revoke --email E              take the administrator role away
  invite create [--uses N] [--expires 7d|12h] [--label L]
                                      make an invite code (printed once)
  invite list                         list the invites
  invite revoke ID                    revoke an invite
  user list                           list the accounts
  user disable --email E              disable an account and end its sessions
  user enable --email E               enable it again
  user reset-password --email E       set a new password and end the account's sessions

TURAWORD_DATABASE_URL (required) is the PostgreSQL URL, postgres://USER:PASSWORD@HOST:5432/DATABASE.";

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
    let mut command = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--config" => file = Some(it.next().ok_or("--config needs a file")?.clone()),
            "--listen" => listen = Some(it.next().ok_or("--listen needs an address")?.clone()),
            "--signup" => signup = Some(it.next().ok_or("--signup needs invite, open or closed")?.clone()),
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
    let get = |k: &str| from_file.get(k).cloned().or_else(|| env(k)).filter(|v| !v.trim().is_empty());
    let database_url = get("TURAWORD_DATABASE_URL").ok_or_else(|| format!("TURAWORD_DATABASE_URL is not set\n\n{USAGE}"))?;
    let listen = parse_listen(&listen.or_else(|| get("TURAWORD_ACCOUNT_LISTEN")).unwrap_or_else(|| DEFAULT_LISTEN.to_string()))?;
    let signup = match signup.or_else(|| get("TURAWORD_SIGNUP")) {
        Some(m) => Signup::parse(&m)?,
        None => Signup::Invite,
    };
    if command.is_empty() && !loopback(listen.ip()) && !allow_public_http {
        return Err(format!(
            "refusing to serve plain HTTP on {listen}, which is not loopback: put the server behind HTTPS (a reverse proxy) and pass --allow-public-http"
        ));
    }
    Ok(Config { database_url, listen, allow_public_http, signup, command })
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
        assert!(from_args(&[], &none).unwrap_err().contains("TURAWORD_DATABASE_URL"));
        let env = |k: &str| (k == "TURAWORD_DATABASE_URL").then(|| "postgres://u:sekrit@localhost/db".to_string());
        let c = from_args(&[], &env).unwrap();
        assert_eq!(c.listen, DEFAULT_LISTEN.parse().unwrap());
        assert!(!format!("{c:?}").contains("sekrit"));
    }

    #[test]
    fn a_public_address_needs_the_flag() {
        let env = |k: &str| (k == "TURAWORD_DATABASE_URL").then(|| "postgres://localhost/db".to_string());
        assert!(from_args(&args(&["--listen", "0.0.0.0:8787"]), &env).unwrap_err().contains("--allow-public-http"));
        assert!(from_args(&args(&["--listen", "0.0.0.0:8787", "--allow-public-http"]), &env).is_ok());
        assert!(from_args(&args(&["--listen", "localhost:9000"]), &env).is_ok());
        assert!(from_args(&args(&["--listen", "[::1]:9000"]), &env).is_ok());
    }

    #[test]
    fn signup_defaults_to_invites_and_a_command_takes_the_rest() {
        let env = |k: &str| (k == "TURAWORD_DATABASE_URL").then(|| "postgres://localhost/db".to_string());
        let c = from_args(&[], &env).unwrap();
        assert_eq!(c.signup, Signup::Invite);
        assert!(c.command.is_empty());
        assert_eq!(from_args(&args(&["--signup", "OPEN"]), &env).unwrap().signup, Signup::Open);
        assert!(from_args(&args(&["--signup", "maybe"]), &env).is_err());
        let env2 = |k: &str| match k {
            "TURAWORD_DATABASE_URL" => Some("postgres://localhost/db".to_string()),
            "TURAWORD_SIGNUP" => Some("closed".to_string()),
            _ => None,
        };
        assert_eq!(from_args(&[], &env2).unwrap().signup, Signup::Closed);
        let c = from_args(&args(&["invite", "create", "--uses", "3", "--label", "x"]), &env).unwrap();
        assert_eq!(c.command, args(&["invite", "create", "--uses", "3", "--label", "x"]));
    }

    #[test]
    fn env_files_read_like_shell_assignments() {
        let m = parse_env_file("# comment\n\nexport A=\"x y\"\nB='z'\nC = plain \n");
        assert_eq!(m.get("A").map(String::as_str), Some("x y"));
        assert_eq!(m.get("B").map(String::as_str), Some("z"));
        assert_eq!(m.get("C").map(String::as_str), Some("plain"));
    }
}
