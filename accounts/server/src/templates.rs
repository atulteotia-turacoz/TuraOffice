//! The organisation's template library (`docs/templates.md`): presentation, document and workbook
//! templates (and plain files to start from) that superadmins and template managers upload, which
//! everyone who may use the app lists and downloads to start new files from.
//!
//! A file is checked by its content, not its name: it must be a zip whose `[Content_Types].xml`
//! gives its main part the content type of a template or document of the app, and the extension
//! must agree. Macro-enabled types, VBA projects and ActiveX controls are refused unless a
//! superadmin allows macros. A template someone may not see is "not found" (404), so ids can't be
//! probed. Template names and contents never reach the log.

use std::io::{Cursor, Read as _};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::blobs::Blobs;
use crate::documents::{caller, content_disposition};
use crate::store::{NewTemplate, Person, Store, StoreError, StoredFile, Template, TemplateFields, TemplateSettings, TemplateVisibility, User};
use crate::{App, Early, app_name, bad_json, crypto, error, store_error};

/// The largest template accepted when nothing says otherwise, in MB.
pub const DEFAULT_MAX_TEMPLATE_MB: u64 = 100;
/// The largest thumbnail accepted, in bytes.
pub const MAX_THUMBNAIL: u64 = 2 * 1024 * 1024;
/// The longest template name, client, category and description, in characters.
pub const MAX_NAME_CHARS: usize = 200;
pub const MAX_CLIENT_CHARS: usize = 100;
pub const MAX_CATEGORY_CHARS: usize = 60;
pub const MAX_DESCRIPTION_CHARS: usize = 1000;
/// The longest file name, in characters.
pub const MAX_FILE_NAME_CHARS: usize = 220;
/// The most people one template may be for.
pub const MAX_PEOPLE: usize = 200;
/// The largest `[Content_Types].xml` read, in bytes.
const MAX_CONTENT_TYPES: u64 = 1024 * 1024;
/// The most entries a template's zip may have.
const MAX_ENTRIES: usize = 20_000;

const NOT_FOUND: &str = "There is no such template, or it isn't available to you.";
const NOT_MANAGER: &str = "Only a superadmin or a template manager can change the organisation's templates.";

/// A type of file the library keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileType {
    /// `.potx`.
    pub ext: &'static str,
    pub app: &'static str,
    /// The content type `[Content_Types].xml` gives the main part.
    pub main: &'static str,
    /// The content type the file is downloaded with.
    pub mime: &'static str,
    /// A template (new files start from it) rather than a document.
    pub template: bool,
    /// Macro-enabled.
    pub macros: bool,
}

const fn ft(ext: &'static str, app: &'static str, main: &'static str, mime: &'static str, template: bool, macros: bool) -> FileType {
    FileType { ext, app, main, mime, template, macros }
}

/// Every type the library keeps.
pub const FILE_TYPES: &[FileType] = &[
    ft(
        ".potx",
        "turappt",
        "application/vnd.openxmlformats-officedocument.presentationml.template.main+xml",
        "application/vnd.openxmlformats-officedocument.presentationml.template",
        true,
        false,
    ),
    ft(
        ".pptx",
        "turappt",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        false,
        false,
    ),
    ft(
        ".potm",
        "turappt",
        "application/vnd.ms-powerpoint.template.macroEnabled.main+xml",
        "application/vnd.ms-powerpoint.template.macroEnabled.12",
        true,
        true,
    ),
    ft(
        ".pptm",
        "turappt",
        "application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml",
        "application/vnd.ms-powerpoint.presentation.macroEnabled.12",
        false,
        true,
    ),
    ft(
        ".dotx",
        "turaword",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.template",
        true,
        false,
    ),
    ft(
        ".docx",
        "turaword",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        false,
        false,
    ),
    ft(
        ".dotm",
        "turaword",
        "application/vnd.ms-word.template.macroEnabledTemplate.main+xml",
        "application/vnd.ms-word.template.macroEnabled.12",
        true,
        true,
    ),
    ft(
        ".docm",
        "turaword",
        "application/vnd.ms-word.document.macroEnabled.main+xml",
        "application/vnd.ms-word.document.macroEnabled.12",
        false,
        true,
    ),
    ft(
        ".xltx",
        "turaexcel",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.template",
        true,
        false,
    ),
    ft(
        ".xlsx",
        "turaexcel",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        false,
        false,
    ),
    ft(
        ".xltm",
        "turaexcel",
        "application/vnd.ms-excel.template.macroEnabled.main+xml",
        "application/vnd.ms-excel.template.macroEnabled.12",
        true,
        true,
    ),
    ft(".xlsm", "turaexcel", "application/vnd.ms-excel.sheet.macroEnabled.main+xml", "application/vnd.ms-excel.sheet.macroEnabled.12", false, true),
];

/// The type with extension `ext` (`.potx`, any case).
pub fn file_type(ext: &str) -> Option<&'static FileType> {
    FILE_TYPES.iter().find(|t| t.ext.eq_ignore_ascii_case(ext))
}

