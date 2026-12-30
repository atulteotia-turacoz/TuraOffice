//! Online pictures, illustrations and icons from openly licensed collections that need no API key:
//! Openverse (Creative Commons images), Wikimedia Commons (freely licensed media) and Iconify
//! (icon sets, kept to those under permissive licences).
//!
//! Every search sends its words to the named outside service, so the app shows a notice before the
//! first one and lets the person (Preferences) or the organisation turn online resources off.
//! Each result says its licence and creator; [`Hit::attribution`] is the credit line the app puts in
//! the slide's notes and the picture's alt text (and on the slide when asked).
//!
//! The HTTP goes through [`Fetch`]: [`UreqFetch`] on the desktop (the suite's one client, ureq with
//! rustls) and a local fake in tests. Nothing here touches the network in a test.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest search answer read, in bytes.
pub const MAX_ANSWER: u64 = 4 << 20;
/// The largest picture downloaded, in bytes.
pub const MAX_PICTURE: u64 = 25 << 20;
/// Results asked for per search.
pub const PAGE: usize = 24;

/// Where a result comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Provider {
    /// Openverse: Creative Commons images and illustrations.
    Openverse,
    /// Wikimedia Commons: freely licensed images and diagrams.
    Wikimedia,
    /// Iconify: open icon sets (only those under permissive licences are offered).
    Iconify,
}

impl Provider {
    pub const ALL: [Provider; 3] = [Provider::Openverse, Provider::Wikimedia, Provider::Iconify];

    /// The id used by commands (`openverse`, `wikimedia`, `iconify`).
    pub fn id(self) -> &'static str {
        match self {
            Provider::Openverse => "openverse",
            Provider::Wikimedia => "wikimedia",
            Provider::Iconify => "iconify",
        }
    }

    /// The service's name, as the notice and the results show it.
    pub fn name(self) -> &'static str {
        match self {
            Provider::Openverse => "Openverse",
            Provider::Wikimedia => "Wikimedia Commons",
            Provider::Iconify => "Iconify",
        }
    }

    /// The host search words are sent to.
    pub fn host(self) -> &'static str {
        match self {
            Provider::Openverse => "api.openverse.org",
            Provider::Wikimedia => "commons.wikimedia.org",
            Provider::Iconify => "api.iconify.design",
        }
    }

    /// The provider called `id`.
    pub fn from_id(id: &str) -> Option<Provider> {
        Provider::ALL.into_iter().find(|p| p.id().eq_ignore_ascii_case(id.trim()))
    }

    fn default_base(self) -> String {
        format!("https://{}", self.host())
    }
}

/// One search result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub provider: Provider,
    /// The title, or the icon's name.
    pub title: String,
    /// The creator's name; empty when the source gives none.
    pub creator: String,
    /// The licence's short name (`CC BY 4.0`, `CC0 1.0`, `MIT`, `Public domain`).
    pub licence: String,
    /// The licence text's address, when the source gives one.
    pub licence_url: String,
    /// The page that describes the work (credit links point here).
    pub source_url: String,
    /// A small picture for the results grid.
    pub thumb_url: String,
    /// The picture to insert (an SVG for an icon).
    pub file_url: String,
    /// The licence asks for the creator to be credited (CC BY, CC BY-SA and the like).
    pub needs_credit: bool,
    /// The work is an icon (inserted smaller, as a vector picture).
    pub icon: bool,
}

impl Hit {
    /// The credit line: `"Title" by Creator, CC BY 4.0 (licence address), via Openverse (source)`.
    pub fn attribution(&self) -> String {
        let mut out = format!("\u{201c}{}\u{201d}", if self.title.is_empty() { "Untitled" } else { &self.title });
        if !self.creator.is_empty() {
            out.push_str(&format!(" by {}", self.creator));
        }
        out.push_str(&format!(", {}", if self.licence.is_empty() { "licence not stated" } else { &self.licence }));
        if !self.licence_url.is_empty() {
            out.push_str(&format!(" ({})", self.licence_url));
        }
        out.push_str(&format!(", via {}", self.provider.name()));
        if !self.source_url.is_empty() {
            out.push_str(&format!(" ({})", self.source_url));
        }
        out
    }
}

/// Why a search or download failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnlineError {
    /// The service could not be reached, or answered with an error status.
    Network(String),
    /// The answer was not what the service documents.
    Unexpected(String),
    /// The search is empty.
    NoQuery,
}

