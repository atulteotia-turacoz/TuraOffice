//! The browser versions of the apps: `/app/<app id>/` serves the static web build in
//! `<web folder>/<app id>/` (its `index.html` for the folder), only to a signed-in browser whose
//! account may use that app. Signed out, it sends the browser to the sign-in page, which brings it
//! back to the app afterwards.
//!
//! The web builds use relative URLs, so they work under this prefix. File names are checked one
//! segment at a time (no `..`, no hidden files, no backslashes) and the file found must still be
//! inside the app's folder after symbolic links are followed. `index.html` is sent with
//! `Cache-Control: no-cache`; `.js`, `.wasm` and `.css` files whose names carry a content hash (as
//! trunk writes them) are cached for a year.

use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use crate::site::{self, Visitor};
use crate::store::{APPS, Store};
use crate::{App, app_name};

/// Apps that are announced but not built yet: their card says "Coming soon".
pub const COMING_SOON: &[&str] = &["turaexcel"];

/// Whether `id` is an app that has no release yet.
pub fn coming_soon(id: &str) -> bool {
    COMING_SOON.contains(&id)
}

/// The app id in a URL, if it is one of [`APPS`] (exactly, in lowercase).
fn known_app(id: &str) -> Option<&'static str> {
    APPS.iter().map(|(a, _)| *a).find(|a| *a == id)
}

/// The path of the app's start page, `/app/<id>/`.
pub fn app_path(id: &str) -> String {
    format!("/app/{id}/")
}

/// The segments of a path inside an app's folder, or `None` when one of them could leave the
/// folder or name a hidden file. An empty path, or one ending in `/`, names a folder.
pub fn safe_segments(rest: &str) -> Option<Vec<&str>> {
    if rest.len() > 1024 {
        return None;
    }
    let trimmed = rest.strip_suffix('/').unwrap_or(rest);
    if trimmed.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for seg in trimmed.split('/') {
        let ok = !seg.is_empty() && !seg.starts_with('.') && !seg.contains(['\\', ':']) && !seg.chars().any(char::is_control) && seg.len() <= 255;
        if !ok {
            return None;
        }
        out.push(seg);
    }
    Some(out)
}

/// The `Content-Type` for a file name.
pub fn mime_for(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "txt" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// Whether a file name carries a content hash, as trunk writes them: `name-<hex>.js`,
/// `name-<hex>_bg.wasm` (8 or more hex digits).
pub fn hashed_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("");
    let stem = stem.strip_suffix("_bg").unwrap_or(stem);
    stem.rsplit_once('-').is_some_and(|(_, h)| h.len() >= 8 && h.chars().all(|c| c.is_ascii_hexdigit()))
}

/// The `Cache-Control` for a file of a browser version.
pub fn cache_control(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".html") || lower.ends_with(".htm") {
        "no-cache"
    } else if [".js", ".mjs", ".wasm", ".css"].iter().any(|e| lower.ends_with(e)) {
        if hashed_name(&lower) { "public, max-age=31536000, immutable" } else { "no-cache" }
    } else {
        "public, max-age=3600"
    }
}

/// `s` with everything but unreserved characters and `/` percent-encoded (for a `Location`).
fn encode_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A page of the website for the visitor (or nobody).
fn page(status: StatusCode, title: &str, v: Option<&Visitor>, body: &str) -> Response {
    site::html(status, site::page(title, v.map(|v| (&v.user, v.csrf.as_str())), body))
}

fn not_found_page(v: Option<&Visitor>) -> Response {
    page(
        StatusCode::NOT_FOUND,
        "Not found",
        v,
        "<section class=\"narrow\"><h1>Not found</h1><p>There is nothing at this address. <a href=\"/\">Go to the start page</a>.</p></section>",
    )
}

/// The page for an app whose browser version is not on the server.
fn not_published(id: &str, v: &Visitor) -> Response {
    let text = if coming_soon(id) {
        format!("{} is coming soon. It isn't available yet, in the browser or as an installer.", app_name(id))
    } else {
        format!(
            "The browser version of {} is not published on this server yet. Ask an administrator, or use the installer from the start page.",
            app_name(id)
        )
    };
    page(
        StatusCode::NOT_FOUND,
        "Not published yet",
        Some(v),
        &format!(
            "<section class=\"narrow\"><h1>{} is not published yet</h1><p>{}</p><p><a href=\"/\">Back to the start page</a></p></section>",
            app_name(id),
            site::esc(&text)
        ),
    )
}

