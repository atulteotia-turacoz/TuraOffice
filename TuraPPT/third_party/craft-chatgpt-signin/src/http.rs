//! HTTP through ureq (rustls). Statuses are answers, not errors; nothing here logs a request.

use std::io::Read;
use std::time::Duration;

use crate::Error;

const USER_AGENT: &str = concat!("craft-chatgpt-signin/", env!("CARGO_PKG_VERSION"));
/// The most bytes of a JSON answer read.
const MAX_BODY: u64 = 4 << 20;

/// A finished answer.
pub(crate) struct Answer {
    pub status: u16,
    pub body: String,
}

impl Answer {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap_or(serde_json::Value::Null)
    }
}

/// The agents: one for short calls, one for answers streamed over minutes.
#[derive(Clone)]
pub(crate) struct Http {
    short: ureq::Agent,
    stream: ureq::Agent,
}

fn agent(body: Duration) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .user_agent(USER_AGENT)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(120)))
        .timeout_recv_body(Some(body))
        .build();
    ureq::Agent::new_with_config(config)
}

fn network(e: ureq::Error) -> Error {
    Error::Network(e.to_string())
}

impl Http {
    pub fn new() -> Http {
        Http { short: agent(Duration::from_secs(60)), stream: agent(Duration::from_secs(15 * 60)) }
    }

    fn finish(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Answer, Error> {
        let mut r = r.map_err(network)?;
        let status = r.status().as_u16();
        let body = r.body_mut().with_config().limit(MAX_BODY).read_to_string().map_err(network)?;
        Ok(Answer { status, body })
    }

    /// A form-encoded POST.
    pub fn post_form(&self, url: &str, fields: &[(&str, &str)]) -> Result<Answer, Error> {
        Self::finish(self.short.post(url).header("Accept", "application/json").send_form(fields.iter().copied()))
    }

    /// A GET, with a bearer token when given.
    pub fn get(&self, url: &str, bearer: Option<&str>) -> Result<Answer, Error> {
        let mut req = self.short.get(url).header("Accept", "application/json");
        if let Some(t) = bearer {
            req = req.header("Authorization", format!("Bearer {t}"));
        }
        Self::finish(req.call())
    }

    /// A JSON POST whose answer is read as it comes: the status and a reader of the body. Dropping
    /// the reader closes the connection.
    pub fn post_stream(&self, url: &str, bearer: &str, body: &str) -> Result<(u16, Box<dyn Read + Send>), Error> {
        let r = self
            .stream
            .post(url)
            .header("Authorization", format!("Bearer {bearer}"))
            .header("Content-Type", "application/json")
            .header("Accept", "text/event-stream")
            .send(body)
            .map_err(network)?;
        let status = r.status().as_u16();
        Ok((status, Box::new(r.into_body().into_reader())))
    }
}
