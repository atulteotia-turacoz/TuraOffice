//! The assistant client: the requests it builds, the server's error codes, and the checks made
//! before anything is sent. Desktop only: the tests drive the client with `block_on`.
#![cfg(not(target_arch = "wasm32"))]

use serde_json::json;

use super::{Ask, AssistClient, AssistError, MAX_REQUEST_BYTES, Turn};
use crate::documents::{Method, Response, block_on};
use crate::fake_assist::FakeAssist;

fn ask(action: &str, text: &str) -> Ask {
    Ask { action: action.into(), text: text.into(), ..Ask::default() }
}

#[test]
fn a_request_posts_the_app_action_text_and_history_and_waits_long() {
    let fake = FakeAssist::new().consented().reply("improve", "Better text.");
    let mut a = ask("improve", "bad text");
    a.history = vec![Turn { role: "user".into(), content: "hi".into() }];
    a.provider = Some("claude".into());
    let reply = block_on(AssistClient::new(&fake).run(&a)).unwrap();
    assert_eq!(reply.text, "Better text.");
    let sent = &fake.asked()[0];
    assert_eq!(sent["app"], "turaword");
    assert_eq!(sent["action"], "improve");
    assert_eq!(sent["history"], json!([{"role": "user", "content": "hi"}]));
    assert!(sent.get("instruction").is_none(), "no empty instruction is sent");
    let r = super::Request::new(Method::Post, "/v1/assist".into()).slow();
    assert!(r.slow && !r.download, "the reply may take minutes but is JSON");
}

#[test]
fn the_servers_error_codes_become_errors_the_window_can_explain() {
    let fake = FakeAssist::new();
    for (status, code, expected) in [
        (412, "no_key", AssistError::NoKey),
        (403, "assist_disabled", AssistError::Disabled("refused".into())),
        (428, "consent_required", AssistError::ConsentRequired),
        (403, "mode_not_allowed", AssistError::ModeNotAllowed("refused".into())),
        (400, "bad_request", AssistError::Rejected("refused".into())),
        (401, "", AssistError::NotSignedIn),
        (413, "", AssistError::TooLarge),
        (429, "", AssistError::RateLimited),
        (503, "", AssistError::Unavailable),
    ] {
        fake.fail_with(Some((status, code)));
        assert_eq!(block_on(AssistClient::new(&fake).run(&ask("summarize", "x"))).unwrap_err(), expected, "{status}");
    }
    fake.fail_with(Some((502, "provider_error")));
    assert_eq!(block_on(AssistClient::new(&fake).run(&ask("summarize", "x"))).unwrap_err().code(), "provider_error");
    fake.fail_with(None);
    fake.set_offline(true);
    assert_eq!(block_on(AssistClient::new(&fake).status()).unwrap_err(), AssistError::Offline);
}

#[test]
fn bad_requests_are_refused_before_anything_is_sent() {
    let fake = FakeAssist::new().consented();
    let c = AssistClient::new(&fake);
    assert!(matches!(block_on(c.run(&ask("dance", "x"))), Err(AssistError::Rejected(_))));
    let mut a = ask("translate", "x");
    a.language = Some("en US; drop".into());
    assert!(matches!(block_on(c.run(&a)), Err(AssistError::Rejected(_))));
    assert_eq!(block_on(c.run(&ask("summarize", &"a".repeat(MAX_REQUEST_BYTES + 1)))), Err(AssistError::TooLarge));
    assert!(matches!(block_on(c.run(&ask("ask", "  "))), Err(AssistError::Rejected(_))), "an empty question");
    assert!(matches!(block_on(c.run(&ask("continue", ""))), Err(AssistError::Rejected(_))), "continue needs text");
    assert!(matches!(block_on(c.run(&ask("translate", "x"))), Err(AssistError::Rejected(_))), "translate needs a language");
    assert!(fake.asked().is_empty());
}

