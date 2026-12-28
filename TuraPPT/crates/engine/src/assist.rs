//! The AI assistant through the TuraOffice server (`turappt_account::assist`), for the `assist.*`
//! commands (`cmd::assist`).
//!
//! Two ways, as the administrator allows: the person's own ChatGPT sign-in on the desktop
//! ([`crate::assist_plan`]: the server prepares the request, this computer sends it to OpenAI), or
//! an API key saved on the website (the server asks the provider). Nothing is sent before the
//! person agreed to the server's data notice (`assist.consent`); the server refuses too.
//!
//! One request runs at a time. In the window and the browser it runs off the UI thread and its
//! answer waits in an inbox until `assist.poll`; elsewhere (CLI, MCP, tests) it finishes before
//! `assist.run` returns. Cancel forgets the running request: its answer is dropped when it comes,
//! and a ChatGPT answer's stream is closed. The last answer and the chat (for follow-up
//! questions) are kept for the session; nothing is written to disk and text is never logged.
//!
//! The reply parsers for slide drafts ([`outline`]) live here; the minutes-of-meeting parser is in
//! [`crate::minutes`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use turappt_account::assist::{Assist as Api, AssistError, AssistReply, AssistRequest, AssistStatus, CHATGPT, Turn};
use turappt_account::docs;
use turappt_model::ShapeKind;

use crate::cloud::{Notify, TransportFactory};
use crate::{DocState, Session};

/// The most characters of slide or deck text sent at once (the server takes about 400 KB).
pub const MAX_CONTEXT_CHARS: usize = 100_000;

pub(crate) enum Done {
    Status(Result<AssistStatus, AssistError>),
    Reply(u64, Result<AssistReply, AssistError>),
    /// Agreeing found the notice changed since it was shown; the new status follows.
    NoticeChanged,
    Plan(crate::assist_plan::PlanDone),
}

/// Where answers made off the UI thread wait for `assist.poll`.
pub(crate) type Inbox = Arc<Mutex<Vec<Done>>>;

/// The request running now.
#[derive(Clone, Debug)]
pub struct Running {
    pub job: u64,
    pub action: String,
    /// The chat turn to record when it succeeds (follow-up questions).
    chat: Option<Turn>,
    /// Set to stop it (a ChatGPT answer's stream is closed).
    cancel: Arc<AtomicBool>,
}

/// A finished request: its answer or why there is none.
#[derive(Clone, Debug, PartialEq)]
pub struct Finished {
    pub job: u64,
    pub action: String,
    pub result: Result<AssistReply, AssistError>,
}

impl Finished {
    /// `{job, action, ok, text?, provider?, model?, truncated?, error?: {kind, message}}`.
    pub fn json(&self) -> Value {
        match &self.result {
            Ok(r) => json!({
                "job": self.job, "action": self.action, "ok": true, "text": r.text,
                "provider": r.provider, "model": r.model, "truncated": r.truncated,
            }),
            Err(e) => json!({"job": self.job, "action": self.action, "ok": false, "error": error_json(e)}),
        }
    }
}

/// `{kind, message, detail?}` for an assistant error.
pub fn error_json(e: &AssistError) -> Value {
    let mut v = json!({"kind": e.kind(), "message": e.to_string()});
    if let Some(d) = e.detail() {
        v["detail"] = json!(d);
    }
    v
}

/// The session's assistant: what the server said, the running request, the last answer and the
/// chat.
#[derive(Default)]
pub struct Assist {
    factory: Option<TransportFactory>,
    background: Option<Notify>,
    status: Option<AssistStatus>,
    status_error: Option<AssistError>,
    asking: bool,
    running: Option<Running>,
    next_job: u64,
    last: Option<Finished>,
    chat: Vec<Turn>,
    inbox: Inbox,
    /// The notice changed while it was shown: agree to the new one.
    notice_changed: bool,
    /// The person's own ChatGPT sign-in (desktop).
    pub plan: crate::assist_plan::Hub,
}

