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
use crate::store::{DocRole, Document, LinkScope, Store};
use crate::{App, Early, app_name, crypto};

/// Fixed messages a redirect may ask the document pages to show.
fn done_text(key: &str) -> Option<&'static str> {
    Some(match key {
        "renamed" => "The document is renamed.",
        "restored" => "The version is restored as the newest version.",
        "shared" => "The document is shared.",
        "removed" => "The person no longer has access.",
        "deleted" => "The document is deleted.",
        "link" => "The link settings are saved.",
        "stopped" => "The document is no longer shared. Only you can open it.",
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
    for a in &people {
        let (p, role) = (&a.person, &a.role);
        let change = if a.via_link {
            format!("{} <span class=\"hint\">(opened the link)</span>", role.label())
        } else if owner && *role != DocRole::Owner {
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
    let org = app.store.org_settings().await.map_err(|e| Box::new(site::unavailable(e)))?;
    let sharing = if owner { link_form(d, &hidden, org.anyone_links) } else { String::new() };
    let delete = if owner {
        format!("<h2>Delete</h2><p><a class=\"button danger\" href=\"/documents/{id}/delete\">Delete this document…</a></p>")
    } else {
        String::new()
    };
    let link = format!("{base}{}", documents::link_path(id));
    Ok(format!(
        "<section class=\"wrap admin\"><p><a href=\"/documents\">← Documents</a></p><h1>{}{}</h1>{message}\
         <dl class=\"facts\"><dt>App</dt><dd>{}</dd><dt>Owner</dt><dd>{}</dd><dt>Your role</dt><dd>{}</dd>\
         <dt>Version</dt><dd>{} ({})</dd><dt>Last change</dt><dd>{}</dd><dt>Editing now</dt><dd>{}</dd>\
         <dt>Link</dt><dd><input class=\"link-box\" readonly aria-label=\"Link\" value=\"{}\"><br><span class=\"hint\">{}</span></dd></dl>\
         <p class=\"actions\"><a class=\"button primary\" href=\"{}\">Open in the browser</a><a class=\"button\" href=\"{}\">Download</a></p>\
         <h2 id=\"versions\">Versions</h2><div class=\"table-wrap\"><table><thead><tr><th scope=\"col\">#</th><th scope=\"col\">Saved</th><th scope=\"col\">By</th>\
         <th scope=\"col\">Size</th><th scope=\"col\"><span class=\"sr\">Actions</span></th></tr></thead><tbody>{vrows}</tbody></table></div>\
         {sharing}<h2 id=\"people\">People</h2>{add}<div class=\"table-wrap\"><table><thead><tr><th scope=\"col\">Person</th><th scope=\"col\">Role</th></tr></thead><tbody>{prows}</tbody></table></div>\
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
        esc(&link_words(d)),
        esc(&open_path(d)),
        esc(&content_path(d)),
    ))
}

/// What the link gives, in words.
fn link_words(d: &Document) -> String {
    let what = if d.link.role.may_edit() { "edit" } else { "view" };
    let who = match d.link.scope {
        LinkScope::People => return "Only the people listed below can open it.".to_string(),
        LinkScope::Org => format!("Everyone in your organisation with the link can {what}."),
        LinkScope::Anyone => format!("Anyone with the link can view; signed-in people in your organisation can {what}."),
    };
    match d.link.expires_at {
        Some(t) => format!("{who} Until {}.", when(t)),
        None => who,
    }
}

/// The owner's link settings: who the link opens the document for, as what, until when; and Stop
/// sharing.
fn link_form(d: &Document, hidden: &str, anyone_allowed: bool) -> String {
    let id = &d.id;
    let mut scopes = String::new();
    for (scope, label) in [
        (LinkScope::People, "Only people I choose"),
        (LinkScope::Org, "Everyone in my organisation with the link"),
        (LinkScope::Anyone, "Anyone with the link (no sign-in, view and download only)"),
    ] {
        if scope == LinkScope::Anyone && !anyone_allowed && d.link.scope != LinkScope::Anyone {
            continue;
        }
        let _ = write!(
            scopes,
            "<label class=\"check\"><input type=\"radio\" name=\"scope\" value=\"{}\"{}> {label}</label>",
            scope.name(),
            if d.link.scope == scope { " checked" } else { "" }
        );
    }
    let roles: String = [(DocRole::Editor, "Can edit"), (DocRole::Viewer, "Can view")]
        .iter()
        .map(|(r, l)| format!("<option value=\"{}\"{}>{l}</option>", r.name(), if d.link.role == *r { " selected" } else { "" }))
        .collect();
    let until = d.link.expires_at.map(date_value).unwrap_or_default();
    format!(
        "<h2 id=\"link\">Link settings</h2><form method=\"post\" action=\"/documents/{id}/link\" class=\"stack\">{hidden}\
         <fieldset><legend>Who the link works for</legend>{scopes}</fieldset>\
         <label>People with the link <select name=\"role\">{roles}</select></label>\
         <label>Link works until (optional) <input type=\"date\" name=\"until\" value=\"{until}\"></label>\
         <button class=\"button primary\" type=\"submit\">Save link settings</button></form>\
         <form method=\"post\" action=\"/documents/{id}/stop\" class=\"inline\">{hidden}\
         <button class=\"button danger\" type=\"submit\">Stop sharing</button></form>"
    )
}

/// A Unix time as an `<input type=date>` value (`2027-01-31`, UTC).
fn date_value(t: i64) -> String {
    let days = t.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian (H. Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// An `<input type=date>` value to the Unix time at the end of that day (UTC); `None` when empty
/// or not a date.
fn end_of_date(s: &str) -> Option<i64> {
    let mut parts = s.trim().split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days from civil (the inverse of civil_from_days).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + 86_399)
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
    show(&app, &v, &d, &documents::base_url(&app, &headers), StatusCode::OK, message).await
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
    show(app, v, d, &documents::base_url(app, headers), r.status, notice("error", &r.message)).await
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
        return show(&app, &v, &d, &documents::base_url(&app, &headers), StatusCode::BAD_REQUEST, notice("error", "Choose a version to restore."))
            .await;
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
            &documents::base_url(&app, &headers),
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
        return show(&app, &v, &d, &documents::base_url(&app, &headers), StatusCode::BAD_REQUEST, notice("error", "Tick the box to confirm.")).await;
    }
    match documents::delete(&app, &v.user, &d).await {
        Ok(()) => redirect("/documents?done=deleted"),
        Err(r) => refused(&app, &v, &d, &headers, r).await,
    }
}

async fn link_post<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<String>, Form(f): Form<Fields>) -> Response {
    let (v, d) = match posted_doc(&app, &headers, &f, &id).await {
        Ok(x) => x,
        Err(r) => return *r,
    };
    let until = field(&f, "until").trim();
    let expires_at = if until.is_empty() {
        None
    } else {
        match end_of_date(until) {
            Some(t) => Some(t),
            None => {
                return refused(&app, &v, &d, &headers, Refusal { status: StatusCode::BAD_REQUEST, message: "Enter a date.".into(), code: None })
                    .await;
            }
        }
    };
    let org = match app.store.org_settings().await {
        Ok(o) => o,
        Err(e) => return site::unavailable(e),
    };
    // A link that already works for anyone may keep doing so while the owner changes something else.
    let allowed = org.anyone_links || d.link.scope == LinkScope::Anyone;
    let result = match documents::link_request(field(&f, "scope"), field(&f, "role"), expires_at, allowed) {
        Ok(l) => documents::set_link(&app, &v.user, &d, l).await,
        Err(r) => Err(r),
    };
    match result {
        Ok(()) => redirect(&format!("/documents/{id}?done=link#link")),
        Err(r) => refused(&app, &v, &d, &headers, r).await,
    }
}

async fn stop_post<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<String>, Form(f): Form<Fields>) -> Response {
    let (v, d) = match posted_doc(&app, &headers, &f, &id).await {
        Ok(x) => x,
        Err(r) => return *r,
    };
    match documents::stop_sharing(&app, &v.user, &d).await {
        Ok(()) => redirect(&format!("/documents/{id}?done=stopped#people")),
        Err(r) => refused(&app, &v, &d, &headers, r).await,
    }
}

/// The page for a link someone may not open: why, and what to do.
fn no_access_page(status: StatusCode, v: Option<&Visitor>, message: &str) -> Response {
    let body = format!(
        "<section class=\"narrow\"><h1>You can't open this document</h1><p>{}</p><p><a href=\"/documents\">Your documents</a></p></section>",
        esc(message)
    );
    html(status, page("No access", v.map(|v| (&v.user, v.csrf.as_str())), &body))
}

/// The page a link that works for anyone shows to someone not signed in: the document's name, a
/// download, and signing in to open it in the browser.
async fn anyone_page<S: Store>(app: &App<S>, id: &str) -> Option<Response> {
    let d = documents::anyone_document(app, id).await?;
    let body = format!(
        "<section class=\"narrow\"><h1>{}{}</h1><p>{} shared this {} with a link.</p>\
         <p class=\"actions\"><a class=\"button primary\" href=\"/d/{id}/download\">Download</a>\
         <a class=\"button\" href=\"/signin?next={}\">Sign in to open it in {}</a></p></section>",
        site::mark(&d.app),
        esc(&d.name),
        esc(&d.owner.name),
        match d.app.as_str() {
            "turappt" => "presentation",
            "turaexcel" => "workbook",
            _ => "document",
        },
        esc(&documents::link_path(id)),
        app_name(&d.app),
    );
    Some(html(StatusCode::OK, page(&d.name, None, &body)))
}

/// `/d/<id>`, the link people send. Signed in: the app's browser version with the document when
/// they may open it (through the link or as someone it is shared with), recorded so it shows in
/// their "Shared with me"; a page saying why not otherwise. Not signed in: the sign-in page and
/// back, or for a link that works for anyone, a page with a download.
async fn link<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if !crypto::valid_document_id(&id) {
        return not_found_page(None);
    }
    let v = match site::visitor(&app, &headers).await {
        Ok(Some(v)) => v,
        Ok(None) => {
            if let Some(r) = anyone_page(&app, &id).await {
                return r;
            }
            return redirect(&format!("/signin?next={}", documents::link_path(&id)));
        }
        Err(r) => return *r,
    };
    match documents::join(&app, &v.user, &id).await {
        Ok(documents::Joined::Open(d)) => redirect(&open_path(&d)),
        Ok(documents::Joined::NoAppAccess(a)) => no_access_page(
            StatusCode::FORBIDDEN,
            Some(&v),
            &format!(
                "This document was shared with you, but your account can't use {}. Ask a TuraOffice administrator to give you access.",
                app_name(&a)
            ),
        ),
        // "Not found" like an unknown id, so ids can't be probed.
        Ok(documents::Joined::NotFound) => no_access_page(
            StatusCode::NOT_FOUND,
            Some(&v),
            "There is no such document, or it isn't shared with you. Ask the person who sent the link to share it with you, or to let everyone in your organisation open the link.",
        ),
        Err(e) => site::unavailable(e),
    }
}