/// The extensions `app` may upload (`.potx, .pptx`), macro-enabled ones only when allowed.
pub fn extensions(app: &str, allow_macros: bool) -> Vec<&'static str> {
    FILE_TYPES.iter().filter(|t| t.app == app && (allow_macros || !t.macros)).map(|t| t.ext).collect()
}

/// Why something about a template was refused, for the API, the website and the command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub status: StatusCode,
    pub message: String,
    pub code: Option<&'static str>,
}

impl Refusal {
    pub(crate) fn new(status: StatusCode, message: impl Into<String>) -> Refusal {
        Refusal { status, message: message.into(), code: None }
    }

    pub(crate) fn coded(status: StatusCode, message: impl Into<String>, code: &'static str) -> Refusal {
        Refusal { status, message: message.into(), code: Some(code) }
    }

    fn bad(message: impl Into<String>) -> Refusal {
        Refusal::new(StatusCode::BAD_REQUEST, message)
    }

    pub(crate) fn not_found() -> Refusal {
        Refusal::new(StatusCode::NOT_FOUND, NOT_FOUND)
    }

    pub(crate) fn store(e: StoreError) -> Refusal {
        let r = store_error(e);
        Refusal::new(r.status(), "The service is unavailable. Try again in a moment.")
    }

    fn internal(why: impl std::fmt::Display) -> Refusal {
        log::error!("{why}");
        Refusal::new(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong on the server.")
    }

    pub(crate) fn response(&self) -> Response {
        match self.code {
            Some(c) => (self.status, Json(json!({ "error": self.message, "code": c }))).into_response(),
            None => error(self.status, &self.message),
        }
    }
}

/// What checking a file found: its type.
pub fn check_file(app: &str, bytes: &[u8], allow_macros: bool) -> Result<&'static FileType, Refusal> {
    let bad_type = |m: &str| Refusal::coded(StatusCode::BAD_REQUEST, m, "bad_type");
    let what = match app {
        "turappt" => "a PowerPoint template or presentation (.potx, .pptx)",
        "turaword" => "a Word template or document (.dotx, .docx)",
        _ => "an Excel template or workbook (.xltx, .xlsx)",
    };
    let not_it = || bad_type(&format!("The file isn't {what}."));
    if bytes.is_empty() {
        return Err(Refusal::bad("The file is empty."));
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| not_it())?;
    if zip.len() > MAX_ENTRIES {
        return Err(not_it());
    }
    let mut active = false;
    for i in 0..zip.len() {
        let Some(Ok(name)) = zip.name_for_index(i).map(|r| r.map(|n| n.to_ascii_lowercase())) else {
            continue;
        };
        if name.ends_with("vbaproject.bin")
            || name.starts_with("ppt/activex/")
            || name.starts_with("word/activex/")
            || name.starts_with("xl/activex/")
        {
            active = true;
        }
    }
    let types = {
        let entry = zip.by_name("[Content_Types].xml").map_err(|_| not_it())?;
        let mut text = String::new();
        entry.take(MAX_CONTENT_TYPES).read_to_string(&mut text).map_err(|_| not_it())?;
        content_types(&text)
    };
    if types.iter().any(|t| t.eq_ignore_ascii_case("application/vnd.ms-office.vbaProject") || t.to_ascii_lowercase().contains("activex")) {
        active = true;
    }
    let found: Vec<&'static FileType> = FILE_TYPES.iter().filter(|f| types.iter().any(|t| t.eq_ignore_ascii_case(f.main))).collect();
    let Some(kind) = found.iter().copied().find(|f| f.app == app) else {
        return Err(match found.first() {
            Some(other) => bad_type(&format!("The file is for {}, not {}.", app_name(other.app), app_name(app))),
            None => not_it(),
        });
    };
    if (kind.macros || active) && !allow_macros {
        return Err(Refusal::coded(
            StatusCode::BAD_REQUEST,
            "Templates with macros or ActiveX controls are turned off for this organisation. Save it without macros, or ask a superadmin.",
            "macro_off",
        ));
    }
    Ok(kind)
}