impl std::fmt::Display for OnlineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OnlineError::Network(e) => write!(f, "The online service could not be reached: {e}"),
            OnlineError::Unexpected(e) => write!(f, "The online service answered something unexpected: {e}"),
            OnlineError::NoQuery => write!(f, "Type something to search for."),
        }
    }
}

impl std::error::Error for OnlineError {}

/// HTTP GET with a size limit.
pub trait Fetch: Send + Sync {
    /// The body at `url`, at most `max` bytes; an error for an error status or a failure.
    fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, OnlineError>;
}

/// Where each provider's API lives: the real services, or a local fake in tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bases {
    pub openverse: String,
    pub wikimedia: String,
    pub iconify: String,
}

impl Default for Bases {
    fn default() -> Self {
        Bases {
            openverse: Provider::Openverse.default_base(),
            wikimedia: Provider::Wikimedia.default_base(),
            iconify: Provider::Iconify.default_base(),
        }
    }
}

impl Bases {
    fn of(&self, p: Provider) -> &str {
        match p {
            Provider::Openverse => &self.openverse,
            Provider::Wikimedia => &self.wikimedia,
            Provider::Iconify => &self.iconify,
        }
    }
}

/// `s` with every byte outside the unreserved set percent-encoded (for a query value).
pub fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The address a search for `query` asks.
pub fn search_url(bases: &Bases, provider: Provider, query: &str) -> String {
    let base = bases.of(provider).trim_end_matches('/');
    let q = encode(query.trim());
    match provider {
        // Only works whose licence allows commercial use: a company's slides are commercial.
        Provider::Openverse => format!("{base}/v1/images/?q={q}&page_size={PAGE}&license_type=commercial&mature=false"),
        Provider::Wikimedia => format!(
            "{base}/w/api.php?action=query&format=json&generator=search&gsrnamespace=6&gsrlimit={PAGE}&gsrsearch={q}%20filetype%3Abitmap%7Cdrawing&prop=imageinfo&iiprop=url%7Cextmetadata&iiurlwidth=320&origin=%2A"
        ),
        Provider::Iconify => format!("{base}/search?query={q}&limit={}", PAGE * 2),
    }
}

/// Searches `provider` for `query`.
pub fn search(fetch: &dyn Fetch, bases: &Bases, provider: Provider, query: &str) -> Result<Vec<Hit>, OnlineError> {
    if query.trim().is_empty() {
        return Err(OnlineError::NoQuery);
    }
    let body = fetch.get(&search_url(bases, provider, query), MAX_ANSWER)?;
    let v: Value = serde_json::from_slice(&body).map_err(|e| OnlineError::Unexpected(e.to_string()))?;
    Ok(match provider {
        Provider::Openverse => parse_openverse(&v),
        Provider::Wikimedia => parse_wikimedia(&v),
        Provider::Iconify => parse_iconify(&v, bases.of(provider)),
    })
}

