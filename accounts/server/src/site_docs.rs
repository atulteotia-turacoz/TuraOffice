//! The website's pages for shared documents: `/documents` (mine and shared with me),
//! `/documents/<id>` (details, versions, people, rename, delete) and `/d/<id>`, the link people
//! send, which opens the document in the app's browser version. Plain HTML forms with the form
//! token, like the rest of the site; the rules are those of the API ([`crate::documents`]).

use std::fmt::Write as _;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::{get, post};

use crate::cli::when;
use crate::documents::{self, Refusal};
use crate::site::{self, Fields, Visitor, esc, field, html, notice, page, redirect};
use crate::store::{DocRole, Document, Store};
use crate::{App, Early, app_name, crypto};

/// Fixed messages a redirect may ask the document pages to show.
fn done_text(key: &str) -> Option<&'static str> {
    Some(match key {
        "renamed" => "The document is renamed.",
        "restored" => "The version is restored as the newest version.",
        "shared" => "The document is shared.",
        "removed" => "The person no longer has access.",
        "deleted" => "The document is deleted.",
        _ => return None,
    })
}

#[derive(serde::Deserialize, Default)]
struct DoneQuery {
    #[serde(default)]
    done: Option<String>,
}

fn not_found_page(v: Option<&Visitor>) -> Response {
    html(
        StatusCode::NOT_FOUND,
        page(
            "Not found",
            v.map(|v| (&v.user, v.csrf.as_str())),
            "<section class=\"narrow\"><h1>Not found</h1><p>There is no such document, or it isn't shared with you. <a href=\"/documents\">Your documents</a>.</p></section>",
        ),
    )
}

/// The size in words: `12 KB`, `3.4 MB`.
fn size_text(bytes: i64) -> String {
    let b = bytes.max(0) as f64;
    if b < 1024.0 * 1024.0 { format!("{:.0} KB", (b / 1024.0).ceil()) } else { format!("{:.1} MB", b / (1024.0 * 1024.0)) }
}

/// Where a document opens in the browser.
fn open_path(d: &Document) -> String {
    format!("/app/{}/?doc={}", d.app, d.id)
}

fn content_path(d: &Document) -> String {
    format!("/v1/documents/{}/content", d.id)
}

fn editing_text(d: &Document, me: i64) -> String {
    match &d.lock {
        Some(l) if l.holder.id == me => "You".to_string(),
        Some(l) => esc(&l.holder.name),
        None => "<span class=\"hint\">Nobody</span>".to_string(),
    }
}

fn row(d: &Document, me: i64, shared: bool) -> String {
    let by = d.updated_by.as_ref().map_or_else(|| "a deleted account".to_string(), |p| p.name.clone());
    let owner = if shared { format!("<td>{}</td>", esc(&d.owner.name)) } else { String::new() };
    let share = if d.role == DocRole::Owner { format!("<a href=\"/documents/{}#people\">Share</a>", d.id) } else { String::new() };
    format!(
        "<tr><td>{}<strong><a href=\"/documents/{id}\">{}</a></strong><br><span class=\"hint\">{} · {}</span></td>{owner}<td>{}<br><span class=\"hint\">by {}</span></td><td>{}</td>\
         <td class=\"actions-cell\"><a href=\"{}\">Open in the browser</a> · <a href=\"{}\">Download</a> · <a href=\"/documents/{id}#versions\">Versions</a>{}</td></tr>",
        site::mark(&d.app),
        esc(&d.name),
        app_name(&d.app),
        d.role.label(),
        esc(&when(d.updated_at)),
        esc(&by),
        editing_text(d, me),
        esc(&open_path(d)),
        esc(&content_path(d)),
        if share.is_empty() { String::new() } else { format!(" · {share}") },
        id = d.id,
    )
}

