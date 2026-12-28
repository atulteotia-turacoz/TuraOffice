//! The two providers: Claude through Anthropic's official Rust SDK, and OpenAI's Responses API
//! over HTTPS with reqwest (OpenAI has no official Rust SDK). Each request uses the caller's own key
//! (or the organisation's); nothing here logs a key or the text, and error messages from a provider
//! are cleaned of anything that looks like a key before they go anywhere.

use std::time::Duration;

use anthropic::types::beta::messages::{
    BetaContentBlock, BetaEffortLevel, BetaFallbacksParam, BetaMessageParam, BetaOutputConfig, BetaStopReason, BetaThinkingConfigAdaptive,
    MessageCreateParams,
};
use anthropic::{CallError, Client};
use serde_json::{Value, json};

/// How long one attempt at a provider may take.
pub const TIMEOUT: Duration = Duration::from_secs(150);
/// How long a whole call may take, retries included (under the reverse proxy's 300 s).
pub const TOTAL_TIMEOUT: Duration = Duration::from_secs(170);
/// The most tokens an answer may have.
pub const MAX_TOKENS: i64 = 16_000;
/// The beta that turns on Anthropic's server-side refusal fallbacks.
pub const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
/// Anthropic's default address.
pub const ANTHROPIC_URL: &str = "https://api.anthropic.com";
/// OpenAI's default address.
pub const OPENAI_URL: &str = "https://api.openai.com";
/// The largest answer read from OpenAI.
const MAX_OPENAI_ANSWER: usize = 8 * 1024 * 1024;
/// The longest provider message passed on.
const MAX_MESSAGE_CHARS: usize = 300;

/// Who said a turn of the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaker {
    User,
    Assistant,
}

/// One request to a provider.
pub struct Prompt {
    pub system: String,
    /// The conversation, ending with the person's message.
    pub turns: Vec<(Speaker, String)>,
    pub model: String,
}

/// A provider's answer.
#[derive(Debug, PartialEq, Eq)]
pub struct Reply {
    pub text: String,
    /// The model that answered (after any fallback).
    pub model: String,
    /// The answer stopped at the token limit.
    pub truncated: bool,
}

/// Why there is no answer. Messages are safe to show and to log: no key, no text.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// The model declined the request.
    Refused(String),
    /// The provider answered with an error, or couldn't be reached.
    Provider(String),
}

impl Failure {
    pub fn message(&self) -> &str {
        match self {
            Failure::Refused(m) | Failure::Provider(m) => m,
        }
    }
}

/// `message` without `key` or anything else that looks like an API key (`sk-…`), and not too long.
pub fn sanitize(message: &str, key: &str) -> String {
    let mut s = if key.len() >= 8 { message.replace(key, "[key]") } else { message.to_string() };
    // Any word starting with sk- (Anthropic's and OpenAI's key prefix) is cut to its prefix.
    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_str();
    while let Some(at) = rest.find("sk-") {
        out.push_str(&rest[..at]);
        out.push_str("sk-…");
        let tail = &rest[at + 3..];
        let end = tail.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).unwrap_or(tail.len());
        rest = &tail[end..];
    }
    out.push_str(rest);
    s = out;
    if s.chars().count() > MAX_MESSAGE_CHARS {
        s = s.chars().take(MAX_MESSAGE_CHARS).collect::<String>() + "…";
    }
    s
}

/// The effort level a setting names.
pub fn effort(name: &str) -> Option<BetaEffortLevel> {
    Some(match name {
        "low" => BetaEffortLevel::Low,
        "medium" => BetaEffortLevel::Medium,
        "high" => BetaEffortLevel::High,
        "xhigh" => BetaEffortLevel::XHigh,
        "max" => BetaEffortLevel::Max,
        _ => return None,
    })
}

