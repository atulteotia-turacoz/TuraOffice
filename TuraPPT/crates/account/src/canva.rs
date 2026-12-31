//! Canva through the TuraOffice server (`/v1/canva`, see `../../docs/canva.md`): whether it can be
//! used, consent to its notice, connecting and disconnecting the person's own Canva account, their
//! designs and thumbnails, creating a design, sending a file to Canva (an import job) and getting a
//! design back (an export job). The server holds the Canva integration's secret and the person's
//! Canva tokens; nothing here ever sees either. Requests travel over the documents API's
//! [`Transport`]s, so the desktop app and the in-memory fake ([`crate::fake_canva`]) reach it the
//! same way. Nothing here keeps state.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Error;
use crate::docs::{Method, Request, Transport, query_escape};

/// The MIME type of a .pptx file.
pub const PPTX: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation";
/// The MIME type of a .docx file.
pub const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
/// The MIME type of a PDF file.
pub const PDF: &str = "application/pdf";

/// Why a Canva request failed. The messages are English keys the UI translates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CanvaError {
    /// The connection, the session or the server itself.
    Account(Error),
    /// The server refused: its `code` (`consent_required`, `not_connected`, `canva_disabled`,
    /// `canva_not_configured`, `canva_rate_limited`, `canva_error`, …) and message.
    Refused { code: String, message: String },
    /// A Canva job ended without a result: Canva's code and message.
    JobFailed { code: String, message: String },
    /// The input is not acceptable before anything is sent.
    Invalid(String),
}

impl std::fmt::Display for CanvaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CanvaError::Account(Error::Unreachable(_)) => f.write_str("Can't reach the TuraOffice server. Check your connection and try again."),
            CanvaError::Account(Error::Timeout) => f.write_str("The TuraOffice server didn't answer in time. Try again later."),
            CanvaError::Account(Error::NotSignedIn) => f.write_str("Sign in to TuraOffice to use Canva."),
            CanvaError::Account(e) => e.fmt(f),
            CanvaError::Refused { message, .. } | CanvaError::Invalid(message) => f.write_str(message),
            CanvaError::JobFailed { code, message } if message.is_empty() => write!(f, "Canva couldn't finish ({code})."),
            CanvaError::JobFailed { message, .. } => write!(f, "Canva couldn't finish: {message}"),
        }
    }
}

impl std::error::Error for CanvaError {}

impl CanvaError {
    /// A short name for automation and the UI: the server's code, or `offline`, `signedOut`,
    /// `server`, `jobFailed`, `invalid`.
    pub fn code(&self) -> &str {
        match self {
            CanvaError::Account(Error::Unreachable(_) | Error::Timeout) => "offline",
            CanvaError::Account(Error::NotSignedIn) => "signedOut",
            CanvaError::Account(_) => "server",
            CanvaError::Refused { code, .. } => code,
            CanvaError::JobFailed { .. } => "jobFailed",
            CanvaError::Invalid(_) => "invalid",
        }
    }
}

/// What `GET /v1/canva` answers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    pub available: bool,
    /// Why not: `not_configured`, `organisation`, `account` or `no_apps`.
    pub reason: Option<String>,
    pub message: Option<String>,
    pub connected: bool,
    pub connected_at: Option<i64>,
    pub consent: Consent,
    pub notice_version: i32,
    pub notice: String,
    pub max_upload_bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Consent {
    pub given: bool,
    pub version: Option<i32>,
}

/// A thumbnail's size; the picture itself comes from [`Canva::thumbnail`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
}

/// One of the person's Canva designs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Design {
    pub id: String,
    pub title: String,
    pub page_count: Option<u32>,
    pub updated_at: Option<i64>,
    /// Opens the design in Canva's editor (for the person who asked; Canva keeps it 30 days).
    pub edit_url: Option<String>,
    pub view_url: Option<String>,
    pub thumbnail: Option<Thumbnail>,
}

/// A page of designs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Designs {
    pub designs: Vec<Design>,
    /// More designs follow: pass it back for the next page.
    pub continuation: Option<String>,
}

/// An import or export job's state.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    pub id: String,
    /// `in_progress`, `success` or `failed`.
    pub status: String,
    /// An import's designs.
    pub designs: Vec<Design>,
    /// An export's files, as many as `count`.
    pub count: usize,
    pub error: Option<JobError>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct JobError {
    pub code: String,
    pub message: String,
}

impl Job {
    pub fn done(&self) -> bool {
        self.status != "in_progress"
    }

    /// The job's failure as an error, when it failed.
    pub fn failure(&self) -> Option<CanvaError> {
        (self.status == "failed").then(|| {
            let e = self.error.clone().unwrap_or_default();
            CanvaError::JobFailed { code: e.code, message: e.message }
        })
    }
}

fn unexpected() -> CanvaError {
    CanvaError::Account(Error::Server("The TuraOffice server answered something unexpected.".into()))
}