/// Downloads `hit`'s picture.
pub fn download(fetch: &dyn Fetch, hit: &Hit) -> Result<Vec<u8>, OnlineError> {
    fetch.get(&hit.file_url, MAX_PICTURE)
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

/// `CC BY 4.0` from Openverse's `by` and `4.0`; `CC0 1.0`, `Public domain mark`.
fn cc_name(code: &str, version: &str) -> String {
    let code = code.trim().to_lowercase();
    let name = match code.as_str() {
        "cc0" => "CC0".to_string(),
        "pdm" => return "Public domain mark".into(),
        other => format!("CC {}", other.to_uppercase()),
    };
    if version.is_empty() { name } else { format!("{name} {version}") }
}

/// Whether a licence's terms ask for credit: every Creative Commons licence but CC0 and the public
/// domain mark, and anything unknown (crediting is the safe side).
fn credit_needed(licence: &str) -> bool {
    let l = licence.to_lowercase();
    !(l.starts_with("cc0") || l.contains("public domain") || l == "pdm")
}

/// The licences a company may use without asking: Creative Commons other than NonCommercial or
/// NoDerivatives, CC0 and the public domain.
fn reusable(licence: &str) -> bool {
    let l = licence.to_lowercase().replace('-', " ");
    if l.split_whitespace().any(|w| w == "nc") || l.contains("noncommercial") {
        return false;
    }
    if l.split_whitespace().any(|w| w == "nd") || l.contains("noderiv") {
        return false;
    }
    l.starts_with("cc") || l.contains("public domain") || l == "pdm"
}

fn parse_openverse(v: &Value) -> Vec<Hit> {
    let results = v.get("results").and_then(Value::as_array).cloned().unwrap_or_default();
    results
        .iter()
        .filter_map(|r| {
            let licence = cc_name(&text(r, "license"), &text(r, "license_version"));
            let file_url = text(r, "url");
            if file_url.is_empty() || !reusable(&licence) {
                return None;
            }
            let thumb = text(r, "thumbnail");
            Some(Hit {
                provider: Provider::Openverse,
                title: text(r, "title"),
                creator: text(r, "creator"),
                needs_credit: credit_needed(&licence),
                licence,
                licence_url: text(r, "license_url"),
                source_url: text(r, "foreign_landing_url"),
                thumb_url: if thumb.is_empty() { file_url.clone() } else { thumb },
                file_url,
                icon: false,
            })
        })
        .collect()
}

/// `s` without HTML tags and with the common entities read (Commons' artist field is HTML).
fn strip_html(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out =
        out.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_wikimedia(v: &Value) -> Vec<Hit> {
    let Some(pages) = v.pointer("/query/pages").and_then(Value::as_object) else { return Vec::new() };
    let mut pages: Vec<&Value> = pages.values().collect();
    pages.sort_by_key(|p| p.get("index").and_then(Value::as_i64).unwrap_or(i64::MAX));
    pages
        .into_iter()
        .filter_map(|p| {
            let info = p.pointer("/imageinfo/0")?;
            let meta = info.get("extmetadata");
            let field = |k: &str| meta.and_then(|m| m.pointer(&format!("/{k}/value"))).and_then(Value::as_str).map(strip_html).unwrap_or_default();
            let licence = field("LicenseShortName");
            let file_url = text(info, "url");
            if file_url.is_empty() || !reusable(&licence) {
                return None;
            }
            let title = text(p, "title");
            let title = title.strip_prefix("File:").unwrap_or(&title);
            let title = title.rsplit_once('.').map_or(title, |(stem, _)| stem).to_string();
            let thumb = text(info, "thumburl");
            Some(Hit {
                provider: Provider::Wikimedia,
                title,
                creator: field("Artist"),
                needs_credit: credit_needed(&licence) || field("AttributionRequired") == "true",
                licence,
                licence_url: field("LicenseUrl"),
                source_url: text(info, "descriptionurl"),
                thumb_url: if thumb.is_empty() { file_url.clone() } else { thumb },
                file_url,
                icon: false,
            })
        })
        .collect()
}

/// The SPDX licences of icon sets offered: MIT, Apache 2.0, ISC, the BSD licences, CC0 and CC BY.
/// Sets under copyleft (GPL, CC BY-SA, OFL for icon fonts), NonCommercial or unknown terms are not.
pub fn permissive_icon_licence(spdx: &str) -> bool {
    matches!(spdx, "MIT" | "Apache-2.0" | "ISC" | "BSD-2-Clause" | "BSD-3-Clause" | "CC0-1.0" | "CC-BY-3.0" | "CC-BY-4.0" | "Unlicense")
}

fn parse_iconify(v: &Value, base: &str) -> Vec<Hit> {
    let base = base.trim_end_matches('/');
    let icons = v.get("icons").and_then(Value::as_array).cloned().unwrap_or_default();
    let collections = v.get("collections").cloned().unwrap_or(Value::Null);
    icons
        .iter()
        .filter_map(Value::as_str)
        .filter_map(|full| {
            let (prefix, name) = full.split_once(':')?;
            if prefix.is_empty() || name.is_empty() || !full.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | ':' | '_')) {
                return None;
            }
            let set = collections.get(prefix)?;
            let spdx = set.pointer("/license/spdx").and_then(Value::as_str).unwrap_or("");
            if !permissive_icon_licence(spdx) {
                return None;
            }
            let licence = set.pointer("/license/title").and_then(Value::as_str).filter(|t| !t.is_empty()).unwrap_or(spdx).to_string();
            let set_name = text(set, "name");
            let author = set.pointer("/author/name").and_then(Value::as_str).unwrap_or("").to_string();
            let file_url = format!("{base}/{prefix}/{name}.svg");
            Some(Hit {
                provider: Provider::Iconify,
                title: format!("{} ({})", name.replace('-', " "), if set_name.is_empty() { prefix } else { &set_name }),
                creator: author,
                needs_credit: spdx.starts_with("CC-BY") || matches!(spdx, "MIT" | "Apache-2.0" | "ISC" | "BSD-2-Clause" | "BSD-3-Clause"),
                licence,
                licence_url: set.pointer("/license/url").and_then(Value::as_str).unwrap_or("").to_string(),
                source_url: format!("https://icon-sets.iconify.design/{prefix}/{name}/"),
                thumb_url: file_url.clone(),
                file_url,
                icon: true,
            })
        })
        .collect()
}

