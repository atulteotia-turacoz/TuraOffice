//! Grammar and style checking through the organisation's LanguageTool behind the TuraOffice
//! server (`docs/grammar-check.md` at the repository root), for the `grammar.*` commands
//! (`cmd::grammar`).
//!
//! Each text box (a shape's text or a table cell) is checked as one text: its paragraphs joined
//! with `\n`. Results are cached by (language, text), so an unchanged box is never sent again and
//! an edited one shows nothing until its new text is checked: a cached match always belongs to
//! exactly the text it was found in. A match's char offsets are mapped to (paragraph, start, end)
//! of the box when it is listed ([`locate`]); one that crosses a paragraph break is dropped.
//!
//! `grammar.tick` schedules the work: the current slide first, then the others; the box being
//! typed in only after its text has been still for [`DEBOUNCE_MS`]; at most [`MAX_IN_FLIGHT`]
//! requests at once. In the window and the browser requests run off the UI thread and their
//! results wait in an inbox for the next tick; elsewhere (CLI, MCP, tests) they finish before the
//! command returns. Failures (offline, 503, 429, signed out) pause checking quietly for a while and
//! are reported by `grammar.status`; spelling never depends on any of it.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use turappt_account::docs;
use turappt_account::grammar::{AUTO, Grammar as Api, GrammarError, GrammarLanguage, GrammarMatch, GrammarResult, GrammarStatus, MAX_TEXT_CHARS};
use turappt_model::{Presentation, ShapeId, ShapeKind};

use crate::cloud::{Notify, TransportFactory};
use crate::{DocState, Session};

/// Milliseconds a text box being typed in must stay unchanged before it is checked.
pub const DEBOUNCE_MS: f64 = 800.0;
/// The most checks running at once.
pub const MAX_IN_FLIGHT: usize = 3;
/// The most texts kept in the cache.
const MAX_CACHED: usize = 4000;
/// How long checking pauses after a failure, in milliseconds, by kind.
const PAUSE_OFFLINE_MS: f64 = 30_000.0;
const PAUSE_RATE_MS: f64 = 60_000.0;
const PAUSE_UNAVAILABLE_MS: f64 = 300_000.0;

/// The time now in milliseconds, from any fixed point (tests give their own).
pub type MsClock = Arc<dyn Fn() -> f64 + Send + Sync>;

/// A text box: a shape's text or a table cell, on a slide.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BoxRef {
    pub slide: usize,
    pub shape: ShapeId,
    pub cell: Option<(usize, usize)>,
}

impl BoxRef {
    /// `{slide, shape, row?, col?}`.
    pub fn json(&self) -> Value {
        let mut v = json!({"slide": self.slide, "shape": self.shape});
        if let Some((r, c)) = self.cell {
            v["row"] = json!(r);
            v["col"] = json!(c);
        }
        v
    }
}

/// A text box's paragraphs and proofing language.
#[derive(Clone, Debug)]
pub struct TextBox {
    pub at: BoxRef,
    pub paras: Vec<String>,
    /// The first language a run of the box names, else `auto`.
    pub lang: String,
}

impl TextBox {
    /// The text sent to the server: the paragraphs joined with `\n`.
    pub fn text(&self) -> String {
        self.paras.join("\n")
    }

    /// What is sent and cached: the language as the server knows it ([`server_language`]) and
    /// the text.
    fn key(&self, languages: &[GrammarLanguage]) -> Key {
        (server_language(&self.lang, languages), self.text())
    }
}

/// The language a box is checked in: its proofing language as the server knows it (exactly, or
/// its main language: `en` for `en-IN`), else `auto`. LanguageTool refuses a code it doesn't know,
/// and PowerPoint files name languages it has no variant for. Before the server listed its
/// languages, the box's own.
pub fn server_language(lang: &str, languages: &[GrammarLanguage]) -> String {
    if lang == AUTO || languages.is_empty() {
        return lang.to_string();
    }
    if let Some(l) = languages.iter().find(|l| l.code.eq_ignore_ascii_case(lang)) {
        return l.code.clone();
    }
    let primary = lang.split(['-', '_']).next().unwrap_or("");
    languages.iter().find(|l| l.code.eq_ignore_ascii_case(primary)).map_or_else(|| AUTO.to_string(), |l| l.code.clone())
}

