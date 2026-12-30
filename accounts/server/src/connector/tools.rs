//! The connector's tools. They see only the documents the account owns or that are shared with
//! it, in the apps it may use, as the website and the apps do; outputs are capped well under
//! Claude's limit (about 150,000 characters a result).

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::mcp::Caller;
use super::{extract, generate};
use crate::store::{DocRole, Document, Locking, NewDocument, NewVersion, Saved};
use crate::{App, Store, app_name, crypto, documents};

/// The most characters `read_document` gives at once, and by default.
pub const MAX_READ_CHARS: usize = 100_000;
pub const DEFAULT_READ_CHARS: usize = 60_000;
/// The largest file read.
pub const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;
/// The largest file searched, the most documents searched and the time a search may take.
pub const MAX_SEARCH_FILE_BYTES: i64 = 20 * 1024 * 1024;
pub const MAX_SEARCHED: usize = 100;
pub const SEARCH_TIME: Duration = Duration::from_secs(30);
/// The longest text a document is made from.
pub const MAX_WRITE_BYTES: usize = 400_000;
/// The longest answer.
const MAX_ANSWER_CHARS: usize = 140_000;

/// Why a tool call failed outside the tool: a JSON-RPC error, or (HTTP 403) a write tool without
/// the write scope.
pub enum CallError {
    Rpc(i64, String),
    Scope,
}

const WRITE_TOOLS: [&str; 2] = ["create_document", "add_document_version"];

fn annotations(title: &str, read_only: bool, destructive: bool) -> Value {
    json!({ "title": title, "readOnlyHint": read_only, "destructiveHint": destructive, "idempotentHint": read_only, "openWorldHint": false })
}

/// The tools offered: the write tools only with the write scope.
pub fn list(write: bool) -> Vec<Value> {
    let app_prop = json!({ "type": "string", "enum": ["turaword", "turappt", "turaexcel"],
        "description": "Only documents of this app: turaword (.docx), turappt (.pptx) or turaexcel (.xlsx)." });
    let mut tools = vec![
        json!({
            "name": "list_documents",
            "title": "List TuraOffice documents",
            "description": "Lists the TuraOffice documents the person owns or that are shared with them, newest first: id, name, \
                app, last change, owner and whether it is theirs. Use the id with read_document.",
            "inputSchema": { "type": "object", "properties": {
                "query": { "type": "string", "description": "Only documents whose name contains this (any case)." },
                "app": app_prop,
                "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "At most this many (50 by default)." }
            }, "additionalProperties": false },
            "annotations": annotations("List TuraOffice documents", true, false),
        }),
        json!({
            "name": "read_document",
            "title": "Read a TuraOffice document",
            "description": "The text of a document's current version: for Word, paragraphs (headings as #), lists, tables (as | a | b |) \
                and comments; for PowerPoint, each slide's title, text and speaker notes; for Excel, each sheet as tab-separated rows \
                (the first 1000 rows with data). Long documents come in parts: call again with the offset it gives.",
            "inputSchema": { "type": "object", "properties": {
                "id": { "type": "string", "description": "The document's id, from list_documents or search_documents." },
                "offset": { "type": "integer", "minimum": 0, "description": "Start at this character (0 by default)." },
                "max_chars": { "type": "integer", "minimum": 1000, "maximum": MAX_READ_CHARS, "description": "At most this many characters (60000 by default)." }
            }, "required": ["id"], "additionalProperties": false },
            "annotations": annotations("Read a TuraOffice document", true, false),
        }),
        json!({
            "name": "search_documents",
            "title": "Search TuraOffice documents",
            "description": "Finds documents whose name or text contains the words given (any case), with short passages around the \
                matches. Searches the 100 most recently changed documents the person can open.",
            "inputSchema": { "type": "object", "properties": {
                "query": { "type": "string", "minLength": 2, "maxLength": 200, "description": "The words to find, as one phrase." },
                "app": app_prop,
                "max_results": { "type": "integer", "minimum": 1, "maximum": 25, "description": "At most this many documents (10 by default)." }
            }, "required": ["query"], "additionalProperties": false },
            "annotations": annotations("Search TuraOffice documents", true, false),
        }),
    ];
    if write {
        tools.push(json!({
            "name": "create_document",
            "title": "Create a TuraOffice document",
            "description": "Creates a new document owned by the person in TuraOffice, visible only to them until they share it, and \
                returns its link. format docx: from content in simple Markdown (# headings, paragraphs, **bold**, *italic*, - and \
                1. lists, | tables |, > quotes). format xlsx: from rows, a list of rows of strings, numbers or booleans (a string \
                starting with = is a formula).",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string", "maxLength": 200, "description": "The document's name; the extension is added." },
                "format": { "type": "string", "enum": ["docx", "xlsx"], "description": "docx (TuraWord, the default) or xlsx (TuraExcel)." },
                "content": { "type": "string", "description": "For docx: the text, in simple Markdown." },
                "rows": { "type": "array", "items": { "type": "array" }, "description": "For xlsx: the rows." },
                "sheet_name": { "type": "string", "maxLength": 31, "description": "For xlsx: the sheet's name (Sheet1 by default)." },
                "header": { "type": "boolean", "description": "For xlsx: the first row is a bold, frozen header (true by default)." }
            }, "required": ["name"], "additionalProperties": false },
            "annotations": annotations("Create a TuraOffice document", false, false),
        }));
        tools.push(json!({
            "name": "add_document_version",
            "title": "Replace a Word document's text",
            "description": "Saves a new version of a Word (.docx) document the person may edit, made from content in simple Markdown \
                as create_document does. It replaces the whole text and its formatting; earlier versions stay in the document's \
                history and can be restored. Refused while someone has the document open for editing.",
            "inputSchema": { "type": "object", "properties": {
                "id": { "type": "string", "description": "The document's id." },
                "content": { "type": "string", "description": "The new text, in simple Markdown." },
                "base_version": { "type": "integer", "description": "Refuse when the current version is no longer this one." }
            }, "required": ["id", "content"], "additionalProperties": false },
            "annotations": annotations("Replace a Word document's text", false, true),
        }));
    }
    tools
}

