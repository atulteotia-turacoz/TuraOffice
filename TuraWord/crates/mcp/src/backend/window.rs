//! `turaword-cli mcp --claude-desktop`: every tool call goes to the open TuraWord window, never to a
//! session without one.
//!
//! While the person has turned on Use with Claude Desktop, the desktop app serves its control
//! channel to agents on loopback and publishes where in its settings folder (`agent-connection.json`,
//! with the token in `agent-control.token` beside it; `craft::control::agents`). This backend reads
//! that file before every call, so Claude Desktop's configuration holds no port and no token and the
//! app may start, quit or move to another port while Claude Desktop stays connected. The window
//! proves it holds the token first (`auth.challenge`), then this client proves it does too: the token
//! never crosses the wire. The window decides whether the call may run (sign-in, the administrator's
//! switches, consent, Stop) and confines the files it opens or saves to the Claude folder.

use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Instant;

use craft::automation::client::{CALL_TIMEOUT, CONNECT_TIMEOUT, MAX_REPLY_BYTES};
use craft::automation::security::{self, ProofRole};
use craft::control::agents::find_window;
use serde_json::{Value, json};

use crate::backend::Backend;

/// The app's name in messages.
const APP: &str = "TuraWord";

/// What a call answers when no window accepts Claude Desktop.
pub const NOT_OPEN: &str = "TuraWord isn't open (or isn't connected to Claude Desktop): open TuraWord, sign in, and turn on Use with Claude Desktop in the AI assistant pane.";

type Conn = (BufReader<TcpStream>, TcpStream);

/// The open window, found again before every call.
pub struct Window {
    /// The app's settings folder: the connection file and the token file.
    settings_dir: Option<PathBuf>,
    /// The connection in use, with the port, process and token it was made for.
    conn: Option<(u16, u32, String, Conn)>,
    next_id: u64,
}

impl Window {
    /// A client for the window whose settings folder is `settings_dir`; nothing connects until a call.
    pub fn new(settings_dir: Option<PathBuf>) -> Self {
        Self { settings_dir, conn: None, next_id: 1 }
    }

    /// A client for the window of this user's TuraWord (its settings folder).
    pub fn for_this_user() -> Self {
        Self::new(turaword_control_key::settings_dir())
    }

    /// The connection for the window the connection file names now, made when it changed.
    fn connection(&mut self) -> Result<&mut Conn, String> {
        let dir = self.settings_dir.as_deref().ok_or_else(|| format!("{NOT_OPEN} (TuraWord has no settings folder on this computer)"))?;
        let Some(w) = find_window(dir, APP)? else {
            self.conn = None;
            return Err(NOT_OPEN.into());
        };
        let same = self.conn.as_ref().is_some_and(|(port, pid, token, _)| *port == w.port && *pid == w.pid && *token == w.token);
        if !same {
            self.conn = None;
            let conn = connect(SocketAddr::from(([127, 0, 0, 1], w.port)), &w.token)?;
            self.conn = Some((w.port, w.pid, w.token.clone(), conn));
        }
        match self.conn.as_mut() {
            Some((_, _, _, conn)) => Ok(conn),
            None => Err(NOT_OPEN.into()),
        }
    }
}

/// Connects and runs the challenge handshake: the app's proof first, then ours.
fn connect(addr: SocketAddr, token: &str) -> Result<Conn, String> {
    let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|e| format!("{NOT_OPEN} ({e})"))?;
    stream.set_nodelay(true).ok();
    stream.set_write_timeout(Some(CALL_TIMEOUT)).map_err(|e| e.to_string())?;
    let mut conn = (BufReader::new(stream.try_clone().map_err(|e| e.to_string())?), stream);
    let client_nonce = security::generate_nonce().map_err(|e| e.to_string())?;
    let challenge = round_trip(&mut conn, 0, security::CHALLENGE_METHOD, json!({"clientNonce": client_nonce}))?
        .map_err(|e| format!("{addr} refused challenge authentication ({e}); the token was not used"))?;
    let field = |key: &str| challenge.get(key).and_then(Value::as_str).filter(|v| security::is_hex256(v)).map(str::to_owned);
    let (Some(server_nonce), Some(server_proof)) = (field("serverNonce"), field("serverProof")) else {
        return Err(format!("{addr} answered the challenge without a proof; the token was not used"));
    };
    if !security::proof_matches(token, ProofRole::Server, &client_nonce, &server_nonce, &server_proof) {
        return Err(format!("{addr} could not prove it is TuraWord; nothing was sent to it"));
    }
    let proof = security::handshake_proof(token, ProofRole::Client, &client_nonce, &server_nonce).map_err(|e| e.to_string())?;
    round_trip(&mut conn, 0, security::AUTH_METHOD, json!({"proof": proof}))?.map_err(|e| format!("TuraWord refused the token: {e}"))?;
    Ok(conn)
}

/// Sends one request and reads the reply with its `id` (lines for other ids are skipped): `Err` when
/// the connection failed, `Ok(Err)` when the app answered with an error.
fn round_trip(conn: &mut Conn, id: u64, method: &str, params: Value) -> Result<Result<Value, String>, String> {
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

/// One reply line, at most [`MAX_REPLY_BYTES`] before its newline, read by `deadline`.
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
        reader.consume(used);
        if line.len() as u64 - u64::from(done) > MAX_REPLY_BYTES {
            return Err("the window's reply is too long".into());
        }
        if done {
            return Ok(line);
        }
    }
}

impl Backend for Window {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let conn = self.connection()?;
        match round_trip(conn, id, method, params) {
            Ok(answer) => answer,
            // Never sent again: the request may have run. The next call reconnects.
            Err(e) => {
                self.conn = None;
                Err(format!(
                    "lost the connection to the TuraWord window ({e}); `{method}` may or may not have run: check the document before retrying"
                ))
            }
        }
    }

    fn has_ui(&self) -> bool {
        true
    }

    fn describe(&self) -> String {
        "the open TuraWord window (Use with Claude Desktop)".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // No settings folder, or one where no window published a connection: the call is refused with
    // what to do, and nothing runs headless.
    #[test]
    fn without_an_open_window_calls_say_what_to_do() {
        let mut none = Window::new(None);
        assert!(none.call("engine.execute", json!({"command": "document.text"})).is_err_and(|e| e.starts_with(NOT_OPEN)));
        let dir = std::env::temp_dir().join(format!("turaword-window-{}", std::process::id()));
        std::fs::create_dir_all(&dir).ok();
        let mut empty = Window::new(Some(dir.clone()));
        assert_eq!(empty.call("document.inspect", json!({})), Err(NOT_OPEN.to_string()));
        assert!(empty.has_ui());
        let _ = std::fs::remove_dir_all(dir);
    }
}