/// The issue type and category of LanguageTool's spelling matches, which the spelling check
/// already underlines. Both are needed: it also gives some grammar rules (`EN_A_VS_AN`, "a apple")
/// the issue type `misspelling`, in other categories.
const MISSPELLING: &str = "misspelling";
const SPELLING_CATEGORY: &str = "TYPOS";

/// Whether `m` is one of LanguageTool's spelling matches.
fn is_spelling(m: &GrammarMatch) -> bool {
    m.rule.issue_type == MISSPELLING && m.rule.category == SPELLING_CATEGORY
}

fn body_box(at: BoxRef, body: &turappt_model::text::TextBody) -> TextBox {
    let lang = body.paragraphs.iter().flat_map(|p| &p.runs).find_map(|r| r.props.lang.clone()).filter(|l| !l.trim().is_empty());
    TextBox { at, paras: body.paragraphs.iter().map(turappt_model::Paragraph::text).collect(), lang: lang.unwrap_or_else(|| AUTO.into()) }
}

/// The text boxes of slide `slide` (every slide for `None`), in document order.
pub fn boxes(doc: &Presentation, slide: Option<usize>) -> Vec<TextBox> {
    let mut out = Vec::new();
    for (i, sl) in doc.slides.iter().enumerate() {
        if slide.is_some_and(|s| s != i) {
            continue;
        }
        turappt_model::walk(&sl.shapes, &mut |sh, _| {
            if let Some(t) = &sh.text {
                out.push(body_box(BoxRef { slide: i, shape: sh.id, cell: None }, t));
            }
            if let ShapeKind::Table(tb) = &sh.kind {
                for (r, row) in tb.rows.iter().enumerate() {
                    for (c, cell) in row.cells.iter().enumerate().filter(|(_, c)| !c.is_covered()) {
                        out.push(body_box(BoxRef { slide: i, shape: sh.id, cell: Some((r, c)) }, &cell.text));
                    }
                }
            }
        });
    }
    out
}

/// Where chars `offset..offset + length` of a box's text (paragraphs of `lens` chars joined by one
/// `\n` each) are: `(paragraph, start, end)` in that paragraph, or `None` when the range is empty,
/// crosses a paragraph break or runs past the text.
pub fn locate(lens: &[usize], offset: usize, length: usize) -> Option<(usize, usize, usize)> {
    if length == 0 {
        return None;
    }
    let end = offset.checked_add(length)?;
    let mut at = 0usize;
    for (i, &n) in lens.iter().enumerate() {
        if offset >= at && end <= at + n {
            return Some((i, offset - at, end - at));
        }
        at = at.checked_add(n)?.checked_add(1)?;
        if offset < at {
            return None;
        }
    }
    None
}

/// A cached match placed in the document.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub at: BoxRef,
    pub para: usize,
    pub start: usize,
    pub end: usize,
    /// The text the match covers.
    pub text: String,
    pub found: GrammarMatch,
}

impl Placed {
    pub fn json(&self) -> Value {
        let mut v = self.at.json();
        let m = &self.found;
        if let Some(o) = v.as_object_mut() {
            o.extend(
                json!({
                    "para": self.para, "start": self.start, "end": self.end, "text": self.text,
                    "message": m.message, "shortMessage": m.short_message, "replacements": m.replacements,
                    "rule": m.rule.id, "category": m.rule.category, "issueType": m.rule.issue_type,
                })
                .as_object()
                .cloned()
                .unwrap_or_default(),
            );
        }
        v
    }
}

type Key = (String, String);

enum Done {
    Status(Result<GrammarStatus, GrammarError>),
    Checked(Key, Result<GrammarResult, GrammarError>),
}

