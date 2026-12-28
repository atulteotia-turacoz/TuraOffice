//! The AI assistant's commands (Review › AI assistant): the logic is in [`crate::assist`].

use crate::CommandSpec;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("assist.status", "AI Assistant Status", "Review › AI assistant", crate::assist::status_cmd)
            .params(r#"{"refresh"?: bool}  (whether the TuraOffice server offers the AI assistant to the signed-in account, its providers and data notice, the request running, the last reply and the conversation) → {"state": "starting"|"ready"|"no_key"|"assist_disabled"|"not_signed_in"|"offline"|…, "message", "server", "noticeAccepted", "running", "result", "history"}"#)
            .pure(),
        CommandSpec::new("assist.acceptNotice", "Agree to the AI Data Notice", "Review › AI assistant", crate::assist::accept_notice)
            .params(r#"{"value"?: bool (default true)}  (the text you send goes to the AI provider you choose; asked once before the first request)"#)
            .pure(),
        CommandSpec::new("assist.run", "Ask the AI Assistant", "Review › AI assistant", crate::assist::run)
            .params(r#"{"action": "ask"|"improve"|"paraphrase"|"fluent"|"formal"|"simple"|"shorten"|"expand"|"summarize"|"translate"|"continue"|"explain", "instruction"?: string, "text"?: string (default: the selection; for continue with no selection, the text before the caret), "provider"?: "claude"|"openai", "language"?: BCP-47 tag (translate into), "followUp"?: bool (send the conversation so far), "acceptNotice"?: true}  (sent to the TuraOffice server, which asks the provider with the key the person saved there; nothing changes in the document) → {"ok", "text", "provider", "model", "truncated"} (in the window: {"started": true})"#)
            .pure(),
        CommandSpec::new("assist.cancel", "Cancel the AI Request", "Review › AI assistant", crate::assist::cancel)
            .params(r#"{}  (forgets the request running: its reply is dropped when it comes) → {"cancelled"}"#)
            .pure(),
        CommandSpec::new("assist.clear", "Clear the AI Conversation", "Review › AI assistant", crate::assist::clear).pure(),
        CommandSpec::new("assist.insert", "Insert the AI Reply", "Review › AI assistant", crate::assist::insert)
            .params(r#"{"mode"?: "replace"|"below"|"cursor" (default replace: in place of the selection), "text"?: string (default: the last reply)}  (one Undo step)"#),
        CommandSpec::new("assist.mom", "Minutes of Meeting", "Home › Voice", crate::assist::minutes)
            .params(r#"{"transcript"?: string (default: the selection), "useAi"?: bool (default: when the AI assistant is ready and its notice agreed to), "newDocument"?: bool (default true; false: at the caret), "title"?: string, "date"?: string, "reply"?: string (a model's reply to lay out), "fromResult"?: true (the reply that came for the window's request), "provider"?, "language"?, "acceptNotice"?: true}  (a document with Title, Date, Attendees, Agenda, Discussion, Decisions, an Action items table (Action, Owner, Due date) and Next meeting; without the AI assistant the transcript goes under Discussion) → {"ai", "structured", "newDocument", "title", "attendees", "actions", "decisions"}"#),
    ]
}
