//! Zotero for TuraPPT: search the running Zotero desktop app and turn its items into reference
//! [`Record`]s, which the engine formats with TuraPPT's own citation styles (`turappt-reflib`).
//!
//! Zotero 7 answers a local API on this computer, `http://127.0.0.1:23119/api/`, with the same
//! paths and JSON as its web API (`/api/users/0/…` is the local library). It is off until the user
//! turns on Zotero › Settings › Advanced › "Allow other applications on this computer to
//! communicate with Zotero". `GET /connector/ping` tells whether Zotero runs at all.
//!
//! Why not TuraWord's way (Zotero's word-processor protocol on port 23116)? That protocol is built
//! around fields in a flowing Word or LibreOffice document: Zotero drives the document through
//! calls such as `Document_insertField` and `Field_setText`, and its citation dialog and
//! bibliography assume one text with a caret. Slides have no such document, PowerPoint has no
//! Zotero plugin, and presenters keep citations as short text with the reference data kept for
//! the deck. So TuraPPT asks Zotero for the items and keeps the records with the presentation.
//!
//! Only `127.0.0.1` is ever contacted (the address is fixed here, never taken from settings), so a
//! search can't leave this computer. In the browser Zotero can't be reached: [`Unavailable`]
//! says so.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

use std::sync::Arc;

use serde_json::Value;
pub use turappt_reflib::Record;

/// Zotero's local port (connector and local API).
pub const PORT: u16 = 23119;
/// The address every request goes to.
pub const BASE: &str = "http://127.0.0.1:23119";
/// The most items one search returns.
pub const MAX_RESULTS: usize = 50;
/// The longest search accepted, in characters.
pub const MAX_QUERY: usize = 200;
/// The largest answer read, in bytes.
pub const MAX_ANSWER: u64 = 8 * 1024 * 1024;

/// Why Zotero couldn't be asked. The messages are English sentences the UI shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZoteroError {
    /// Nothing answers on Zotero's port.
    NotRunning,
    /// Zotero runs but its local API is off (403) or too old to have one (404).
    ApiOff,
    /// The browser can't reach programs on this computer.
    Unavailable,
    /// A bad item key or search.
    Rejected(String),
    /// Zotero answered something unexpected.
    Protocol(String),
}

impl std::fmt::Display for ZoteroError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ZoteroError::NotRunning => f.write_str("Zotero isn't running: start the Zotero app and try again."),
            ZoteroError::ApiOff => f.write_str(
                "Zotero's local API is off: in Zotero 7 or later, turn on Settings › Advanced › \"Allow other applications on this computer to communicate with Zotero\".",
            ),
            ZoteroError::Unavailable => f.write_str("The browser can't reach Zotero: use the desktop app."),
            ZoteroError::Rejected(m) | ZoteroError::Protocol(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for ZoteroError {}

impl ZoteroError {
    /// A short name for automation: `notRunning`, `apiOff`, `unavailable`, `rejected`, `protocol`.
    pub fn kind(&self) -> &'static str {
        match self {
            ZoteroError::NotRunning => "notRunning",
            ZoteroError::ApiOff => "apiOff",
            ZoteroError::Unavailable => "unavailable",
            ZoteroError::Rejected(_) => "rejected",
            ZoteroError::Protocol(_) => "protocol",
        }
    }
}

/// One GET to Zotero: the path and query after [`BASE`] → (status, body).
pub trait Transport: Send + Sync {
    fn get(&self, path: &str) -> Result<(u16, String), ZoteroError>;
}

/// Zotero on this computer over HTTP (desktop).
#[cfg(not(target_arch = "wasm32"))]
pub struct Local {
    agent: ureq::Agent,
}