/// [`Fetch`] through ureq with rustls, the suite's HTTP client. Redirects are followed (image hosts
/// use them); answers are capped.
#[cfg(not(target_arch = "wasm32"))]
pub struct UreqFetch {
    agent: ureq::Agent,
}

#[cfg(not(target_arch = "wasm32"))]
impl Default for UreqFetch {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(20)))
            .timeout_connect(Some(std::time::Duration::from_secs(10)))
            .max_redirects(5)
            .user_agent(concat!("TuraPPT/", env!("CARGO_PKG_VERSION"), " (online resources)"))
            .build();
        UreqFetch { agent: ureq::Agent::new_with_config(config) }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Fetch for UreqFetch {
    fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, OnlineError> {
        if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1") {
            return Err(OnlineError::Network(format!("refused a non-HTTPS address: {url}")));
        }
        let mut resp = self.agent.get(url).call().map_err(|e| OnlineError::Network(e.to_string()))?;
        resp.body_mut().with_config().limit(max).read_to_vec().map_err(|e| OnlineError::Network(e.to_string()))
    }
}

/// A [`Fetch`] that answers from a table of address prefixes, for tests: no network.
#[derive(Default)]
pub struct FakeFetch {
    pub answers: Vec<(String, Vec<u8>)>,
    pub asked: std::sync::Mutex<Vec<String>>,
}

impl FakeFetch {
    /// Answers `body` for every address starting with `prefix`.
    pub fn answer(mut self, prefix: &str, body: impl Into<Vec<u8>>) -> Self {
        self.answers.push((prefix.to_string(), body.into()));
        self
    }
}

