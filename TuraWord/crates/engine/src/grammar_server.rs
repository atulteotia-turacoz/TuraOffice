//! Grammar and style checking with the organisation's own server, beside the built-in spelling and
//! grammar check (`docs/grammar-check.md` in TuraOffice). The requests are
//! [`turaword_account::grammar`]'s, over the same transport as server documents: the signed-in
//! account's token on the desktop, the website's cookie and CSRF token in the browser.
//!
//! What a paragraph sends is its text without tracked deletions and inline objects ([`sent_text`]),
//! in its proofing language (else `auto`). Answers are cached by that text and language, so an
//! unchanged paragraph is never sent again, and a match holds only while its paragraph still sends
//! the same text: an edit hides the paragraph's matches at once, and the next check brings new
//! ones. Character offsets in the answers are mapped back to the paragraph's bytes.
//!
//! The window calls [`tick`] every frame: a moment ([`DEBOUNCE`]) after the document stops
//! changing, the paragraphs without an answer are sent, the caret's first, at most
//! [`MAX_IN_FLIGHT`] at a time, each on a thread of its own on the desktop and asynchronously in the
//! browser. When the server can't be reached, has no grammar checking (503), or has had enough
//! checks for a minute (429), the matches are hidden, the reason is kept for the proofing pane, and
//! checking is tried again later; the built-in spelling check goes on. The CLI, MCP and tests set no
//! notifier: there `review.grammarCheck` finishes its requests before it returns.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use turaword_account::documents::Transport;
use turaword_account::grammar::{Checked, GrammarClient, GrammarError, Language, MAX_TEXT_CHARS, Match, Status};
use turaword_doc::{Path, Pos, StoryRef};

use crate::server_docs::{Notify, TransportFactory};
use crate::{CmdError, CmdResult, Selection, Session, p};

/// How long the document must stay unchanged before its paragraphs are checked, seconds.
pub const DEBOUNCE: f64 = 1.0;
/// The most checks waiting for an answer at once.
pub const MAX_IN_FLIGHT: usize = 3;
/// The most answers cached; past it the cache starts again.
const MAX_CACHE: usize = 4096;
/// The most paragraphs looked at in one document.
const MAX_PARAGRAPHS: usize = 5000;
/// The most matches shown or listed.
pub const MAX_ISSUES: usize = 2000;
/// How long until checking is tried again after a failure, seconds.
const RETRY: f64 = 30.0;
/// … after the server said too many checks (429).
const RETRY_LIMITED: f64 = 60.0;
/// … after the server said it has no grammar checking.
const RETRY_UNAVAILABLE: f64 = 300.0;

/// The issue type and category of the server's spelling matches, which the built-in check already
/// underlines. Both are needed: LanguageTool also gives some grammar rules (`EN_A_VS_AN`, "a apple")
/// the issue type `misspelling`, in other categories.
const MISSPELLING: &str = "misspelling";
const SPELLING_CATEGORY: &str = "TYPOS";

/// Whether `m` is one of the server's spelling matches.
fn is_spelling(m: &Match) -> bool {
    m.rule.issue_type == MISSPELLING && m.rule.category == SPELLING_CATEGORY
}

/// What is cached: the text sent and its language.
type Key = (String, String);

/// What a paragraph sends: its text without tracked deletions and inline objects, the bytes in the
/// paragraph of each character sent, the stretches left unchecked (hidden text, links, text marked
/// "do not check"), and its language.
#[derive(Clone, Debug, PartialEq)]
pub struct Sent {
    pub text: String,
    pub language: String,
    /// Per character sent: its byte range in the paragraph.
    chars: Vec<(usize, usize)>,
    skipped: Vec<(usize, usize)>,
}

