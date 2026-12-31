//! The website's template library page, `/admin/templates` (`docs/templates.md`): superadmins and
//! template managers upload templates with their fields, list them with their thumbnails, change
//! the fields, replace the file or the thumbnail and delete them; a superadmin also allows or
//! refuses macro-enabled templates. Plain HTML forms, like the rest of the site: uploads are
//! `multipart/form-data`, read here with a small parser of our own, and every form carries the
//! session's form token.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use axum::routing::{get, post};
use serde::Deserialize;

use crate::cli::when;
use crate::site::{Fields, Visitor, esc, field, html, notice, page, posted, redirect, unavailable, visitor};
use crate::store::{APPS, Store, Template, TemplateSettings, TemplateVisibility};
use crate::templates::{Library, MAX_THUMBNAIL, RawFields, Refusal, email_list, extensions, manages, matches, read_body};
use crate::{App, Early, app_name};

/// One part of a `multipart/form-data` body.
#[derive(Debug, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    /// The file name, for a file field.
    pub filename: Option<String>,
    pub data: Vec<u8>,
}

/// The boundary of a `multipart/form-data` content type.
pub fn boundary(content_type: &str) -> Option<String> {
    let (kind, rest) = content_type.split_once(';')?;
    if !kind.trim().eq_ignore_ascii_case("multipart/form-data") {
        return None;
    }
    rest.split(';').find_map(|p| {
        let (k, v) = p.split_once('=')?;
        k.trim().eq_ignore_ascii_case("boundary").then(|| v.trim().trim_matches('"').to_string()).filter(|b| !b.is_empty() && b.len() <= 200)
    })
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    let first = needle[0];
    let mut i = from;
    while i + needle.len() <= hay.len() {
        i += hay[i..hay.len() - needle.len() + 1].iter().position(|b| *b == first)?;
        if &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The value of `key="…"` in a `Content-Disposition` header.
fn disposition_value(line: &str, key: &str) -> Option<String> {
    let mut rest = line;
    while let Some(i) = rest.find(key) {
        let before = rest[..i].chars().last();
        let after = &rest[i + key.len()..];
        if before.is_none_or(|c| c == ';' || c == ' ') && after.starts_with("=\"") {
            let v = &after[2..];
            return v.find('"').map(|end| v[..end].to_string());
        }
        rest = after;
    }
    None
}

/// Splits a `multipart/form-data` body into its parts; `None` when it is malformed.
pub fn parse_multipart(body: &[u8], boundary: &str) -> Option<Vec<Part>> {
    let delim = format!("--{boundary}");
    let next = format!("\r\n--{boundary}");
    let mut at = find(body, delim.as_bytes(), 0)? + delim.len();
    let mut parts = Vec::new();
    loop {
        if body.get(at..at + 2) == Some(b"--") {
            return Some(parts);
        }
        if body.get(at..at + 2) != Some(b"\r\n") {
            return None;
        }
        at += 2;
        let head_end = find(body, b"\r\n\r\n", at)?;
        let head = std::str::from_utf8(&body[at..head_end]).ok()?;
        let mut name = None;
        let mut filename = None;
        for line in head.split("\r\n") {
            let (k, v) = line.split_once(':')?;
            if k.trim().eq_ignore_ascii_case("content-disposition") {
                name = disposition_value(v, "name");
                filename = disposition_value(v, "filename");
            }
        }
        let start = head_end + 4;
        let end = find(body, next.as_bytes(), start)?;
        parts.push(Part { name: name?, filename, data: body[start..end].to_vec() });
        at = end + next.len();
        if parts.len() > 64 {
            return None;
        }
    }
}

/// A multipart form: its text fields (for the form token) and its files.
struct Upload {
    fields: Fields,
    files: Vec<Part>,
}

impl Upload {
    fn file(&self, name: &str) -> Option<&Part> {
        self.files.iter().find(|p| p.name == name && !p.data.is_empty())
    }
}

async fn read_upload<S: Store>(app: &App<S>, headers: &HeaderMap, body: Body) -> Result<Upload, Refusal> {
    let kind = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
    let Some(b) = boundary(kind) else {
        return Err(Refusal::new(StatusCode::BAD_REQUEST, "The form wasn't sent as an upload. Reload the page and try again."));
    };
    let max = app.max_template + MAX_THUMBNAIL + 64 * 1024;
    let too_large = format!("The upload is too large: a template may be {} MB at most.", app.max_template / (1024 * 1024));
    let bytes = read_body(headers, body, max, &too_large).await?;
    let parts = parse_multipart(&bytes, &b).ok_or_else(|| Refusal::new(StatusCode::BAD_REQUEST, "The upload couldn't be read. Try again."))?;
    let (files, texts): (Vec<Part>, Vec<Part>) = parts.into_iter().partition(|p| p.filename.is_some());
    let fields = texts.into_iter().map(|p| (p.name, String::from_utf8_lossy(&p.data).into_owned())).collect();
    Ok(Upload { fields, files })
}

/// A visitor who manages templates, or the answer to give instead.
async fn manager_visitor<S: Store>(app: &App<S>, headers: &HeaderMap) -> Result<Visitor, Early> {
    match visitor(app, headers).await? {
        Some(v) => match manages(&app.store, &v.user).await {
            Ok(true) => Ok(v),
            Ok(false) => Err(Box::new(html(
                StatusCode::FORBIDDEN,
                page(
                    "Templates",
                    Some((&v.user, &v.csrf)),
                    "<section class=\"narrow\"><h1>Template managers only</h1><p>Ask a superadmin to make you a template manager.</p></section>",
                ),
            ))),
            Err(e) => Err(Box::new(unavailable(e))),
        },
        None => Err(Box::new(redirect("/signin?next=/admin/templates"))),
    }
}

/// A post from a template manager with a valid form token.
async fn manager_post<S: Store>(app: &App<S>, headers: &HeaderMap, f: &Fields) -> Result<Visitor, Early> {
    let v = posted(app, headers, f, "/admin/templates").await?;
    match manages(&app.store, &v.user).await {
        Ok(true) => Ok(v),
        Ok(false) => Err(manager_visitor(app, headers).await.err().unwrap_or_else(|| Box::new(redirect("/admin/templates")))),
        Err(e) => Err(Box::new(unavailable(e))),
    }
}

#[derive(Deserialize, Default)]
struct PageQuery {
    #[serde(default)]
    done: Option<String>,
    #[serde(default)]
    app: Option<String>,
    #[serde(default)]
    client: Option<String>,
    #[serde(default)]
    q: Option<String>,
}

fn done_text(key: &str) -> Option<&'static str> {
    Some(match key {
        "added" => "The template is added to the library.",
        "edited" => "The template's details are saved.",
        "replaced" => "The template's file is replaced.",
        "thumbnail" => "The thumbnail is saved.",
        "deleted" => "The template is deleted.",
        "settings" => "The template settings are saved.",
        _ => return None,
    })
}

fn app_options(chosen: &str, any: bool) -> String {
    let mut s = String::new();
    if any {
        let _ = write!(s, "<option value=\"\"{}>Every app</option>", if chosen.is_empty() { " selected" } else { "" });
    }
    for (id, name) in APPS {
        let _ = write!(s, "<option value=\"{id}\"{}>{name}</option>", if *id == chosen { " selected" } else { "" });
    }
    s
}

fn accept(allow_macros: bool) -> String {
    let mut all = Vec::new();
    for (id, _) in APPS {
        all.extend(extensions(id, allow_macros));
    }
    all.join(",")
}

fn size_text(bytes: i64) -> String {
    if bytes >= 1024 * 1024 { format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0)) } else { format!("{} KB", (bytes + 1023) / 1024) }
}