/// The `ContentType` of every `Default` and `Override` in `[Content_Types].xml`.
fn content_types(xml: &str) -> Vec<String> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut out = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                let local = e.local_name();
                if local.as_ref() == "Override" || local.as_ref() == "Default" {
                    for a in e.attributes().with_checks(false).flatten() {
                        if a.key.local_name().as_ref() == "ContentType"
                            && let Ok(v) = a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        {
                            out.push(v.trim().to_string());
                        }
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

/// Whether `bytes` are a PNG picture.
pub fn is_png(bytes: &[u8]) -> bool {
    bytes.len() > 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") && &bytes[12..16] == b"IHDR"
}

fn plain_text(raw: &str, what: &str, max: usize, required: bool, lines: bool) -> Result<String, Refusal> {
    let v = raw.trim();
    if required && v.is_empty() {
        return Err(Refusal::bad(format!("Enter the template's {what}.")));
    }
    if v.chars().count() > max {
        return Err(Refusal::bad(format!("The {what} is too long ({max} characters at most).")));
    }
    if v.chars().any(|c| c.is_control() && !(lines && (c == '\n' || c == '\r' || c == '\t'))) {
        return Err(Refusal::bad(format!("The {what} can't contain control characters.")));
    }
    Ok(v.to_string())
}

/// The fields as typed, before the people's emails are looked up.
#[derive(Clone, Debug, Default)]
pub struct RawFields {
    pub name: String,
    pub client: String,
    pub category: String,
    pub description: String,
    pub visibility: String,
    pub people: Vec<String>,
}

/// Splits a list of emails on commas, semicolons, spaces and new lines.
pub fn email_list(raw: &str) -> Vec<String> {
    raw.split([',', ';', ' ', '\n', '\r', '\t']).map(str::trim).filter(|e| !e.is_empty()).map(str::to_string).collect()
}

/// Checks the fields and finds the people's accounts.
pub async fn fields<S: Store>(store: &S, raw: &RawFields) -> Result<TemplateFields, Refusal> {
    let name = plain_text(&raw.name, "name", MAX_NAME_CHARS, true, false)?;
    let client = plain_text(&raw.client, "client", MAX_CLIENT_CHARS, false, false)?;
    let category = plain_text(&raw.category, "category", MAX_CATEGORY_CHARS, false, false)?;
    let description = plain_text(&raw.description, "description", MAX_DESCRIPTION_CHARS, false, true)?;
    let visibility = match raw.visibility.trim() {
        "" => TemplateVisibility::Org,
        v => TemplateVisibility::parse(v).ok_or_else(|| Refusal::bad("The visibility must be org or people."))?,
    };
    if raw.people.len() > MAX_PEOPLE {
        return Err(Refusal::bad(format!("A template can be for {MAX_PEOPLE} people at most.")));
    }
    let mut people = Vec::new();
    for e in &raw.people {
        let email = crate::validate::email(e).map_err(|m| Refusal::bad(format!("{e}: {m}")))?;
        match store.find_account(&email).await.map_err(Refusal::store)? {
            Some(a) => {
                if !people.contains(&a.user.id) {
                    people.push(a.user.id);
                }
            }
            None => {
                return Err(Refusal::coded(StatusCode::BAD_REQUEST, format!("There is no TuraOffice account with the email {email}."), "no_account"));
            }
        }
    }
    if visibility == TemplateVisibility::People && people.is_empty() {
        return Err(Refusal::bad("Name at least one person who may use the template, or make it available to everyone."));
    }
    Ok(TemplateFields { name, client, category, description, visibility, people })
}

/// The name the file is kept under: `typed` (or the template's name) with `kind`'s extension.
/// A typed extension of another type is refused.
pub fn file_name(typed: Option<&str>, name: &str, kind: &FileType) -> Result<String, Refusal> {
    let base = typed.map(str::trim).filter(|t| !t.is_empty()).unwrap_or(name.trim());
    if base.chars().any(|c| c == '/' || c == '\\' || c.is_control()) {
        return Err(Refusal::bad("A file name can't contain /, \\ or control characters."));
    }
    let lower = base.to_ascii_lowercase();
    let typed_ext = FILE_TYPES.iter().find(|t| lower.ends_with(t.ext));
    let name = match typed_ext {
        Some(t) if t.ext == kind.ext => base.to_string(),
        Some(t) => {
            return Err(Refusal::coded(
                StatusCode::BAD_REQUEST,
                format!("The file's content is a {} file, but its name ends in {}.", kind.ext, t.ext),
                "bad_type",
            ));
        }
        None => format!("{base}{}", kind.ext),
    };
    if name.chars().count() > MAX_FILE_NAME_CHARS {
        return Err(Refusal::bad("The file name is too long."));
    }
    Ok(name)
}

/// What the library needs: the store, where files go and the size limit.
pub struct Library<'a, S: Store> {
    pub store: &'a S,
    pub blobs: &'a Blobs,
    pub max: u64,
}

impl<'a, S: Store> Library<'a, S> {
    pub fn of(app: &'a App<S>) -> Library<'a, S> {
        Library { store: &app.store, blobs: &app.templates, max: app.max_template }
    }

    async fn settings(&self) -> Result<TemplateSettings, Refusal> {
        self.store.template_settings().await.map_err(Refusal::store)
    }

    /// Stores `bytes` as a new file of template `id`, named `blob`.
    async fn put(&self, id: &str, blob: &str, bytes: &[u8]) -> Result<StoredFile, Refusal> {
        let mut up = self.blobs.begin(id).await.map_err(|e| Refusal::internal(format!("can't store a template: {e}")))?;
        if let Err(e) = up.write(bytes).await {
            self.blobs.discard(up).await;
            return Err(Refusal::internal(format!("can't store a template: {e}")));
        }
        let (size, sha256) = (i64::try_from(up.size()).unwrap_or(i64::MAX), up.sha256());
        self.blobs.keep(up, blob).await.map_err(|e| Refusal::internal(format!("can't store a template: {e}")))?;
        Ok(StoredFile { size, sha256, blob: blob.to_string() })
    }

    fn too_large(&self) -> Refusal {
        Refusal::coded(StatusCode::PAYLOAD_TOO_LARGE, format!("The template is too large: at most {} MB.", self.max / (1024 * 1024)), "too_large")
    }

    /// Adds a template of `app` with `bytes` as its file, uploaded by `by`.
    pub async fn add(&self, by: Option<i64>, app: &str, raw: &RawFields, typed_name: Option<&str>, bytes: &[u8]) -> Result<Template, Refusal> {
        if !crate::store::APPS.iter().any(|(a, _)| *a == app) {
            return Err(Refusal::bad("`app` must be turaword, turappt or turaexcel."));
        }
        if bytes.len() as u64 > self.max {
            return Err(self.too_large());
        }
        let fields = fields(self.store, raw).await?;
        let kind = check_file(app, bytes, self.settings().await?.allow_macros)?;
        let file_name = file_name(typed_name, &fields.name, kind)?;
        let id = crypto::new_document_id().map_err(Refusal::internal)?;
        let blob = Blobs::new_name(1).map_err(Refusal::internal)?;
        let file = self.put(&id, &blob, bytes).await?;
        let new = NewTemplate { id: id.clone(), app: app.to_string(), fields, file_name, file, created_by: by };
        if let Err(e) = self.store.create_template(new).await {
            let _ = self.blobs.remove_document(&id).await;
            return Err(Refusal::store(e));
        }
        log::info!("template {id} ({app}) added by {}", who(by));
        self.get(&id).await
    }

    /// The template `id`.
    pub async fn get(&self, id: &str) -> Result<Template, Refusal> {
        if !crypto::valid_document_id(id) {
            return Err(Refusal::not_found());
        }
        self.store.template(id).await.map_err(Refusal::store)?.ok_or_else(Refusal::not_found)
    }

    /// Changes a template's fields.
    pub async fn edit(&self, by: Option<i64>, id: &str, raw: &RawFields) -> Result<Template, Refusal> {
        self.get(id).await?;
        let fields = fields(self.store, raw).await?;
        if !self.store.set_template_fields(id, &fields, by).await.map_err(Refusal::store)? {
            return Err(Refusal::not_found());
        }
        log::info!("template {id} changed by {}", who(by));
        self.get(id).await
    }

    /// Replaces a template's file with `bytes` (of the same app).
    pub async fn replace(&self, by: Option<i64>, id: &str, typed_name: Option<&str>, bytes: &[u8]) -> Result<Template, Refusal> {
        let t = self.get(id).await?;
        if bytes.len() as u64 > self.max {
            return Err(self.too_large());
        }
        let kind = check_file(&t.app, bytes, self.settings().await?.allow_macros)?;
        // Without a name, the old one with the new type's extension.
        let stem = file_type(&extension(&t.file_name)).map_or(t.file_name.as_str(), |old| &t.file_name[..t.file_name.len() - old.ext.len()]);
        let file_name = file_name(typed_name.or(Some(stem)), &t.name, kind)?;
        let blob = Blobs::new_name(t.version.saturating_add(1)).map_err(Refusal::internal)?;
        let file = self.put(id, &blob, bytes).await?;
        match self.store.replace_template_file(id, &file_name, file, by).await {
            Ok(Some(before)) => {
                self.blobs.remove(id, &before.file.blob).await;
                log::info!("template {id} file replaced (version {}) by {}", before.version + 1, who(by));
                self.get(id).await
            }
            Ok(None) => {
                self.blobs.remove(id, &blob).await;
                Err(Refusal::not_found())
            }
            Err(e) => {
                self.blobs.remove(id, &blob).await;
                Err(Refusal::store(e))
            }
        }
    }

    /// Sets a template's thumbnail to the PNG `bytes`, or removes it (`None`).
    pub async fn thumbnail(&self, by: Option<i64>, id: &str, bytes: Option<&[u8]>) -> Result<Template, Refusal> {
        self.get(id).await?;
        let stored = match bytes {
            Some(b) => {
                if b.len() as u64 > MAX_THUMBNAIL {
                    return Err(Refusal::coded(StatusCode::PAYLOAD_TOO_LARGE, "The thumbnail is too large: at most 2 MB.", "too_large"));
                }
                if !is_png(b) {
                    return Err(Refusal::coded(StatusCode::BAD_REQUEST, "The thumbnail must be a PNG picture.", "bad_type"));
                }
                let blob = format!("t-{}", crypto::random_hex::<8>().map_err(Refusal::internal)?);
                Some(self.put(id, &blob, b).await?)
            }
            None => None,
        };
        let new_blob = stored.as_ref().map(|s| s.blob.clone());
        match self.store.set_template_thumbnail(id, stored, by).await {
            Ok(Some(before)) => {
                if let Some(old) = before.thumbnail {
                    self.blobs.remove(id, &old.blob).await;
                }
                self.get(id).await
            }
            other => {
                if let Some(b) = new_blob {
                    self.blobs.remove(id, &b).await;
                }
                match other {
                    Err(e) => Err(Refusal::store(e)),
                    _ => Err(Refusal::not_found()),
                }
            }
        }
    }

    /// Deletes a template and its files.
    pub async fn delete(&self, by: Option<i64>, id: &str) -> Result<(), Refusal> {
        self.get(id).await?;
        if !self.store.delete_template(id).await.map_err(Refusal::store)? {
            return Err(Refusal::not_found());
        }
        if let Err(e) = self.blobs.remove_document(id).await {
            // The hourly sweep removes it later.
            log::warn!("couldn't remove the files of template {id}: {e}");
        }
        log::info!("template {id} deleted by {}", who(by));
        Ok(())
    }
}

fn who(by: Option<i64>) -> String {
    by.map_or_else(|| "the command line".to_string(), |id| format!("account {id}"))
}

/// The extension of a file name, lowercased, with its dot (empty when none).
fn extension(name: &str) -> String {
    name.rfind('.').map(|i| name[i..].to_ascii_lowercase()).unwrap_or_default()
}

/// Whether `me` manages templates: a superadmin, or an account with the permission.
pub async fn manages<S: Store>(store: &S, me: &User) -> Result<bool, StoreError> {
    if me.is_superadmin() {
        return Ok(true);
    }
    store.is_template_manager(me.id).await
}

/// Whether `me` (a manager or not) may see template `t`: they may use its app, and it is for
/// everyone, for them, or they manage templates.
pub fn may_see(me: &User, manager: bool, t: &Template) -> bool {
    me.may_use(&t.app) && (manager || t.for_user(me.id))
}

fn person_json(p: &Person) -> Value {
    json!({ "name": p.name, "email": p.email })
}

/// A template as the API shows it; the people it is for only to managers.
pub fn template_json(t: &Template, manager: bool) -> Value {
    let kind = file_type(&extension(&t.file_name));
    let people: Vec<Value> =
        if manager { t.people.iter().map(|p| json!({ "user_id": p.id, "name": p.name, "email": p.email })).collect() } else { Vec::new() };
    json!({
        "id": t.id,
        "app": t.app,
        "name": t.name,
        "client": t.client,
        "category": t.category,
        "description": t.description,
        "file_name": t.file_name,
        "kind": if kind.is_none_or(|k| k.template) { "template" } else { "document" },
        "macro_enabled": kind.is_some_and(|k| k.macros),
        "version": t.version,
        "size": t.file.size,
        "sha256": crypto::hex(&t.file.sha256),
        "thumbnail_sha256": t.thumbnail.as_ref().map(|th| crypto::hex(&th.sha256)),
        "visibility": t.visibility.name(),
        "people": people,
        "created_by": t.created_by.as_ref().map(person_json),
        "created_at": t.created_at,
        "updated_at": t.updated_at,
        "updated_by": t.updated_by.as_ref().map(person_json),
        "file_url": format!("/v1/templates/{}/file", t.id),
        "thumbnail_url": t.thumbnail.as_ref().map(|_| format!("/v1/templates/{}/thumbnail", t.id)),
    })
}

fn early(r: Response) -> Early {
    Box::new(r)
}

/// The caller and whether they manage templates.
async fn who_asks<S: Store>(app: &App<S>, method: &Method, headers: &HeaderMap) -> Result<(User, bool), Early> {
    let me = caller(app, method, headers).await?;
    let manager = manages(&app.store, &me).await.map_err(|e| early(store_error(e)))?;
    Ok((me, manager))
}

/// The caller when they manage templates; 403 `not_manager` otherwise.
async fn manager<S: Store>(app: &App<S>, method: &Method, headers: &HeaderMap) -> Result<User, Early> {
    match who_asks(app, method, headers).await? {
        (me, true) => Ok(me),
        _ => Err(early(Refusal::coded(StatusCode::FORBIDDEN, NOT_MANAGER, "not_manager").response())),
    }
}

/// Template `id` when `me` may see it; 404 otherwise.
async fn visible<S: Store>(app: &App<S>, me: &User, manager: bool, id: &str) -> Result<Template, Early> {
    match Library::of(app).get(id).await {
        Ok(t) if may_see(me, manager, &t) => Ok(t),
        Ok(_) => Err(early(Refusal::not_found().response())),
        Err(r) => Err(early(r.response())),
    }
}

/// Reads a body of at most `max` bytes: 413 past it.
pub(crate) async fn read_body(headers: &HeaderMap, body: Body, max: u64, too_large: &str) -> Result<Vec<u8>, Refusal> {
    let refuse = || Refusal::coded(StatusCode::PAYLOAD_TOO_LARGE, too_large, "too_large");
    let declared = headers.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|n| n > max) {
        return Err(refuse());
    }
    let mut out = Vec::new();
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| Refusal::bad("The upload broke off."))?;
        if (out.len() + chunk.len()) as u64 > max {
            return Err(refuse());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

#[derive(Deserialize)]
struct ListQuery {
    #[serde(default)]
    app: Option<String>,
    #[serde(default)]
    client: Option<String>,
    #[serde(default)]
    q: Option<String>,
}

/// Whether `t` matches the search `q` (every word somewhere in its name, client, category or
/// description, ignoring case).
pub fn matches(t: &Template, q: &str) -> bool {
    let hay = format!("{} {} {} {}", t.name, t.client, t.category, t.description).to_lowercase();
    q.to_lowercase().split_whitespace().all(|w| hay.contains(w))
}

async fn list<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Query(q): Query<ListQuery>) -> Response {
    let (me, manager) = match who_asks(&app, &method, &headers).await {
        Ok(w) => w,
        Err(r) => return *r,
    };
    let filter = q.app.as_deref().map(str::trim).filter(|a| !a.is_empty());
    if let Some(a) = filter
        && !crate::store::APPS.iter().any(|(id, _)| *id == a)
    {
        return error(StatusCode::BAD_REQUEST, "`app` must be turaword, turappt or turaexcel.");
    }
    let (all, settings) = match (app.store.templates().await, app.store.template_settings().await) {
        (Ok(a), Ok(s)) => (a, s),
        (Err(e), _) | (_, Err(e)) => return store_error(e),
    };
    let seen: Vec<&Template> = all.iter().filter(|t| may_see(&me, manager, t) && filter.is_none_or(|a| a == t.app)).collect();
    let mut clients: Vec<String> = Vec::new();
    for t in &seen {
        if !t.client.is_empty() && !clients.iter().any(|c| c.eq_ignore_ascii_case(&t.client)) {
            clients.push(t.client.clone());
        }
    }
    clients.sort_by_key(|c| c.to_lowercase());
    let client = q.client.as_deref().map(str::trim).filter(|c| !c.is_empty());
    let search = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let list: Vec<Value> = seen
        .iter()
        .filter(|t| client.is_none_or(|c| t.client.eq_ignore_ascii_case(c)) && search.is_none_or(|s| matches(t, s)))
        .map(|t| template_json(t, manager))
        .collect();
    Json(json!({
        "templates": list,
        "clients": clients,
        "can_manage": manager,
        "allow_macros": settings.allow_macros,
        "max_mb": app.max_template / (1024 * 1024),
    }))
    .into_response()
}

async fn get_one<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let r = async {
        let (me, manager) = who_asks(&app, &method, &headers).await?;
        let t = visible(&app, &me, manager, &id).await?;
        Ok::<_, Early>(Json(json!({ "template": template_json(&t, manager) })).into_response())
    }
    .await;
    r.unwrap_or_else(|e| *e)
}

