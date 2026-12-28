//! Agents in the open window: the CLI's side of the window's agents link.
//!
//! While the person has turned on *Use with Claude Desktop* in TuraPPT's AI assistant pane, the
//! desktop app serves its control channel on loopback and publishes where in its settings folder
//! (`craft::automation::agents::AgentLink`, `turappt_ui_egui::agents`); every request it gets there
//! passes the TuraOffice gate first (signed in, the assistant on, the administrator's
//! `claude_desktop` mode, consent to the data notice: `turappt_ui_egui::claude_desktop`).
//! `turappt-cli mcp` reads that file on every tool call ([`LiveBackend`], over the shared
//! `craft::automation::agents::Live`), so an MCP client's configuration holds no port and no token,
//! and the app may start, quit or move to another port while the client stays connected. The entry
//! in Claude Desktop's configuration is written by the app itself (`turappt_account::claude_desktop`)
//! and runs `turappt-cli mcp --claude-desktop` ([`LiveConfig::claude_desktop`]): the open window only,
//! never a session without one.
//!
//! What is TuraPPT's here: its window client ([`Window`], which makes the app prove it holds the
//! token before the client proves it holds it too) and its headless session ([`Headless`] with the
//! agent folders as automation roots).

use std::cell::RefCell;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use craft::automation::agents::{self as shared, AgentSettings, Consent, HeadlessFolders, Route, WhenAppClosed};
use craft::automation::client::{CALL_TIMEOUT, CONNECT_TIMEOUT, MAX_REPLY_BYTES};
use craft::automation::security::{self, ProofRole};
use craft::control::agents::{AgentFolders, folders_answer};
use serde_json::{Value, json};
use turappt_engine::file_access::AutomationRoots;

use crate::backend::Backend;
use crate::headless::Headless;

/// The app's id: its server name in Claude Desktop's configuration.
pub const APP_ID: &str = "turappt";
/// The app's name in messages and its agent folder (`Documents/TuraOffice/Claude/TuraPPT`).
pub const APP_NAME: &str = "TuraPPT";
/// The desktop app's file name beside the CLI (without `.exe`).
pub const APP_EXE: &str = "turappt";
pub use crate::headless::{FOLDERS_METHOD, NEEDS_WINDOW};

/// What `mcp --claude-desktop` answers while no window accepts agents.
pub const CLAUDE_DESKTOP_CLOSED: &str =
    "TuraPPT isn't open (or isn't connected to Claude Desktop): open TuraPPT, sign in, and turn on Use with Claude Desktop in the AI assistant pane.";

/// Plain `mcp` without a window: agents get a session without one, with the command's folders only.
/// The open window is reached only while it listens, which the person turns on in the app.
fn closed_app_not_for_agents() -> bool {
    false
}

/// The automation roots for `folders`: what a session with these folders may open and save. A kind
/// without a folder is refused, and so is everything when there is no folder at all.
pub fn roots_for(folders: &AgentFolders) -> Result<Arc<AutomationRoots>, String> {
    let read: Vec<PathBuf> = folders.read.iter().cloned().collect();
    let write: Vec<PathBuf> = folders.write.iter().cloned().collect();
    Ok(AutomationRoots::new(&read, &write)?.unwrap_or_else(AutomationRoots::none))
}

// ---- The open window ---------------------------------------------------------------------------

/// One authenticated connection to the open window. The app proves it holds the token first
/// (`auth.challenge`), then the client answers with its own proof: the token never crosses the
/// wire, and a program that took a stale port learns nothing derived from it.
pub struct Window {
    addr: SocketAddr,
    token: String,
    conn: Option<(BufReader<TcpStream>, TcpStream)>,
    next_id: u64,
}

impl Window {
    /// A client for the window on `127.0.0.1:port` with `token`; connects on the first call.
    pub fn new(port: u16, token: String) -> Self {
        Self { addr: SocketAddr::from(([127, 0, 0, 1], port)), token, conn: None, next_id: 1 }
    }

    /// Connects and runs the challenge handshake.
    pub fn connect(&mut self) -> Result<(), String> {
        self.conn = None;
        let stream = TcpStream::connect_timeout(&self.addr, CONNECT_TIMEOUT).map_err(|e| e.to_string())?;
        stream.set_nodelay(true).ok();
        stream.set_write_timeout(Some(CALL_TIMEOUT)).map_err(|e| e.to_string())?;
        let mut conn = (BufReader::new(stream.try_clone().map_err(|e| e.to_string())?), stream);
        let client_nonce = security::generate_nonce().map_err(|e| e.to_string())?;
        let challenge = round_trip(&mut conn, 0, security::CHALLENGE_METHOD, json!({"clientNonce": client_nonce}))?
            .map_err(|e| format!("{} refused challenge authentication ({e}); the agent token was not used", self.addr))?;
        let field = |key: &str| challenge.get(key).and_then(Value::as_str).filter(|v| security::is_hex256(v)).map(str::to_owned);
        let (Some(server_nonce), Some(server_proof)) = (field("serverNonce"), field("serverProof")) else {
            return Err(format!("{} answered the challenge without a proof; the agent token was not used", self.addr));
        };
        if !security::proof_matches(&self.token, ProofRole::Server, &client_nonce, &server_nonce, &server_proof) {
            return Err(format!("{} could not prove it holds TuraPPT's agent token; nothing was sent to it", self.addr));
        }
        let proof = security::handshake_proof(&self.token, ProofRole::Client, &client_nonce, &server_nonce).map_err(|e| e.to_string())?;
        round_trip(&mut conn, 0, security::AUTH_METHOD, json!({"proof": proof}))?.map_err(|e| format!("TuraPPT refused the agent token: {e}"))?;
        self.conn = Some(conn);
        Ok(())
    }
}