/// The error an answer means, or `None` for a success.
pub fn error_of(status: u16, v: &Value) -> Option<CanvaError> {
    if (200..300).contains(&status) {
        return None;
    }
    let code = v.get("code").and_then(Value::as_str).unwrap_or_default().to_string();
    let message = v.get("message").and_then(Value::as_str).or_else(|| v.get("error").and_then(Value::as_str)).unwrap_or_default().to_string();
    Some(match status {
        401 => CanvaError::Account(Error::NotSignedIn),
        403 if code == "no_app_access" => CanvaError::Account(Error::NoAppAccess),
        500..=599 if code.is_empty() => CanvaError::Account(Error::Server(if message.is_empty() {
            format!("The TuraOffice server answered with status {status}.")
        } else {
            message
        })),
        _ => CanvaError::Refused {
            code: if code.is_empty() { format!("http_{status}") } else { code },
            message: if message.is_empty() { "The TuraOffice server refused the Canva request.".into() } else { message },
        },
    })
}

/// Canva's ids (designs, jobs) as the server checks them.
fn check_id(id: &str) -> Result<(), CanvaError> {
    let ok = !id.is_empty() && id.len() <= 200 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok { Ok(()) } else { Err(CanvaError::Invalid("That isn't a Canva design.".into())) }
}

/// The Canva API of the TuraOffice server over a [`Transport`].
#[derive(Clone)]
pub struct Canva {
    transport: Arc<dyn Transport>,
}

impl Canva {
    pub fn new(transport: Arc<dyn Transport>) -> Canva {
        Canva { transport }
    }

    async fn value(&self, request: Request) -> Result<Value, CanvaError> {
        let r = self.transport.send(request).await.map_err(CanvaError::Account)?;
        let v = r.value();
        match error_of(r.status, &v) {
            None => Ok(v),
            Some(e) => Err(e),
        }
    }

    async fn bytes(&self, path: String) -> Result<Vec<u8>, CanvaError> {
        let mut request = Request::new(Method::Get, path);
        request.large = true;
        let r = self.transport.send(request).await.map_err(CanvaError::Account)?;
        match error_of(r.status, &r.value()) {
            None if !r.body.is_empty() => Ok(r.body),
            None => Err(unexpected()),
            Some(e) => Err(e),
        }
    }

    fn parse<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, CanvaError> {
        serde_json::from_value(v).map_err(|_| unexpected())
    }

    pub async fn status(&self) -> Result<Status, CanvaError> {
        Self::parse(self.value(Request::new(Method::Get, "/v1/canva")).await?)
    }

    /// Agrees to notice `version` (`Some`), or withdraws (which also disconnects).
    pub async fn consent(&self, version: Option<i32>) -> Result<Status, CanvaError> {
        let body = match version {
            Some(v) => json!({"accept": true, "version": v}),
            None => json!({"accept": false}),
        };
        Self::parse(self.value(Request::new(Method::Post, "/v1/canva/consent").json(&body)).await?)
    }

    /// The address of Canva's sign-in, to open in the browser.
    pub async fn connect(&self) -> Result<String, CanvaError> {
        let v = self.value(Request::new(Method::Post, "/v1/canva/connect").json(&json!({}))).await?;
        v["url"].as_str().filter(|u| u.starts_with("https://") || u.starts_with("http://")).map(str::to_string).ok_or_else(unexpected)
    }

    pub async fn disconnect(&self) -> Result<Status, CanvaError> {
        Self::parse(self.value(Request::new(Method::Post, "/v1/canva/disconnect").json(&json!({}))).await?)
    }

    /// The person's designs (matching `query` when it isn't empty), from `continuation`.
    pub async fn designs(&self, query: &str, continuation: Option<&str>) -> Result<Designs, CanvaError> {
        let mut path = String::from("/v1/canva/designs?limit=30");
        let query = query.trim();
        if !query.is_empty() {
            path.push_str(&format!("&query={}", query_escape(query)));
        } else {
            path.push_str("&sort_by=modified_descending");
        }
        if let Some(c) = continuation.filter(|c| !c.is_empty()) {
            path.push_str(&format!("&continuation={}", query_escape(c)));
        }
        Self::parse(self.value(Request::new(Method::Get, path)).await?)
    }

    pub async fn design(&self, id: &str) -> Result<Design, CanvaError> {
        check_id(id)?;
        let v = self.value(Request::new(Method::Get, format!("/v1/canva/designs/{id}"))).await?;
        Self::parse(v["design"].clone())
    }

    /// Design `id`'s thumbnail picture.
    pub async fn thumbnail(&self, id: &str) -> Result<Vec<u8>, CanvaError> {
        check_id(id)?;
        self.bytes(format!("/v1/canva/designs/{id}/thumbnail")).await
    }

    /// A new empty design of `width` × `height` pixels.
    pub async fn create(&self, title: &str, width: u32, height: u32) -> Result<Design, CanvaError> {
        let v = self.value(Request::new(Method::Post, "/v1/canva/designs").json(&json!({"title": title, "width": width, "height": height}))).await?;
        Self::parse(v["design"].clone())
    }

