//! Settings from the environment, a `KEY=VALUE` file given with `--config`, and flags.
//!
//! The database URL holds a password: it is never printed, and [`Config`]'s `Debug` hides it.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;

/// Where the server listens when nothing says otherwise.
pub const DEFAULT_LISTEN: &str = "127.0.0.1:8787";

pub const USAGE: &str = "usage: turaword-account-server [--config FILE] [--listen ADDR] [--allow-public-http]

  --config FILE        read TURAWORD_DATABASE_URL and TURAWORD_ACCOUNT_LISTEN from a KEY=VALUE file
                       (its values win over the environment)
  --listen ADDR        the address to listen on (default 127.0.0.1:8787, or TURAWORD_ACCOUNT_LISTEN)
  --allow-public-http  allow listening on an address other than loopback; put the server behind
                       HTTPS (a reverse proxy) when you do

TURAWORD_DATABASE_URL (required) is the PostgreSQL URL, postgres://USER:PASSWORD@HOST:5432/DATABASE.";

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub listen: SocketAddr,
    pub allow_public_http: bool,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("database_url", &"<hidden>")
            .field("listen", &self.listen)
            .field("allow_public_http", &self.allow_public_http)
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
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--config" => file = Some(it.next().ok_or("--config needs a file")?.clone()),
            "--listen" => listen = Some(it.next().ok_or("--listen needs an address")?.clone()),
            "--allow-public-http" => allow_public_http = true,
            "-h" | "--help" => return Err(USAGE.to_string()),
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
    if !loopback(listen.ip()) && !allow_public_http {
        return Err(format!(
            "refusing to serve plain HTTP on {listen}, which is not loopback: put the server behind HTTPS (a reverse proxy) and pass --allow-public-http"
        ));
    }
    Ok(Config { database_url, listen, allow_public_http })
}

#[cfg(unix)]
fn warn_if_readable_by_others(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    if let Ok(m) = std::fs::metadata(path)
        && m.permissions().mode() & 0o077 != 0
    {
        log::warn!("{} can be read by other users; it holds the database password (chmod 600 it)", path.display());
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
    fn env_files_read_like_shell_assignments() {
        let m = parse_env_file("# comment\n\nexport A=\"x y\"\nB='z'\nC = plain \n");
        assert_eq!(m.get("A").map(String::as_str), Some("x y"));
        assert_eq!(m.get("B").map(String::as_str), Some("z"));
        assert_eq!(m.get("C").map(String::as_str), Some("plain"));
    }
}
