//! The organisation's template library on the TuraOffice server (`/v1/templates`, see
//! `../../docs/templates.md`): listing TuraPPT's templates, downloading a template and its
//! thumbnail, and (template managers) publishing one. Requests travel over the documents API's
//! [`Transport`]s with the same authentication, so the desktop app, the browser version and the
//! in-memory fake ([`crate::fake_templates`]) reach it the same way. Nothing here keeps state.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::docs::{DocError, Method, Request, Transport, error_of, query_escape};
use crate::{APP, Error};

/// Longest template name the server takes, in characters.
pub const MAX_NAME: usize = 200;
/// Longest client name.
pub const MAX_CLIENT: usize = 100;
/// Longest category.
pub const MAX_CATEGORY: usize = 60;
/// Longest description.
pub const MAX_DESCRIPTION: usize = 1000;
/// Largest thumbnail the server takes, in bytes.
pub const MAX_THUMBNAIL: usize = 2 << 20;

/// One template in the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Template {
    pub id: String,
    pub app: String,
    pub name: String,
    /// The client it is for ("" when none).
    pub client: String,
    pub category: String,
    pub description: String,
    pub file_name: String,
    /// `template` (.potx/.potm) or `document` (.pptx/.pptm).
    pub kind: String,
    pub macro_enabled: bool,
    pub version: u64,
    pub size: u64,
    /// The file's SHA-256 (hex): with the id, the offline cache's key.
    pub sha256: String,
    pub thumbnail_sha256: Option<String>,
    /// `org` or `people`.
    pub visibility: String,
    pub created_at: i64,
    pub updated_at: i64,
}

/// What the library holds for the caller.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub templates: Vec<Template>,
    /// The clients of the visible templates, for a filter.
    pub clients: Vec<String>,
    /// The caller may publish, edit and delete templates.
    pub can_manage: bool,
    pub allow_macros: bool,
    /// The largest file the server takes, in MB.
    pub max_mb: u64,
}

/// What a template is published as.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Publish {
    pub name: String,
    pub client: String,
    pub category: String,
    pub description: String,
    /// The file's name, with its extension (.potx or .pptx).
    pub file_name: String,
    /// `true`: everyone in the organisation who may use TuraPPT; `false`: only `people` (emails).
    pub everyone: bool,
    pub people: Vec<String>,
}

/// A downloaded template file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Download {
    /// The copy the caller has is current (its SHA-256 matched): `304 Not Modified`.
    Unchanged,
    Bytes(Vec<u8>),
}

fn unexpected() -> DocError {
    DocError::Account(Error::Server("The TuraOffice server answered something unexpected.".into()))
}

fn failure(status: u16, v: &Value) -> DocError {
    match error_of(status, v) {
        Some(DocError::NotFound) => DocError::Rejected("The template isn't in the library any more, or you don't have access to it.".into()),
        Some(DocError::TooBig) => DocError::Rejected("The template is larger than the TuraOffice server takes.".into()),
        Some(e) => e,
        None => unexpected(),
    }
}

fn check(field: &str, value: &str, max: usize, required: bool) -> Result<(), DocError> {
    let n = value.trim().chars().count();
    if required && n == 0 {
        return Err(DocError::Invalid(format!("The template needs a {field}.")));
    }
    if n > max {
        return Err(DocError::Invalid(format!("The {field} is longer than {max} characters.")));
    }
    if value.chars().any(char::is_control) {
        return Err(DocError::Invalid(format!("The {field} holds control characters.")));
    }
    Ok(())
}