/// Sends one request and reads the reply with its `id` (lines for other ids are skipped): `Err`
/// when the connection failed, `Ok(Err)` when the app answered with an error.
fn round_trip(conn: &mut (BufReader<TcpStream>, TcpStream), id: u64, method: &str, params: Value) -> Result<Result<Value, String>, String> {
    let (reader, writer) = conn;
    let line = json!({"id": id, "method": method, "params": params}).to_string();
    writer.write_all(line.as_bytes()).and_then(|()| writer.write_all(b"\n")).and_then(|()| writer.flush()).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + CALL_TIMEOUT;
    loop {
        let reply = read_line(reader, deadline)?;
        let v: Value = serde_json::from_slice(&reply).map_err(|e| format!("bad reply from the window: {e}"))?;
        if v.get("id").and_then(Value::as_u64) != Some(id) {
            continue;
        }
        return Ok(if v.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(v.get("result").cloned().unwrap_or(Value::Null))
        } else {
            Err(v.get("error").and_then(Value::as_str).unwrap_or("unknown error").to_owned())
        });
    }
}

/// One reply line, at most [`MAX_REPLY_BYTES`] before its newline, read by `deadline`. One read at
/// a time, so the deadline holds between reads: a peer that trickles bytes can't stretch it.
fn read_line(reader: &mut BufReader<TcpStream>, deadline: Instant) -> Result<Vec<u8>, String> {
    let mut line = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("the window did not answer in time".into());
        }
        reader.get_ref().set_read_timeout(Some(left)).map_err(|e| e.to_string())?;
        let (used, done) = match reader.fill_buf() {
            Ok([]) => return Err("the window closed the connection".into()),
            Ok(buf) => {
                let end = buf.iter().position(|&b| b == b'\n').map_or((buf.len(), false), |i| (i + 1, true));
                line.extend_from_slice(&buf[..end.0]);
                end
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => continue,
            Err(e) => return Err(e.to_string()),
        };
        // What follows the newline stays buffered for the next line.
        reader.consume(used);
        let body = line.len() as u64 - u64::from(done);
        if body > MAX_REPLY_BYTES {
            return Err("the window's reply is too long".into());
        }
        if done {
            return Ok(line);
        }
    }
}

impl Backend for Window {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        if self.conn.is_none() {
            self.connect().map_err(|e| format!("the TuraPPT window is not reachable: {e}; `{method}`: nothing was sent"))?;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let Some(conn) = self.conn.as_mut() else { return Err("not connected".into()) };
        match round_trip(conn, id, method, params) {
            Ok(answer) => answer,
            // Never sent again: the request may have run. The next call reconnects.
            Err(e) => {
                self.conn = None;
                Err(format!(
                    "lost the connection to the TuraPPT window ({e}); `{method}` may or may not have run: check the document before retrying"
                ))
            }
        }
    }

    fn has_ui(&self) -> bool {
        true
    }

    fn describe(&self) -> String {
        format!("the open TuraPPT window ({})", self.addr)
    }
}

// ---- The live backend --------------------------------------------------------------------------

type SharedWindow = Arc<Mutex<Window>>;
/// The headless session stays on the server's thread, as the backend does.
type SharedHeadless = Rc<RefCell<Headless>>;

/// Makes each new headless session from its automation roots.
pub type HeadlessMaker = Box<dyn Fn(Option<Arc<AutomationRoots>>) -> Headless + Send + Sync>;

/// What plain `turappt-cli mcp` needs to find the window.
pub struct LiveConfig {
    /// The app's settings folder: connection file, token file and agent settings.
    pub config_dir: PathBuf,
    /// Reads the agent settings saved in a settings folder (`agents.json`).
    pub read_settings: fn(&Path) -> AgentSettings,
    /// Overrides the app's closed-app choice (`--when-closed`).
    pub when_closed: Option<WhenAppClosed>,
    /// Starts the app; `None` when this install can't.
    pub launch: Option<shared::LaunchFn>,
    pub launch_timeout: Duration,
    /// Whether agents may use the app while no window accepts them (the closed-app choice, the
    /// agent folders): never for plain `mcp`; tests replace it.
    pub allowed: fn() -> bool,
    /// `mcp --claude-desktop`: every call goes to the open window, never to a session without one;
    /// without a window the call fails with [`CLAUDE_DESKTOP_CLOSED`].
    pub claude_desktop: bool,
    /// The default agent folder for an empty folder setting; tests replace it.
    pub default_folder: Option<PathBuf>,
    /// Makes each new headless session.
    pub headless: HeadlessMaker,
}