impl Assist {
    /// Requests go through `factory` (tests); `None` is the signed-in account's server (the
    /// website in the browser).
    pub fn set_transport(&mut self, factory: Option<TransportFactory>) {
        self.factory = factory;
    }

    /// Requests run off the UI thread and call `notify` when done (`Some`: the window); `None`
    /// finishes them before the command returns (except in the browser, which can't wait).
    pub fn set_background(&mut self, notify: Option<Notify>) {
        self.background = notify;
    }

    fn background_mode(&self) -> bool {
        self.background.is_some() || cfg!(target_arch = "wasm32")
    }

    /// Whether requests run off the UI thread (the window, the browser).
    pub fn running_in_background(&self) -> bool {
        self.background_mode()
    }

    pub(crate) fn background(&self) -> Option<Notify> {
        self.background.clone()
    }

    pub(crate) fn inbox(&self) -> Inbox {
        self.inbox.clone()
    }

    /// ChatGPT sign-in through `plan` (the desktop app gives the real one; tests a fake).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_plan(&mut self, plan: Option<Arc<dyn crate::chatgpt::Plan>>) {
        self.plan.set(plan);
    }

    /// The real ChatGPT sign-in, keeping its tokens in `dir` (the desktop app's own folder).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn use_chatgpt_folder(&mut self, dir: std::path::PathBuf) {
        self.plan.set(Some(crate::chatgpt::plan(dir)));
    }

    /// Whether the notice changed while it was shown (agree to the new one).
    pub fn notice_changed(&self) -> bool {
        self.notice_changed
    }

    /// What the server last said about the assistant.
    pub fn status(&self) -> Option<&AssistStatus> {
        self.status.as_ref()
    }

    /// Why the status couldn't be read, if it couldn't.
    pub fn status_error(&self) -> Option<&AssistError> {
        self.status_error.as_ref()
    }

    /// The request running now.
    pub fn running(&self) -> Option<&Running> {
        self.running.as_ref()
    }

    /// The last finished request.
    pub fn last(&self) -> Option<&Finished> {
        self.last.as_ref()
    }

    /// The chat so far (questions and answers of `ask` follow-ups).
    pub fn chat(&self) -> &[Turn] {
        &self.chat
    }

    /// Whether `assist.poll` has something to apply.
    pub fn wants_poll(&self) -> bool {
        !self.inbox.lock().unwrap_or_else(PoisonError::into_inner).is_empty()
    }

    pub(crate) fn clear_chat(&mut self) {
        self.chat.clear();
    }

    /// Forgets the running request; its answer is dropped when it comes (a ChatGPT stream is
    /// closed). Whether one was running.
    pub(crate) fn cancel(&mut self) -> bool {
        match self.running.take() {
            Some(r) => {
                r.cancel.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    /// The choice requests go with: `chosen` (the pane's or a script's) when known, else ChatGPT
    /// when the administrator allows it and this program can sign in (or it is the only way
    /// allowed), else the website's choice (`None`).
    pub fn choice(&self, chosen: &str) -> Option<String> {
        if turappt_account::assist::known_choice(chosen) {
            return Some(chosen.to_string());
        }
        // Where this program can't sign in (the browser, scripts) ChatGPT is still the choice when it
        // is the only way allowed, so the pane and scripts say why it can't be used here.
        let chatgpt = self.status.as_ref().is_some_and(|st| st.chatgpt_allowed() && (self.plan.available() || st.key_providers().is_empty()));
        chatgpt.then(|| CHATGPT.to_string())
    }

    fn apply(&mut self, done: Done) {
        match done {
            Done::Status(r) => {
                self.asking = false;
                match r {
                    Ok(st) => {
                        if st.consented() {
                            self.notice_changed = false;
                        }
                        self.status = Some(st);
                        self.status_error = None;
                    }
                    Err(e) => self.status_error = Some(e),
                }
                self.plan.reload_account();
            }
            Done::NoticeChanged => self.notice_changed = true,
            Done::Plan(p) => self.plan.apply(p),
            Done::Reply(job, result) => {
                // A cancelled or replaced request's answer is dropped.
                let Some(running) = self.running.take_if(|r| r.job == job) else { return };
                if let (Ok(reply), Some(question)) = (&result, running.chat) {
                    self.chat.push(question);
                    self.chat.push(Turn { role: "assistant".into(), content: reply.text.clone() });
                }
                match &result {
                    Err(AssistError::Disabled(_) | AssistError::NoKey | AssistError::ModeNotAllowed(_)) => {
                        // The account's settings changed on the website: ask again next time.
                        self.status = None;
                    }
                    Err(AssistError::ConsentRequired(_)) => {
                        if let Some(st) = self.status.as_mut() {
                            st.consent.given = false;
                        }
                    }
                    Err(AssistError::Plan { .. }) => self.plan.reload_account(),
                    _ => {}
                }
                self.last = Some(Finished { job, action: running.action, result });
            }
        }
    }

    pub(crate) fn take_inbox(&mut self) {
        let done: Vec<Done> = std::mem::take(&mut *self.inbox.lock().unwrap_or_else(PoisonError::into_inner));
        for d in done {
            self.apply(d);
        }
    }
}

fn transport(s: &Session) -> Result<Arc<dyn docs::Transport>, AssistError> {
    match s.assist.factory.as_ref() {
        Some(f) => Ok(f()),
        None => crate::cloud::transport(s).map_err(|_| AssistError::SignedOut),
    }
}

/// Asks the server whether the assistant may be used (off the UI thread in the window; the answer
/// comes with the next `assist.poll`).
pub fn refresh_status(s: &mut Session) {
    let transport = match transport(s) {
        Ok(t) => t,
        Err(e) => {
            s.assist.status_error = Some(e);
            return;
        }
    };
    if s.assist.asking {
        return;
    }
    s.assist.asking = true;
    if s.assist.background_mode() {
        let inbox = s.assist.inbox.clone();
        let notify = s.assist.background.clone();
        let spawned = docs::spawn(move || {
            Box::pin(async move {
                let r = Api::new(transport).status().await;
                inbox.lock().unwrap_or_else(PoisonError::into_inner).push(Done::Status(r));
                if let Some(n) = notify {
                    n();
                }
            })
        });
        if spawned.is_err() {
            s.assist.asking = false;
        }
        return;
    }
    let r = docs::block_on(Api::new(transport).status());
    s.assist.apply(Done::Status(r));
}

/// The status, asked for now when it isn't known (headless). In the window an unknown status is
/// asked for and the request refused until it comes.
fn known_status(s: &mut Session) -> Result<AssistStatus, AssistError> {
    if s.assist.status.is_none() {
        refresh_status(s);
    }
    match (&s.assist.status, &s.assist.status_error) {
        (Some(st), _) => Ok(st.clone()),
        (None, Some(e)) if !s.assist.asking => Err(e.clone()),
        _ => Err(AssistError::Server("The AI assistant is still checking with the TuraOffice server. Try again in a moment.".into())),
    }
}

async fn consent_work(transport: Arc<dyn docs::Transport>, accept: bool, version: i64) -> Vec<Done> {
    let api = Api::new(transport);
    match api.consent(accept, version).await {
        Err(AssistError::ConsentRequired(_)) => vec![Done::NoticeChanged, Done::Status(api.status().await)],
        r => vec![Done::Status(r)],
    }
}

/// `assist.consent`: agrees to the notice the server showed (`accept`), or withdraws. In the window
/// the new status comes with the next `assist.poll`.
pub fn consent(s: &mut Session, accept: bool) -> Result<(), AssistError> {
    let transport = transport(s)?;
    let version = known_status(s)?.notice_version;
    s.assist.asking = true;
    if s.assist.background_mode() {
        let inbox = s.assist.inbox.clone();
        let notify = s.assist.background.clone();
        let spawned = docs::spawn(move || {
            Box::pin(async move {
                let done = consent_work(transport, accept, version).await;
                inbox.lock().unwrap_or_else(PoisonError::into_inner).extend(done);
                if let Some(n) = notify {
                    n();
                }
            })
        });
        if let Err(e) = spawned {
            s.assist.asking = false;
            return Err(AssistError::Server(format!("Couldn't start the request: {e}")));
        }
        return Ok(());
    }
    let done = docs::block_on(consent_work(transport, accept, version));
    for d in done {
        s.assist.apply(d);
    }
    match &s.assist.status_error {
        Some(e) => Err(e.clone()),
        None => Ok(()),
    }
}

/// Starts `request` (replacing a running one). In the window it runs off the UI thread and
/// `Ok(None)` comes back; elsewhere its finished result. `follow_up` keeps the question and answer
/// in the chat. Refused before anything is sent while the person hasn't agreed to the notice.
pub fn start(s: &mut Session, mut request: AssistRequest, follow_up: bool) -> Result<Option<Finished>, AssistError> {
    let transport = transport(s)?;
    s.assist.take_inbox();
    let status = known_status(s)?;
    if !status.consented() {
        return Err(AssistError::ConsentRequired(status.notice_version));
    }
    if request.provider.is_none() {
        request.provider = s.assist.choice("");
    }
    let chatgpt = request.provider.as_deref() == Some(CHATGPT);
    if chatgpt {
        request.provider = None;
    }
    s.assist.next_job += 1;
    let job = s.assist.next_job;
    let chat = follow_up.then(|| {
        let content = match (&request.instruction, request.text.trim().is_empty()) {
            (Some(i), true) => i.clone(),
            (Some(i), false) => format!("{i}\n\n{}", request.text),
            (None, _) => request.text.clone(),
        };
        Turn { role: "user".into(), content }
    });
    if follow_up {
        request.history = s.assist.chat.clone();
    }
    let cancel = Arc::new(AtomicBool::new(false));
    s.assist.running = Some(Running { job, action: request.action.clone(), chat, cancel: cancel.clone() });
    if chatgpt {
        if let Err(e) = crate::assist_plan::start_job(s, job, request, transport, cancel) {
            s.assist.running = None;
            return Err(e);
        }
        if s.assist.background_mode() {
            return Ok(None);
        }
        s.assist.take_inbox();
        return Ok(s.assist.last.clone());
    }
    if s.assist.background_mode() {
        let inbox = s.assist.inbox.clone();
        let notify = s.assist.background.clone();
        let spawned = docs::spawn(move || {
            Box::pin(async move {
                let r = Api::new(transport).run(request).await;
                inbox.lock().unwrap_or_else(PoisonError::into_inner).push(Done::Reply(job, r));
                if let Some(n) = notify {
                    n();
                }
            })
        });
        if let Err(e) = spawned {
            s.assist.running = None;
            return Err(AssistError::Server(format!("Couldn't start the request: {e}")));
        }
        return Ok(None);
    }
    let r = docs::block_on(Api::new(transport).run(request));
    s.assist.apply(Done::Reply(job, r));
    Ok(s.assist.last.clone())
}

/// The text of the selection: the selected characters while text is edited (the whole text when
/// nothing is selected in it), else the text of the selected shapes; `None` when there is none.
pub fn selected_text(st: &DocState) -> Option<String> {
    if let Some(t) = &st.selection.text {
        let body = crate::cmd::text::body_of(st, t)?;
        let paras: Vec<String> = body.paragraphs.iter().map(turappt_model::Paragraph::text).collect();
        if !t.is_range() {
            let all = paras.join("\n");
            return (!all.trim().is_empty()).then_some(all);
        }
        let ((p0, c0), (p1, c1)) = t.ordered();
        let mut out = Vec::new();
        for (i, p) in paras.iter().enumerate().take(p1 + 1).skip(p0) {
            let chars: Vec<char> = p.chars().collect();
            let start = if i == p0 { c0.min(chars.len()) } else { 0 };
            let end = if i == p1 { c1.min(chars.len()) } else { chars.len() };
            out.push(chars.get(start..end.max(start)).map(|c| c.iter().collect::<String>()).unwrap_or_default());
        }
        let text = out.join("\n");
        return (!text.trim().is_empty()).then_some(text);
    }
    let texts: Vec<String> = st.selected_shapes().iter().filter_map(|sh| shape_text(sh)).filter(|t| !t.trim().is_empty()).collect();
    (!texts.is_empty()).then(|| texts.join("\n\n"))
}

/// A shape's text, or a table's cells (tab between cells, a line per row).
fn shape_text(sh: &turappt_model::Shape) -> Option<String> {
    if let ShapeKind::Table(tb) = &sh.kind {
        let rows: Vec<String> = tb.rows.iter().map(|r| r.cells.iter().map(|c| body_text(&c.text)).collect::<Vec<_>>().join("\t")).collect();
        return Some(rows.join("\n"));
    }
    if let ShapeKind::Group { children, .. } = &sh.kind {
        let parts: Vec<String> = children.iter().filter_map(shape_text).filter(|t| !t.trim().is_empty()).collect();
        return (!parts.is_empty()).then(|| parts.join("\n"));
    }
    sh.text.as_ref().map(body_text)
}

/// A text body's paragraphs, a line each.
pub fn body_text(body: &turappt_model::text::TextBody) -> String {
    body.paragraphs.iter().map(turappt_model::Paragraph::text).collect::<Vec<_>>().join("\n")
}

/// The text of slide `i`: its title, then the other text boxes, then its notes.
pub fn slide_text(st: &DocState, i: usize) -> Option<String> {
    let slide = st.doc.slides.get(i)?;
    let title = slide.title();
    let mut out = Vec::new();
    if !title.trim().is_empty() {
        out.push(format!("Title: {}", title.trim()));
    }
    for sh in &slide.shapes {
        if sh.ph_type().is_some_and(|k| k.is_title()) {
            continue;
        }
        if let Some(t) = shape_text(sh).filter(|t| !t.trim().is_empty()) {
            out.push(t);
        }
    }
    let notes = body_text(&slide.notes);
    if !notes.trim().is_empty() {
        out.push(format!("Speaker notes: {}", notes.trim()));
    }
    Some(out.join("\n"))
}

/// The text of every slide, each headed `Slide n`, cut at [`MAX_CONTEXT_CHARS`].
pub fn deck_text(st: &DocState) -> String {
    let mut out = String::new();
    for i in 0..st.doc.slides.len() {
        let Some(t) = slide_text(st, i) else { continue };
        out.push_str(&format!("Slide {}\n{}\n\n", i + 1, t));
        if out.chars().count() > MAX_CONTEXT_CHARS {
            break;
        }
    }
    cut(out.trim_end(), MAX_CONTEXT_CHARS)
}

/// `text`, at most `max` characters.
pub fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Strips markdown emphasis and code marks a provider may put around words.
pub fn plain(line: &str) -> String {
    let t = line.trim().replace("**", "").replace("__", "").replace('`', "");
    t.trim().to_string()
}

/// A list item's marker removed: `- `, `* `, `• `, `+ `, `1. `, `1) `, `a) `. `None` when the line
/// has no marker.
pub fn strip_bullet(line: &str) -> Option<&str> {
    let t = line.trim_start();
    for m in ["- ", "* ", "• ", "+ ", "– ", "— ", "▪ ", "◦ "] {
        if let Some(rest) = t.strip_prefix(m) {
            return Some(rest.trim());
        }
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    let letter = usize::from(digits == 0 && t.chars().next().is_some_and(|c| c.is_ascii_lowercase()) && t.chars().nth(1).is_some_and(|c| c == ')'));
    let n = digits.max(letter);
    if n > 0 && n <= 3 {
        let rest = &t[n..];
        if let Some(r) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return Some(r.trim());
        }
    }
    None
}

/// The outline level of an indented line: a tab or two spaces a level, at most 4.
fn indent_level(line: &str) -> usize {
    let mut width = 0;
    for c in line.chars() {
        match c {
            ' ' => width += 1,
            '\t' => width += 2,
            _ => break,
        }
    }
    (width / 2).min(4)
}

/// A provider's reply drafted as a slide: the title, then the bullets (outline level, text).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    pub title: String,
    pub bullets: Vec<(usize, String)>,
}

impl Outline {
    /// The bullets as `slide.new`'s body: a paragraph each, leading tabs for the level.
    pub fn body(&self) -> String {
        self.bullets.iter().map(|(l, t)| format!("{}{}", "\t".repeat(*l), t)).collect::<Vec<_>>().join("\n")
    }
}

/// Reads a slide draft from a reply: the title is the first heading, `Title:` line or first line;
/// list items (at their indentation) and other lines are bullets. Code fences, `Bullets:` labels
/// and empty lines are skipped; a reply with nothing in it has an empty title and no bullets.
pub fn outline(reply: &str) -> Outline {
    let mut out = Outline::default();
    let mut min_level = usize::MAX;
    let mut raw = Vec::new();
    for line in reply.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("```") || trimmed.chars().all(|c| c == '-' || c == '=' || c == '*') {
            continue;
        }
        let heading = trimmed.trim_start_matches('#');
        let is_heading = heading.len() < trimmed.len();
        let text = plain(heading);
        let lower = text.to_lowercase();
        if out.title.is_empty()
            && let Some(t) = ["slide title:", "title:"].iter().find_map(|k| lower.starts_with(k).then(|| text[k.len()..].trim().to_string()))
        {
            out.title = t;
            continue;
        }
        if ["bullets:", "bullet points:", "content:", "body:", "points:"].contains(&lower.as_str()) {
            continue;
        }
        if out.title.is_empty() && (is_heading || strip_bullet(line).is_none()) {
            out.title = text.trim_end_matches(':').to_string();
            continue;
        }
        let level = indent_level(line);
        let item = strip_bullet(line).map_or_else(|| text.clone(), plain);
        if !item.is_empty() {
            min_level = min_level.min(level);
            raw.push((level, item));
        }
    }
    let base = if min_level == usize::MAX { 0 } else { min_level };
    out.bullets = raw.into_iter().map(|(l, t)| (l - base, t)).collect();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_markdown_reply_becomes_a_title_and_levelled_bullets() {
        let o = outline(
            "```markdown\n# **Phase III results**\n\n- Primary endpoint met\n  - HR 0.72 (95% CI 0.61–0.85)\n- Safety consistent\n1. Next: filing\n```",
        );
        assert_eq!(o.title, "Phase III results");
        assert_eq!(
            o.bullets,
            vec![
                (0, "Primary endpoint met".into()),
                (1, "HR 0.72 (95% CI 0.61–0.85)".into()),
                (0, "Safety consistent".into()),
                (0, "Next: filing".into())
            ]
        );
        assert_eq!(o.body(), "Primary endpoint met\n\tHR 0.72 (95% CI 0.61–0.85)\nSafety consistent\nNext: filing");
    }

    #[test]
    fn labelled_and_plain_replies_are_read_too() {
        let o = outline("Title: Study design\nBullets:\n* Randomised\n* Double-blind\n");
        assert_eq!(o.title, "Study design");
        assert_eq!(o.bullets.len(), 2);
        let o = outline("Overview\nFirst point\nSecond point");
        assert_eq!((o.title.as_str(), o.bullets.len()), ("Overview", 2));
        let o = outline("   ");
        assert!(o.title.is_empty() && o.bullets.is_empty());
        // Indented throughout: levels start at 0.
        let o = outline("T\n    - a\n      - b");
        assert_eq!(o.bullets, vec![(0, "a".into()), (1, "b".into())]);
    }

    #[test]
    fn bullet_markers_are_recognised_but_numbers_in_text_are_not() {
        assert_eq!(strip_bullet("12. Twelve"), Some("Twelve"));
        assert_eq!(strip_bullet("b) Second"), Some("Second"));
        assert_eq!(strip_bullet("• dot"), Some("dot"));
        assert_eq!(strip_bullet("2024 was a year"), None);
        assert_eq!(strip_bullet("3.5 mg"), None);
    }
}