impl Sent {
    /// The paragraph's bytes for characters `offset..offset + length` of the text sent; `None` when
    /// that is past its end.
    pub fn bytes(&self, offset: usize, length: usize) -> Option<(usize, usize)> {
        let end = offset.checked_add(length)?;
        if end > self.chars.len() {
            return None;
        }
        if length == 0 {
            let at = self.chars.get(offset).map(|c| c.0).or_else(|| self.chars.last().map(|c| c.1)).unwrap_or(0);
            return Some((at, at));
        }
        Some((self.chars.get(offset)?.0, self.chars.get(end - 1)?.1))
    }

    fn skips(&self, a: usize, b: usize) -> bool {
        self.skipped.iter().any(|&(s, e)| s < b.max(a + 1) && a < e)
    }
}

/// The language a paragraph is checked in: its first checked run's proofing language, as the server
/// knows it (exactly, or its main language), else `auto`.
fn server_language(tag: Option<String>, languages: &[Language]) -> String {
    let Some(tag) = tag.and_then(|t| turaword_proof::lang::normalize_tag(&t)) else { return "auto".into() };
    if languages.is_empty() {
        return if turaword_account::grammar::valid_language(&tag) { tag } else { "auto".into() };
    }
    if let Some(l) = languages.iter().find(|l| l.code.eq_ignore_ascii_case(&tag)) {
        return l.code.clone();
    }
    let primary = tag.split('-').next().unwrap_or("");
    if let Some(l) = languages.iter().find(|l| l.code.eq_ignore_ascii_case(primary)) {
        return l.code.clone();
    }
    "auto".into()
}

/// What the paragraph at `path` in `story` sends (see [`Sent`]); `None` when there is nothing to
/// check, or more than the server takes.
pub fn sent_text(doc: &turaword_doc::Document, story: StoryRef, path: &Path, languages: &[Language]) -> Option<Sent> {
    let p = doc.para(story, path)?;
    if p.text.trim().is_empty() {
        return None;
    }
    // The proofing text has the paragraph's bytes, with each byte of a tracked deletion or an inline
    // object turned into U+0001: those characters are left out of what is sent.
    let proof = turaword_layout::para::proof_text(p);
    let mut text = String::with_capacity(proof.len());
    let mut chars = Vec::new();
    for (i, c) in proof.char_indices() {
        if c == '\u{1}' {
            continue;
        }
        text.push(c);
        chars.push((i, i + c.len_utf8()));
        if chars.len() > MAX_TEXT_CHARS {
            return None;
        }
    }
    if text.trim().is_empty() {
        return None;
    }
    let runs = turaword_layout::para::proof_runs(doc, p, None);
    let skipped: Vec<(usize, usize)> = runs.iter().filter(|r| r.skip).map(|r| (r.range.start, r.range.end)).collect();
    let style = p.props.style.as_deref();
    let tag = p
        .run_ranges()
        .filter(|(r, _)| !r.is_empty() && !skipped.iter().any(|&(s, e)| s <= r.start && r.end <= e))
        .find_map(|(_, c)| doc.styles.resolve_char_in(style, None, c).lang);
    Some(Sent { text, language: server_language(tag, languages), chars, skipped })
}

/// One grammar or style match on the document: bytes `start..end` of the paragraph at `path` in
/// `story`.
#[derive(Clone, Debug, PartialEq)]
pub struct GrammarIssue {
    pub story: StoryRef,
    pub path: Path,
    pub start: usize,
    pub end: usize,
    /// The flagged text.
    pub text: String,
    pub message: String,
    pub short_message: String,
    /// At most five.
    pub replacements: Vec<String>,
    pub rule: String,
    pub category: String,
    pub issue_type: String,
    pub language: String,
}

impl GrammarIssue {
    pub fn start_pos(&self) -> Pos {
        Pos { story: self.story, path: self.path.clone(), off: self.start }
    }

    pub fn end_pos(&self) -> Pos {
        Pos { story: self.story, path: self.path.clone(), off: self.end }
    }