/// Asks Claude, with adaptive thinking, the configured effort and Anthropic's default refusal
/// fallbacks. `base` overrides Anthropic's address (tests).
pub async fn claude(key: &str, base: Option<&str>, effort_name: &str, prompt: Prompt) -> Result<Reply, Failure> {
    let mut builder = Client::builder().api_key(key).timeout(TIMEOUT).total_timeout(TOTAL_TIMEOUT).max_retries(1);
    if let Some(b) = base {
        builder = builder.base_url(b);
    }
    let client = builder.build().map_err(|e| Failure::Provider(sanitize(&format!("The Claude client can't be set up: {e}"), key)))?;
    let messages: Vec<BetaMessageParam> = prompt
        .turns
        .into_iter()
        .map(|(who, text)| match who {
            Speaker::User => BetaMessageParam::user(text),
            Speaker::Assistant => BetaMessageParam::assistant(text),
        })
        .collect();
    let mut config = BetaOutputConfig::new();
    if let Some(level) = effort(effort_name) {
        config = config.effort(level);
    }
    let params = MessageCreateParams::new(prompt.model.as_str(), messages, MAX_TOKENS)
        .system(prompt.system)
        .thinking(BetaThinkingConfigAdaptive::new())
        .output_config(config)
        .fallbacks(BetaFallbacksParam::Default)
        .add_beta(FALLBACK_BETA);
    let message = client.beta().messages().create(params).await.map_err(|e| claude_failure(&e, key))?;
    if message.stop_reason == Some(BetaStopReason::Refusal) {
        return Err(Failure::Refused("Claude declined this request. Rephrase it, or try the other provider.".into()));
    }
    // Text before a fallback block came from the model that declined: only what follows counts.
    let mut text = String::new();
    for block in &message.content {
        match block {
            BetaContentBlock::Fallback(_) => text.clear(),
            BetaContentBlock::Text(t) => text.push_str(&t.text),
            _ => {}
        }
    }
    Ok(Reply { text, model: message.model.as_str().to_string(), truncated: message.stop_reason == Some(BetaStopReason::MaxTokens) })
}

fn claude_failure(e: &CallError, key: &str) -> Failure {
    let m = match e {
        CallError::Api(api) => {
            let status = api.status().as_u16();
            let detail = api.message().unwrap_or("no details");
            match status {
                401 => "Anthropic refused the API key (401). Check or replace it in your TuraOffice account settings.".to_string(),
                403 => format!("Anthropic refused the request (403): {detail}"),
                429 => format!("Anthropic's rate limit or spending limit for this key was reached (429): {detail}"),
                529 => "Claude is overloaded at the moment (529). Try again shortly.".to_string(),
                s => format!("Anthropic answered with an error ({s}): {detail}"),
            }
        }
        CallError::Timeout(_) => "Claude took too long to answer. Try a shorter text or try again.".to_string(),
        CallError::Connection(_) => "The TuraOffice server can't reach Anthropic's API at the moment.".to_string(),
        other => format!("The Claude request failed: {other}"),
    };
    Failure::Provider(sanitize(&m, key))
}

/// The JSON body of a Responses API request.
pub fn openai_body(prompt: &Prompt) -> Value {
    let input: Vec<Value> =
        prompt.turns.iter().map(|(who, text)| json!({"role": if *who == Speaker::User { "user" } else { "assistant" }, "content": text})).collect();
    json!({
        "model": prompt.model,
        "instructions": prompt.system,
        "input": input,
        "max_output_tokens": MAX_TOKENS,
        // OpenAI keeps no copy for later retrieval.
        "store": false,
    })
}

/// A Responses API answer as a [`Reply`].
pub fn openai_reply(answer: &Value, key: &str) -> Result<Reply, Failure> {
    let mut text = String::new();
    let mut refusal = None;
    for item in answer["output"].as_array().into_iter().flatten() {
        if item["type"] != "message" {
            continue;
        }
        for part in item["content"].as_array().into_iter().flatten() {
            match part["type"].as_str() {
                Some("output_text") => text.push_str(part["text"].as_str().unwrap_or_default()),
                Some("refusal") => refusal = Some(part["refusal"].as_str().unwrap_or_default().to_string()),
                _ => {}
            }
        }
    }
    let status = answer["status"].as_str().unwrap_or("completed");
    let reason = answer["incomplete_details"]["reason"].as_str().unwrap_or("");
    if text.is_empty() {
        if let Some(r) = refusal {
            return Err(Failure::Refused(sanitize(&format!("ChatGPT declined this request: {r}"), key)));
        }
        if status == "incomplete" && reason == "content_filter" {
            return Err(Failure::Refused("OpenAI's content filter stopped this answer.".into()));
        }
        if status == "failed" {
            let m = answer["error"]["message"].as_str().unwrap_or("no details");
            return Err(Failure::Provider(sanitize(&format!("OpenAI couldn't answer: {m}"), key)));
        }
    }
    Ok(Reply {
        text,
        model: answer["model"].as_str().unwrap_or_default().to_string(),
        truncated: status == "incomplete" && reason == "max_output_tokens",
    })
}