/// The session's grammar checks and what the server last said.
#[derive(Default)]
pub struct Grammar {
    factory: Option<TransportFactory>,
    background: Option<Notify>,
    clock: Option<MsClock>,
    status: Option<GrammarStatus>,
    asking: bool,
    failure: Option<GrammarError>,
    retry_at: f64,
    cache: HashMap<Key, Arc<Vec<GrammarMatch>>>,
    order: VecDeque<Key>,
    queue: VecDeque<Key>,
    in_flight: HashSet<Key>,
    inbox: Arc<Mutex<Vec<Done>>>,
    /// (rule id, text) pairs Ignore skipped for the rest of the session.
    ignored: HashSet<(String, String)>,
    /// The box being typed in, its text and when that text was first seen.
    typing: Option<(BoxRef, String, f64)>,
    /// What the last scan saw: (document, revision, slide, generation).
    scanned: Option<(usize, u64, usize, u64)>,
    /// Moves whenever what [`placed`] would list may have changed.
    generation: u64,
}

impl Grammar {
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

    /// Uses `clock` for the time (tests); `None` is the system clock.
    pub fn set_clock(&mut self, clock: Option<MsClock>) {
        self.clock = clock;
    }

    fn now(&self) -> f64 {
        self.clock.as_ref().map_or_else(system_ms, |c| c())
    }

    /// Moves when the matches [`placed`] lists may have changed (the window redraws its marks).
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Why checking is paused, if it is.
    pub fn failure(&self) -> Option<&GrammarError> {
        self.failure.as_ref()
    }

    /// Checks running now.
    pub fn in_flight(&self) -> usize {
        self.in_flight.len()
    }

    /// Checks waiting or running.
    pub fn pending(&self) -> usize {
        self.queue.len() + self.in_flight.len()
    }

    /// Whether `grammar.tick` has something to do: results to apply, a check to start or a
    /// typed box whose pause may be over.
    pub fn wants_tick(&self) -> bool {
        !self.inbox.lock().unwrap_or_else(PoisonError::into_inner).is_empty() || !self.queue.is_empty() || self.typing.is_some()
    }

    fn background_mode(&self) -> bool {
        self.background.is_some() || cfg!(target_arch = "wasm32")
    }

    fn store(&mut self, key: Key, matches: Vec<GrammarMatch>) {
        if self.cache.len() >= MAX_CACHED
            && let Some(old) = self.order.pop_front()
        {
            self.cache.remove(&old);
        }
        if self.cache.insert(key.clone(), Arc::new(matches)).is_none() {
            self.order.push_back(key);
        }
        self.generation = self.generation.wrapping_add(1);
    }

    fn fail(&mut self, e: GrammarError) {
        let pause = match e {
            GrammarError::Offline | GrammarError::SignedOut => PAUSE_OFFLINE_MS,
            GrammarError::RateLimited => PAUSE_RATE_MS,
            GrammarError::TooLong | GrammarError::Rejected(_) => return,
            _ => PAUSE_UNAVAILABLE_MS,
        };
        if matches!(e, GrammarError::Unavailable) {
            self.status = Some(GrammarStatus { available: false, languages: Vec::new() });
        }
        log::info!("grammar: checking paused: {}", e.kind());
        self.failure = Some(e);
        self.retry_at = self.now() + pause;
        // Underlines go quietly while checking is paused.
        self.generation = self.generation.wrapping_add(1);
    }

    fn apply(&mut self, done: Done) {
        match done {
            Done::Status(r) => {
                self.asking = false;
                match r {
                    Ok(st) if st.available => {
                        self.status = Some(st);
                        self.failure = None;
                    }
                    Ok(st) => {
                        self.status = Some(st);
                        self.fail(GrammarError::Unavailable);
                    }
                    // A refusal of the status request itself (a server without the grammar
                    // service answers 404) is no per-text refusal: without a pause the next frame
                    // would ask again at once, and the window would spin a core asking.
                    Err(GrammarError::Rejected(_) | GrammarError::TooLong) => self.fail(GrammarError::Unavailable),
                    Err(e) => self.fail(e),
                }
                self.scanned = None;
            }
            Done::Checked(key, r) => {
                self.in_flight.remove(&key);
                match r {
                    Ok(result) => {
                        self.failure = None;
                        self.store(key, result.matches);
                    }
                    Err(GrammarError::TooLong | GrammarError::Rejected(_)) => self.store(key, Vec::new()),
                    Err(e) => {
                        self.fail(e);
                        self.queue.clear();
                        self.scanned = None;
                    }
                }
            }
        }
    }

    fn take_inbox(&mut self) {
        let done: Vec<Done> = std::mem::take(&mut *self.inbox.lock().unwrap_or_else(PoisonError::into_inner));
        for d in done {
            self.apply(d);
        }
    }