/// `/app/<id>`: the app's folder, with the slash its relative URLs need.
async fn app_root_redirect(Path(id): Path<String>) -> Response {
    match known_app(&id) {
        Some(id) => site::redirect(&app_path(id)),
        None => not_found_page(None),
    }
}

async fn app_index<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    serve(&app, &headers, &id, "").await
}

async fn app_file<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path((id, rest)): Path<(String, String)>) -> Response {
    serve(&app, &headers, &id, &rest).await
}

async fn serve<S: Store>(app: &App<S>, headers: &HeaderMap, id: &str, rest: &str) -> Response {
    let Some(id) = known_app(id) else {
        return not_found_page(None);
    };
    let v = match site::visitor(app, headers).await {
        Ok(Some(v)) => v,
        // Back to the app's start page after signing in (the id is one of ours: no open redirect).
        Ok(None) => return site::redirect(&format!("/signin?next={}", app_path(id))),
        Err(r) => return *r,
    };
    if !v.user.may_use(id) {
        let body = format!(
            "<section class=\"narrow\"><h1>No access</h1><p>Your account can't use {}. Ask an administrator for access.</p><p><a href=\"/\">Back to the start page</a></p></section>",
            app_name(id)
        );
        return page(StatusCode::FORBIDDEN, "No access", Some(&v), &body);
    }
    let Some(segments) = safe_segments(rest) else {
        return not_found_page(Some(&v));
    };
    let Some(web) = app.web.as_deref() else {
        return not_published(id, &v);
    };
    let Ok(root) = tokio::fs::canonicalize(web.join(id)).await else {
        return not_published(id, &v);
    };
    if !tokio::fs::try_exists(root.join("index.html")).await.unwrap_or(false) {
        return not_published(id, &v);
    }
    let mut wanted: PathBuf = root.clone();
    for s in &segments {
        wanted.push(s);
    }
    let Some(file) = inside(&root, &wanted).await else {
        return not_found_page(Some(&v));
    };
    let file = match tokio::fs::metadata(&file).await {
        Ok(m) if m.is_dir() => {
            if !rest.is_empty() && !rest.ends_with('/') {
                return site::redirect(&encode_path(&format!("/app/{id}/{rest}/")));
            }
            match inside(&root, &file.join("index.html")).await {
                Some(f) => f,
                None => return not_found_page(Some(&v)),
            }
        }
        Ok(m) if m.is_file() => file,
        _ => return not_found_page(Some(&v)),
    };
    if segments.is_empty() || segments == ["index.html"] {
        return send_app_page(&file, &v).await.unwrap_or_else(|| not_found_page(Some(&v)));
    }
    send_file(&file).await.unwrap_or_else(|| not_found_page(Some(&v)))
}

/// The app's start page with who is signed in, for the app's title bar: `tura-user-name`,
/// `tura-user-email` and `tura-csrf` (the token the Sign out form needs) as `<meta>` elements.
fn with_signed_in(page: &str, name: &str, email: &str, csrf: &str) -> String {
    let metas = format!(
        "<meta name=\"tura-user-name\" content=\"{}\"><meta name=\"tura-user-email\" content=\"{}\"><meta name=\"tura-csrf\" content=\"{}\">",
        site::esc(name),
        site::esc(email),
        site::esc(csrf)
    );
    let at = page.find("</head>").or_else(|| page.find("<title")).unwrap_or(0);
    format!("{}{metas}{}", &page[..at], &page[at..])
}

/// Sends the app's start page, never cached, with [`with_signed_in`]'s elements.
async fn send_app_page(path: &FsPath, v: &site::Visitor) -> Option<Response> {
    let page = tokio::fs::read_to_string(path).await.ok()?;
    let mut r = with_signed_in(&page, &v.user.display_name, &v.user.email, &v.csrf).into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("referrer-policy", HeaderValue::from_static("same-origin"));
    Some(r)
}