fn hex(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// Characters a template id may have: the server makes 22 URL-safe characters.
fn check_id(id: &str) -> Result<(), DocError> {
    let ok = !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok { Ok(()) } else { Err(DocError::Invalid("That isn't a template of the TuraOffice server.".into())) }
}

/// The template library API over a [`Transport`].
#[derive(Clone)]
pub struct Templates {
    transport: Arc<dyn Transport>,
}

impl Templates {
    pub fn new(transport: Arc<dyn Transport>) -> Templates {
        Templates { transport }
    }

    async fn value(&self, request: Request) -> Result<Value, DocError> {
        let r = self.transport.send(request).await.map_err(DocError::Account)?;
        let v = r.value();
        if (200..300).contains(&r.status) { Ok(v) } else { Err(failure(r.status, &v)) }
    }

    /// TuraPPT's templates the caller may see.
    pub async fn list(&self) -> Result<Library, DocError> {
        let v = self.value(Request::new(Method::Get, format!("/v1/templates?app={APP}"))).await?;
        serde_json::from_value(v).map_err(|_| unexpected())
    }

    /// Template `id`'s file; with `have` (the SHA-256 of the copy the caller keeps) the server
    /// may answer that it is unchanged.
    pub async fn file(&self, id: &str, have: Option<&str>) -> Result<Download, DocError> {
        check_id(id)?;
        let mut request = Request::new(Method::Get, format!("/v1/templates/{id}/file"));
        request.large = true;
        if let Some(sha) = have.filter(|s| hex(s)) {
            request = request.header("If-None-Match", format!("\"{sha}\""));
        }
        let r = self.transport.send(request).await.map_err(DocError::Account)?;
        match r.status {
            304 => Ok(Download::Unchanged),
            200..=299 if !r.body.is_empty() => Ok(Download::Bytes(r.body)),
            200..=299 => Err(unexpected()),
            status => Err(failure(status, &r.value())),
        }
    }

    /// Template `id`'s thumbnail (PNG), or `None` when it has none.
    pub async fn thumbnail(&self, id: &str) -> Result<Option<Vec<u8>>, DocError> {
        check_id(id)?;
        let mut request = Request::new(Method::Get, format!("/v1/templates/{id}/thumbnail"));
        request.large = true;
        let r = self.transport.send(request).await.map_err(DocError::Account)?;
        match r.status {
            404 => Ok(None),
            200..=299 if r.body.starts_with(PNG) => Ok(Some(r.body)),
            200..=299 => Err(unexpected()),
            status => Err(failure(status, &r.value())),
        }
    }

    /// Publishes `bytes` as a new TuraPPT template (template managers).
    pub async fn publish(&self, meta: &Publish, bytes: Vec<u8>) -> Result<Template, DocError> {
        check("name", &meta.name, MAX_NAME, true)?;
        check("client", &meta.client, MAX_CLIENT, false)?;
        check("category", &meta.category, MAX_CATEGORY, false)?;
        check("description", &meta.description, MAX_DESCRIPTION, false)?;
        check("file name", &meta.file_name, 220, true)?;
        if bytes.is_empty() {
            return Err(DocError::Invalid("The template is empty.".into()));
        }
        let people: Vec<&str> = meta.people.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
        if !meta.everyone && people.is_empty() {
            return Err(DocError::Invalid("Name the people who may use the template, or share it with everyone.".into()));
        }
        let mut path = format!("/v1/templates?app={APP}");
        for (key, value) in [
            ("name", meta.name.trim()),
            ("file_name", meta.file_name.trim()),
            ("client", meta.client.trim()),
            ("category", meta.category.trim()),
            ("description", meta.description.trim()),
            ("visibility", if meta.everyone { "org" } else { "people" }),
        ] {
            path.push_str(&format!("&{key}={}", query_escape(value)));
        }
        if !meta.everyone {
            path.push_str(&format!("&people={}", query_escape(&people.join(","))));
        }
        let v = self.value(Request::new(Method::Post, path).bytes(bytes)).await?;
        serde_json::from_value(v["template"].clone()).map_err(|_| unexpected())
    }

    /// Sets template `id`'s thumbnail (a PNG; template managers).
    pub async fn set_thumbnail(&self, id: &str, png: Vec<u8>) -> Result<Template, DocError> {
        check_id(id)?;
        if png.len() > MAX_THUMBNAIL || !png.starts_with(PNG) {
            return Err(DocError::Invalid("A thumbnail is a PNG picture of at most 2 MB.".into()));
        }
        let mut request = Request::new(Method::Put, format!("/v1/templates/{id}/thumbnail")).bytes(png);
        request.headers.retain(|(k, _)| *k != "Content-Type");
        let v = self.value(request.header("Content-Type", "image/png")).await?;
        serde_json::from_value(v["template"].clone()).map_err(|_| unexpected())
    }
}

/// The start of every PNG file.
pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

#[cfg(test)]
mod tests;