    pub fn json(&self) -> Value {
        json!({
            "start": crate::cmd::pos_json(&self.start_pos()), "end": crate::cmd::pos_json(&self.end_pos()),
            "text": self.text, "message": self.message, "shortMessage": self.short_message,
            "replacements": self.replacements, "rule": self.rule, "category": self.category,
            "issueType": self.issue_type, "language": self.language, "kind": "grammarServer",
        })
    }
}

enum Job {
    Status,
    Check(Key),
}

enum Arrival {
    Status(Result<Status, GrammarError>),
    Checked(Key, Result<Checked, GrammarError>),
}

/// The session's side of the server's grammar checking.
#[derive(Default)]
pub struct Hub {
    factory: Option<TransportFactory>,
    notify: Option<Notify>,
    inbox: Arc<Mutex<Vec<Arrival>>>,
    /// The policy's word, when a test or the caller set it (else [`crate::policy`]'s).
    policy: Option<bool>,
    /// What `GET /v1/grammar` said last; `None` until it answers.
    status: Option<Status>,
    asking_status: bool,
    cache: HashMap<Key, Arc<Vec<Match>>>,
    in_flight: HashSet<Key>,
    /// Why checking stopped, and when (the window's clock).
    failure: Option<GrammarError>,
    failed_at: f64,
    /// Matches ignored until the app closes: (rule, flagged text).
    ignored: HashSet<(String, String)>,
    /// The document and revision last seen, and when it was first seen (the pause starts then).
    seen: Option<(u64, u64)>,
    changed_at: f64,
    now: f64,
    /// Bumped whenever an answer, a failure or an Ignore changes what is shown.
    generation: u64,
    /// The document, revision and generation nothing was left to send at.
    idle_at: Option<(u64, u64, u64)>,
    /// The matches for a document, revision and generation.
    shown: Option<((u64, u64, u64), Arc<Vec<GrammarIssue>>)>,
    /// An explicit check of the document: no pause before sending.
    check_all: bool,
    /// The account change last seen: a sign-in tries again at once.
    account_seen: u64,
}

/// Makes requests go through `factory` (`None`: HTTP with the signed-in account on the desktop,
/// `fetch` in the browser).
pub fn set_transport(s: &mut Session, factory: Option<TransportFactory>) {
    s.grammar_hub.factory = factory;
}

/// Run requests in the background, calling `notify` as each answer arrives (`Some`: the window),
/// or finish them before the command returns (`None`).
pub fn set_notify(s: &mut Session, notify: Option<Notify>) {
    s.grammar_hub.notify = notify;
}

/// Whether requests run in the background ([`set_notify`]).
pub fn has_notify(s: &Session) -> bool {
    s.grammar_hub.notify.is_some()
}

/// Overrides what the organisation's policy says (`None`: the policy file's word again).
pub fn set_policy(s: &mut Session, allowed: Option<bool>) {
    s.grammar_hub.policy = allowed;
    s.grammar_hub.generation += 1;
}

/// Whether the organisation's policy allows checking grammar with its server.
pub fn policy_allows(s: &Session) -> bool {
    s.grammar_hub.policy.unwrap_or_else(crate::policy::grammar_server_allowed)
}

/// Whether grammar is checked with the server as you type: the policy allows it and the person
/// didn't turn it off (File › Options › Proofing; on by default).
pub fn enabled(s: &Session) -> bool {
    policy_allows(s) && s.prefs.grammar_server.unwrap_or(true)
}

fn transport(s: &Session) -> Result<Box<dyn Transport>, GrammarError> {
    if let Some(f) = &s.grammar_hub.factory {
        return Ok(f());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if crate::account::stand_in() {
            return Err(GrammarError::Unavailable);
        }
        let server = crate::account::server(s).map_err(GrammarError::Server)?;
        let token = crate::account::token(&server).ok_or(GrammarError::NotSignedIn)?;
        Ok(Box::new(turaword_account::documents::HttpTransport::new(&server, Some(token))))
    }
    #[cfg(target_arch = "wasm32")]
    Ok(Box::new(turaword_account::documents::FetchTransport::from_page()))
}