/// Sends one of template `t`'s files with `mime`, its SHA-256 as the ETag (304 when the client has
/// it).
async fn send<S: Store>(app: &App<S>, t: &Template, headers: &HeaderMap, f: &StoredFile, mime: &str, name: Option<&str>) -> Response {
    let etag = format!("\"{}\"", crypto::hex(&f.sha256));
    let has = headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()).is_some_and(|v| v.split(',').any(|e| e.trim() == etag));
    let mut r = if has {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let (body, len) = match app.templates.open(&t.id, &f.blob).await {
            Ok(b) => b,
            Err(e) => return crate::internal(format!("can't read a file of template {}: {e}", t.id)),
        };
        let mut r = body.into_response();
        r.headers_mut().insert(header::CONTENT_LENGTH, HeaderValue::from(len));
        if let Ok(v) = HeaderValue::from_str(mime) {
            r.headers_mut().insert(header::CONTENT_TYPE, v);
        }
        if let Some(cd) = name.and_then(|n| HeaderValue::from_str(&content_disposition(n)).ok()) {
            r.headers_mut().insert(header::CONTENT_DISPOSITION, cd);
        }
        r
    };
    let h = r.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&etag) {
        h.insert(header::ETAG, v);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("x-template-version", HeaderValue::from(t.version));
    r
}