    /// The matches cached for `text` in `lang`, if it was checked.
    /// The languages the server said it checks (none until it answered).
    fn languages(&self) -> &[GrammarLanguage] {
        self.status.as_ref().map_or(&[], |st| st.languages.as_slice())
    }

    pub fn cached(&self, lang: &str, text: &str) -> Option<&[GrammarMatch]> {
        self.cache.get(&(lang.to_string(), text.to_string())).map(|v| v.as_slice())
    }

    fn is_ignored(&self, m: &GrammarMatch, text: &str) -> bool {
        !self.ignored.is_empty() && self.ignored.contains(&(m.rule.id.clone(), text.to_string()))
    }

    /// Skips matches of rule `rule` on `text` for the rest of the session.
    pub(crate) fn ignore(&mut self, rule: &str, text: &str) {
        self.ignored.insert((rule.to_string(), text.to_string()));
        self.generation = self.generation.wrapping_add(1);
    }
}

/// Milliseconds by the system's clock.
fn system_ms() -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
    }
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now()
    }
}

/// The matches of `bx` from the cache, placed, without ignored ones; `None` when it isn't checked.
fn placed_in(g: &Grammar, bx: &TextBox) -> Option<Vec<Placed>> {
    let matches = g.cache.get(&bx.key(g.languages()))?;
    let lens: Vec<usize> = bx.paras.iter().map(|p| p.chars().count()).collect();
    let mut out = Vec::new();
    // Misspellings are the spelling check's: grammar and style only.
    for m in matches.iter().filter(|m| !is_spelling(m)) {
        let Some((para, start, end)) = locate(&lens, m.offset, m.length) else { continue };
        let text: String = bx.paras.get(para).map(|p| p.chars().skip(start).take(end - start).collect()).unwrap_or_default();
        if g.is_ignored(m, &text) {
            continue;
        }
        out.push(Placed { at: bx.at, para, start, end, text, found: m.clone() });
    }
    Some(out)
}

/// The checked matches of the active presentation on slide `slide` (every slide for `None`). Empty
/// while checking is off or paused: underlines go quietly.
pub fn placed(s: &Session, slide: Option<usize>) -> Vec<Placed> {
    let Some(st) = s.active() else { return Vec::new() };
    if !s.prefs.grammar_server || s.grammar.failure.is_some() {
        return Vec::new();
    }
    boxes(&st.doc, slide).iter().filter_map(|bx| placed_in(&s.grammar, bx)).flatten().collect()
}

/// Sends one check (off the UI thread when there is one, else now).
fn dispatch(s: &mut Session, key: Key) {
    let transport = match s.grammar.factory.as_ref().map_or_else(|| crate::cloud::transport(s), |f| Ok(f())) {
        Ok(t) => t,
        Err(_) => {
            s.grammar.fail(GrammarError::SignedOut);
            return;
        }
    };
    s.grammar.in_flight.insert(key.clone());
    if s.grammar.background_mode() {
        let inbox = s.grammar.inbox.clone();
        let notify = s.grammar.background.clone();
        let spawned = docs::spawn(move || {
            Box::pin(async move {
                let r = Api::new(transport).check(&key.1, &key.0).await;
                inbox.lock().unwrap_or_else(PoisonError::into_inner).push(Done::Checked(key, r));
                if let Some(n) = notify {
                    n();
                }
            })
        });
        if spawned.is_err() {
            s.grammar.in_flight.clear();
        }
        return;
    }
    let r = docs::block_on(Api::new(transport).check(&key.1, &key.0));
    s.grammar.apply(Done::Checked(key, r));
}

fn ask_status(s: &mut Session) {
    let transport = match s.grammar.factory.as_ref().map_or_else(|| crate::cloud::transport(s), |f| Ok(f())) {
        Ok(t) => t,
        Err(_) => {
            s.grammar.fail(GrammarError::SignedOut);
            return;
        }
    };
    s.grammar.asking = true;
    if s.grammar.background_mode() {
        let inbox = s.grammar.inbox.clone();
        let notify = s.grammar.background.clone();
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
            s.grammar.asking = false;
        }
        return;
    }
    let r = docs::block_on(Api::new(transport).status());
    s.grammar.apply(Done::Status(r));
}