fn visibility_options(v: TemplateVisibility) -> String {
    format!(
        "<option value=\"org\"{}>Everyone who may use the app</option><option value=\"people\"{}>Only the people named</option>",
        if v == TemplateVisibility::Org { " selected" } else { "" },
        if v == TemplateVisibility::People { " selected" } else { "" }
    )
}

fn template_row(t: &Template, csrf: &str) -> String {
    let id = &t.id;
    let hidden = format!("<input type=\"hidden\" name=\"csrf\" value=\"{}\">", esc(csrf));
    let thumb = match &t.thumbnail {
        Some(th) => format!(
            "<img class=\"thumb\" src=\"/v1/templates/{id}/thumbnail?v={}\" alt=\"Thumbnail of {}\" width=\"160\">",
            &crate::crypto::hex(&th.sha256)[..12],
            esc(&t.name)
        ),
        None => "<span class=\"hint\">No thumbnail</span>".to_string(),
    };
    let people: Vec<String> = t.people.iter().map(|p| p.email.clone()).collect();
    let who = match t.visibility {
        TemplateVisibility::Org => "Everyone".to_string(),
        TemplateVisibility::People => format!("Only: {}", esc(&people.join(", "))),
    };
    let by = t.updated_by.as_ref().map_or_else(String::new, |p| format!(" by {}", esc(&p.name)));
    format!(
        "<tr><td>{thumb}</td>\
         <td><strong>{name}</strong><br><span class=\"hint\">{client}{cat}</span><br><span class=\"hint\">{desc}</span></td>\
         <td>{app}<br><span class=\"hint\">{file} · v{ver} · {size}</span></td><td>{who}</td><td>{updated}{by}</td>\
         <td class=\"actions-cell\"><a class=\"button small\" href=\"/v1/templates/{id}/file\">Download</a>\
         <details><summary>Edit details</summary>\
         <form method=\"post\" action=\"/admin/templates/{id}/edit\" class=\"stack\">{hidden}\
         <label>Name <input name=\"name\" required maxlength=\"200\" value=\"{name}\"></label>\
         <label>Client or brand <input name=\"client\" maxlength=\"100\" list=\"tpl-clients\" value=\"{client}\"></label>\
         <label>Category <input name=\"category\" maxlength=\"60\" list=\"tpl-categories\" value=\"{category}\"></label>\
         <label>Description <textarea name=\"description\" maxlength=\"1000\" rows=\"3\">{desc}</textarea></label>\
         <label>Who may use it <select name=\"visibility\">{vis}</select></label>\
         <label>People (emails, for “only the people named”) <textarea name=\"people\" rows=\"2\">{people}</textarea></label>\
         <button class=\"button small\" type=\"submit\">Save details</button></form></details>\
         <details><summary>Replace file</summary>\
         <form method=\"post\" action=\"/admin/templates/{id}/file\" enctype=\"multipart/form-data\" class=\"stack\">{hidden}\
         <input type=\"file\" name=\"file\" required aria-label=\"New file for {name}\">\
         <button class=\"button small\" type=\"submit\">Replace file</button></form></details>\
         <details><summary>Thumbnail</summary>\
         <form method=\"post\" action=\"/admin/templates/{id}/thumbnail\" enctype=\"multipart/form-data\" class=\"stack\">{hidden}\
         <input type=\"file\" name=\"thumbnail\" accept=\"image/png\" aria-label=\"Thumbnail for {name}\">\
         <label class=\"check\"><input type=\"checkbox\" name=\"remove\" value=\"yes\"> Remove the thumbnail</label>\
         <button class=\"button small\" type=\"submit\">Save thumbnail</button></form></details>\
         <form method=\"post\" action=\"/admin/templates/{id}/delete\" class=\"inline\">{hidden}\
         <label class=\"check\"><input type=\"checkbox\" name=\"confirm\" value=\"yes\" required> Sure</label>\
         <button class=\"button small danger\" type=\"submit\" aria-label=\"Delete {name}\">Delete</button></form></td></tr>",
        name = esc(&t.name),
        client = esc(&t.client),
        cat = if t.category.is_empty() { String::new() } else { format!(" · {}", esc(&t.category)) },
        category = esc(&t.category),
        desc = esc(&t.description),
        app = app_name(&t.app),
        file = esc(&t.file_name),
        ver = t.version,
        size = size_text(t.file.size),
        updated = esc(&when(t.updated_at)),
        vis = visibility_options(t.visibility),
        people = esc(&people.join(", ")),
    )
}

