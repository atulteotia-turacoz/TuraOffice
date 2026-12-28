//! The AI assistant's commands (Review › AI assistant): the logic is in [`crate::assist`].

use crate::CommandSpec;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("assist.status", "AI Assistant Status", "Review › AI assistant", crate::assist::status_cmd)
            .params(r#"{"refresh"?: bool}  (whether the TuraOffice server offers the AI assistant to the signed-in account and in which ways, its data notice and the person's consent, the provider in use, the ChatGPT sign-in on this computer, the request running, the last reply and the conversation) → {"state": "starting"|"ready"|"consent_required"|"chatgpt_sign_in"|"chatgpt_desktop_only"|"no_key"|"mode_not_allowed"|"assist_disabled"|"not_signed_in"|"offline"|…, "message", "server", "consented", "provider", "providers", "chatgpt": {"available", "signedIn", "email", "planUsage", "models", "model", "welcomePending", "signingIn", "signingOut", "signedOut", "error", "manageUsage"}, "running", "result", "history"}"#)
            .pure(),
        CommandSpec::new("assist.consent", "Agree to the AI Data Notice", "Review › AI assistant", crate::assist::consent)
            .params(r#"{"accept"?: bool (default true; false withdraws)}  (agrees to the server's current notice: what is sent, to whom, what is kept. The TuraOffice server keeps the answer for the person; nothing goes to an AI provider before they agree) → {"consented", "noticeVersion"} (in the window: {"started": true})"#)
            .pure(),
        CommandSpec::new("assist.acceptNotice", "Agree to the AI Data Notice (Former Name)", "Review › AI assistant", crate::assist::accept_notice)
            .params(r#"{"value"?: bool (default true)}  (the former name of assist.consent)"#)
            .pure(),
        CommandSpec::new("assist.signIn", "Continue with ChatGPT", "Review › AI assistant", crate::assist::plan::sign_in)
            .params(r#"{"newAccount"?: bool (register another ChatGPT account or workspace)}  (desktop only: signs in with your own ChatGPT account in the system browser so AI requests use your ChatGPT plan; the sign-in stays on this computer) → {"signedIn", "email", "planUsage"} (in the window: {"started": true})"#)
            .pure(),
        CommandSpec::new("assist.signInCancel", "Cancel ChatGPT Sign-in", "Review › AI assistant", crate::assist::plan::sign_in_cancel).pure(),
        CommandSpec::new("assist.signOut", "Disconnect ChatGPT", "Review › AI assistant", crate::assist::plan::sign_out)
            .params(r#"{}  (ends the ChatGPT session at OpenAI and clears the sign-in on this computer) → {"signedIn": false, "revoked"} (revoked false: OpenAI didn't confirm; disconnect the app in ChatGPT's settings)"#)
            .pure(),
        CommandSpec::new("assist.models", "ChatGPT Models", "Review › AI assistant", crate::assist::plan::models_cmd)
            .params(r#"{"refresh"?: bool}  (the models your ChatGPT account may use, in OpenAI's order) → {"models": [{"slug", "name"}], "model", "loading"}"#)
            .pure(),
        CommandSpec::new("assist.setModel", "Choose the ChatGPT Model", "Review › AI assistant", crate::assist::plan::set_model)
            .params(r#"{"model": string (a slug assist.models lists; "" the first)}"#)
            .pure(),
        CommandSpec::new("assist.setProvider", "Choose the AI Provider", "Review › AI assistant", crate::assist::plan::set_provider)
            .params(r#"{"provider": "chatgpt" (your ChatGPT plan, desktop) | "claude" | "openai" (API keys on your account page, when the administrator allows them) | "" (ChatGPT where allowed)}"#)
            .pure(),
        CommandSpec::new("assist.dismissWelcome", "Dismiss the ChatGPT Plan Message", "Review › AI assistant", crate::assist::plan::dismiss_welcome).pure(),
        CommandSpec::new("assist.run", "Ask the AI Assistant", "Review › AI assistant", crate::assist::run)
            .params(r#"{"action": "ask"|"improve"|"paraphrase"|"fluent"|"formal"|"simple"|"shorten"|"expand"|"summarize"|"translate"|"continue"|"explain", "instruction"?: string, "text"?: string (default: the selection; for continue with no selection, the text before the caret), "provider"?: "chatgpt"|"claude"|"openai" (default: the one picked), "language"?: BCP-47 tag (translate into), "followUp"?: bool (send the conversation so far), "acceptNotice"?: true (agree to the notice first)}  (ChatGPT: the TuraOffice server checks the request and builds the prompt, then it goes from this computer to OpenAI with your own ChatGPT sign-in; claude/openai: the server asks the provider with your saved key. Nothing changes in the document) → {"ok", "text", "provider", "model", "truncated"} (in the window: {"started": true})"#)
            .pure(),
        CommandSpec::new("assist.cancel", "Cancel the AI Request", "Review › AI assistant", crate::assist::cancel)
            .params(r#"{}  (stops the request running: ChatGPT's answer stops being read; an API-key request's reply is dropped when it comes) → {"cancelled"}"#)
            .pure(),
        CommandSpec::new("assist.clear", "Clear the AI Conversation", "Review › AI assistant", crate::assist::clear).pure(),
        CommandSpec::new("assist.insert", "Insert the AI Reply", "Review › AI assistant", crate::assist::insert)
            .params(r#"{"mode"?: "replace"|"below"|"cursor" (default replace: in place of the selection), "text"?: string (default: the last reply)}  (one Undo step)"#),
        CommandSpec::new("assist.mom", "Minutes of Meeting", "Home › Voice", crate::assist::minutes)
            .params(r#"{"transcript"?: string (default: the selection), "useAi"?: bool (default: when the AI assistant is ready and its notice agreed to), "newDocument"?: bool (default true; false: at the caret), "title"?: string, "date"?: string, "reply"?: string (a model's reply to lay out), "fromResult"?: true (the reply that came for the window's request), "provider"?, "language"?, "acceptNotice"?: true}  (a document with Title, Date, Attendees, Agenda, Discussion, Decisions, an Action items table (Action, Owner, Due date) and Next meeting; without the AI assistant the transcript goes under Discussion) → {"ai", "structured", "newDocument", "title", "attendees", "actions", "decisions"}"#),
    ]
}