fn text_result(text: String, error: bool) -> Value {
    let text = cap(text, MAX_ANSWER_CHARS);
    json!({ "content": [{ "type": "text", "text": text }], "isError": error })
}

fn cap(s: String, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}\n[cut at {max} characters]", &s[..i]),
        None => s,
    }
}

/// Runs `tools/call`.
pub(crate) async fn call<S: Store>(app: &App<S>, c: &Caller, params: &Value) -> Result<Value, CallError> {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    if !["list_documents", "read_document", "search_documents"].contains(&name) && !WRITE_TOOLS.contains(&name) {
        return Err(CallError::Rpc(-32602, format!("Unknown tool: {name}")));
    }
    if WRITE_TOOLS.contains(&name) && !c.may_write() {
        return Err(CallError::Scope);
    }
    let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    if !args.is_object() {
        return Ok(text_result("The arguments must be an object.".into(), true));
    }
    let key = format!("mcp:{}", c.user.id);
    let now = Instant::now();
    if app.connector.calls.blocked(&key, now) {
        return Ok(text_result("Too many TuraOffice requests in the last minute. Wait a moment and try again.".into(), true));
    }
    app.connector.calls.failed(&key, now);
    match super::check(app, &c.user, true).await {
        Ok(Ok(())) => {}
        Ok(Err(why)) => {
            log::info!("connector: account {} client {} tool {name} refused ({})", c.user.id, c.grant.client_id, why.code());
            return Ok(text_result(why.message().to_string(), true));
        }
        Err(e) => {
            log::error!("connector: database: {e:?}");
            return Ok(text_result("TuraOffice is unavailable. Try again later.".into(), true));
        }
    }
    let started = Instant::now();
    let mut meta = Meta::default();
    let outcome = match name {
        "list_documents" => list_documents(app, c, &args).await,
        "read_document" => read_document(app, c, &args, &mut meta).await,
        "search_documents" => search_documents(app, c, &args, &mut meta).await,
        "create_document" => create_document(app, c, &args, &mut meta).await,
        _ => add_document_version(app, c, &args, &mut meta).await,
    };
    let (text, error) = match outcome {
        Ok(t) => (t, false),
        Err(t) => (t, true),
    };
    log::info!(
        "connector: account {} client {} tool {name}{} {} chars out{} in {} ms",
        c.user.id,
        c.grant.client_id,
        meta.doc.as_deref().map(|d| format!(" document {d}")).unwrap_or_default(),
        text.chars().count(),
        if error { " (refused)" } else { "" },
        started.elapsed().as_millis()
    );
    Ok(text_result(text, error))
}

/// What the log may say about a call besides its tool.
#[derive(Default)]
struct Meta {
    doc: Option<String>,
}