async fn list_page<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Query(q): Query<DoneQuery>) -> Response {
    let v = match site::visitor(&app, &headers).await {
        Ok(Some(v)) => v,
        Ok(None) => return redirect("/signin?next=/documents"),
        Err(r) => return *r,
    };
    let docs = match app.store.documents_of(v.user.id).await {
        Ok(d) => d,
        Err(e) => return site::unavailable(e),
    };
    let (mut mine, mut shared) = (String::new(), String::new());
    for d in docs.iter().filter(|d| v.user.may_use(&d.app)) {
        if d.role == DocRole::Owner {
            mine.push_str(&row(d, v.user.id, false));
        } else {
            shared.push_str(&row(d, v.user.id, true));
        }
    }
    if mine.is_empty() {
        mine.push_str("<tr><td colspan=\"4\" class=\"hint\">None yet. In TuraWord or TuraPPT, File › Share puts a document here.</td></tr>");
    }
    if shared.is_empty() {
        shared.push_str("<tr><td colspan=\"5\" class=\"hint\">Nothing is shared with you yet.</td></tr>");
    }
    let message = q.done.as_deref().and_then(done_text).map(|t| notice("ok", t)).unwrap_or_default();
    let head = "<th scope=\"col\">Name</th>";
    let rest = "<th scope=\"col\">Last change</th><th scope=\"col\">Editing now</th><th scope=\"col\"><span class=\"sr\">Actions</span></th>";
    let body = format!(
        "<section class=\"wrap admin\"><h1>Documents</h1>{message}\
         <p>Documents, presentations and workbooks kept on the TuraOffice server. Share one from TuraWord, TuraPPT or TuraExcel with File › Share.</p>\
         <h2>My documents</h2><div class=\"table-wrap\"><table><thead><tr>{head}{rest}</tr></thead><tbody>{mine}</tbody></table></div>\
         <h2>Shared with me</h2><div class=\"table-wrap\"><table><thead><tr>{head}<th scope=\"col\">Owner</th>{rest}</tr></thead><tbody>{shared}</tbody></table></div></section>"
    );
    html(StatusCode::OK, page("Documents", Some((&v.user, &v.csrf)), &body))
}

/// The signed-in visitor and the document `id` they may see; the answer to give otherwise.
async fn visitor_and_doc<S: Store>(app: &App<S>, headers: &HeaderMap, id: &str, back: &str) -> Result<(Visitor, Document), Early> {
    let v = match site::visitor(app, headers).await {
        Ok(Some(v)) => v,
        Ok(None) => return Err(Box::new(redirect(&format!("/signin?next={back}")))),
        Err(r) => return Err(r),
    };
    match documents::visible(app, &v.user, id).await {
        Ok(d) => Ok((v, d)),
        Err(r) if r.status() == StatusCode::NOT_FOUND => Err(Box::new(not_found_page(Some(&v)))),
        Err(r) => Err(r),
    }
}