/// Whether requests may be sent now: the setting is on, someone is signed in (or a test's
/// transport, or the browser) and checking isn't paused. A pause that has run out ends here.
fn ready(s: &mut Session) -> bool {
    if !s.prefs.grammar_server {
        s.grammar.queue.clear();
        return false;
    }
    let now = s.grammar.now();
    if s.grammar.failure.is_some() {
        if now < s.grammar.retry_at {
            return false;
        }
        s.grammar.failure = None;
        s.grammar.scanned = None;
        if s.grammar.status.as_ref().is_some_and(|st| !st.available) {
            s.grammar.status = None;
        }
        s.grammar.generation = s.grammar.generation.wrapping_add(1);
    }
    if !signed_in(s) {
        s.grammar.fail(GrammarError::SignedOut);
        return false;
    }
    true
}

/// Whether requests can carry a session, without looking for a saved sign-in (the window has
/// looked at start; a background pass must not open the keychain): a test's transport, the
/// browser's website session, or the account signed in to the server in use.
fn signed_in(s: &Session) -> bool {
    s.grammar.factory.is_some()
        || cfg!(target_arch = "wasm32")
        || crate::account::server(s).ok().is_some_and(|server| crate::account::token(&server).is_some())
}

/// Queues the unchecked boxes of the active presentation: the current slide first. The box being
/// typed in waits for [`DEBOUNCE_MS`] of stillness.
fn scan(s: &mut Session) {
    let Some(st) = s.active() else { return };
    let key = (Arc::as_ptr(&st.doc) as usize, st.revision, st.selection.slide, s.grammar.generation);
    if s.grammar.scanned == Some(key) && s.grammar.typing.is_none() {
        return;
    }
    let editing = st.selection.text.as_ref().filter(|t| !t.notes).map(|t| BoxRef { slide: st.selection.slide, shape: t.shape, cell: t.cell });
    let order = ordered_boxes(st);
    let now = s.grammar.now();
    let g = &mut s.grammar;
    let mut queue = VecDeque::new();
    let mut waiting = None;
    for bx in order {
        let text = bx.text();
        if text.trim().is_empty() || text.chars().count() > MAX_TEXT_CHARS {
            continue;
        }
        let k = (server_language(&bx.lang, g.languages()), text);
        if g.cache.contains_key(&k) || g.in_flight.contains(&k) || queue.contains(&k) {
            continue;
        }
        if editing == Some(bx.at) {
            let since = match &g.typing {
                Some((at, t, since)) if *at == bx.at && *t == k.1 => *since,
                _ => now,
            };
            if now - since < DEBOUNCE_MS {
                waiting = Some((bx.at, k.1, since));
                continue;
            }
        }
        queue.push_back(k);
    }
    g.queue = queue;
    g.typing = waiting;
    g.scanned = Some(key);
}

fn ordered_boxes(st: &DocState) -> Vec<TextBox> {
    let current = st.selection.slide;
    let mut all = boxes(&st.doc, Some(current));
    all.extend(boxes(&st.doc, None).into_iter().filter(|b| b.at.slide != current));
    all
}

fn start_queued(s: &mut Session) {
    while s.grammar.in_flight.len() < MAX_IN_FLIGHT && s.grammar.failure.is_none() {
        let Some(key) = s.grammar.queue.pop_front() else { break };
        if s.grammar.cache.contains_key(&key) || s.grammar.in_flight.contains(&key) {
            continue;
        }
        dispatch(s, key);
    }
}

/// One scheduling pass (`grammar.tick`): applies finished checks, asks whether the server checks
/// grammar, queues unchecked boxes and starts checks. Its status.
pub(crate) fn tick(s: &mut Session) -> Value {
    let before = s.grammar.generation;
    s.grammar.take_inbox();
    if ready(s) {
        if s.grammar.status.is_none() && !s.grammar.asking {
            ask_status(s);
        }
        // Without a UI thread the answer is already in.
        if s.grammar.failure.is_none() && s.grammar.status.as_ref().is_some_and(|st| st.available) {
            scan(s);
            start_queued(s);
        }
    }
    let mut v = status(s);
    v["changed"] = json!(s.grammar.generation != before);
    v
}