async fn page_body<S: Store>(app: &App<S>, v: &Visitor, q: &PageQuery, message: Option<String>) -> Result<String, Early> {
    let all = app.store.templates().await.map_err(|e| Box::new(unavailable(e)))?;
    let settings = app.store.template_settings().await.map_err(|e| Box::new(unavailable(e)))?;
    let csrf = esc(&v.csrf);
    let app_filter = q.app.as_deref().unwrap_or("").trim();
    let client_filter = q.client.as_deref().unwrap_or("").trim();
    let search = q.q.as_deref().unwrap_or("").trim();
    let mine: Vec<&Template> = all.iter().filter(|t| v.user.may_use(&t.app)).collect();
    let clients: BTreeSet<String> = mine.iter().map(|t| t.client.clone()).filter(|c| !c.is_empty()).collect();
    let categories: BTreeSet<String> = mine
        .iter()
        .map(|t| t.category.clone())
        .filter(|c| !c.is_empty())
        .chain(["Presentation", "Report", "Letter", "Poster"].map(String::from))
        .collect();
    let mut datalists = String::from("<datalist id=\"tpl-clients\">");
    for c in &clients {
        let _ = write!(datalists, "<option value=\"{}\">", esc(c));
    }
    datalists.push_str("</datalist><datalist id=\"tpl-categories\">");
    for c in &categories {
        let _ = write!(datalists, "<option value=\"{}\">", esc(c));
    }
    datalists.push_str("</datalist>");
    let mut client_opts = format!("<option value=\"\"{}>Every client</option>", if client_filter.is_empty() { " selected" } else { "" });
    for c in &clients {
        let sel = if c.eq_ignore_ascii_case(client_filter) { " selected" } else { "" };
        let _ = write!(client_opts, "<option value=\"{0}\"{sel}>{0}</option>", esc(c));
    }
    let mut rows = String::new();
    let shown: Vec<&&Template> = mine
        .iter()
        .filter(|t| {
            (app_filter.is_empty() || t.app == app_filter)
                && (client_filter.is_empty() || t.client.eq_ignore_ascii_case(client_filter))
                && (search.is_empty() || matches(t, search))
        })
        .collect();
    for t in &shown {
        rows.push_str(&template_row(t, &v.csrf));
    }
    if rows.is_empty() {
        rows.push_str("<tr><td colspan=\"6\" class=\"hint\">No templates match.</td></tr>");
    }
    let settings_form = if v.user.is_superadmin() {
        format!(
            "<h2>Settings</h2><form method=\"post\" action=\"/admin/templates/settings\" class=\"row-form\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
             <label class=\"check\"><input type=\"checkbox\" name=\"allow_macros\" value=\"yes\"{}> Allow macro-enabled templates \
             (.potm, .dotm, .xltm and files with macros or ActiveX controls)</label>\
             <button class=\"button small\" type=\"submit\">Save settings</button></form>",
            if settings.allow_macros { " checked" } else { "" }
        )
    } else {
        String::new()
    };
    let max_mb = app.max_template / (1024 * 1024);
    Ok(format!(
        "<section class=\"wrap admin\"><h1>Templates</h1>\
         <p>The organisation's templates: people start new presentations, documents and workbooks from them in TuraPPT, TuraWord and \
         TuraExcel (File › New › Organisation). Client templates stay on this server and are offered only to the people who may see them.</p>{msg}\
         {datalists}<h2>Add a template</h2>\
         <form method=\"post\" action=\"/admin/templates\" enctype=\"multipart/form-data\" class=\"stack\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
         <label>App <select name=\"app\" required>{apps}</select></label>\
         <label>File ({exts}; at most {max_mb} MB) <input type=\"file\" name=\"file\" required accept=\"{accept}\"></label>\
         <label>Name <input name=\"name\" required maxlength=\"200\" placeholder=\"Example Pharma presentation\"></label>\
         <label>Client or brand <input name=\"client\" maxlength=\"100\" list=\"tpl-clients\"></label>\
         <label>Category <input name=\"category\" maxlength=\"60\" list=\"tpl-categories\"></label>\
         <label>Description <textarea name=\"description\" maxlength=\"1000\" rows=\"3\"></textarea></label>\
         <label>Who may use it <select name=\"visibility\">{vis}</select></label>\
         <label>People (emails, for “only the people named”) <textarea name=\"people\" rows=\"2\"></textarea></label>\
         <label>Thumbnail (PNG, optional; the apps make one when they publish) <input type=\"file\" name=\"thumbnail\" accept=\"image/png\"></label>\
         <button class=\"button primary\" type=\"submit\">Add template</button></form>\
         {settings_form}\
         <h2>Library</h2><form method=\"get\" action=\"/admin/templates\" class=\"row-form\">\
         <label>App <select name=\"app\">{app_filter_opts}</select></label><label>Client <select name=\"client\">{client_opts}</select></label>\
         <label>Search <input name=\"q\" value=\"{search}\"></label><button class=\"button small\" type=\"submit\">Show</button></form>\
         <p class=\"stats\"><span>Templates: {total}</span><span>Shown: {shown}</span><span>Clients: {nclients}</span></p>\
         <div class=\"table-wrap\"><table><thead><tr><th scope=\"col\">Preview</th><th scope=\"col\">Template</th><th scope=\"col\">App and file</th>\
         <th scope=\"col\">Who may use it</th><th scope=\"col\">Updated</th><th scope=\"col\">Actions</th></tr></thead><tbody>{rows}</tbody></table></div></section>",
        msg = message.unwrap_or_default(),
        apps = app_options("turappt", false),
        exts = accept(settings.allow_macros).replace(',', ", "),
        accept = accept(settings.allow_macros),
        vis = visibility_options(TemplateVisibility::Org),
        app_filter_opts = app_options(app_filter, true),
        search = esc(search),
        total = mine.len(),
        shown = shown.len(),
        nclients = clients.len(),
    ))
}