#[test]
fn the_status_lists_only_providers_the_client_knows() {
    let fake = FakeAssist::new().with_providers(&["claude", "openai", "other"]);
    let st = block_on(AssistClient::new(&fake).status()).unwrap();
    assert!(st.enabled && st.own_keys.claude && st.own_keys.openai);
    assert_eq!(st.usable(), vec!["claude".to_string(), "openai".to_string()]);
    assert!(!st.notice.is_empty());
    let unexpected = Response::json(200, &json!([1, 2]));
    assert!(super::failure(&Response { status: 418, ..unexpected }).code() == "server");
}

#[test]
fn the_status_carries_modes_consent_and_the_notice_paragraphs() {
    let fake = FakeAssist::new();
    let st = block_on(AssistClient::new(&fake).status()).unwrap();
    assert!(st.chatgpt_allowed() && st.api_key_allowed());
    assert!(!st.consented());
    assert_eq!(st.notice_version, 1);
    assert_eq!(st.notice_paragraphs().len(), 2, "paragraphs are split at blank lines");
    fake.set_enabled(false);
    let off = block_on(AssistClient::new(&fake).status()).unwrap();
    assert!(!off.chatgpt_allowed() && !off.api_key_allowed());
    assert_eq!(off.disabled_reason.as_deref(), Some("organisation"));
}

#[test]
fn consent_is_recorded_for_the_version_shown_and_can_be_withdrawn() {
    let fake = FakeAssist::new();
    let c = AssistClient::new(&fake);
    let st = block_on(c.consent(true, 1)).unwrap();
    assert!(st.consented());
    assert_eq!(st.consent.version, Some(1));
    assert!(st.consent.at.is_some(), "when, in Unix seconds");
    assert!(!block_on(c.consent(false, 1)).unwrap().consented());
    // The notice changed after it was shown (409 notice_changed): agree to the new one first.
    fake.set_notice_version(2);
    assert_eq!(block_on(c.consent(true, 1)), Err(AssistError::ConsentRequired));
    assert_eq!(fake.consent(), None);
}

#[test]
fn prepare_is_refused_until_consent_and_returns_the_prompt_without_the_provider() {
    let fake = FakeAssist::new();
    let c = AssistClient::new(&fake);
    let mut a = ask("improve", "draft");
    a.provider = Some("chatgpt".into());
    a.history = vec![Turn { role: "user".into(), content: "earlier".into() }, Turn { role: "assistant".into(), content: "answer".into() }];
    assert_eq!(block_on(c.prepare(&a)), Err(AssistError::ConsentRequired));
    assert!(fake.prepared().is_empty(), "nothing passes before consent");
    block_on(c.consent(true, 1)).unwrap();
    let p = block_on(c.prepare(&a)).unwrap();
    assert!(p.instructions.contains("improve"));
    assert!(p.input.contains("draft"));
    assert_eq!(p.history.len(), 2);
    assert_eq!(p.history[1].role, "assistant");
    assert!(p.max_chars > 0);
    assert!(fake.prepared()[0].get("provider").is_none(), "the server only builds the prompt");
}

#[test]
fn prepare_follows_the_administrators_switches() {
    let fake = FakeAssist::new().consented().with_modes(&["api_key"]);
    let c = AssistClient::new(&fake);
    assert!(matches!(block_on(c.prepare(&ask("summarize", "x"))), Err(AssistError::ModeNotAllowed(m)) if !m.is_empty()));
    fake.set_enabled(false);
    let e = block_on(c.prepare(&ask("summarize", "x"))).unwrap_err();
    assert_eq!(e.code(), "assist_disabled");
    assert!(e.to_string().starts_with("The AI assistant is turned off by your administrator."), "{e}");
}

#[test]
fn chatgpt_failures_keep_their_codes() {
    let e: AssistError = craft_chatgpt_signin::Error::UsageLimit.into();
    assert_eq!(e.code(), "subscription_sharing_usage_limit_exceeded");
    assert!(e.to_string().contains("Usage limit reached"));
    let other = AssistError::Plan { code: "something_new".into(), message: "m".into() };
    assert_eq!(other.code(), "chatgpt_error");
}