async fn run(transport: Box<dyn Transport>, job: Job, inbox: Arc<Mutex<Vec<Arrival>>>, notify: Option<Notify>) {
    let c = GrammarClient::new(transport.as_ref());
    let arrival = match job {
        Job::Status => Arrival::Status(c.status().await),
        Job::Check(key) => {
            let result = c.check(&key.0, &key.1).await;
            Arrival::Checked(key, result)
        }
    };
    inbox.lock().unwrap_or_else(PoisonError::into_inner).push(arrival);
    if let Some(n) = notify {
        n();
    }
}

fn fail(s: &mut Session, e: GrammarError) {
    let hub = &mut s.grammar_hub;
    hub.failure = Some(e);
    hub.failed_at = hub.now;
    hub.generation += 1;
}

/// Starts `job`: in the background when a notifier is set, else to its end now (its answer is
/// applied before this returns).
fn start(s: &mut Session, job: Job) {
    let transport = match transport(s) {
        Ok(t) => t,
        Err(e) => {
            if let Job::Check(key) = &job {
                s.grammar_hub.in_flight.remove(key);
            }
            s.grammar_hub.asking_status = false;
            fail(s, e);
            return;
        }
    };
    match &job {
        Job::Status => s.grammar_hub.asking_status = true,
        Job::Check(key) => {
            s.grammar_hub.in_flight.insert(key.clone());
        }
    }
    let inbox = s.grammar_hub.inbox.clone();
    let notify = s.grammar_hub.notify.clone();
    #[cfg(not(target_arch = "wasm32"))]
    match notify {
        Some(notify) => {
            let key = match &job {
                Job::Check(key) => Some(key.clone()),
                Job::Status => None,
            };
            let spawned = std::thread::Builder::new()
                .name("grammar-check".into())
                .spawn(move || turaword_account::documents::block_on(run(transport, job, inbox, Some(notify))));
            if spawned.is_err() {
                match key {
                    Some(k) => {
                        s.grammar_hub.in_flight.remove(&k);
                    }
                    None => s.grammar_hub.asking_status = false,
                }
                fail(s, GrammarError::Offline);
            }
        }
        None => turaword_account::documents::block_on(run(transport, job, inbox, None)),
    }
    #[cfg(target_arch = "wasm32")]
    turaword_account::documents::spawn(run(transport, job, inbox, notify));
    poll(s);
}

/// Whether requests finish before their command returns (no notifier: the CLI, MCP, tests).
fn finishes_now(s: &Session) -> bool {
    cfg!(not(target_arch = "wasm32")) && s.grammar_hub.notify.is_none()
}

/// Applies the answers that arrived. Returns whether any did.
pub fn poll(s: &mut Session) -> bool {
    let arrived = std::mem::take(&mut *s.grammar_hub.inbox.lock().unwrap_or_else(PoisonError::into_inner));
    let any = !arrived.is_empty();
    for a in arrived {
        match a {
            Arrival::Status(Ok(status)) => {
                let hub = &mut s.grammar_hub;
                hub.asking_status = false;
                let available = status.available;
                hub.status = Some(status);
                hub.generation += 1;
                if available {
                    hub.failure = None;
                } else {
                    fail(s, GrammarError::Unavailable);
                }
            }
            Arrival::Status(Err(e)) => {
                s.grammar_hub.asking_status = false;
                fail(s, e);
            }
            Arrival::Checked(key, Ok(checked)) => {
                let hub = &mut s.grammar_hub;
                hub.in_flight.remove(&key);
                if hub.cache.len() >= MAX_CACHE {
                    hub.cache.clear();
                }
                hub.cache.insert(key, Arc::new(checked.matches));
                hub.failure = None;
                hub.generation += 1;
            }
            Arrival::Checked(key, Err(e)) => {
                let hub = &mut s.grammar_hub;
                hub.in_flight.remove(&key);
                match e {
                    // This text can't be checked: it isn't sent again, and the rest goes on.
                    GrammarError::TooLong | GrammarError::Rejected(_) => {
                        hub.cache.insert(key, Arc::new(Vec::new()));
                        hub.generation += 1;
                    }
                    e => fail(s, e),
                }
            }
        }
    }
    any
}