/// The Templates section of the Admin page: how many there are and the link to the library.
pub(crate) async fn admin_section<S: Store>(app: &App<S>, v: &Visitor) -> Result<String, Early> {
    let n = app.store.template_ids().await.map_err(|e| Box::new(unavailable(e)))?.len();
    let managers = app.store.template_managers().await.map_err(|e| Box::new(unavailable(e)))?.len();
    let manage = if manages(&app.store, &v.user).await.unwrap_or(false) {
        "<a class=\"button\" href=\"/admin/templates\">Open the template library</a>"
    } else {
        "<span class=\"hint\">Superadmins and template managers manage the library.</span>"
    };
    Ok(format!(
        "<h2>Templates</h2><p>The organisation's template library has {n} template{}; {managers} account{} may manage it besides the superadmins \
         (the “Make template manager” button in the Accounts table).</p><p>{manage}</p>",
        if n == 1 { "" } else { "s" },
        if managers == 1 { "" } else { "s" }
    ))
}

async fn render<S: Store>(app: &App<S>, v: &Visitor, q: &PageQuery, status: StatusCode, message: Option<String>) -> Response {
    match page_body(app, v, q, message).await {
        Ok(body) => html(status, page("Templates", Some((&v.user, &v.csrf)), &body)),
        Err(r) => *r,
    }
}