/// `path` with its links followed, if it exists and is still inside `root`.
async fn inside(root: &FsPath, path: &FsPath) -> Option<PathBuf> {
    let real = tokio::fs::canonicalize(path).await.ok()?;
    real.starts_with(root).then_some(real)
}

async fn send_file(path: &FsPath) -> Option<Response> {
    let file = tokio::fs::File::open(path).await.ok()?;
    let meta = file.metadata().await.ok()?;
    if !meta.is_file() {
        return None;
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let mut r = Body::from_stream(tokio_util::io::ReaderStream::new(file)).into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime_for(name)));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache_control(name)));
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(meta.len()));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("referrer-policy", HeaderValue::from_static("same-origin"));
    Some(r)
}

/// The routes of the browser versions.
pub fn routes<S: Store>() -> Router<Arc<App<S>>> {
    Router::new()
        .route("/app", get(|| async { site::redirect("/") }))
        .route("/app/", get(|| async { site::redirect("/") }))
        .route("/app/{id}", get(app_root_redirect))
        .route("/app/{id}/", get(app_index::<S>))
        .route("/app/{id}/{*rest}", get(app_file::<S>))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside_the_app_folder() {
        assert_eq!(safe_segments(""), Some(vec![]));
        assert_eq!(safe_segments("index.html"), Some(vec!["index.html"]));
        assert_eq!(safe_segments("snippets/a-1/x.js"), Some(vec!["snippets", "a-1", "x.js"]));
        assert_eq!(safe_segments("assets/"), Some(vec!["assets"]));
        for bad in ["../x", "a/../../x", "..", ".env", "a/.git/config", "a\\..\\b", "a//b", "/etc/passwd", "c:x", "a\nb", "a\0b"] {
            assert_eq!(safe_segments(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn types_and_caching_suit_a_wasm_app() {
        assert_eq!(mime_for("app_bg.wasm"), "application/wasm");
        assert_eq!(mime_for("app.js"), "text/javascript; charset=utf-8");
        assert_eq!(mime_for("index.html"), "text/html; charset=utf-8");
        assert_eq!(mime_for("x.unknown"), "application/octet-stream");
        assert_eq!(cache_control("index.html"), "no-cache");
        assert_eq!(cache_control("wordcraft-web-ea4c1fc0d6d7b3ff.js"), "public, max-age=31536000, immutable");
        assert_eq!(cache_control("turappt-web-0123abcd_bg.wasm"), "public, max-age=31536000, immutable");
        assert_eq!(cache_control("app.js"), "no-cache");
        assert_eq!(cache_control("turappt-web.wasm"), "no-cache");
        assert_eq!(cache_control("logo.png"), "public, max-age=3600");
    }

    #[test]
    fn only_known_apps_have_a_folder() {
        assert_eq!(known_app("turappt"), Some("turappt"));
        assert_eq!(known_app("turaexcel"), Some("turaexcel"));
        for bad in ["TuraPPT", "excel", "..", ""] {
            assert_eq!(known_app(bad), None, "{bad:?}");
        }
        assert!(coming_soon("turaexcel") && !coming_soon("turaword"));
    }

    #[test]
    fn the_start_page_names_who_is_signed_in_escaped_in_its_head() {
        let page = with_signed_in("<html><head><title>T</title></head><body></body></html>", "Ada \"<b>\" & Co", "ada@example.com", "c1");
        let head_end = page.find("</head>").unwrap();
        let meta = page.find("<meta name=\"tura-user-name\" content=\"Ada &quot;&lt;b&gt;&quot; &amp; Co\">").unwrap();
        assert!(meta < head_end && page.find("<title>").unwrap() < meta, "{page}");
        assert!(page.contains("<meta name=\"tura-csrf\" content=\"c1\">") && !page.contains("<b>"));
    }

    #[test]
    fn redirects_encode_the_path() {
        assert_eq!(encode_path("/app/turaword/a b/"), "/app/turaword/a%20b/");
        assert_eq!(encode_path("/app/x/?#"), "/app/x/%3F%23");
    }
}
