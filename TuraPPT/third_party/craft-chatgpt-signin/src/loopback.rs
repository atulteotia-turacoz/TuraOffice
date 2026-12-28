//! The loopback listener that takes the browser's answer: `127.0.0.1` only, any free port, path
//! `/auth/callback`.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::{CALLBACK_PATH, Error};

/// The port tried first (the one in OpenAI's examples); any free port when it is taken.
pub const PREFERRED_PORT: u16 = 1455;
/// The most bytes of a request head read.
const MAX_HEAD: usize = 16 * 1024;

/// A listener started before the browser is opened.
pub struct Listener {
    inner: TcpListener,
    port: u16,
}

impl Listener {
    /// Listens on `127.0.0.1:preferred`, or on any free port when that is taken (`0`: any).
    pub fn bind(preferred: u16) -> Result<Listener, Error> {
        let local = |port| TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
        let inner = match local(preferred) {
            Ok(l) => l,
            Err(_) => local(0).map_err(|e| Error::Network(format!("can't listen on 127.0.0.1: {e}")))?,
        };
        let port = inner.local_addr().map_err(|e| Error::Network(e.to_string()))?.port();
        inner.set_nonblocking(true).map_err(|e| Error::Network(e.to_string()))?;
        Ok(Listener { inner, port })
    }

    /// The port listened on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Waits for a `GET /auth/callback?…` and returns its query string, answering the browser with
    /// a page that names `app`. Other paths get 404 and the wait goes on. Stops when `cancel` is set
    /// or after `timeout`.
    pub fn wait(&self, app: &str, cancel: &AtomicBool, timeout: Duration) -> Result<String, Error> {
        let end = Instant::now() + timeout;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            if Instant::now() >= end {
                return Err(Error::TimedOut);
            }
            match self.inner.accept() {
                Ok((stream, _)) => {
                    if let Some(q) = serve(stream, app) {
                        return Ok(q);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(40)),
                Err(e) => return Err(Error::Network(e.to_string())),
            }
        }
    }
}

/// Reads one request; the query string when it is the callback.
fn serve(mut stream: TcpStream, app: &str) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut head = Vec::new();
    let mut buf = [0u8; 2048];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < MAX_HEAD {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => head.extend_from_slice(&buf[..n]),
        }
    }
    let text = String::from_utf8_lossy(&head);
    let line = text.lines().next().unwrap_or_default();
    let mut parts = line.split(' ');
    let (method, target) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if method != "GET" || path != CALLBACK_PATH {
        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return None;
    }
    let body = page(app);
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(reply.as_bytes());
    let _ = stream.flush();
    Some(query.to_string())
}

/// The page the browser shows after answering. The app reports whether signing in worked.
fn page(app: &str) -> String {
    let app: String = app.chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{app}</title></head>\
         <body style=\"font-family:sans-serif;margin:3em\"><h1>{app}</h1>\
         <p>You can close this tab and return to {app}. {app} shows whether ChatGPT is connected.</p></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn get(port: u16, path: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    }

    #[test]
    fn the_callback_query_is_returned_and_other_paths_get_404() {
        let l = Listener::bind(0).unwrap();
        let port = l.port();
        let t = std::thread::spawn(move || {
            let other = get(port, "/callback?code=x");
            let ok = get(port, "/auth/callback?code=abc&state=s");
            (other, ok)
        });
        let q = l.wait("TuraWord", &AtomicBool::new(false), Duration::from_secs(10)).unwrap();
        let (other, ok) = t.join().unwrap();
        assert_eq!(q, "code=abc&state=s");
        assert!(other.starts_with("HTTP/1.1 404"));
        assert!(ok.starts_with("HTTP/1.1 200") && ok.contains("return to TuraWord"));
    }

    #[test]
    fn it_listens_on_127_0_0_1_and_falls_back_to_a_free_port() {
        let a = Listener::bind(0).unwrap();
        let b = Listener::bind(a.port()).unwrap();
        assert_ne!(a.port(), b.port());
        assert_eq!(a.inner.local_addr().unwrap().ip().to_string(), "127.0.0.1");
    }

    #[test]
    fn waiting_stops_on_cancel_and_on_timeout() {
        let l = Listener::bind(0).unwrap();
        let cancel = Arc::new(AtomicBool::new(true));
        assert_eq!(l.wait("X", &cancel, Duration::from_secs(10)), Err(Error::Cancelled));
        assert_eq!(l.wait("X", &AtomicBool::new(false), Duration::from_millis(50)), Err(Error::TimedOut));
    }
}