async fn refused<S: Store>(app: &App<S>, v: &Visitor, r: &Refusal) -> Response {
    render(app, v, &PageQuery::default(), r.status, Some(notice("error", &r.message))).await
}

async fn library_page<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Query(q): Query<PageQuery>) -> Response {
    let v = match manager_visitor(&app, &headers).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let message = q.done.as_deref().and_then(done_text).map(|t| notice("ok", t));
    render(&app, &v, &q, StatusCode::OK, message).await
}

fn raw_fields(f: &Fields) -> RawFields {
    RawFields {
        name: field(f, "name").to_string(),
        client: field(f, "client").to_string(),
        category: field(f, "category").to_string(),
        description: field(f, "description").to_string(),
        visibility: field(f, "visibility").to_string(),
        people: email_list(field(f, "people")),
    }
}

/// Reads an upload and checks its form token: the visitor and the upload, or the answer.
async fn upload_post<S: Store>(app: &App<S>, headers: &HeaderMap, body: Body) -> Result<(Visitor, Upload), Early> {
    let up = match read_upload(app, headers, body).await {
        Ok(u) => u,
        Err(r) => {
            // Without the form token there is no telling who sent it: show the page (or sign in).
            let v = manager_visitor(app, headers).await?;
            return Err(Box::new(refused(app, &v, &r).await));
        }
    };
    let v = manager_post(app, headers, &up.fields).await?;
    Ok((v, up))
}

async fn add<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, body: Body) -> Response {
    let (v, up) = match upload_post(&app, &headers, body).await {
        Ok(x) => x,
        Err(r) => return *r,
    };
    let which = field(&up.fields, "app").to_string();
    if let Err(r) = crate::templates::need_app(&v.user, &which) {
        return refused(&app, &v, &r).await;
    }
    let Some(file) = up.file("file") else {
        return refused(&app, &v, &Refusal::new(StatusCode::BAD_REQUEST, "Choose the template's file.")).await;
    };
    let lib = Library::of(&app);
    let t = match lib.add(Some(v.user.id), &which, &raw_fields(&up.fields), file.filename.as_deref(), &file.data).await {
        Ok(t) => t,
        Err(r) => return refused(&app, &v, &r).await,
    };
    if let Some(th) = up.file("thumbnail")
        && let Err(r) = lib.thumbnail(Some(v.user.id), &t.id, Some(&th.data)).await
    {
        let m = format!("The template is added, but its thumbnail wasn't: {}", r.message);
        return render(&app, &v, &PageQuery::default(), r.status, Some(notice("error", &m))).await;
    }
    redirect("/admin/templates?done=added")
}