/// How long checking rests after `e`, seconds.
fn retry_after(e: &GrammarError) -> f64 {
    match e {
        GrammarError::RateLimited => RETRY_LIMITED,
        GrammarError::Unavailable | GrammarError::Forbidden => RETRY_UNAVAILABLE,
        _ => RETRY,
    }
}

/// The paragraphs checked, the caret's first and then on from it (the part on screen, as a rule),
/// then the rest of its story and the other stories (headers, footers, notes, text boxes).
fn ordered_paragraphs(s: &Session) -> Vec<(StoryRef, Path)> {
    let caret = &s.sel.focus;
    let mut stories = crate::cmd::addins::proof_stories(&s.doc);
    if let Some(k) = stories.iter().position(|st| *st == caret.story) {
        let st = stories.remove(k);
        stories.insert(0, st);
    }
    let mut out = Vec::new();
    for story in stories {
        let mut paths = s.doc.para_paths(story);
        if story == caret.story
            && let Some(k) = paths.iter().position(|p| *p == caret.path)
        {
            paths.rotate_left(k);
        }
        out.extend(paths.into_iter().map(|p| (story, p)));
        if out.len() >= MAX_PARAGRAPHS {
            out.truncate(MAX_PARAGRAPHS);
            break;
        }
    }
    out
}

fn languages(s: &Session) -> Vec<Language> {
    s.grammar_hub.status.as_ref().map(|st| st.languages.clone()).unwrap_or_default()
}

/// Sends the paragraphs without an answer, up to [`MAX_IN_FLIGHT`] waiting at once. Returns how
/// many were sent.
fn schedule(s: &mut Session) -> usize {
    let mark = (s.document_id(), s.rev(), s.grammar_hub.generation);
    if s.grammar_hub.idle_at == Some(mark) {
        return 0;
    }
    let free = MAX_IN_FLIGHT.saturating_sub(s.grammar_hub.in_flight.len());
    if free == 0 {
        return 0;
    }
    let langs = languages(s);
    let mut jobs: Vec<Key> = Vec::new();
    for (story, path) in ordered_paragraphs(s) {
        let Some(sent) = sent_text(&s.doc, story, &path, &langs) else { continue };
        let key = (sent.text, sent.language);
        let hub = &s.grammar_hub;
        if hub.cache.contains_key(&key) || hub.in_flight.contains(&key) || jobs.contains(&key) {
            continue;
        }
        jobs.push(key);
        if jobs.len() >= free {
            break;
        }
    }
    if jobs.is_empty() {
        if s.grammar_hub.in_flight.is_empty() {
            s.grammar_hub.idle_at = Some(mark);
        }
        return 0;
    }
    let sent = jobs.len();
    for key in jobs {
        start(s, Job::Check(key));
        if s.grammar_hub.failure.is_some() {
            break;
        }
    }
    sent
}