    /// Sends a file (`mime`: [`PPTX`], [`DOCX`] or [`PDF`]) to Canva to become a design.
    pub async fn import(&self, title: &str, mime: &str, bytes: Vec<u8>) -> Result<Job, CanvaError> {
        if bytes.is_empty() {
            return Err(CanvaError::Invalid("There is nothing to send.".into()));
        }
        let mut request = Request::new(Method::Post, format!("/v1/canva/imports?title={}", query_escape(title.trim()))).bytes(bytes);
        request.headers.retain(|(k, _)| *k != "Content-Type");
        let v = self.value(request.header("Content-Type", mime)).await?;
        Self::parse(v["job"].clone())
    }

    pub async fn import_job(&self, id: &str) -> Result<Job, CanvaError> {
        check_id(id)?;
        let v = self.value(Request::new(Method::Get, format!("/v1/canva/imports/{id}"))).await?;
        Self::parse(v["job"].clone())
    }

    /// Starts exporting design `id` as `format` (`pptx`, `pdf`, `png`, `jpg`), only `pages`
    /// (from 1) when given.
    pub async fn export(&self, id: &str, format: &str, pages: &[u32]) -> Result<Job, CanvaError> {
        check_id(id)?;
        let mut body = json!({"design_id": id, "format": format});
        if !pages.is_empty() {
            body["pages"] = json!(pages);
        }
        let v = self.value(Request::new(Method::Post, "/v1/canva/exports").json(&body)).await?;
        Self::parse(v["job"].clone())
    }

    pub async fn export_job(&self, id: &str) -> Result<Job, CanvaError> {
        check_id(id)?;
        let v = self.value(Request::new(Method::Get, format!("/v1/canva/exports/{id}"))).await?;
        Self::parse(v["job"].clone())
    }

    /// File `n` (from 0) of finished export `id`.
    pub async fn export_file(&self, id: &str, n: usize) -> Result<Vec<u8>, CanvaError> {
        check_id(id)?;
        self.bytes(format!("/v1/canva/exports/{id}/files/{n}")).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_become_errors_with_the_servers_code() {
        assert_eq!(error_of(200, &json!({})), None);
        assert_eq!(error_of(401, &json!({})), Some(CanvaError::Account(Error::NotSignedIn)));
        let e = error_of(428, &json!({"error": "consent_required", "code": "consent_required", "message": "Read the notice."})).unwrap();
        assert_eq!((e.code(), e.to_string().as_str()), ("consent_required", "Read the notice."));
        assert_eq!(error_of(412, &json!({"code": "not_connected", "message": "Connect."})).unwrap().code(), "not_connected");
        assert_eq!(error_of(502, &json!({"code": "canva_error", "message": "Canva refused."})).unwrap().code(), "canva_error");
        assert_eq!(error_of(503, &json!({})).unwrap().code(), "server");
        let failed = Job {
            id: "e".into(),
            status: "failed".into(),
            error: Some(JobError { code: "license_required".into(), message: String::new() }),
            ..Job::default()
        };
        assert_eq!(failed.failure().unwrap().to_string(), "Canva couldn't finish (license_required).");
        assert!(Job { status: "in_progress".into(), ..Job::default() }.failure().is_none());
    }

    #[test]
    fn the_whole_path_against_the_fake() {
        use crate::docs::block_on;
        use crate::fake_canva::{FakeCanva, PIXEL_PNG};
        let fake = FakeCanva::new();
        let c = Canva::new(Arc::new(fake.clone()));
        let st = block_on(c.status()).unwrap();
        assert!(st.available && !st.connected && !st.consent.given);
        assert_eq!(block_on(c.connect()).unwrap_err().code(), "consent_required");
        assert!(block_on(c.consent(Some(st.notice_version))).unwrap().consent.given);
        assert!(block_on(c.connect()).unwrap().starts_with("https://www.canva.com/"));
        assert_eq!(block_on(c.designs("", None)).unwrap_err().code(), "not_connected");
        fake.finish_connect();
        fake.add_design("DAF1", "Poster", &[("png", vec![PIXEL_PNG.to_vec()])]);
        assert_eq!(block_on(c.designs("post", None)).unwrap().designs[0].id, "DAF1");
        assert_eq!(block_on(c.thumbnail("DAF1")).unwrap(), PIXEL_PNG);
        let job = block_on(c.import("Deck", PPTX, b"PK\x03\x04".to_vec())).unwrap();
        let done = block_on(c.import_job(&job.id)).unwrap();
        assert!(done.done() && done.designs.len() == 1);
        assert_eq!(fake.imported()[0].mime, PPTX);
        let job = block_on(c.export("DAF1", "png", &[1])).unwrap();
        assert_eq!(block_on(c.export_job(&job.id)).unwrap().count, 1);
        assert_eq!(block_on(c.export_file(&job.id, 0)).unwrap(), PIXEL_PNG);
        let failed = block_on(c.export("DAF1", "pptx", &[])).unwrap();
        assert_eq!(block_on(c.export_job(&failed.id)).unwrap().failure().unwrap().code(), "jobFailed");
        assert!(!block_on(c.disconnect()).unwrap().connected);
    }

    #[test]
    fn ids_are_checked_before_sending() {
        assert!(check_id("DAF-1_x").is_ok());
        assert!(check_id("../etc").is_err());
        assert!(check_id("").is_err());
    }
}