async fn edit<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<String>, Form(f): Form<Fields>) -> Response {
    let v = match manager_post(&app, &headers, &f).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match Library::of(&app).edit(Some(v.user.id), &id, &raw_fields(&f)).await {
        Ok(_) => redirect("/admin/templates?done=edited"),
        Err(r) => refused(&app, &v, &r).await,
    }
}

async fn replace<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<String>, body: Body) -> Response {
    let (v, up) = match upload_post(&app, &headers, body).await {
        Ok(x) => x,
        Err(r) => return *r,
    };
    let Some(file) = up.file("file") else {
        return refused(&app, &v, &Refusal::new(StatusCode::BAD_REQUEST, "Choose the new file.")).await;
    };
    match Library::of(&app).replace(Some(v.user.id), &id, file.filename.as_deref(), &file.data).await {
        Ok(_) => redirect("/admin/templates?done=replaced"),
        Err(r) => refused(&app, &v, &r).await,
    }
}

async fn thumbnail<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<String>, body: Body) -> Response {
    let (v, up) = match upload_post(&app, &headers, body).await {
        Ok(x) => x,
        Err(r) => return *r,
    };
    let bytes = if field(&up.fields, "remove") == "yes" {
        None
    } else {
        match up.file("thumbnail") {
            Some(p) => Some(p.data.as_slice()),
            None => return refused(&app, &v, &Refusal::new(StatusCode::BAD_REQUEST, "Choose a PNG picture, or tick “Remove the thumbnail”.")).await,
        }
    };
    match Library::of(&app).thumbnail(Some(v.user.id), &id, bytes).await {
        Ok(_) => redirect("/admin/templates?done=thumbnail"),
        Err(r) => refused(&app, &v, &r).await,
    }
}

async fn delete<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<String>, Form(f): Form<Fields>) -> Response {
    let v = match manager_post(&app, &headers, &f).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if field(&f, "confirm") != "yes" {
        return refused(&app, &v, &Refusal::new(StatusCode::BAD_REQUEST, "Tick “Sure” to delete the template.")).await;
    }
    match Library::of(&app).delete(Some(v.user.id), &id).await {
        Ok(()) => redirect("/admin/templates?done=deleted"),
        Err(r) => refused(&app, &v, &r).await,
    }
}

async fn settings<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Form(f): Form<Fields>) -> Response {
    let v = match manager_post(&app, &headers, &f).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if !v.user.is_superadmin() {
        return refused(&app, &v, &Refusal::new(StatusCode::FORBIDDEN, "Only a superadmin can change the template settings.")).await;
    }
    let s = TemplateSettings { allow_macros: field(&f, "allow_macros") == "yes" };
    match app.store.set_template_settings(s, Some(v.user.id)).await {
        Ok(()) => {
            log::info!("macro-enabled templates {} by account {}", if s.allow_macros { "allowed" } else { "refused" }, v.user.id);
            redirect("/admin/templates?done=settings")
        }
        Err(e) => unavailable(e),
    }
}

/// The page's routes.
pub fn routes<S: Store>() -> Router<Arc<App<S>>> {
    Router::new()
        .route("/admin/templates", get(library_page::<S>).post(add::<S>))
        .route("/admin/templates/settings", post(settings::<S>))
        .route("/admin/templates/{id}/edit", post(edit::<S>))
        .route("/admin/templates/{id}/file", post(replace::<S>))
        .route("/admin/templates/{id}/thumbnail", post(thumbnail::<S>))
        .route("/admin/templates/{id}/delete", post(delete::<S>))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multipart_forms_are_split_into_fields_and_files() {
        let b = "XyZ";
        let body = b"--XyZ\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\nabc\r\n--XyZ\r\n\
            Content-Disposition: form-data; name=\"file\"; filename=\"Deck.potx\"\r\nContent-Type: application/octet-stream\r\n\r\nPK\r\n\x03\x04--X\r\n--XyZ--\r\n";
        let parts = parse_multipart(body, b).unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0], Part { name: "csrf".into(), filename: None, data: b"abc".to_vec() });
        assert_eq!(parts[1].filename.as_deref(), Some("Deck.potx"));
        assert_eq!(parts[1].data, b"PK\r\n\x03\x04--X");
        assert_eq!(boundary("multipart/form-data; boundary=\"XyZ\"").as_deref(), Some("XyZ"));
        assert_eq!(boundary("application/x-www-form-urlencoded"), None);
        assert!(parse_multipart(b"--XyZ\r\nbroken", b).is_none());
        assert!(parse_multipart(b"nothing", b).is_none());
    }
}