/// One frame of checking as you type at time `now` (seconds, the window's clock). Returns how long
/// until it wants to look again, if it does.
pub fn tick(s: &mut Session, now: f64) -> Option<f64> {
    s.grammar_hub.now = now;
    poll(s);
    if !enabled(s) {
        return None;
    }
    let key = (s.document_id(), s.rev());
    if s.grammar_hub.seen != Some(key) {
        s.grammar_hub.seen = Some(key);
        s.grammar_hub.changed_at = now;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Someone signed in or out: what failed for want of an account is tried again at once.
        let account = crate::account::generation();
        if account != s.grammar_hub.account_seen {
            s.grammar_hub.account_seen = account;
            if matches!(s.grammar_hub.failure, Some(GrammarError::NotSignedIn | GrammarError::Forbidden)) {
                s.grammar_hub.failure = None;
                s.grammar_hub.status = None;
            }
        }
    }
    if let Some(f) = &s.grammar_hub.failure {
        let wait = retry_after(f) - (now - s.grammar_hub.failed_at);
        if wait > 0.0 {
            return Some(wait);
        }
        // Time to try again, from asking whether the server checks grammar.
        let hub = &mut s.grammar_hub;
        hub.failure = None;
        hub.status = None;
        hub.idle_at = None;
        hub.generation += 1;
    }
    if s.grammar_hub.status.is_none() {
        if !s.grammar_hub.asking_status {
            start(s, Job::Status);
        }
        return Some(0.25);
    }
    if !s.grammar_hub.check_all {
        let wait = DEBOUNCE - (now - s.grammar_hub.changed_at);
        if wait > 0.0 {
            return Some(wait);
        }
    }
    schedule(s);
    if s.grammar_hub.in_flight.is_empty() {
        s.grammar_hub.check_all = false;
        None
    } else {
        // An answer that arrives without a wake-up (the browser's) is still picked up.
        Some(0.25)
    }
}

/// The matches on the active document now: none while checking has failed or the policy forbids
/// it. Each holds only while its paragraph sends the text it was checked as, and ignored ones are
/// left out.
pub fn issues(s: &mut Session) -> Arc<Vec<GrammarIssue>> {
    if !policy_allows(s) || s.grammar_hub.failure.is_some() || s.grammar_hub.cache.is_empty() {
        return Arc::new(Vec::new());
    }
    let mark = (s.document_id(), s.rev(), s.grammar_hub.generation);
    if let Some((at, list)) = &s.grammar_hub.shown
        && *at == mark
    {
        return list.clone();
    }
    let langs = languages(s);
    let mut out = Vec::new();
    'paragraphs: for (story, path) in ordered_paragraphs_in_order(s) {
        let Some(sent) = sent_text(&s.doc, story, &path, &langs) else { continue };
        let Some(matches) = s.grammar_hub.cache.get(&(sent.text.clone(), sent.language.clone())) else { continue };
        let Some(para) = s.doc.para(story, &path) else { continue };
        // Misspellings are the built-in spelling check's: the server's grammar and style only.
        for m in matches.iter().filter(|m| !is_spelling(m)) {
            let Some((a, b)) = sent.bytes(m.offset, m.length) else { continue };
            if sent.skips(a, b) {
                continue;
            }
            let text = para.text.get(a..b).unwrap_or_default().to_string();
            if s.grammar_hub.ignored.contains(&(m.rule.id.clone(), text.clone())) {
                continue;
            }
            out.push(GrammarIssue {
                story,
                path: path.clone(),
                start: a,
                end: b,
                text,
                message: m.message.clone(),
                short_message: m.short_message.clone().unwrap_or_default(),
                replacements: m.replacements.clone(),
                rule: m.rule.id.clone(),
                category: m.rule.category.clone(),
                issue_type: m.rule.issue_type.clone(),
                language: sent.language.clone(),
            });
            if out.len() >= MAX_ISSUES {
                break 'paragraphs;
            }
        }
    }
    let list = Arc::new(out);
    s.grammar_hub.shown = Some((mark, list.clone()));
    list
}

/// The paragraphs in document order: the body, then the other stories.
fn ordered_paragraphs_in_order(s: &Session) -> Vec<(StoryRef, Path)> {
    let mut out = Vec::new();
    for story in crate::cmd::addins::proof_stories(&s.doc) {
        out.extend(s.doc.para_paths(story).into_iter().map(|p| (story, p)));
        if out.len() >= MAX_PARAGRAPHS {
            out.truncate(MAX_PARAGRAPHS);
            break;
        }
    }
    out
}