/// `/d/<id>/download`: the current version, for a link that works for anyone (no sign-in).
async fn anyone_download<S: Store>(State(app): State<Arc<App<S>>>, Path(id): Path<String>) -> Response {
    match documents::anyone_document(&app, &id).await {
        Some(d) => documents::send_content(&app, &d, None).await,
        None => not_found_page(None),
    }
}

/// The Admin page's sharing and online resources settings: a form for superadmins, the state for
/// other administrators.
pub(crate) async fn admin_section<S: Store>(app: &App<S>, v: &Visitor) -> Result<String, Early> {
    let org = app.store.org_settings().await.map_err(|e| Box::new(site::unavailable(e)))?;
    let yes_no = |b: bool| if b { "allowed" } else { "not allowed" };
    let mut s = String::from(
        "<h2 id=\"sharing\">Sharing and online resources</h2><p>Whether document owners may make links that work without signing in \
         (view and download only; links for everyone in the organisation always work), and whether the apps may offer pictures, icons \
         and diagrams from the internet.</p>",
    );
    if !v.user.is_superadmin() {
        let _ = write!(
            s,
            "<p><strong>Links for anyone: {}. Online resources: {}.</strong></p><p class=\"hint\">A superadmin can change this.</p>",
            yes_no(org.anyone_links),
            yes_no(org.online_resources)
        );
        return Ok(s);
    }
    let checked = |b: bool| if b { " checked" } else { "" };
    let _ = write!(
        s,
        "<form method=\"post\" action=\"/admin/settings\" class=\"row-form\"><input type=\"hidden\" name=\"csrf\" value=\"{}\">\
         <label class=\"check\"><input type=\"checkbox\" name=\"anyone_links\" value=\"yes\"{}> Allow \"Anyone with the link\" (no sign-in)</label>\
         <label class=\"check\"><input type=\"checkbox\" name=\"online_resources\" value=\"yes\"{}> Allow online resources in the apps</label>\
         <button class=\"button primary\" type=\"submit\">Save</button></form>",
        esc(&v.csrf),
        checked(org.anyone_links),
        checked(org.online_resources)
    );
    Ok(s)
}