fn arg_str<'a>(args: &'a Value, k: &str) -> Option<&'a str> {
    args.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn arg_usize(args: &Value, k: &str, default: usize, min: usize, max: usize) -> usize {
    args.get(k).and_then(Value::as_u64).map_or(default, |n| usize::try_from(n).unwrap_or(max)).clamp(min, max)
}

/// An app filter from its id or its format's name.
fn app_arg(args: &Value) -> Result<Option<&'static str>, String> {
    let Some(a) = arg_str(args, "app") else { return Ok(None) };
    match a.to_ascii_lowercase().trim_start_matches('.') {
        "turaword" | "word" | "docx" => Ok(Some("turaword")),
        "turappt" | "powerpoint" | "pptx" => Ok(Some("turappt")),
        "turaexcel" | "excel" | "xlsx" => Ok(Some("turaexcel")),
        _ => Err("app must be turaword, turappt or turaexcel.".into()),
    }
}

fn iso(secs: i64) -> String {
    chrono::DateTime::from_timestamp(secs, 0).map_or_else(|| secs.to_string(), |d| d.format("%Y-%m-%dT%H:%M:%SZ").to_string())
}

fn format_of(app: &str) -> &'static str {
    crate::store::DOC_APPS.iter().find(|(a, _)| *a == app).map_or("", |(_, e)| e.trim_start_matches('.'))
}

fn owner_of(d: &Document, me: i64) -> String {
    if d.owner.id == me { "you".into() } else { d.owner.name.clone() }
}

/// A document as the tools show it: no other person's email.
fn doc_json(d: &Document, c: &Caller) -> Value {
    json!({
        "id": d.id,
        "name": d.name,
        "app": app_name(&d.app),
        "format": format_of(&d.app),
        "updated": iso(d.updated_at),
        "version": d.version,
        "size_bytes": d.size,
        "owner": owner_of(d, c.user.id),
        "mine": d.owner.id == c.user.id,
        "your_role": d.role.name(),
        "link": format!("{}{}", c.base, documents::link_path(&d.id)),
    })
}

/// The documents the caller can open (in the apps they may use), newest first.
async fn documents_of<S: Store>(app: &App<S>, c: &Caller, only: Option<&str>) -> Result<Vec<Document>, String> {
    let mut docs = app.store.documents_of(c.user.id).await.map_err(|e| {
        log::error!("connector: database: {e:?}");
        "TuraOffice is unavailable. Try again later.".to_string()
    })?;
    docs.retain(|d| c.user.may_use(&d.app) && only.is_none_or(|a| d.app == a));
    docs.sort_by_key(|d| std::cmp::Reverse(d.updated_at));
    Ok(docs)
}

async fn list_documents<S: Store>(app: &App<S>, c: &Caller, args: &Value) -> Result<String, String> {
    let only = app_arg(args)?;
    let limit = arg_usize(args, "limit", 50, 1, 200);
    let mut docs = documents_of(app, c, only).await?;
    if let Some(q) = arg_str(args, "query") {
        let q = q.to_lowercase();
        docs.retain(|d| d.name.to_lowercase().contains(&q));
    }
    let total = docs.len();
    let shown: Vec<Value> = docs.iter().take(limit).map(|d| doc_json(d, c)).collect();
    let v = json!({ "total": total, "shown": shown.len(), "documents": shown });
    Ok(serde_json::to_string_pretty(&v).unwrap_or_default())
}

/// A document the caller can open and has in their lists (theirs, shared with them by name, or
/// whose link they opened themselves): Claude never reaches a document only because it was told
/// an id whose link works. The one answer for every other case.
async fn open_doc<S: Store>(app: &App<S>, c: &Caller, id: &str) -> Result<Document, String> {
    let none = || format!("There is no document {id} that you can open.");
    let d = documents::visible(app, &c.user, id).await.map_err(|_| none())?;
    let listed = app.store.documents_of(c.user.id).await.map_err(|_| none())?.iter().any(|l| l.id == d.id);
    if listed { Ok(d) } else { Err(none()) }
}

/// The current version's text.
async fn text_of<S: Store>(app: &App<S>, d: &Document, max_bytes: u64) -> Result<String, String> {
    let v = match app.store.document_version(&d.id, None).await {
        Ok(Some(v)) => v,
        Ok(None) => return Err("The document has no saved version.".into()),
        Err(e) => {
            log::error!("connector: database: {e:?}");
            return Err("TuraOffice is unavailable. Try again later.".into());
        }
    };
    let bytes = app.blobs.read(&d.id, &v.blob, max_bytes).await.map_err(|e| {
        if e.kind() == std::io::ErrorKind::InvalidData {
            format!("The document is too large to read here (more than {} MB).", max_bytes / (1024 * 1024))
        } else {
            log::warn!("connector: document {} version {}: can't read its file: {e}", d.id, v.version);
            "The document's file can't be read.".to_string()
        }
    })?;
    let kind = d.app.clone();
    tokio::task::spawn_blocking(move || extract::text_of(&kind, bytes))
        .await
        .map_err(|_| "The document can't be read.".to_string())?
        .map_err(|e| format!("The document can't be read: {e}."))
}