/// `grammar.status`.
pub(crate) fn status(s: &Session) -> Value {
    let g = &s.grammar;
    let available = g.status.as_ref().map(|st| st.available);
    json!({
        "setting": s.prefs.grammar_server,
        "enabled": s.prefs.grammar_server && available == Some(true) && g.failure.is_none(),
        "available": available,
        "languages": g.status.as_ref().map(|st| st.languages.clone()).unwrap_or_default(),
        "reason": g.failure.as_ref().map(GrammarError::kind),
        "message": g.failure.as_ref().map(ToString::to_string),
        "pending": g.pending(),
        "checked": g.cache.len(),
    })
}

/// Checks `text` in `lang` now (or from the cache). In the window and the browser an unchecked
/// text is started and `Ok(None)` comes back; its result arrives with a later tick.
pub(crate) fn check_text(s: &mut Session, text: &str, lang: &str) -> Result<Option<Vec<GrammarMatch>>, GrammarError> {
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(GrammarError::TooLong);
    }
    let key = (lang.to_string(), text.to_string());
    if let Some(m) = s.grammar.cache.get(&key) {
        return Ok(Some(m.to_vec()));
    }
    if s.grammar.factory.is_none() && crate::cloud::available(s).is_err() {
        return Err(GrammarError::SignedOut);
    }
    if s.grammar.background_mode() {
        if !s.grammar.in_flight.contains(&key) {
            dispatch(s, key);
        }
        return Ok(None);
    }
    let transport = s.grammar.factory.as_ref().map_or_else(|| crate::cloud::transport(s), |f| Ok(f())).map_err(|_| GrammarError::SignedOut)?;
    let r = docs::block_on(Api::new(transport).check(text, lang));
    match r {
        Ok(result) => {
            s.grammar.failure = None;
            s.grammar.store(key, result.matches.clone());
            Ok(Some(result.matches))
        }
        Err(e) => {
            s.grammar.fail(e.clone());
            Err(e)
        }
    }
}