async fn detail_body<S: Store>(app: &App<S>, v: &Visitor, d: &Document, base: &str, message: String) -> Result<String, Early> {
    let versions = app.store.document_versions(&d.id).await.map_err(|e| Box::new(site::unavailable(e)))?;
    let people = app.store.document_people(&d.id).await.map_err(|e| Box::new(site::unavailable(e)))?;
    let hidden = format!("<input type=\"hidden\" name=\"csrf\" value=\"{}\">", esc(&v.csrf));
    let id = &d.id;
    let editor = d.role.may_edit();
    let owner = d.role == DocRole::Owner;

    let mut vrows = String::new();
    for ver in &versions {
        let author = ver.author.as_ref().map_or_else(|| "a deleted account".to_string(), |p| p.name.clone());
        let restore = if editor && ver.version != d.version {
            format!(
                "<form method=\"post\" action=\"/documents/{id}/restore\" class=\"inline\">{hidden}<input type=\"hidden\" name=\"version\" value=\"{}\">\
                 <button class=\"button small\" type=\"submit\" aria-label=\"Restore version {0}\">Restore</button></form>",
                ver.version
            )
        } else if ver.version == d.version {
            "<span class=\"tag yes\">Current</span>".to_string()
        } else {
            String::new()
        };
        let _ = write!(
            vrows,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"actions-cell\"><a href=\"/v1/documents/{id}/content?version={0}\">Download</a> {restore}</td></tr>",
            ver.version,
            esc(&when(ver.created_at)),
            esc(&author),
            size_text(ver.size),
        );
    }

    let mut prows = String::new();
    for (p, role) in &people {
        let change = if owner && *role != DocRole::Owner {
            let mut opts = String::new();
            for r in [DocRole::Viewer, DocRole::Editor] {
                let _ = write!(opts, "<option value=\"{}\"{}>{}</option>", r.name(), if r == *role { " selected" } else { "" }, r.label());
            }
            format!(
                "<form method=\"post\" action=\"/documents/{id}/share\" class=\"inline\">{hidden}<input type=\"hidden\" name=\"email\" value=\"{}\">\
                 <label class=\"sr\" for=\"role{}\">Role of {0}</label><select id=\"role{1}\" name=\"role\">{opts}</select>\
                 <button class=\"button small\" type=\"submit\">Set</button></form>\
                 <form method=\"post\" action=\"/documents/{id}/people/{1}/remove\" class=\"inline\">{hidden}\
                 <button class=\"button small danger\" type=\"submit\" aria-label=\"Remove {0}\">Remove</button></form>",
                esc(&p.email),
                p.id
            )
        } else {
            role.label().to_string()
        };
        let _ = write!(
            prows,
            "<tr><td><strong>{}</strong><br><span class=\"hint\">{}</span></td><td class=\"actions-cell\">{change}</td></tr>",
            esc(&p.name),
            esc(&p.email)
        );
    }
    let add = if owner {
        format!(
            "<form method=\"post\" action=\"/documents/{id}/share\" class=\"row-form\">{hidden}\
             <label>Email <input name=\"email\" type=\"email\" required placeholder=\"name@example.com\"></label>\
             <label>Role <select name=\"role\"><option value=\"viewer\">Viewer</option><option value=\"editor\">Editor</option></select></label>\
             <button class=\"button primary\" type=\"submit\">Share</button></form>"
        )
    } else {
        String::new()
    };
    let rename = if editor {
        format!(
            "<h2>Rename</h2><form method=\"post\" action=\"/documents/{id}/rename\" class=\"row-form\">{hidden}\
             <label>Name <input name=\"name\" required maxlength=\"200\" value=\"{}\"></label>\
             <button class=\"button\" type=\"submit\">Rename</button></form>",
            esc(&d.name)
        )
    } else {
        String::new()
    };
    let delete = if owner {
        format!("<h2>Delete</h2><p><a class=\"button danger\" href=\"/documents/{id}/delete\">Delete this document…</a></p>")
    } else {
        String::new()
    };
    let link = format!("{base}{}", documents::link_path(id));
    Ok(format!(
        "<section class=\"wrap admin\"><p><a href=\"/documents\">← Documents</a></p><h1>{}{}</h1>{message}\
         <dl class=\"facts\"><dt>App</dt><dd>{}</dd><dt>Owner</dt><dd>{}</dd><dt>Your role</dt><dd>{}</dd>\
         <dt>Version</dt><dd>{} ({})</dd><dt>Last change</dt><dd>{}</dd><dt>Editing now</dt><dd>{}</dd><dt>Link</dt><dd><code>{}</code></dd></dl>\
         <p class=\"actions\"><a class=\"button primary\" href=\"{}\">Open in the browser</a><a class=\"button\" href=\"{}\">Download</a></p>\
         <h2 id=\"versions\">Versions</h2><div class=\"table-wrap\"><table><thead><tr><th scope=\"col\">#</th><th scope=\"col\">Saved</th><th scope=\"col\">By</th>\
         <th scope=\"col\">Size</th><th scope=\"col\"><span class=\"sr\">Actions</span></th></tr></thead><tbody>{vrows}</tbody></table></div>\
         <h2 id=\"people\">People</h2>{add}<div class=\"table-wrap\"><table><thead><tr><th scope=\"col\">Person</th><th scope=\"col\">Role</th></tr></thead><tbody>{prows}</tbody></table></div>\
         {rename}{delete}</section>",
        site::mark(&d.app),
        esc(&d.name),
        app_name(&d.app),
        esc(&format!("{} ({})", d.owner.name, d.owner.email)),
        d.role.label(),
        d.version,
        size_text(d.size),
        esc(&when(d.updated_at)),
        editing_text(d, v.user.id),
        esc(&link),
        esc(&open_path(d)),
        esc(&content_path(d)),
    ))
}

