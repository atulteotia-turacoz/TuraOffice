//! The documents API on the desktop: ureq with rustls and the signed-in account's bearer token.

use std::time::Duration;

use zeroize::Zeroizing;

use crate::docs::{Method, Pending, Request, Response, Transport};
use crate::{Error, TIMEOUT, Token};

/// The largest JSON answer read, in bytes.
const MAX_ANSWER: u64 = 1024 * 1024;
/// The largest workbook read, in bytes: a little over the server's default limit (200 MB).
const MAX_CONTENT: u64 = 256 * 1024 * 1024;
/// How long a request carrying a whole workbook may take.
const LARGE_TIMEOUT: Duration = Duration::from_secs(600);

/// The documents API of the server at `base` (an address [`crate::check_server`] accepted), as the
/// account `token` signed in to it.
pub struct HttpDocs {
    base: String,
    token: Token,
    agent: ureq::Agent,
    large: ureq::Agent,
    slow: ureq::Agent,
}

fn agent(base: &str, timeout: Duration) -> ureq::Agent {
    let builder = ureq::Agent::config_builder();
    // Plain http:// is only ever this computer ([`crate::check_server`]): never through a proxy.
    let builder = if base.starts_with("http://") { builder.proxy(None) } else { builder };
    let config = builder
        // Answers with an error status carry a message; read them rather than failing.
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .timeout_connect(Some(TIMEOUT))
        // A redirect could send the token somewhere else.
        .max_redirects(0)
        .user_agent(concat!("TuraExcel/", env!("CARGO_PKG_VERSION")))
        .build();
    ureq::Agent::new_with_config(config)
}

impl HttpDocs {
    pub fn new(base: &str, token: Token) -> HttpDocs {
        HttpDocs {
            base: base.trim_end_matches('/').to_string(),
            token,
            agent: agent(base, TIMEOUT),
            large: agent(base, LARGE_TIMEOUT),
            slow: agent(base, crate::assist::TIMEOUT),
        }
    }

    fn send_now(&self, request: Request) -> Result<Response, Error> {
        let url = format!("{}{}", self.base, request.path);
        // The header holds the token: wiped when dropped, like the token.
        let auth = Zeroizing::new(format!("Bearer {}", self.token.expose()));
        let mut builder = ureq::http::Request::builder()
            .method(request.method.name())
            .uri(&url)
            .header("Accept", "application/json")
            .header("Authorization", auth.as_str());
        for (k, v) in &request.headers {
            builder = builder.header(*k, v.as_str());
        }
        let agent = if request.large {
            &self.large
        } else if request.slow {
            &self.slow
        } else {
            &self.agent
        };
        let invalid = |e: ureq::http::Error| Error::Invalid(e.to_string());
        let result = match request.body {
            Some(body) => agent.run(builder.body(body).map_err(invalid)?),
            None if matches!(request.method, Method::Get | Method::Delete) => agent.run(builder.body(()).map_err(invalid)?),
            None => agent.run(builder.body(Vec::new()).map_err(invalid)?),
        };
        let mut resp = result.map_err(network)?;
        let status = resp.status().as_u16();
        let headers = resp.headers().iter().filter_map(|(k, v)| Some((k.as_str().to_string(), v.to_str().ok()?.to_string()))).collect();
        let limit = if request.large && (200..300).contains(&status) { MAX_CONTENT } else { MAX_ANSWER };
        let body = resp.body_mut().with_config().limit(limit).read_to_vec().map_err(network)?;
        Ok(Response { status, headers, body })
    }
}

fn network(e: ureq::Error) -> Error {
    match e {
        ureq::Error::Timeout(_) => Error::Timeout,
        other => Error::Unreachable(other.to_string()),
    }
}

impl Transport for HttpDocs {
    fn send(&self, request: Request) -> Pending<'_, Result<Response, Error>> {
        let answer = self.send_now(request);
        Box::pin(std::future::ready(answer))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;

    use super::*;
    use crate::docs::{DocError, Docs, block_on};

    /// What [`one_shot`] received: the request line, the headers lowercased and the body.
    type Received = (String, Vec<(String, String)>, Vec<u8>);