impl LiveConfig {
    /// The settings in `config_dir` as `read_settings` reads them, the agent folder, and a headless
    /// session with a new presentation.
    pub fn new(config_dir: PathBuf, read_settings: fn(&Path) -> AgentSettings) -> Self {
        Self {
            config_dir,
            read_settings,
            when_closed: None,
            launch: None,
            launch_timeout: shared::LAUNCH_TIMEOUT,
            allowed: closed_app_not_for_agents,
            claude_desktop: false,
            default_folder: turappt_account::claude_desktop::folder(APP_NAME),
            headless: Box::new(|roots| Headless::with_document().with_automation_roots(roots)),
        }
    }
}

/// Plain `turappt-cli mcp`: every call goes to the open window while it accepts agents, otherwise
/// to a headless session. The lookup is the shared `craft::automation::agents::Live`; a session
/// that went headless stays headless. With `--claude-desktop` only the window is used.
pub struct LiveBackend {
    live: shared::Live<SharedWindow, SharedHeadless>,
    claude_desktop: bool,
    config_dir: PathBuf,
    read_settings: fn(&Path) -> AgentSettings,
    default_folder: Option<PathBuf>,
}

impl LiveBackend {
    pub fn new(cfg: LiveConfig) -> Self {
        let LiveConfig {
            config_dir,
            read_settings,
            mut when_closed,
            mut launch,
            launch_timeout,
            mut allowed,
            claude_desktop,
            default_folder,
            headless,
        } = cfg;
        if claude_desktop {
            // The window or an error: allowed with the error choice never makes a headless session.
            allowed = || true;
            when_closed = Some(WhenAppClosed::Error);
            launch = None;
        }
        let consent = move |dir: &Path| Consent::new(allowed(), read_settings(dir));
        let connect = |w: &shared::Window| -> Result<SharedWindow, String> {
            let mut window = Window::new(w.port, w.token.clone());
            window.connect()?;
            Ok(Arc::new(Mutex::new(window)))
        };
        let settings_dir = config_dir.clone();
        let make_headless = move |wanted: &HeadlessFolders| -> Result<SharedHeadless, String> {
            // No folders: unconfined only for plain `mcp` as it always ran, with agents not let in.
            // A session for agents the person let in that has no agent folder may use no files.
            let agents_in = || allowed() && read_settings(&settings_dir).allow_agent_control;
            let roots = if wanted.read.is_empty() && wanted.write.is_none() {
                agents_in().then(AutomationRoots::none)
            } else {
                let write: Vec<PathBuf> = wanted.write.iter().cloned().collect();
                Some(AutomationRoots::new(&wanted.read, &write)?.unwrap_or_else(AutomationRoots::none))
            };
            Ok(Rc::new(RefCell::new(headless(roots))))
        };
        let mut shared_cfg = shared::LiveConfig::new(APP_NAME, config_dir.clone(), consent, connect, make_headless);
        shared_cfg.when_closed = when_closed;
        shared_cfg.launch = launch;
        shared_cfg.launch_timeout = launch_timeout;
        shared_cfg.default_folder = default_folder.clone();
        Self { live: shared::Live::new(shared_cfg), claude_desktop, config_dir, read_settings, default_folder }
    }

    /// The folders the open window lets agents use, as the window opens them.
    fn window_folders(&self) -> Value {
        folders_answer(&(self.read_settings)(&self.config_dir).folders_with(self.default_folder.as_deref()))
    }
}

impl Backend for LiveBackend {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let route = self.live.resolve().map_err(|e| if self.claude_desktop { format!("{CLAUDE_DESKTOP_CLOSED} ({e})") } else { e })?;
        match route {
            Route::Window(_) if method == FOLDERS_METHOD => Ok(self.window_folders()),
            Route::Window(w) => w.lock().unwrap_or_else(PoisonError::into_inner).call(method, params),
            // Never reached: the error choice makes none. Refused all the same.
            Route::Headless(_) if self.claude_desktop => Err(CLAUDE_DESKTOP_CLOSED.into()),
            Route::Headless(h) => h.borrow_mut().call(method, params),
        }
    }

    fn has_ui(&self) -> bool {
        matches!(self.live.resolve(), Ok(Route::Window(_)))
    }

    fn describe(&self) -> String {
        if self.claude_desktop {
            "the open TuraPPT window (Use with Claude Desktop)".into()
        } else {
            "the open TuraPPT window while it accepts agents (Use with Claude Desktop), otherwise a session without a window".into()
        }
    }
}

#[cfg(test)]
mod tests;