async fn get_file<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let r = async {
        let (me, manager) = who_asks(&app, &method, &headers).await?;
        let t = visible(&app, &me, manager, &id).await?;
        let mime = file_type(&extension(&t.file_name)).map_or("application/octet-stream", |k| k.mime);
        Ok::<_, Early>(send(&app, &t, &headers, &t.file, mime, Some(&t.file_name)).await)
    }
    .await;
    r.unwrap_or_else(|e| *e)
}

async fn get_thumbnail<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let r = async {
        let (me, manager) = who_asks(&app, &method, &headers).await?;
        let t = visible(&app, &me, manager, &id).await?;
        let Some(th) = &t.thumbnail else {
            return Ok(error(StatusCode::NOT_FOUND, "This template has no thumbnail."));
        };
        Ok::<_, Early>(send(&app, &t, &headers, th, "image/png", None).await)
    }
    .await;
    r.unwrap_or_else(|e| *e)
}

#[derive(Deserialize, Default)]
struct UploadQuery {
    #[serde(default)]
    app: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    file_name: Option<String>,
    #[serde(default)]
    client: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    visibility: String,
    #[serde(default)]
    people: String,
}

fn refusal(r: Refusal) -> Early {
    early(r.response())
}

/// 403 when `me` may not use `app`.
pub(crate) fn need_app(me: &User, app: &str) -> Result<(), Refusal> {
    if crate::store::APPS.iter().any(|(a, _)| *a == app) && !me.may_use(app) {
        let m = format!("Your account can't use {}. Ask an administrator for access.", app_name(app));
        return Err(Refusal::coded(StatusCode::FORBIDDEN, m, crate::NO_APP_ACCESS_CODE));
    }
    Ok(())
}