async fn show<S: Store>(app: &App<S>, v: &Visitor, d: &Document, base: &str, status: StatusCode, message: String) -> Response {
    match detail_body(app, v, d, base, message).await {
        Ok(body) => html(status, page(&d.name, Some((&v.user, &v.csrf)), &body)),
        Err(r) => *r,
    }
}

async fn detail_page<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<String>, Query(q): Query<DoneQuery>) -> Response {
    let (v, d) = match visitor_and_doc(&app, &headers, &id, &format!("/documents/{id}")).await {
        Ok(x) => x,
        Err(r) => return *r,
    };
    let message = q.done.as_deref().and_then(done_text).map(|t| notice("ok", t)).unwrap_or_default();
    show(&app, &v, &d, &documents::public_base(&headers), StatusCode::OK, message).await
}

/// A form post about document `id`: the visitor (from this site, with the form token) and the
/// document they may see.
async fn posted_doc<S: Store>(app: &App<S>, headers: &HeaderMap, f: &Fields, id: &str) -> Result<(Visitor, Document), Early> {
    if !crypto::valid_document_id(id) {
        return Err(Box::new(not_found_page(None)));
    }
    let v = site::posted(app, headers, f, &format!("/documents/{id}")).await?;
    match documents::visible(app, &v.user, id).await {
        Ok(d) => Ok((v, d)),
        Err(r) if r.status() == StatusCode::NOT_FOUND => Err(Box::new(not_found_page(Some(&v)))),
        Err(r) => Err(r),
    }
}

/// The document page again with the refusal's message.
async fn refused<S: Store>(app: &App<S>, v: &Visitor, d: &Document, headers: &HeaderMap, r: Refusal) -> Response {
    show(app, v, d, &documents::public_base(headers), r.status, notice("error", &r.message)).await
}

async fn rename_post<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<String>, Form(f): Form<Fields>) -> Response {
    let (v, d) = match posted_doc(&app, &headers, &f, &id).await {
        Ok(x) => x,
        Err(r) => return *r,
    };
    match documents::rename(&app, &d, field(&f, "name")).await {
        Ok(()) => redirect(&format!("/documents/{id}?done=renamed")),
        Err(r) => refused(&app, &v, &d, &headers, r).await,
    }
}

async fn restore_post<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<String>, Form(f): Form<Fields>) -> Response {
    let (v, d) = match posted_doc(&app, &headers, &f, &id).await {
        Ok(x) => x,
        Err(r) => return *r,
    };
    let Some(n) = field(&f, "version").trim().parse::<i32>().ok().filter(|n| *n >= 1) else {
        return show(&app, &v, &d, &documents::public_base(&headers), StatusCode::BAD_REQUEST, notice("error", "Choose a version to restore.")).await;
    };
    match documents::restore(&app, &v.user, &d, n).await {
        Ok(_) => redirect(&format!("/documents/{id}?done=restored#versions")),
        Err(r) => refused(&app, &v, &d, &headers, r).await,
    }
}

async fn share_post<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<String>, Form(f): Form<Fields>) -> Response {
    let (v, d) = match posted_doc(&app, &headers, &f, &id).await {
        Ok(x) => x,
        Err(r) => return *r,
    };
    match documents::share(&app, &v.user, &d, field(&f, "email"), field(&f, "role")).await {
        Ok(()) => redirect(&format!("/documents/{id}?done=shared#people")),
        Err(r) => refused(&app, &v, &d, &headers, r).await,
    }
}