/// The matches the window shows: [`issues`] while checking as you type is on.
pub fn shown(s: &mut Session) -> Arc<Vec<GrammarIssue>> {
    if enabled(s) { issues(s) } else { Arc::new(Vec::new()) }
}

/// The match under `at`: the one the selection covers exactly, else one holding `at`.
pub fn issue_at(s: &mut Session, at: &Pos) -> Option<GrammarIssue> {
    let list = issues(s);
    let (a, b) = s.sel.ordered();
    if at == &s.sel.focus
        && let Some(i) = list.iter().find(|i| i.start_pos() == a && i.end_pos() == b)
    {
        return Some(i.clone());
    }
    list.iter().find(|i| i.story == at.story && i.path == at.path && i.start <= at.off && at.off <= i.end).cloned()
}

/// Checks running now.
pub fn checking(s: &Session) -> usize {
    s.grammar_hub.in_flight.len() + usize::from(s.grammar_hub.asking_status)
}

/// Why matches from the server aren't shown, in words for the proofing pane (an English key), or
/// `None` when nothing is wrong.
pub fn reason(s: &Session) -> Option<String> {
    if !policy_allows(s) {
        return Some("Your organisation has turned off grammar checking with its server.".into());
    }
    s.grammar_hub.failure.as_ref().map(ToString::to_string)
}

/// The state for scripts: `policy`, `off`, `starting`, `ready`, or a failure's code.
fn state_code(s: &Session) -> &'static str {
    if !policy_allows(s) {
        "policy"
    } else if let Some(f) = &s.grammar_hub.failure {
        f.code()
    } else if s.prefs.grammar_server == Some(false) {
        "off"
    } else if s.grammar_hub.status.is_none() {
        "starting"
    } else {
        "ready"
    }
}

/// The setting and how checking stands (`review.grammarServer`).
pub fn status_json(s: &Session) -> Value {
    json!({
        "value": enabled(s),
        "policy": policy_allows(s),
        "available": s.grammar_hub.status.as_ref().map(|st| st.available),
        "languages": s.grammar_hub.status.as_ref().map(|st| st.languages.iter().map(|l| json!({"code": l.code, "name": l.name})).collect::<Vec<_>>()).unwrap_or_default(),
        "state": state_code(s),
        "reason": reason(s),
        "checking": checking(s),
    })
}

/// `review.grammarServer`: turns checking with the server on or off (or reads it).
pub(crate) fn setting(s: &mut Session, v: &Value) -> CmdResult {
    match v.get("value") {
        None | Some(Value::Null) => {}
        Some(Value::Bool(on)) => {
            if *on && !policy_allows(s) {
                return Err(CmdError::Disabled("your organisation has turned off grammar checking with its server".into()));
            }
            s.prefs.grammar_server = Some(*on);
            let hub = &mut s.grammar_hub;
            hub.generation += 1;
            hub.idle_at = None;
            if *on {
                // Turned on again: try the server now rather than after a failure's rest.
                hub.failure = None;
                hub.status = None;
            }
        }
        Some(_) => return Err(CmdError::Params("`value` must be true or false".into())),
    }
    Ok(status_json(s))
}

/// `review.grammarCheck`: checks `text` (and lists its matches, by character), or the document.
pub(crate) fn check(s: &mut Session, v: &Value) -> CmdResult {
    if !policy_allows(s) {
        return Err(CmdError::Disabled("your organisation has turned off grammar checking with its server".into()));
    }
    if let Some(text) = p::str(v, "text") {
        return check_text(s, text, p::str(v, "language").unwrap_or("auto"));
    }
    s.grammar_hub.failure = None;
    s.grammar_hub.idle_at = None;
    if !finishes_now(s) {
        // The window: the paragraphs go in the background, from the next frame, without the pause.
        s.grammar_hub.check_all = true;
        s.grammar_hub.generation += 1;
        return Ok(json!({"started": true, "state": state_code(s)}));
    }
    if s.grammar_hub.status.is_none() {
        start(s, Job::Status);
    }
    while s.grammar_hub.failure.is_none() && schedule(s) > 0 {}
    if let Some(f) = &s.grammar_hub.failure {
        return Err(CmdError::Failed(f.to_string()));
    }
    let list = issues(s);
    Ok(json!({"state": state_code(s), "issues": list.iter().map(GrammarIssue::json).collect::<Vec<_>>()}))
}