    /// A server on this computer that answers one request with `status` and `body`, and hands back
    /// what it received: (request line, headers lowercased, body).
    fn one_shot(status: u16, extra: &'static str, body: &'static [u8]) -> (String, std::thread::JoinHandle<Received>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut headers = Vec::new();
            loop {
                let mut h = String::new();
                reader.read_line(&mut h).unwrap();
                let h = h.trim_end();
                if h.is_empty() {
                    break;
                }
                let (k, v) = h.split_once(':').unwrap();
                headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
            }
            let len = headers.iter().find(|(k, _)| k == "content-length").map_or(0, |(_, v)| v.parse::<usize>().unwrap());
            let mut got = vec![0; len];
            reader.read_exact(&mut got).unwrap();
            let mut stream = stream;
            let reason = if status == 200 { "OK" } else { "Error" };
            write!(stream, "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n", body.len()).unwrap();
            stream.write_all(body).unwrap();
            stream.flush().unwrap();
            (line.trim_end().to_string(), headers, got)
        });
        (address, handle)
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    const DOC: &[u8] = br#"{"document":{"id":"abc","app":"turaexcel","name":"Book.xlsx","version":8,"role":"owner","link":"https://x/d/abc"}}"#;

    #[test]
    fn a_save_sends_the_bytes_with_if_match_the_lock_and_the_bearer_token() {
        let (address, server) = one_shot(200, "Content-Type: application/json\r\n", DOC);
        let docs = Docs::new(Arc::new(HttpDocs::new(&address, Token::new("session-token"))));
        let saved = block_on(docs.save("abc", b"PK-bytes".to_vec(), 7, &Token::new("lock-1"))).unwrap();
        assert_eq!(saved.version, 8);
        let (line, headers, body) = server.join().unwrap();
        assert_eq!(line, "PUT /v1/documents/abc/content HTTP/1.1");
        assert_eq!(header(&headers, "authorization"), Some("Bearer session-token"));
        assert_eq!(header(&headers, "if-match"), Some("7"));
        assert_eq!(header(&headers, "x-lock-token"), Some("lock-1"));
        assert_eq!(header(&headers, "content-type"), Some("application/octet-stream"));
        assert_eq!(body, b"PK-bytes");
    }

    #[test]
    fn a_conflict_comes_back_with_the_servers_document() {
        let body = br#"{"error":"newer","code":"conflict","document":{"id":"abc","name":"Book.xlsx","version":9,"role":"editor"}}"#;
        let (address, server) = one_shot(409, "Content-Type: application/json\r\n", body);
        let docs = Docs::new(Arc::new(HttpDocs::new(&address, Token::new("t"))));
        let err = block_on(docs.save("abc", b"x".to_vec(), 7, &Token::new("l"))).unwrap_err();
        assert!(matches!(err, DocError::Conflict(d) if d.version == 9));
        server.join().unwrap();
    }

    #[test]
    fn an_upload_names_the_app_and_the_escaped_name() {
        let (address, server) = one_shot(201, "Content-Type: application/json\r\n", DOC);
        let docs = Docs::new(Arc::new(HttpDocs::new(&address, Token::new("t"))));
        let made = block_on(docs.upload("Q3 plan", b"PK".to_vec())).unwrap();
        assert_eq!(made.id, "abc");
        let (line, _, body) = server.join().unwrap();
        assert_eq!(line, "POST /v1/documents?app=turaexcel&name=Q3%20plan.xlsx HTTP/1.1");
        assert_eq!(body, b"PK");
    }

    #[test]
    fn a_download_reads_the_version_header() {
        let (address, server) = one_shot(200, "X-Document-Version: 4\r\nContent-Type: application/octet-stream\r\n", b"PKbytes");
        let docs = Docs::new(Arc::new(HttpDocs::new(&address, Token::new("t"))));
        let content = block_on(docs.content("abc", Some(4))).unwrap();
        assert_eq!(content.bytes, b"PKbytes");
        assert_eq!(content.version, Some(4));
        let (line, _, _) = server.join().unwrap();
        assert_eq!(line, "GET /v1/documents/abc/content?version=4 HTTP/1.1");
    }

    /// Nothing listens on port 9 of this computer (discard): the call fails as offline, at once.
    #[test]
    fn a_server_that_is_off_is_offline() {
        let docs = Docs::new(Arc::new(HttpDocs::new("http://127.0.0.1:9", Token::new("t"))));
        assert!(block_on(docs.list()).unwrap_err().is_offline());
    }
}