async fn remove_post<S: Store>(
    State(app): State<Arc<App<S>>>,
    headers: HeaderMap,
    Path((id, user)): Path<(String, String)>,
    Form(f): Form<Fields>,
) -> Response {
    let (v, d) = match posted_doc(&app, &headers, &f, &id).await {
        Ok(x) => x,
        Err(r) => return *r,
    };
    let Ok(user_id) = user.parse::<i64>() else {
        return not_found_page(Some(&v));
    };
    match documents::unshare(&app, &v.user, &d, user_id).await {
        Ok(()) => redirect(&format!("/documents/{id}?done=removed#people")),
        Err(r) => refused(&app, &v, &d, &headers, r).await,
    }
}

async fn delete_page<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let (v, d) = match visitor_and_doc(&app, &headers, &id, &format!("/documents/{id}")).await {
        Ok(x) => x,
        Err(r) => return *r,
    };
    if d.role != DocRole::Owner {
        return show(
            &app,
            &v,
            &d,
            &documents::public_base(&headers),
            StatusCode::FORBIDDEN,
            notice("error", "Only the document's owner can delete it."),
        )
        .await;
    }
    let body = format!(
        "<section class=\"narrow\"><h1>Delete {}?</h1><p>The document, all {} of its versions and its sharing are deleted for everyone. This can't be undone.</p>\
         <form method=\"post\" action=\"/documents/{id}/delete\" class=\"stack\"><input type=\"hidden\" name=\"csrf\" value=\"{}\">\
         <label class=\"check\"><input type=\"checkbox\" name=\"confirm\" value=\"yes\" required> Yes, delete it</label>\
         <button class=\"button danger\" type=\"submit\">Delete</button></form><p><a href=\"/documents/{id}\">Cancel</a></p></section>",
        esc(&d.name),
        d.version,
        esc(&v.csrf),
    );
    html(StatusCode::OK, page("Delete", Some((&v.user, &v.csrf)), &body))
}

async fn delete_post<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<String>, Form(f): Form<Fields>) -> Response {
    let (v, d) = match posted_doc(&app, &headers, &f, &id).await {
        Ok(x) => x,
        Err(r) => return *r,
    };
    if field(&f, "confirm") != "yes" {
        return show(&app, &v, &d, &documents::public_base(&headers), StatusCode::BAD_REQUEST, notice("error", "Tick the box to confirm.")).await;
    }
    match documents::delete(&app, &v.user, &d).await {
        Ok(()) => redirect("/documents?done=deleted"),
        Err(r) => refused(&app, &v, &d, &headers, r).await,
    }
}

/// `/d/<id>`, the link people send: the app's browser version with the document, after signing
/// in; "not found" without access, like an unknown id.
async fn link<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if !crypto::valid_document_id(&id) {
        return not_found_page(None);
    }
    match visitor_and_doc(&app, &headers, &id, &documents::link_path(&id)).await {
        Ok((_, d)) => redirect(&open_path(&d)),
        Err(r) => *r,
    }
}

/// The document pages' routes.
pub fn routes<S: Store>() -> Router<Arc<App<S>>> {
    Router::new()
        .route("/documents", get(list_page::<S>))
        .route("/documents/{id}", get(detail_page::<S>))
        .route("/documents/{id}/rename", post(rename_post::<S>))
        .route("/documents/{id}/restore", post(restore_post::<S>))
        .route("/documents/{id}/share", post(share_post::<S>))
        .route("/documents/{id}/people/{user_id}/remove", post(remove_post::<S>))
        .route("/documents/{id}/delete", get(delete_page::<S>).post(delete_post::<S>))
        .route("/d/{id}", get(link::<S>))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_in_kilobytes_and_megabytes() {
        assert_eq!(size_text(1), "1 KB");
        assert_eq!(size_text(2048), "2 KB");
        assert_eq!(size_text(5 * 1024 * 1024 + 1024 * 512), "5.5 MB");
    }
}