async fn read_document<S: Store>(app: &App<S>, c: &Caller, args: &Value, meta: &mut Meta) -> Result<String, String> {
    let id = arg_str(args, "id").ok_or("Give the document's id.")?;
    let d = open_doc(app, c, id).await?;
    meta.doc = Some(d.id.clone());
    let text = text_of(app, &d, MAX_FILE_BYTES).await?;
    let total = text.chars().count();
    let offset = arg_usize(args, "offset", 0, 0, usize::MAX).min(total);
    let max = arg_usize(args, "max_chars", DEFAULT_READ_CHARS, 1000, MAX_READ_CHARS);
    let part: String = text.chars().skip(offset).take(max).collect();
    let end = offset + part.chars().count();
    let more = if end < total { format!(" More follows: call read_document with offset {end}.") } else { String::new() };
    Ok(format!(
        "Document: {} ({}, id {}, version {}, changed {}, owner {}, your role {})\nCharacters {}–{end} of {total}.{more}\n\n{part}",
        d.name,
        app_name(&d.app),
        d.id,
        d.version,
        iso(d.updated_at),
        owner_of(&d, c.user.id),
        d.role.name(),
        if total == 0 { 0 } else { offset + 1 },
    ))
}

/// The byte index at or before `i` that starts a character.
fn floor_boundary(s: &str, mut i: usize) -> usize {
    i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Up to `max` passages of `text` around `needle` (lowercase), and how many matches there are.
pub fn passages(text: &str, needle: &str, max: usize) -> (usize, Vec<String>) {
    let lower = text.to_lowercase();
    // Lowercasing keeps the byte positions for almost all text; when it doesn't, show the lowercased text.
    let shown = if lower.len() == text.len() { text } else { lower.as_str() };
    let mut count = 0;
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find(needle) {
        let start = from + at;
        count += 1;
        if out.len() < max {
            let a = floor_boundary(shown, start.saturating_sub(120));
            let b = floor_boundary(shown, start + needle.len() + 120);
            out.push(format!("…{}…", shown[a..b].split_whitespace().collect::<Vec<_>>().join(" ")));
        }
        from = start + needle.len().max(1);
        if from >= lower.len() {
            break;
        }
    }
    (count, out)
}

async fn search_documents<S: Store>(app: &App<S>, c: &Caller, args: &Value, meta: &mut Meta) -> Result<String, String> {
    let query = arg_str(args, "query").ok_or("Give the words to find.")?;
    if query.chars().count() < 2 || query.chars().count() > 200 {
        return Err("The query must be 2 to 200 characters.".into());
    }
    let needle = query.to_lowercase();
    let only = app_arg(args)?;
    let max_results = arg_usize(args, "max_results", 10, 1, 25);
    let docs = documents_of(app, c, only).await?;
    let started = Instant::now();
    let (mut scanned, mut skipped) = (0usize, 0usize);
    let mut results = Vec::new();
    for d in docs.iter().take(MAX_SEARCHED) {
        if results.len() >= max_results || started.elapsed() > SEARCH_TIME {
            break;
        }
        let name_match = d.name.to_lowercase().contains(&needle);
        let (count, snippets) = if d.size > MAX_SEARCH_FILE_BYTES {
            skipped += 1;
            (0, Vec::new())
        } else {
            match text_of(app, d, MAX_SEARCH_FILE_BYTES.unsigned_abs()).await {
                Ok(t) => {
                    scanned += 1;
                    passages(&t, &needle, 3)
                }
                Err(_) => {
                    skipped += 1;
                    (0, Vec::new())
                }
            }
        };
        if count > 0 || name_match {
            let mut j = doc_json(d, c);
            j["name_matches"] = json!(name_match);
            j["matches_in_text"] = json!(count);
            j["passages"] = json!(snippets);
            results.push(j);
        }
    }
    meta.doc = Some(format!("{} results", results.len()));
    let considered = docs.len().min(MAX_SEARCHED);
    let mut note = format!("Searched {scanned} of {considered} documents");
    if skipped > 0 {
        note.push_str(&format!("; {skipped} too large or unreadable were left out"));
    }
    if docs.len() > MAX_SEARCHED {
        note.push_str(&format!("; only the {MAX_SEARCHED} most recently changed of {} were considered", docs.len()));
    }
    note.push('.');
    let v = json!({ "query": query, "results": results, "note": note });
    Ok(serde_json::to_string_pretty(&v).unwrap_or_default())
}

/// Stores `bytes` as the file of version `version` of document `id`.
async fn store_bytes<S: Store>(app: &App<S>, id: &str, version: i32, bytes: &[u8]) -> Result<NewVersion, String> {
    let fail = |e: String| {
        log::error!("connector: can't store a document's file: {e}");
        "The document can't be stored. Try again later.".to_string()
    };
    let mut up = app.blobs.begin(id).await.map_err(|e| fail(e.to_string()))?;
    if let Err(e) = up.write(bytes).await {
        app.blobs.discard(up).await;
        return Err(fail(e.to_string()));
    }
    let size = i64::try_from(up.size()).unwrap_or(i64::MAX);
    let sha256 = up.sha256();
    let blob = match crate::blobs::Blobs::new_name(version) {
        Ok(b) => b,
        Err(e) => {
            app.blobs.discard(up).await;
            return Err(fail(e));
        }
    };
    app.blobs.keep(up, &blob).await.map_err(|e| fail(e.to_string()))?;
    Ok(NewVersion { size, sha256, blob })
}

fn content_arg(args: &Value) -> Result<&str, String> {
    let content = args.get("content").and_then(Value::as_str).unwrap_or("");
    if content.len() > MAX_WRITE_BYTES {
        return Err(format!("The content is too long (at most {MAX_WRITE_BYTES} bytes)."));
    }
    Ok(content)
}

async fn create_document<S: Store>(app: &App<S>, c: &Caller, args: &Value, meta: &mut Meta) -> Result<String, String> {
    let raw = arg_str(args, "name").ok_or("Give the document a name.")?;
    let format = arg_str(args, "format").unwrap_or("docx").to_ascii_lowercase();
    let kind = match format.trim_start_matches('.') {
        "docx" => "turaword",
        "xlsx" => "turaexcel",
        _ => return Err("format must be docx or xlsx.".into()),
    };
    if !c.user.may_use(kind) {
        return Err(format!("Your account can't use {}. Ask your TuraOffice administrator for access.", app_name(kind)));
    }
    let name = documents::document_name(raw, kind).map_err(str::to_string)?;
    if name.len() as u64 > app.max_document {
        return Err("The name is too long.".into());
    }
    let bytes = if kind == "turaword" {
        generate::docx(&name, content_arg(args)?)?
    } else {
        let rows: Vec<Vec<Value>> = match args.get("rows") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(list)) => {
                let mut rows = Vec::new();
                for r in list {
                    match r {
                        Value::Array(cells) => rows.push(cells.clone()),
                        _ => return Err("rows must be a list of lists.".into()),
                    }
                }
                rows
            }
            Some(_) => return Err("rows must be a list of lists.".into()),
        };
        let sheet = arg_str(args, "sheet_name").unwrap_or("Sheet1");
        if !generate::valid_sheet_name(sheet) {
            return Err("sheet_name must be 1 to 31 characters, without [ ] : * ? / \\.".into());
        }
        let header = args.get("header").and_then(Value::as_bool).unwrap_or(true);
        generate::xlsx(&name, sheet, &rows, header)?
    };
    if bytes.len() as u64 > app.max_document {
        return Err("The document would be too large.".into());
    }
    let id = crypto::new_document_id().map_err(|e| {
        log::error!("connector: {e}");
        "The document can't be made now.".to_string()
    })?;
    meta.doc = Some(id.clone());
    let first = store_bytes(app, &id, 1, &bytes).await?;
    let new =
        NewDocument { id: id.clone(), app: kind.to_string(), name: name.clone(), owner_id: c.user.id, first, link: crate::store::DocLink::default() };
    if let Err(e) = app.store.create_document(new).await {
        let _ = app.blobs.remove_document(&id).await;
        log::error!("connector: database: {e:?}");
        return Err("The document can't be saved now. Try again later.".into());
    }
    log::info!("document {id} ({kind}) created by account {} through the Claude connector", c.user.id);
    Ok(format!(
        "Created \"{name}\" ({}, id {id}) in the person's TuraOffice documents. Only they can see it until they share it. \
         Open it at {}{}",
        app_name(kind),
        c.base,
        documents::link_path(&id)
    ))
}