async fn create<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Query(q): Query<UploadQuery>, body: Body) -> Response {
    let r = async {
        let me = manager(&app, &method, &headers).await?;
        need_app(&me, &q.app).map_err(refusal)?;
        let lib = Library::of(&app);
        let bytes = read_body(&headers, body, lib.max, &lib.too_large().message).await.map_err(refusal)?;
        let raw = RawFields {
            name: q.name,
            client: q.client,
            category: q.category,
            description: q.description,
            visibility: q.visibility,
            people: email_list(&q.people),
        };
        let t = lib.add(Some(me.id), &q.app, &raw, q.file_name.as_deref(), &bytes).await.map_err(refusal)?;
        Ok::<_, Early>((StatusCode::CREATED, Json(json!({ "template": template_json(&t, true) }))).into_response())
    }
    .await;
    r.unwrap_or_else(|e| *e)
}

#[derive(Deserialize)]
struct PatchReq {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    client: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    visibility: Option<String>,
    #[serde(default)]
    people: Option<Vec<String>>,
}

/// The fields of `t` as typed, with `p`'s changes.
fn patched(t: &Template, p: PatchReq) -> RawFields {
    RawFields {
        name: p.name.unwrap_or_else(|| t.name.clone()),
        client: p.client.unwrap_or_else(|| t.client.clone()),
        category: p.category.unwrap_or_else(|| t.category.clone()),
        description: p.description.unwrap_or_else(|| t.description.clone()),
        visibility: p.visibility.unwrap_or_else(|| t.visibility.name().to_string()),
        people: p.people.unwrap_or_else(|| t.people.iter().map(|x| x.email.clone()).collect()),
    }
}