#[cfg(not(target_arch = "wasm32"))]
impl Default for Local {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Local {
    pub fn new() -> Local {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            // This computer only: never through a proxy, never redirected elsewhere.
            .proxy(None)
            .max_redirects(0)
            .timeout_connect(Some(std::time::Duration::from_secs(2)))
            .timeout_global(Some(std::time::Duration::from_secs(20)))
            .user_agent(concat!("TuraPPT/", env!("CARGO_PKG_VERSION")))
            .build();
        Local { agent: ureq::Agent::new_with_config(config) }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Transport for Local {
    fn get(&self, path: &str) -> Result<(u16, String), ZoteroError> {
        let url = format!("{BASE}{path}");
        let mut resp =
            self.agent.get(&url).header("Accept", "application/json").header("Zotero-Allowed-Request", "1").call().map_err(|e| match e {
                ureq::Error::Io(_) | ureq::Error::ConnectionFailed | ureq::Error::HostNotFound | ureq::Error::Timeout(_) => ZoteroError::NotRunning,
                other => ZoteroError::Protocol(format!("Zotero couldn't be asked: {other}")),
            })?;
        let status = resp.status().as_u16();
        let body = resp
            .body_mut()
            .with_config()
            .limit(MAX_ANSWER)
            .read_to_string()
            .map_err(|e| ZoteroError::Protocol(format!("Zotero's answer couldn't be read: {e}")))?;
        Ok((status, body))
    }
}

/// No Zotero (the browser).
pub struct Unavailable;

impl Transport for Unavailable {
    fn get(&self, _path: &str) -> Result<(u16, String), ZoteroError> {
        Err(ZoteroError::Unavailable)
    }
}

/// The transport for this build: [`Local`] on the desktop, [`Unavailable`] in the browser.
pub fn default_transport() -> Arc<dyn Transport> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Arc::new(Local::new())
    }
    #[cfg(target_arch = "wasm32")]
    {
        Arc::new(Unavailable)
    }
}

/// Zotero's API over a [`Transport`].
#[derive(Clone)]
pub struct Zotero {
    transport: Arc<dyn Transport>,
}

/// `s` percent-encoded for a query string (unreserved characters kept).
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Whether `key` looks like a Zotero item key (8 letters and digits).
pub fn check_key(key: &str) -> bool {
    key.len() == 8 && key.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl Zotero {
    pub fn new(transport: Arc<dyn Transport>) -> Zotero {
        Zotero { transport }
    }

    /// Whether Zotero is running.
    pub fn ping(&self) -> Result<(), ZoteroError> {
        match self.transport.get("/connector/ping")? {
            (200..=299, _) => Ok(()),
            (status, _) => Err(ZoteroError::Protocol(format!("Zotero answered with status {status}."))),
        }
    }

    /// A GET of the local API. 403 is the API turned off; 404 is no API (an older Zotero, or
    /// off) for a search, and no such item for `item` requests.
    fn api(&self, path: &str, item: bool) -> Result<Value, ZoteroError> {
        let (status, body) = self.transport.get(path)?;
        match status {
            200..=299 => serde_json::from_str(&body).map_err(|_| ZoteroError::Protocol("Zotero answered something unexpected.".into())),
            403 => Err(ZoteroError::ApiOff),
            404 if item => Err(ZoteroError::Rejected("Zotero doesn't have that item.".into())),
            404 => Err(ZoteroError::ApiOff),
            s => Err(ZoteroError::Protocol(format!("Zotero answered with status {s}."))),
        }
    }

    /// The top-level items of the local library matching `query` (title, creator, year), at most
    /// [`MAX_RESULTS`]; notes and attachments left out.
    pub fn search(&self, query: &str) -> Result<Vec<Record>, ZoteroError> {
        let q = query.trim();
        if q.chars().count() > MAX_QUERY {
            return Err(ZoteroError::Rejected("The search is too long.".into()));
        }
        let path = format!("/api/users/0/items/top?q={}&qmode=titleCreatorYear&limit={MAX_RESULTS}&format=json", encode(q));
        let v = self.api(&path, false)?;
        let items = v.as_array().ok_or_else(|| ZoteroError::Protocol("Zotero answered something unexpected.".into()))?;
        Ok(items.iter().filter_map(record).take(MAX_RESULTS).collect())
    }

    /// The item with key `key`.
    pub fn item(&self, key: &str) -> Result<Record, ZoteroError> {
        if !check_key(key) {
            return Err(ZoteroError::Rejected("That isn't a Zotero item key.".into()));
        }
        let v = self.api(&format!("/api/users/0/items/{key}?format=json"), true)?;
        record(&v).ok_or_else(|| ZoteroError::Rejected("That Zotero item can't be cited (a note or an attachment).".into()))
    }
}

/// Zotero's item types to EndNote's reference type names.
fn ref_type(item_type: &str) -> &'static str {
    match item_type {
        "journalArticle" => "Journal Article",
        "book" => "Book",
        "bookSection" => "Book Section",
        "conferencePaper" => "Conference Paper",
        "report" => "Report",
        "thesis" => "Thesis",
        "webpage" | "blogPost" | "forumPost" => "Web Page",
        "magazineArticle" => "Magazine Article",
        "newspaperArticle" => "Newspaper Article",
        "patent" => "Patent",
        "dataset" => "Dataset",
        "preprint" => "Electronic Article",
        "manuscript" => "Manuscript",
        "statute" | "bill" | "case" | "hearing" => "Government Document",
        _ => "Generic",
    }
}

fn s(data: &Value, key: &str) -> String {
    data.get(key).and_then(Value::as_str).map(str::trim).unwrap_or_default().to_string()
}

/// The first four-digit year in a Zotero date (`2019-03-01`, `March 2019`).
fn year_of(date: &str) -> String {
    let b = date.as_bytes();
    (0..b.len().saturating_sub(3))
        .find(|&i| {
            b[i..i + 4].iter().all(u8::is_ascii_digit) && (i == 0 || !b[i - 1].is_ascii_digit()) && b.get(i + 4).is_none_or(|c| !c.is_ascii_digit())
        })
        .and_then(|i| date.get(i..i + 4))
        .unwrap_or_default()
        .to_string()
}

/// A creator as `Last, First` (or the single-field name).
fn name(c: &Value) -> String {
    let last = s(c, "lastName");
    let first = s(c, "firstName");
    match (last.is_empty(), first.is_empty()) {
        (false, false) => format!("{last}, {first}"),
        (false, true) => last,
        _ => s(c, "name"),
    }
}

/// A Zotero item (`{key, data: {…}}`, or the `data` object itself) as a record; `None` for notes,
/// attachments and annotations, which can't be cited.
pub fn record(item: &Value) -> Option<Record> {
    let data = item.get("data").unwrap_or(item);
    let item_type = s(data, "itemType");
    if item_type.is_empty() || matches!(item_type.as_str(), "note" | "attachment" | "annotation") {
        return None;
    }
    let mut r = Record { ref_type: ref_type(&item_type).into(), ..Record::default() };
    r.ref_type_num = turappt_reflib::enxml::type_number(&r.ref_type);
    r.zotero_key = item.get("key").and_then(Value::as_str).map_or_else(|| s(data, "key"), str::to_string);
    if !check_key(&r.zotero_key) {
        r.zotero_key.clear();
    }
    for c in data.get("creators").and_then(Value::as_array).into_iter().flatten() {
        let n = name(c);
        if n.is_empty() {
            continue;
        }
        match c.get("creatorType").and_then(Value::as_str).unwrap_or("author") {
            "editor" | "seriesEditor" => r.editors.push(n),
            "author" | "inventor" | "presenter" | "programmer" | "artist" | "director" | "contributor" => r.authors.push(n),
            _ => {}
        }
    }
    r.title = s(data, "title");
    r.journal = [
        "publicationTitle",
        "bookTitle",
        "proceedingsTitle",
        "websiteTitle",
        "blogTitle",
        "conferenceName",
        "university",
        "institution",
        "repository",
    ]
    .iter()
    .map(|k| s(data, k))
    .find(|v| !v.is_empty())
    .unwrap_or_default();
    r.journal_abbr = s(data, "journalAbbreviation");
    let date = s(data, "date");
    r.year = year_of(&date);
    let rest = date.replacen(&r.year, "", 1);
    r.date = rest.trim_matches(|c: char| c == '-' || c == ',' || c.is_whitespace()).to_string();
    r.volume = s(data, "volume");
    r.issue = s(data, "issue");
    r.pages = s(data, "pages");
    r.edition = s(data, "edition");
    r.publisher = s(data, "publisher");
    r.place = s(data, "place");
    r.isbn = [s(data, "ISBN"), s(data, "ISSN")].into_iter().find(|v| !v.is_empty()).unwrap_or_default();
    r.doi = s(data, "DOI").trim_start_matches("https://doi.org/").to_string();
    let url = s(data, "url");
    if !url.is_empty() {
        r.urls.push(url);
    }
    r.keywords = data.get("tags").and_then(Value::as_array).into_iter().flatten().map(|t| s(t, "tag")).filter(|t| !t.is_empty()).collect();
    r.abstract_text = s(data, "abstractNote");
    r.language = s(data, "language");
    r.accession = s(data, "extra")
        .lines()
        .find_map(|l| l.trim().strip_prefix("PMID:").map(|p| p.trim().to_string()))
        .filter(|p| p.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or_default();
    r.bound();
    (!r.title.is_empty() || !r.authors.is_empty()).then_some(r)
}

#[cfg(any(test, feature = "test-support"))]
pub mod fake;

#[cfg(test)]
mod tests;