async fn add_document_version<S: Store>(app: &App<S>, c: &Caller, args: &Value, meta: &mut Meta) -> Result<String, String> {
    let id = arg_str(args, "id").ok_or("Give the document's id.")?;
    let content = content_arg(args)?;
    let d = open_doc(app, c, id).await?;
    meta.doc = Some(d.id.clone());
    if d.app != "turaword" {
        return Err("Only Word (.docx) documents can get a new version this way. Use create_document to make a new document instead.".into());
    }
    if d.role < DocRole::Editor {
        return Err("The person can view this document but not change it.".into());
    }
    if let Some(l) = &d.lock {
        let who = if l.holder.id == c.user.id { "the person themself".to_string() } else { l.holder.name.clone() };
        return Err(format!("The document is open for editing by {who}. Ask them to close it, or create a new document instead."));
    }
    if let Some(b) = args.get("base_version").and_then(Value::as_i64)
        && b != i64::from(d.version)
    {
        return Err(format!("The document has changed: its current version is {}, not {b}. Read it again first.", d.version));
    }
    let bytes = generate::docx(&d.name, content)?;
    if bytes.len() as u64 > app.max_document {
        return Err("The document would be too large.".into());
    }
    let proposed = crypto::new_lock_token().map_err(|e| {
        log::error!("connector: {e}");
        "The document can't be changed now.".to_string()
    })?;
    let token = match app.store.lock_document(&d.id, c.user.id, &proposed, app.lock_ttl).await {
        Ok(Locking::Held(t)) => t,
        Ok(Locking::Locked) => return Err("Someone opened the document for editing just now. Try again later.".into()),
        Ok(Locking::Gone) => return Err(format!("There is no document {id} that you can open.")),
        Err(e) => {
            log::error!("connector: database: {e:?}");
            return Err("TuraOffice is unavailable. Try again later.".into());
        }
    };
    let result = save_locked(app, c, &d, &token, &bytes).await;
    let _ = app.store.release_lock(&d.id, c.user.id, &token).await;
    result
}