async fn patch<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Result<Json<PatchReq>, JsonRejection>,
) -> Response {
    let r = async {
        let me = manager(&app, &method, &headers).await?;
        let Json(req) = body.map_err(|r| early(bad_json(r)))?;
        let t = visible(&app, &me, true, &id).await?;
        let t = Library::of(&app).edit(Some(me.id), &t.id, &patched(&t, req)).await.map_err(refusal)?;
        Ok::<_, Early>(Json(json!({ "template": template_json(&t, true) })).into_response())
    }
    .await;
    r.unwrap_or_else(|e| *e)
}

#[derive(Deserialize, Default)]
struct FileQuery {
    #[serde(default)]
    file_name: Option<String>,
}

async fn put_file<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<FileQuery>,
    body: Body,
) -> Response {
    let r = async {
        let me = manager(&app, &method, &headers).await?;
        let t = visible(&app, &me, true, &id).await?;
        let lib = Library::of(&app);
        let bytes = read_body(&headers, body, lib.max, &lib.too_large().message).await.map_err(refusal)?;
        let t = lib.replace(Some(me.id), &t.id, q.file_name.as_deref(), &bytes).await.map_err(refusal)?;
        Ok::<_, Early>(Json(json!({ "template": template_json(&t, true) })).into_response())
    }
    .await;
    r.unwrap_or_else(|e| *e)
}

async fn put_thumbnail<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>, body: Body) -> Response {
    let r = async {
        let me = manager(&app, &method, &headers).await?;
        let t = visible(&app, &me, true, &id).await?;
        let bytes = read_body(&headers, body, MAX_THUMBNAIL, "The thumbnail is too large: at most 2 MB.").await.map_err(refusal)?;
        let t = Library::of(&app).thumbnail(Some(me.id), &t.id, Some(&bytes)).await.map_err(refusal)?;
        Ok::<_, Early>(Json(json!({ "template": template_json(&t, true) })).into_response())
    }
    .await;
    r.unwrap_or_else(|e| *e)
}

async fn delete_thumbnail<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let r = async {
        let me = manager(&app, &method, &headers).await?;
        let t = visible(&app, &me, true, &id).await?;
        let t = Library::of(&app).thumbnail(Some(me.id), &t.id, None).await.map_err(refusal)?;
        Ok::<_, Early>(Json(json!({ "template": template_json(&t, true) })).into_response())
    }
    .await;
    r.unwrap_or_else(|e| *e)
}

async fn delete<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let r = async {
        let me = manager(&app, &method, &headers).await?;
        let t = visible(&app, &me, true, &id).await?;
        Library::of(&app).delete(Some(me.id), &t.id).await.map_err(refusal)?;
        Ok::<_, Early>(StatusCode::NO_CONTENT.into_response())
    }
    .await;
    r.unwrap_or_else(|e| *e)
}

async fn superadmin<S: Store>(app: &App<S>, method: &Method, headers: &HeaderMap) -> Result<User, Early> {
    let me = caller(app, method, headers).await?;
    if me.is_superadmin() { Ok(me) } else { Err(early(error(StatusCode::FORBIDDEN, "This needs a superadmin of the account server."))) }
}

async fn get_settings<S: Store>(State(app): State<Arc<App<S>>>, method: Method, headers: HeaderMap) -> Response {
    if let Err(r) = superadmin(&app, &method, &headers).await {
        return *r;
    }
    match app.store.template_settings().await {
        Ok(s) => Json(json!({ "allow_macros": s.allow_macros })).into_response(),
        Err(e) => store_error(e),
    }
}

#[derive(Deserialize)]
struct SettingsReq {
    allow_macros: bool,
}