/// Asks OpenAI's Responses API at `base` (`https://api.openai.com`).
pub async fn openai(http: &reqwest::Client, key: &str, base: &str, prompt: Prompt) -> Result<Reply, Failure> {
    let url = format!("{}/v1/responses", base.trim_end_matches('/'));
    let body = serde_json::to_vec(&openai_body(&prompt)).map_err(|e| Failure::Provider(format!("The request can't be written: {e}")))?;
    let sent = http
        .post(url)
        .bearer_auth(key)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| {
            Failure::Provider(if e.is_timeout() {
                "ChatGPT took too long to answer. Try a shorter text or try again.".to_string()
            } else {
                "The TuraOffice server can't reach OpenAI's API at the moment.".to_string()
            })
        })?;
    let status = sent.status().as_u16();
    let bytes = sent.bytes().await.map_err(|_| Failure::Provider("OpenAI's answer couldn't be read.".into()))?;
    if bytes.len() > MAX_OPENAI_ANSWER {
        return Err(Failure::Provider("OpenAI's answer is too large.".into()));
    }
    let answer: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if status != 200 {
        let detail = answer["error"]["message"].as_str().unwrap_or("no details");
        let m = match status {
            401 => "OpenAI refused the API key (401). Check or replace it in your TuraOffice account settings.".to_string(),
            429 => format!("OpenAI's rate limit or quota for this key was reached (429): {detail}"),
            s => format!("OpenAI answered with an error ({s}): {detail}"),
        };
        return Err(Failure::Provider(sanitize(&m, key)));
    }
    openai_reply(&answer, key)
}

/// The HTTP client for OpenAI: rustls, the timeout, no redirects.
pub fn openai_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(TOTAL_TIMEOUT)
        .connect_timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("turaoffice-server")
        .build()
        .map_err(|e| format!("the HTTP client for OpenAI can't be set up: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_never_survive_sanitizing() {
        let key = "sk-ant-api03-SECRETSECRETSECRET";
        let m = sanitize(&format!("invalid x-api-key {key} (also sk-proj-OTHERKEY123, and sk-)"), key);
        assert!(!m.contains("SECRET") && !m.contains("OTHERKEY"), "{m}");
        assert!(m.contains("[key]") && m.contains("sk-…"), "{m}");
        let long = sanitize(&"x".repeat(1000), key);
        assert_eq!(long.chars().count(), MAX_MESSAGE_CHARS + 1);
    }

    #[test]
    fn effort_levels() {
        assert_eq!(effort("medium"), Some(BetaEffortLevel::Medium));
        assert_eq!(effort("max"), Some(BetaEffortLevel::Max));
        assert_eq!(effort("extreme"), None);
    }

    #[test]
    fn openai_requests_and_answers() {
        let p = Prompt {
            system: "sys".into(),
            turns: vec![(Speaker::User, "a".into()), (Speaker::Assistant, "b".into()), (Speaker::User, "c".into())],
            model: "m".into(),
        };
        let b = openai_body(&p);
        assert_eq!(b["instructions"], "sys");
        assert_eq!(b["store"], false);
        assert_eq!(b["input"][1], json!({"role": "assistant", "content": "b"}));
        let ok = json!({"model": "m-1", "status": "completed", "output": [
            {"type": "reasoning", "summary": []},
            {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "Hello "}, {"type": "output_text", "text": "there"}]}
        ]});
        assert_eq!(openai_reply(&ok, "k").unwrap(), Reply { text: "Hello there".into(), model: "m-1".into(), truncated: false });
        let cut = json!({"model": "m", "status": "incomplete", "incomplete_details": {"reason": "max_output_tokens"},
            "output": [{"type": "message", "content": [{"type": "output_text", "text": "Hal"}]}]});
        assert!(openai_reply(&cut, "k").unwrap().truncated);
        let no = json!({"status": "completed", "output": [{"type": "message", "content": [{"type": "refusal", "refusal": "I can't help"}]}]});
        assert!(matches!(openai_reply(&no, "k"), Err(Failure::Refused(_))));
    }
}