/// `POST /admin/settings`: a superadmin sets the organisation-wide sharing settings.
async fn admin_settings_post<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Form(f): Form<Fields>) -> Response {
    let v = match site::posted(&app, &headers, &f, "/admin").await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if !v.user.is_superadmin() {
        return site::admin_error(&app, &v, StatusCode::FORBIDDEN, "Only a superadmin can change the sharing settings.").await;
    }
    let settings =
        crate::store::OrgSettings { anyone_links: field(&f, "anyone_links") == "yes", online_resources: field(&f, "online_resources") == "yes" };
    if let Err(e) = app.store.set_org_settings(settings, Some(v.user.id)).await {
        return site::unavailable(e);
    }
    log::info!("organisation settings {settings:?} set by account {}", v.user.id);
    redirect("/admin?done=org_settings#sharing")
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
        .route("/documents/{id}/link", post(link_post::<S>))
        .route("/documents/{id}/stop", post(stop_post::<S>))
        .route("/d/{id}", get(link::<S>))
        .route("/d/{id}/download", get(anyone_download::<S>))
        .route("/admin/settings", post(admin_settings_post::<S>))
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

    #[test]
    fn link_end_dates_round_trip() {
        assert_eq!(date_value(0), "1970-01-01");
        let t = end_of_date("2027-01-31").unwrap();
        assert_eq!(date_value(t), "2027-01-31");
        assert_eq!(t % 86_400, 86_399);
        assert_eq!(end_of_date("2024-02-29").map(date_value).as_deref(), Some("2024-02-29"));
        for bad in ["", "2027-13-01", "2027-01", "x-y-z", "2027-01-01-01"] {
            assert_eq!(end_of_date(bad), None, "{bad}");
        }
    }
}
