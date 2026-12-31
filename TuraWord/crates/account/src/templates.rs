//! The organisation's template library on the TuraOffice server (`/v1/templates`): listing the
//! templates of an app, downloading a template and its thumbnail, and (template managers)
//! publishing one. Requests travel over the documents API's [`Transport`]s, with the same
//! authentication, so the desktop app, the browser version and the in-memory fake
//! (`fake_templates`) all reach it the same way. Nothing here keeps state between calls.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde::{Deserialize, Serialize};

use crate::documents::{Body, DocError, Method, Request, Transport, failure, parse, percent_encode};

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
    /// `template` (.dotx/.dotm) or `document` (.docx/.docm).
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
    /// The clients of the visible templates of the app, for a filter.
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
    /// The file's name, with its extension (.dotx, .docx…).
    pub file_name: String,
    /// `true`: everyone in the organisation who may use the app; `false`: only the people named
    /// (`people`, emails).
    pub everyone: bool,
    pub people: Vec<String>,
}

/// A downloaded template file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Download {
    /// The file the caller already has (its SHA-256 matched): `304 Not Modified`.
    Unchanged,
    Bytes(Vec<u8>),
}

fn not_found(e: DocError) -> DocError {
    match e {
        DocError::NotFound => DocError::Rejected("The template isn't in the library any more, or you don't have access to it.".into()),
        e => e,
    }
}

fn check(field: &str, value: &str, max: usize, required: bool) -> Result<(), DocError> {
    let n = value.trim().chars().count();
    if required && n == 0 {
        return Err(DocError::Rejected(format!("The template needs a {field}.")));
    }
    if n > max {
        return Err(DocError::Rejected(format!("The {field} is longer than {max} characters.")));
    }
    if value.chars().any(char::is_control) {
        return Err(DocError::Rejected(format!("The {field} holds control characters.")));
    }
    Ok(())
}

/// The template library API, over a transport.
pub struct Client<'a> {
    transport: &'a dyn Transport,
}

impl<'a> Client<'a> {
    pub fn new(transport: &'a dyn Transport) -> Client<'a> {
        Client { transport }
    }

    fn path(id: &str) -> String {
        format!("/v1/templates/{}", percent_encode(id))
    }

    async fn json(&self, request: Request) -> Result<serde_json::Value, DocError> {
        let r = self.transport.send(request).await?;
        if (200..300).contains(&r.status) { Ok(r.value()) } else { Err(not_found(failure(&r))) }
    }

    /// The templates of `app` the caller may see, filtered by `client` (exact) and `query`.
    pub async fn list(&self, app: &str, client: Option<&str>, query: Option<&str>) -> Result<Library, DocError> {
        let mut path = format!("/v1/templates?app={}", percent_encode(app));
        for (key, value) in [("client", client), ("q", query)] {
            if let Some(v) = value.map(str::trim).filter(|v| !v.is_empty()) {
                path.push_str(&format!("&{key}={}", percent_encode(v)));
            }
        }
        parse(&self.json(Request::new(Method::Get, path)).await?)
    }

    /// Template `id`'s file; with `have` (the SHA-256 of a copy the caller keeps) the server may
    /// answer that it is unchanged.
    pub async fn file(&self, id: &str, have: Option<&str>) -> Result<Download, DocError> {
        let mut request = Request::new(Method::Get, format!("{}/file", Self::path(id)));
        request.download = true;
        if let Some(sha) = have.filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_hexdigit())) {
            request = request.header("If-None-Match", format!("\"{sha}\""));
        }
        let r = self.transport.send(request).await?;
        match r.status {
            304 => Ok(Download::Unchanged),
            200..=299 => Ok(Download::Bytes(r.body)),
            _ => Err(not_found(failure(&r))),
        }
    }

    /// Template `id`'s thumbnail (PNG), or `None` when it has none.
    pub async fn thumbnail(&self, id: &str) -> Result<Option<Vec<u8>>, DocError> {
        let mut request = Request::new(Method::Get, format!("{}/thumbnail", Self::path(id)));
        request.download = true;
        let r = self.transport.send(request).await?;
        match r.status {
            404 => Ok(None),
            200..=299 => Ok(Some(r.body)),
            _ => Err(failure(&r)),
        }
    }

    /// Publishes `bytes` as a new template of `app` (template managers).
    pub async fn publish(&self, app: &str, meta: &Publish, bytes: Vec<u8>) -> Result<Template, DocError> {
        check("name", &meta.name, MAX_NAME, true)?;
        check("client", &meta.client, MAX_CLIENT, false)?;
        check("category", &meta.category, MAX_CATEGORY, false)?;
        check("description", &meta.description, MAX_DESCRIPTION, false)?;
        check("file name", &meta.file_name, 255, true)?;
        if bytes.is_empty() {
            return Err(DocError::Rejected("The template is empty.".into()));
        }
        if !meta.everyone && meta.people.is_empty() {
            return Err(DocError::Rejected("Name the people who may use the template, or share it with everyone.".into()));
        }
        let mut path = format!("/v1/templates?app={}", percent_encode(app));
        for (key, value) in [
            ("name", meta.name.trim()),
            ("file_name", meta.file_name.trim()),
            ("client", meta.client.trim()),
            ("category", meta.category.trim()),
            ("description", meta.description.trim()),
            ("visibility", if meta.everyone { "org" } else { "people" }),
        ] {
            path.push_str(&format!("&{key}={}", percent_encode(value)));
        }
        if !meta.everyone {
            let people: Vec<&str> = meta.people.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
            path.push_str(&format!("&people={}", percent_encode(&people.join(","))));
        }
        let v = self.json(Request::new(Method::Post, path).body(Body::Bytes(bytes))).await?;
        parse(&v["template"])
    }

    /// Sets template `id`'s thumbnail (a PNG, template managers).
    pub async fn set_thumbnail(&self, id: &str, png: Vec<u8>) -> Result<Template, DocError> {
        if png.len() > MAX_THUMBNAIL || !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(DocError::Rejected("A thumbnail is a PNG picture of at most 2 MB.".into()));
        }
        let v = self.json(Request::new(Method::Put, format!("{}/thumbnail", Self::path(id))).body(Body::Bytes(png))).await?;
        parse(&v["template"])
    }
}

#[cfg(test)]
mod tests;