impl Fetch for FakeFetch {
    fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, OnlineError> {
        self.asked.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(url.to_string());
        let body = self.answers.iter().find(|(p, _)| url.starts_with(p.as_str())).map(|(_, b)| b.clone());
        match body {
            Some(b) if b.len() as u64 <= max => Ok(b),
            Some(_) => Err(OnlineError::Network("answer too large".into())),
            None => Err(OnlineError::Network(format!("no answer for {url}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bases() -> Bases {
        Bases { openverse: "http://127.0.0.1:1/ov".into(), wikimedia: "http://127.0.0.1:1/wm".into(), iconify: "http://127.0.0.1:1/ic".into() }
    }

    #[test]
    fn openverse_results_carry_licence_and_creator_and_skip_non_commercial_ones() {
        let body = json!({"results": [
            {"title": "Heart model", "creator": "A. Maker", "license": "by", "license_version": "4.0", "license_url": "https://creativecommons.org/licenses/by/4.0/", "url": "https://example.org/h.jpg", "thumbnail": "https://example.org/h_t.jpg", "foreign_landing_url": "https://example.org/h"},
            {"title": "No commerce", "creator": "B", "license": "by-nc", "license_version": "2.0", "url": "https://example.org/n.jpg"},
            {"title": "Free", "creator": "", "license": "cc0", "license_version": "1.0", "url": "https://example.org/f.png"}
        ]});
        let fetch = FakeFetch::default().answer("http://127.0.0.1:1/ov/v1/images/", body.to_string());
        let hits = search(&fetch, &bases(), Provider::Openverse, "heart model").unwrap();
        assert_eq!(hits.len(), 2, "the NonCommercial work is left out");
        assert_eq!(hits[0].licence, "CC BY 4.0");
        assert!(hits[0].needs_credit && !hits[1].needs_credit);
        assert_eq!(
            hits[0].attribution(),
            "\u{201c}Heart model\u{201d} by A. Maker, CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/), via Openverse (https://example.org/h)"
        );
        let asked = fetch.asked.lock().unwrap().clone();
        assert!(asked[0].contains("q=heart%20model") && asked[0].contains("license_type=commercial"), "{asked:?}");
    }

    #[test]
    fn wikimedia_results_read_html_artists_and_keep_free_licences_only() {
        let body = json!({"query": {"pages": {
            "12": {"index": 2, "title": "File:Neuron diagram.svg", "imageinfo": [{"url": "https://upload.example/n.svg", "thumburl": "https://upload.example/n.png", "descriptionurl": "https://commons.example/File:Neuron", "extmetadata": {"LicenseShortName": {"value": "CC BY-SA 4.0"}, "Artist": {"value": "<a href=\"x\">Jane &amp; Co</a>"}, "LicenseUrl": {"value": "https://creativecommons.org/licenses/by-sa/4.0"}}}]},
            "7": {"index": 1, "title": "File:Cell.jpg", "imageinfo": [{"url": "https://upload.example/c.jpg", "extmetadata": {"LicenseShortName": {"value": "Public domain"}}}]},
            "9": {"index": 3, "title": "File:Logo.png", "imageinfo": [{"url": "https://upload.example/l.png", "extmetadata": {"LicenseShortName": {"value": "CC BY-ND 3.0"}}}]}
        }}});
        let fetch = FakeFetch::default().answer("http://127.0.0.1:1/wm/w/api.php", body.to_string());
        let hits = search(&fetch, &bases(), Provider::Wikimedia, "neuron").unwrap();
        assert_eq!(hits.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["Cell", "Neuron diagram"], "in result order; NoDerivatives left out");
        assert_eq!(hits[1].creator, "Jane & Co");
        assert!(hits[1].needs_credit && !hits[0].needs_credit);
        assert_eq!(hits[1].thumb_url, "https://upload.example/n.png");
    }

    #[test]
    fn iconify_offers_only_permissively_licensed_sets() {
        let body = json!({
            "icons": ["mdi:stethoscope", "gpl-set:stethoscope", "tabler:pill", "bad name:x"],
            "collections": {
                "mdi": {"name": "Material Design Icons", "license": {"title": "Apache 2.0", "spdx": "Apache-2.0", "url": "https://example.org/apache"}, "author": {"name": "Pictogrammers"}},
                "gpl-set": {"name": "Copyleft", "license": {"title": "GPL", "spdx": "GPL-3.0"}},
                "tabler": {"name": "Tabler Icons", "license": {"title": "MIT", "spdx": "MIT"}, "author": {"name": "Paweł Kuna"}}
            }
        });
        let fetch = FakeFetch::default().answer("http://127.0.0.1:1/ic/search", body.to_string());
        let hits = search(&fetch, &bases(), Provider::Iconify, "stethoscope").unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].file_url, "http://127.0.0.1:1/ic/mdi/stethoscope.svg");
        assert_eq!(hits[0].licence, "Apache 2.0");
        assert_eq!(hits[0].creator, "Pictogrammers");
        assert!(hits.iter().all(|h| h.icon && h.needs_credit));
    }

    #[test]
    fn an_empty_search_sends_nothing_and_failures_are_errors() {
        let fetch = FakeFetch::default();
        assert_eq!(search(&fetch, &bases(), Provider::Openverse, "  "), Err(OnlineError::NoQuery));
        assert!(fetch.asked.lock().unwrap().is_empty());
        assert!(matches!(search(&fetch, &bases(), Provider::Openverse, "x"), Err(OnlineError::Network(_))));
        let junk = FakeFetch::default().answer("http://127.0.0.1:1/ov", "not json");
        assert!(matches!(search(&junk, &bases(), Provider::Openverse, "x"), Err(OnlineError::Unexpected(_))));
        assert_eq!(Provider::from_id("Wikimedia"), Some(Provider::Wikimedia));
        assert_eq!(encode("a b&c/é"), "a%20b%26c%2F%C3%A9");
    }

    #[test]
    fn licences_are_sorted_into_reusable_and_not() {
        for ok in ["CC BY 4.0", "CC BY-SA 3.0", "CC0 1.0", "Public domain", "Public domain mark"] {
            assert!(reusable(ok), "{ok}");
        }
        for no in ["CC BY-NC 4.0", "CC BY-NC-SA 2.0", "CC BY-ND 4.0", "All rights reserved", "", "GFDL"] {
            assert!(!reusable(no), "{no}");
        }
    }
}
