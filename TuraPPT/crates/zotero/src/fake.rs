//! An in-memory Zotero for tests here, in the engine and in the window (feature `test-support`).
//! It answers `/connector/ping` and the local API's item search and item-by-key the way Zotero 7
//! does, with the items a test adds; it can be "not running" or have its local API off.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};

use crate::{Transport, ZoteroError};

#[derive(Default)]
struct State {
    items: Vec<Value>,
    log: Vec<String>,
}

/// A fake Zotero. Clones share it.
#[derive(Clone)]
pub struct FakeZotero {
    state: Arc<Mutex<State>>,
    running: Arc<AtomicBool>,
    api_on: Arc<AtomicBool>,
}

impl Default for FakeZotero {
    fn default() -> Self {
        Self::new()
    }
}

/// `%XX` escapes and `+` undone.
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex {
                    Some(v) => {
                        out.push(v);
                        i += 3;
                        continue;
                    }
                    None => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl FakeZotero {
    /// A running Zotero with the local API on and no items.
    pub fn new() -> FakeZotero {
        FakeZotero { state: Arc::default(), running: Arc::new(AtomicBool::new(true)), api_on: Arc::new(AtomicBool::new(true)) }
    }

    /// Adds a journal article with item key `key` (8 characters).
    pub fn add_article(&self, key: &str, authors: &[(&str, &str)], title: &str, journal: &str, year: &str) {
        let creators: Vec<Value> =
            authors.iter().map(|(last, first)| json!({"creatorType": "author", "lastName": last, "firstName": first})).collect();
        self.add_item(json!({
            "key": key, "version": 1,
            "data": {"key": key, "itemType": "journalArticle", "title": title, "creators": creators,
                     "publicationTitle": journal, "date": format!("{year}-01-15"), "volume": "12", "issue": "3", "pages": "100-110"}
        }));
    }

    /// Adds an item as Zotero's JSON (`{key, data: {...}}`).
    pub fn add_item(&self, item: Value) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).items.push(item);
    }

    /// Whether Zotero is running (when not, every request fails to connect).
    pub fn set_running(&self, on: bool) {
        self.running.store(on, Ordering::SeqCst);
    }

    /// Whether the local API is turned on (when not, `/api/` answers 403).
    pub fn set_api(&self, on: bool) {
        self.api_on.store(on, Ordering::SeqCst);
    }

    /// The paths asked so far.
    pub fn requests(&self) -> Vec<String> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).log.clone()
    }

    fn search(items: &[Value], q: &str) -> Vec<Value> {
        let q = q.to_lowercase();
        items
            .iter()
            .filter(|it| {
                let d = &it["data"];
                let mut hay = d["title"].as_str().unwrap_or_default().to_lowercase();
                for c in d["creators"].as_array().into_iter().flatten() {
                    hay.push(' ');
                    hay.push_str(&c["lastName"].as_str().unwrap_or_default().to_lowercase());
                }
                hay.push(' ');
                hay.push_str(d["date"].as_str().unwrap_or_default());
                q.split_whitespace().all(|w| hay.contains(w))
            })
            .cloned()
            .collect()
    }
}

impl Transport for FakeZotero {
    fn get(&self, path: &str) -> Result<(u16, String), ZoteroError> {
        if !self.running.load(Ordering::SeqCst) {
            return Err(ZoteroError::NotRunning);
        }
        let mut st = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        st.log.push(path.to_string());
        if path == "/connector/ping" {
            return Ok((200, "<html><body>Zotero is running</body></html>".into()));
        }
        if !path.starts_with("/api/") {
            return Ok((404, "Not found".into()));
        }
        if !self.api_on.load(Ordering::SeqCst) {
            return Ok((403, "Local API is not enabled".into()));
        }
        let (route, query) = path.split_once('?').unwrap_or((path, ""));
        if route == "/api/users/0/items/top" {
            let q = query.split('&').find_map(|kv| kv.strip_prefix("q=")).map(decode).unwrap_or_default();
            return Ok((200, Value::Array(Self::search(&st.items, &q)).to_string()));
        }
        if let Some(key) = route.strip_prefix("/api/users/0/items/") {
            return Ok(match st.items.iter().find(|it| it["key"] == key) {
                Some(it) => (200, it.to_string()),
                None => (404, "Item not found".into()),
            });
        }
        Ok((404, "Not found".into()))
    }
}
