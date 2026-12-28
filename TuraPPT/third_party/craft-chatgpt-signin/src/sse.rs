//! Server-sent events from `POST /v1/responses` with `"stream": true`: text arrives in
//! `response.output_text.delta`; only `response.completed` is success; `response.failed`,
//! `response.incomplete` and `error` are failures, and a stream that ends without
//! `response.completed` is one too.

use std::io::{BufRead, BufReader, Read};
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;

use crate::Error;
use crate::responses::Answer;

/// The most bytes of answer text kept.
pub const MAX_TEXT: usize = 4 << 20;

/// One event.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Event {
    /// The `event:` field (may be empty).
    pub event: String,
    /// The `data:` lines joined with newlines.
    pub data: String,
}

/// Turns lines into events.
#[derive(Debug, Default)]
pub struct Parser {
    event: String,
    data: String,
    has_data: bool,
}

impl Parser {
    /// Takes one line (without its line ending); an event when the line ends one.
    pub fn line(&mut self, line: &str) -> Option<Event> {
        if line.is_empty() {
            let had = std::mem::take(&mut self.has_data);
            let ev = Event { event: std::mem::take(&mut self.event), data: std::mem::take(&mut self.data) };
            return had.then_some(ev);
        }
        if line.starts_with(':') {
            return None;
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => self.event = value.to_string(),
            "data" => {
                if self.has_data {
                    self.data.push('\n');
                }
                self.data.push_str(value);
                self.has_data = true;
            }
            _ => {}
        }
        None
    }
}

/// What an event means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// A piece of the answer's text.
    Text(String),
    /// The answer is complete; the model that gave it, when named.
    Completed(String),
    /// The answer failed.
    Failed(Error),
    /// Nothing the app needs.
    Other,
}

fn s<'a>(v: &'a Value, path: &[&str]) -> &'a str {
    let mut cur = v;
    for p in path {
        match cur.get(p) {
            Some(x) => cur = x,
            None => return "",
        }
    }
    cur.as_str().unwrap_or_default()
}

/// Reads one event.
pub fn interpret(ev: &Event) -> Step {
    if ev.data.trim() == "[DONE]" {
        return Step::Other;
    }
    let v: Value = serde_json::from_str(&ev.data).unwrap_or(Value::Null);
    let kind = match s(&v, &["type"]) {
        "" => ev.event.as_str(),
        t => t,
    };
    match kind {
        "response.output_text.delta" => Step::Text(s(&v, &["delta"]).to_string()),
        "response.completed" => Step::Completed(s(&v, &["response", "model"]).to_string()),
        "response.failed" => Step::Failed(Error::from_api(0, s(&v, &["response", "error", "code"]), s(&v, &["response", "error", "message"]), "")),
        "response.incomplete" => Step::Failed(Error::Incomplete(crate::error::short(s(&v, &["response", "incomplete_details", "reason"])))),
        "error" => {
            let e = v.get("error").filter(|e| e.is_object()).unwrap_or(&v);
            Step::Failed(Error::from_api(0, s(e, &["code"]), s(e, &["message"]), s(e, &["param"])))
        }
        _ => Step::Other,
    }
}