fn match_json(m: &Match) -> Value {
    json!({
        "offset": m.offset, "length": m.length, "message": m.message, "shortMessage": m.short_message,
        "replacements": m.replacements, "rule": m.rule.id, "category": m.rule.category, "issueType": m.rule.issue_type,
    })
}

fn check_text(s: &mut Session, text: &str, language: &str) -> CmdResult {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (s, text, language);
        Err(CmdError::Disabled("the browser version checks the document, not a given text: run review.grammarCheck without text".into()))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let t = transport(s).map_err(|e| CmdError::Failed(e.to_string()))?;
        let checked = turaword_account::documents::block_on(GrammarClient::new(t.as_ref()).check(text, language))
            .map_err(|e| CmdError::Failed(e.to_string()))?;
        Ok(json!({"language": checked.language, "matches": checked.matches.iter().map(match_json).collect::<Vec<_>>()}))
    }
}

/// `review.grammarIssues`: the matches on the document (or at the caret), and how checking stands.
pub(crate) fn list(s: &mut Session, v: &Value) -> CmdResult {
    let at_caret = p::bool(v, "atCaret").unwrap_or(false) || v.get("pos").is_some();
    let list: Vec<GrammarIssue> = if at_caret {
        let at = v.get("pos").and_then(crate::cmd::parse_pos).unwrap_or_else(|| s.sel.focus.clone());
        issue_at(s, &at).into_iter().collect()
    } else {
        issues(s).as_ref().clone()
    };
    Ok(json!({"state": state_code(s), "reason": reason(s), "issues": list.iter().map(GrammarIssue::json).collect::<Vec<_>>()}))
}

fn target(s: &mut Session, v: &Value) -> Result<GrammarIssue, CmdError> {
    let at = v.get("pos").and_then(crate::cmd::parse_pos).unwrap_or_else(|| s.sel.focus.clone());
    issue_at(s, &at).ok_or_else(|| CmdError::Failed("there is no grammar or style match from the server there".into()))
}

/// `review.grammarApply`: puts a replacement in place of the match (an ordinary, undoable edit).
pub(crate) fn apply(s: &mut Session, v: &Value) -> CmdResult {
    let issue = target(s, v)?;
    let replacement = match (p::str(v, "replacement"), p::u64(v, "index")) {
        (Some(r), _) => r.to_string(),
        (None, Some(k)) => usize::try_from(k)
            .ok()
            .and_then(|k| issue.replacements.get(k).cloned())
            .ok_or_else(|| CmdError::Params(format!("`index` must be below {}", issue.replacements.len())))?,
        (None, None) => {
            issue.replacements.first().cloned().ok_or_else(|| CmdError::Params("the match offers no replacement: give `replacement`".into()))?
        }
    };
    s.sel = Selection { anchor: issue.start_pos(), focus: issue.end_pos() };
    crate::cmd::type_text(s, &replacement)?;
    crate::cmd::sel_result(s)
}

/// `review.grammarIgnore`: hides the match, and the same rule on the same text, until the app closes.
pub(crate) fn ignore(s: &mut Session, v: &Value) -> CmdResult {
    let issue = target(s, v)?;
    s.grammar_hub.ignored.insert((issue.rule.clone(), issue.text.clone()));
    s.grammar_hub.generation += 1;
    Ok(json!({"ignored": issue.text, "rule": issue.rule}))
}

#[cfg(test)]
mod tests;