/// Checks the unchecked boxes of slide `slide` (every slide for `None`). Without a UI thread they
/// are checked before this returns (stopping at the first failure); else they are queued.
pub(crate) fn check_document(s: &mut Session, slide: Option<usize>) -> Result<usize, GrammarError> {
    if s.active().is_none() {
        return Ok(0);
    }
    // The server's languages, to send each box's language as it knows it.
    if s.grammar.status.is_none() && !s.grammar.background_mode() {
        ask_status(s);
        if let Some(e) = &s.grammar.failure {
            return Err(e.clone());
        }
    }
    let Some(st) = s.active() else { return Ok(0) };
    let languages = s.grammar.languages();
    let keys: Vec<Key> = boxes(&st.doc, slide)
        .iter()
        .map(|b| b.key(languages))
        .filter(|k| !k.1.trim().is_empty() && k.1.chars().count() <= MAX_TEXT_CHARS)
        .collect::<Vec<_>>();
    let mut n = 0;
    for key in keys {
        if s.grammar.cache.contains_key(&key) || s.grammar.queue.contains(&key) || s.grammar.in_flight.contains(&key) {
            continue;
        }
        n += 1;
        if s.grammar.background_mode() {
            s.grammar.queue.push_back(key);
        } else {
            match check_text(s, &key.1, &key.0) {
                // This box can't be checked: it isn't sent again, and the others go on.
                Err(GrammarError::TooLong | GrammarError::Rejected(_)) => s.grammar.store(key, Vec::new()),
                Err(e) => return Err(e),
                Ok(_) => {}
            }
        }
    }
    if s.grammar.background_mode() {
        start_queued(s);
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn offsets_map_to_paragraphs_and_drop_ranges_across_breaks() {
        // "ab\ncde\n\nf": paragraphs of 2, 3, 0 and 1 chars.
        let lens = [2, 3, 0, 1];
        assert_eq!(locate(&lens, 0, 2), Some((0, 0, 2)));
        assert_eq!(locate(&lens, 3, 3), Some((1, 0, 3)));
        assert_eq!(locate(&lens, 4, 1), Some((1, 1, 2)));
        assert_eq!(locate(&lens, 8, 1), Some((3, 0, 1)));
        assert_eq!(locate(&lens, 1, 3), None, "crosses the first break");
        assert_eq!(locate(&lens, 2, 1), None, "the break itself");
        assert_eq!(locate(&lens, 9, 1), None, "past the end");
        assert_eq!(locate(&lens, 0, 0), None, "empty");
        assert_eq!(locate(&lens, usize::MAX, 2), None);
    }

    #[test]
    fn languages_go_as_the_server_knows_them() {
        let langs: Vec<GrammarLanguage> =
            ["en", "en-US", "de-DE"].iter().map(|c| GrammarLanguage { code: (*c).to_string(), name: String::new() }).collect();
        assert_eq!(server_language("en-US", &langs), "en-US");
        assert_eq!(server_language("EN-us", &langs), "en-US");
        assert_eq!(server_language("en-IN", &langs), "en");
        assert_eq!(server_language("de-AT", &langs), "auto", "no `de` listed");
        assert_eq!(server_language("hi-IN", &langs), "auto");
        assert_eq!(server_language("auto", &langs), "auto");
        assert_eq!(server_language("en-IN", &[]), "en-IN", "before the server listed its languages");
    }

    /// A server whose status request is refused (404: no grammar service there) pauses checking
    /// like an unavailable one; before, every tick asked again, a request per frame.
    #[test]
    fn a_server_without_the_grammar_service_is_not_asked_again_every_frame() {
        use serde_json::json;
        use turappt_account::fake_grammar::FakeGrammar;
        let fake = FakeGrammar::new();
        fake.answer_with(Some(404));
        let mut s = Session::with_new();
        let f = fake.clone();
        s.grammar.set_transport(Some(Arc::new(move || Arc::new(f.clone()))));
        let now = Arc::new(Mutex::new(1_000.0_f64));
        let clock = now.clone();
        s.grammar.set_clock(Some(Arc::new(move || *clock.lock().unwrap())));
        for _ in 0..50 {
            s.execute("grammar.tick", &json!({})).unwrap();
            *now.lock().unwrap() += 16.0;
        }
        assert_eq!(fake.requests().len(), 1, "asked once, then paused");
        assert!(s.grammar.failure().is_some());
        // After the pause it asks once more.
        *now.lock().unwrap() += PAUSE_UNAVAILABLE_MS;
        s.execute("grammar.tick", &json!({})).unwrap();
        assert_eq!(fake.requests().len(), 2);
    }

    /// A box the server refuses (a language its list named, then refused) is left unchecked and the
    /// others are still checked.
    #[test]
    fn a_refused_box_doesnt_stop_the_others() {
        use serde_json::json;
        use turappt_account::fake_grammar::FakeGrammar;
        let fake = FakeGrammar::new();
        fake.add_rule("their is", "m", &["there is"]);
        let mut s = Session::with_new();
        let f = fake.clone();
        s.grammar.set_transport(Some(Arc::new(move || Arc::new(f.clone()))));
        s.execute("slide.layout", &json!({"layout": "blank"})).unwrap();
        for (i, (text, lang)) in [("so their is hope", "en-US"), ("their is", "pt-BR"), ("and their is more", "en-US")].iter().enumerate() {
            let id = s.execute("shape.insert", &json!({"preset": "rect", "rect": [10 + 60 * i, 10, 50, 50]})).unwrap()["id"].clone();
            s.execute("text.set", &json!({"id": id, "text": text})).unwrap();
            s.execute("edit.select", &json!({"ids": [id]})).unwrap();
            s.execute("format.language", &json!({"lang": lang})).unwrap();
        }
        s.execute("edit.select", &json!({"ids": []})).unwrap();
        let langs = ["en-US", "pt-BR"].iter().map(|c| GrammarLanguage { code: (*c).to_string(), name: String::new() }).collect();
        s.grammar.status = Some(GrammarStatus { available: true, languages: langs });
        let v = s.execute("grammar.check", &json!({})).unwrap();
        assert_eq!(v.as_array().map(Vec::len), Some(2), "{v}");
        assert!(s.grammar.failure().is_none());
        s.execute("grammar.check", &json!({})).unwrap();
        assert_eq!(fake.checked_texts().len(), 3, "the refused box isn't sent again");
    }
}