/// Reads a stream to `response.completed`, giving each piece of text to `on_text`. Stops (and drops
/// the reader, closing the connection) when `cancel` is set.
pub fn read(body: impl Read, cancel: &AtomicBool, on_text: &mut dyn FnMut(&str)) -> Result<Answer, Error> {
    let mut reader = BufReader::new(body);
    let mut parser = Parser::default();
    let mut text = String::new();
    let mut line = String::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        line.clear();
        let n = reader.read_line(&mut line).map_err(|e| Error::Network(e.to_string()))?;
        if n == 0 {
            return Err(Error::NoCompletion);
        }
        let Some(ev) = parser.line(line.trim_end_matches(['\r', '\n'])) else { continue };
        match interpret(&ev) {
            Step::Text(t) => {
                if text.len() + t.len() > MAX_TEXT {
                    return Err(Error::Incomplete("max_output".into()));
                }
                if cancel.load(Ordering::Relaxed) {
                    return Err(Error::Cancelled);
                }
                on_text(&t);
                text.push_str(&t);
            }
            Step::Completed(model) => return Ok(Answer { text, model }),
            Step::Failed(e) => return Err(e),
            Step::Other => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(stream: &str) -> (Result<Answer, Error>, Vec<String>) {
        let mut pieces = Vec::new();
        let r = read(stream.as_bytes(), &AtomicBool::new(false), &mut |t| pieces.push(t.to_string()));
        (r, pieces)
    }

    #[test]
    fn text_is_collected_until_response_completed() {
        let stream = "event: response.created\ndata: {\"type\":\"response.created\"}\n\n\
            : keep-alive\n\n\
            event: response.output_text.delta\r\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"Hello, \"}\r\n\r\n\
            data: {\"type\":\"response.output_text.delta\",\"delta\":\"world!\"}\n\n\
            event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"model\":\"gpt-x\"}}\n\n";
        let (r, pieces) = run(stream);
        assert_eq!(r.unwrap(), Answer { text: "Hello, world!".into(), model: "gpt-x".into() });
        assert_eq!(pieces, vec!["Hello, ", "world!"]);
    }

    #[test]
    fn a_stream_that_ends_without_completion_fails() {
        let (r, pieces) = run("data: {\"type\":\"response.output_text.delta\",\"delta\":\"half\"}\n\n");
        assert_eq!(r, Err(Error::NoCompletion));
        assert_eq!(pieces, vec!["half"]);
        assert_eq!(run("").0, Err(Error::NoCompletion));
        // An event not ended by a blank line doesn't count either.
        assert_eq!(run("data: {\"type\":\"response.completed\"}").0, Err(Error::NoCompletion));
    }

    #[test]
    fn failures_carry_their_codes() {
        let failed = "data: {\"type\":\"response.failed\",\"response\":{\"error\":{\"code\":\"subscription_sharing_usage_limit_exceeded\",\"message\":\"limit\"}}}\n\n";
        assert_eq!(run(failed).0, Err(Error::UsageLimit));
        let unavailable = "data: {\"type\":\"response.failed\",\"response\":{\"error\":{\"code\":\"subscription_sharing_usage_unavailable\"}}}\n\n";
        assert_eq!(run(unavailable).0, Err(Error::TemporarilyUnavailable));
        let incomplete = "data: {\"type\":\"response.incomplete\",\"response\":{\"incomplete_details\":{\"reason\":\"max_output_tokens\"}}}\n\n";
        assert_eq!(run(incomplete).0, Err(Error::Incomplete("max_output_tokens".into())));
        let error = "event: error\ndata: {\"type\":\"error\",\"code\":\"subscription_sharing_unsupported_capability\",\"message\":\"no\",\"param\":\"temperature\"}\n\n";
        assert_eq!(run(error).0, Err(Error::UnsupportedCapability("temperature".into())));
        let nested = "data: {\"type\":\"error\",\"error\":{\"code\":\"subscription_sharing_user_not_eligible\"}}\n\n";
        assert_eq!(run(nested).0, Err(Error::NotEligible));
        let other = "data: {\"type\":\"response.failed\",\"response\":{\"error\":{\"code\":\"server_error\",\"message\":\"boom\"}}}\n\n";
        assert_eq!(run(other).0, Err(Error::Failed { status: 0, code: "server_error".into(), message: "boom".into() }));
    }

    #[test]
    fn multi_line_data_and_event_names_without_a_type() {
        let mut p = Parser::default();
        assert_eq!(p.line("event: response.output_text.delta"), None);
        assert_eq!(p.line("data: {\"delta\":"), None);
        assert_eq!(p.line("data: \"x\"}"), None);
        let ev = p.line("").unwrap();
        assert_eq!(ev.data, "{\"delta\":\n\"x\"}");
        assert_eq!(interpret(&ev), Step::Text("x".into()));
        assert_eq!(p.line(""), None);
    }

    #[test]
    fn cancel_stops_before_more_text_is_taken() {
        let cancel = AtomicBool::new(true);
        let r = read("data: {\"type\":\"response.output_text.delta\",\"delta\":\"a\"}\n\n".as_bytes(), &cancel, &mut |_| {});
        assert_eq!(r, Err(Error::Cancelled));
    }
}