async fn put_settings<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    body: Result<Json<SettingsReq>, JsonRejection>,
) -> Response {
    let me = match superadmin(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let Json(req) = match body {
        Ok(b) => b,
        Err(r) => return bad_json(r),
    };
    let s = TemplateSettings { allow_macros: req.allow_macros };
    match app.store.set_template_settings(s, Some(me.id)).await {
        Ok(()) => {
            log::info!("macro-enabled templates {} by account {}", if s.allow_macros { "allowed" } else { "refused" }, me.id);
            Json(json!({ "allow_macros": s.allow_macros })).into_response()
        }
        Err(e) => store_error(e),
    }
}

#[derive(Deserialize)]
struct ManagerReq {
    enabled: bool,
}

async fn set_manager<S: Store>(
    State(app): State<Arc<App<S>>>,
    method: Method,
    headers: HeaderMap,
    Path(id): Path<i64>,
    body: Result<Json<ManagerReq>, JsonRejection>,
) -> Response {
    let me = match superadmin(&app, &method, &headers).await {
        Ok(u) => u,
        Err(r) => return *r,
    };
    let Json(req) = match body {
        Ok(b) => b,
        Err(r) => return bad_json(r),
    };
    match app.store.set_template_manager(id, req.enabled).await {
        Ok(true) => {
            log::info!("account {id} template manager: {}, set by account {}", req.enabled, me.id);
            Json(json!({ "user_id": id, "template_manager": req.enabled })).into_response()
        }
        Ok(false) => error(StatusCode::NOT_FOUND, "There is no such account."),
        Err(e) => store_error(e),
    }
}

/// The template library's routes.
pub fn routes<S: Store>() -> Router<Arc<App<S>>> {
    Router::new()
        .route("/v1/templates", get(list::<S>).post(create::<S>))
        .route("/v1/templates/{id}", get(get_one::<S>).patch(patch::<S>).delete(delete::<S>))
        .route("/v1/templates/{id}/file", get(get_file::<S>).put(put_file::<S>))
        .route("/v1/templates/{id}/thumbnail", get(get_thumbnail::<S>).put(put_thumbnail::<S>).delete(delete_thumbnail::<S>))
        .route("/v1/admin/template-settings", get(get_settings::<S>).put(put_settings::<S>))
        .route("/v1/admin/users/{id}/template-manager", post(set_manager::<S>))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    /// A zip with `[Content_Types].xml` giving `main` to the main part, and `extra` entries.
    pub(crate) fn package(main: &str, extra: &[&str]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        w.start_file("[Content_Types].xml", o).unwrap();
        write!(
            w,
            "<?xml version=\"1.0\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
             <Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/main.xml\" ContentType=\"{main}\"/></Types>"
        )
        .unwrap();
        w.start_file("main.xml", o).unwrap();
        w.write_all(b"<x/>").unwrap();
        for e in extra {
            w.start_file(*e, o).unwrap();
            w.write_all(b"x").unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn files_are_checked_by_content_and_macros_are_off_unless_allowed() {
        let potx = package(FILE_TYPES[0].main, &[]);
        assert_eq!(check_file("turappt", &potx, false).unwrap().ext, ".potx");
        // A PowerPoint template isn't a Word one.
        assert_eq!(check_file("turaword", &potx, false).unwrap_err().code, Some("bad_type"));
        assert_eq!(check_file("turappt", b"not a zip", false).unwrap_err().code, Some("bad_type"));
        let dotx = package(file_type(".dotx").unwrap().main, &[]);
        assert_eq!(check_file("turaword", &dotx, false).unwrap().ext, ".dotx");
        let xltx = package(file_type(".xltx").unwrap().main, &[]);
        assert_eq!(check_file("turaexcel", &xltx, false).unwrap().ext, ".xltx");
        let potm = package(file_type(".potm").unwrap().main, &[]);
        assert_eq!(check_file("turappt", &potm, false).unwrap_err().code, Some("macro_off"));
        assert_eq!(check_file("turappt", &potm, true).unwrap().ext, ".potm");
        // A VBA project inside a file typed as a plain template is still refused.
        let sneaky = package(FILE_TYPES[0].main, &["ppt/vbaProject.bin"]);
        assert_eq!(check_file("turappt", &sneaky, false).unwrap_err().code, Some("macro_off"));
        assert!(check_file("turappt", &sneaky, true).is_ok());
    }

    #[test]
    fn file_names_take_the_contents_extension() {
        let potx = file_type(".potx").unwrap();
        assert_eq!(file_name(None, "Example Pharma", potx).unwrap(), "Example Pharma.potx");
        assert_eq!(file_name(Some("deck.POTX"), "x", potx).unwrap(), "deck.POTX");
        assert_eq!(file_name(Some("deck.pptx"), "x", potx).unwrap_err().code, Some("bad_type"));
        assert!(file_name(Some("a/b"), "x", potx).is_err());
        assert_eq!(extensions("turappt", false), [".potx", ".pptx"]);
        assert_eq!(extensions("turaword", true), [".dotx", ".docx", ".dotm", ".docm"]);
    }

    #[test]
    fn thumbnails_must_be_png() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0; 17]);
        assert!(is_png(&png));
        assert!(!is_png(b"GIF89a................................"));
        assert_eq!(email_list("a@x.com, b@y.com;c@z.com\nd@w.com"), ["a@x.com", "b@y.com", "c@z.com", "d@w.com"]);
    }
}