async fn save_locked<S: Store>(app: &App<S>, c: &Caller, d: &Document, token: &str, bytes: &[u8]) -> Result<String, String> {
    let new = store_bytes(app, &d.id, d.version.saturating_add(1), bytes).await?;
    let blob = new.blob.clone();
    let outcome = app.store.save_document(&d.id, c.user.id, d.version, token, new, app.lock_ttl).await;
    if !matches!(outcome, Ok(Saved::Done(_))) {
        app.blobs.remove(&d.id, &blob).await;
    }
    match outcome {
        Ok(Saved::Done(v)) => {
            log::info!("document {} version {v} saved by account {} through the Claude connector", d.id, c.user.id);
            Ok(format!(
                "Saved version {v} of \"{}\" (id {}). Version {} and earlier stay in its history. Open it at {}{}",
                d.name,
                d.id,
                d.version,
                c.base,
                documents::link_path(&d.id)
            ))
        }
        Ok(Saved::Conflict) => Err("The document changed meanwhile. Read it again first.".into()),
        Ok(Saved::Locked | Saved::NoLock) => Err("Someone opened the document for editing just now. Try again later.".into()),
        Ok(Saved::NoVersion | Saved::Gone) => Err("The document is gone.".into()),
        Err(e) => {
            log::error!("connector: database: {e:?}");
            Err("TuraOffice is unavailable. Try again later.".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passages_around_matches() {
        let text = format!("{} Primary endpoint met. {} primary ENDPOINT again.", "a ".repeat(100), "b ".repeat(100));
        let (n, p) = passages(&text, "primary endpoint", 1);
        assert_eq!(n, 2);
        assert_eq!(p.len(), 1);
        assert!(p[0].contains("Primary endpoint met.") && p[0].starts_with('…'));
        assert_eq!(passages("Ünïcödé text", "text", 3).0, 1);
        assert_eq!(cap("abcdef".into(), 3), "abc\n[cut at 3 characters]");
    }

    #[test]
    fn write_tools_only_with_the_write_scope() {
        let names = |w| list(w).iter().map(|t| t["name"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>();
        assert_eq!(names(false), ["list_documents", "read_document", "search_documents"]);
        assert_eq!(names(true).len(), 5);
        assert!(list(true).iter().all(|t| t["inputSchema"]["type"] == "object" && t["description"].as_str().is_some()));
    }
}
