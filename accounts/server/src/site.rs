//! The website: TuraOffice's landing page with Sign in and Sign up in its header, which shows a
//! signed-in account a card for each app (TuraWord, TuraPPT, TuraExcel) that opens its browser
//! version and lists its installers; the account page, the installers for the apps an account may
//! use, and the administration page where administrators manage users and invites and a superadmin
//! controls everything. The browser versions themselves are served by [`crate::web`].
//!
//! Plain HTML forms and CSS: the pages run no scripts. A signed-in browser holds the same kind of
//! session as the apps, in an `HttpOnly`, `SameSite=Lax` cookie (`Secure` behind HTTPS). Every form
//! that changes something carries a token derived from the session, and requests another site
//! starts are refused.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{ConnectInfo, Form, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

use crate::cli::when;
use crate::crypto::{self, TokenHash};
use crate::store::{APPS, Account, Invite, NewInvite, Role, Store, StoreError, User, normalize_apps};
use crate::{
    App, Early, SESSION_TTL, SignIn, Signup, WRONG_LOGIN, app_name, check_sign_in, do_register, hash, invite_settings, new_session, validate,
};

/// The cookie that holds a browser's session token.
pub const COOKIE: &str = "tura_session";
const STYLE: &str = include_str!("../site/style.css");

pub(crate) type Fields = Vec<(String, String)>;

/// The value of the form field `name`.
pub(crate) fn field<'a>(f: &'a Fields, name: &str) -> &'a str {
    f.iter().find(|(k, _)| k == name).map_or("", |(_, v)| v.as_str())
}

/// Every value of the form field `name` (checkboxes).
fn fields<'a>(f: &'a Fields, name: &str) -> Vec<&'a str> {
    f.iter().filter(|(k, _)| k == name).map(|(_, v)| v.as_str()).collect()
}

/// `s` safe inside HTML text and attribute values.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// The token a form must send back: derived from the session, so another site can't know it.
pub fn csrf_token(session_token: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"tura-form:");
    h.update(session_token.as_bytes());
    URL_SAFE_NO_PAD.encode(h.finalize())
}

/// The session token in the request's cookie.
pub(crate) fn cookie_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == COOKIE)
        .map(|(_, v)| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Whether the request reached the server over HTTPS (the reverse proxy says so).
fn https(headers: &HeaderMap) -> bool {
    headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).is_some_and(|v| v.eq_ignore_ascii_case("https"))
}

fn session_cookie(token: &str, headers: &HeaderMap) -> String {
    let secure = if https(headers) { "; Secure" } else { "" };
    format!("{COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{secure}", SESSION_TTL.as_secs())
}

fn clear_cookie(headers: &HeaderMap) -> String {
    let secure = if https(headers) { "; Secure" } else { "" };
    format!("{COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}")
}

/// Whether a form post comes from this site: a browser's `Sec-Fetch-Site` or `Origin` naming
/// another site refuses it.
pub fn same_site(headers: &HeaderMap) -> bool {
    if let Some(site) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok())
        && site.eq_ignore_ascii_case("cross-site")
    {
        return false;
    }
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    if origin == "null" {
        return false;
    }
    let origin_host = origin.split_once("://").map_or(origin, |(_, h)| h).trim_end_matches('/');
    let host = headers.get("x-forwarded-host").or_else(|| headers.get(header::HOST)).and_then(|v| v.to_str().ok()).unwrap_or("");
    origin_host.eq_ignore_ascii_case(host)
}

/// A signed-in browser.
pub(crate) struct Visitor {
    pub(crate) user: User,
    token_hash: TokenHash,
    pub(crate) csrf: String,
}

pub(crate) async fn visitor<S: Store>(app: &App<S>, headers: &HeaderMap) -> Result<Option<Visitor>, Early> {
    let Some(token) = cookie_token(headers) else {
        return Ok(None);
    };
    let Some(th) = crypto::token_hash(&token) else {
        return Ok(None);
    };
    match app.store.session_user(th, SESSION_TTL).await {
        Ok(Some(user)) => Ok(Some(Visitor { user, token_hash: th, csrf: csrf_token(&token) })),
        Ok(None) => Ok(None),
        Err(e) => Err(Box::new(unavailable(e))),
    }
}

pub(crate) fn redirect(to: &str) -> Response {
    (StatusCode::SEE_OTHER, [(header::LOCATION, to.to_string())]).into_response()
}

fn redirect_with_cookie(to: &str, cookie: String) -> Response {
    (StatusCode::SEE_OTHER, [(header::LOCATION, to.to_string()), (header::SET_COOKIE, cookie)]).into_response()
}

/// A path on this site to go back to after signing in; anything else goes home.
fn local_path(next: &str) -> &str {
    if next.starts_with('/') && !next.starts_with("//") && !next.contains('\\') && !next.chars().any(char::is_control) { next } else { "/" }
}

pub(crate) fn html(status: StatusCode, body: String) -> Response {
    let mut r = (status, body).into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("referrer-policy", HeaderValue::from_static("same-origin"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; style-src 'self'; img-src 'self' data:; form-action 'self'; frame-ancestors 'none'; base-uri 'none'",
        ),
    );
    r
}

pub(crate) fn unavailable(e: StoreError) -> Response {
    if let StoreError::Unavailable(why) = &e {
        log::error!("database: {why}");
    }
    let body = page("Unavailable", None, "<section class=\"narrow\"><h1>The service is unavailable</h1><p>Try again in a moment.</p></section>");
    html(StatusCode::SERVICE_UNAVAILABLE, body)
}

fn forbidden_form() -> Response {
    let body =
        page("Refused", None, "<section class=\"narrow\"><h1>That form has expired</h1><p>Go back, reload the page and try again.</p></section>");
    html(StatusCode::FORBIDDEN, body)
}

/// The TuraWord mark: a sheet of paper with a folded corner and lines of text.
const WORD_MARK: &str = "<svg class=\"mark\" viewBox=\"0 0 32 32\" aria-hidden=\"true\"><path d=\"M7 3h13l6 6v18a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z\" fill=\"#0f766e\"/><path d=\"M20 3v6h6\" fill=\"#5eead4\"/><path d=\"M10 14h12M10 18.5h12M10 23h7\" stroke=\"#fff\" stroke-width=\"2.2\" stroke-linecap=\"round\"/></svg>";
/// The TuraPPT mark: a slide on a stand with a rising line.
const PPT_MARK: &str = "<svg class=\"mark\" viewBox=\"0 0 32 32\" aria-hidden=\"true\"><rect x=\"3\" y=\"5\" width=\"26\" height=\"18\" rx=\"3\" fill=\"#c2410c\"/><path d=\"M16 23v5M11 28h10\" stroke=\"#c2410c\" stroke-width=\"2.2\" stroke-linecap=\"round\"/><path d=\"M9 17l5-5 3 3 6-6\" stroke=\"#fff\" stroke-width=\"2.2\" fill=\"none\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/></svg>";
/// The TuraExcel mark: a rounded sheet with a grid of cells and one cell picked out.
const EXCEL_MARK: &str = "<svg class=\"mark\" viewBox=\"0 0 32 32\" aria-hidden=\"true\"><rect x=\"4\" y=\"4\" width=\"24\" height=\"24\" rx=\"4\" fill=\"#6d28d9\"/><path d=\"M4 12h24M4 20h24M12 4v24M20 4v24\" stroke=\"#fff\" stroke-width=\"1.6\" opacity=\".85\"/><rect x=\"13.5\" y=\"13.5\" width=\"5\" height=\"5\" rx=\"1\" fill=\"#fde68a\"/></svg>";
/// The site's mark, TuraOffice: a T on a dark tile.
const TURA_MARK: &str = "<svg class=\"mark\" viewBox=\"0 0 32 32\" aria-hidden=\"true\"><rect x=\"2\" y=\"2\" width=\"28\" height=\"28\" rx=\"8\" fill=\"#102a27\"/><path d=\"M9 10h14M16 10v13\" stroke=\"#f59e0b\" stroke-width=\"3\" stroke-linecap=\"round\"/></svg>";

/// The icon of an app.
pub fn mark(app: &str) -> &'static str {
    match app {
        "turappt" => PPT_MARK,
        "turaexcel" => EXCEL_MARK,
        _ => WORD_MARK,
    }
}

/// A whole page: the header with Sign in and Sign up (or the account), `main` and the footer.
pub(crate) fn page(title: &str, who: Option<(&User, &str)>, main: &str) -> String {
    let mut nav = String::from(
        "<li><a href=\"/#turaword\">TuraWord</a></li><li><a href=\"/#turappt\">TuraPPT</a></li><li><a href=\"/#turaexcel\">TuraExcel</a></li>",
    );
    let auth = match who {
        Some((u, csrf)) => {
            nav.push_str("<li><a href=\"/documents\">Documents</a></li>");
            if u.is_admin() {
                nav.push_str("<li><a href=\"/admin\">Admin</a></li>");
            }
            format!(
                "<a class=\"who\" href=\"/account\"><span class=\"avatar\" aria-hidden=\"true\">{}</span><span>{}</span></a>\
                 <form method=\"post\" action=\"/signout\" class=\"inline\"><input type=\"hidden\" name=\"csrf\" value=\"{}\">\
                 <button class=\"button ghost\" type=\"submit\">Sign out</button></form>",
                esc(&validate::initials(&u.display_name)),
                esc(&u.display_name),
                esc(csrf)
            )
        }
        None => "<a class=\"button ghost\" href=\"/signin\">Sign in</a><a class=\"button primary\" href=\"/signup\">Sign up</a>".to_string(),
    };
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <meta name=\"color-scheme\" content=\"light dark\">\n<title>{} · TuraOffice</title>\n<link rel=\"stylesheet\" href=\"/style.css\">\n</head>\n<body>\n\
         <a class=\"skip\" href=\"#main\">Skip to content</a>\n\
         <header class=\"top\"><div class=\"wrap top-row\">\
         <a class=\"brand\" href=\"/\">{TURA_MARK}<span>TuraOffice</span></a>\
         <nav aria-label=\"Main\"><ul>{nav}</ul></nav>\
         <div class=\"auth\">{auth}</div>\
         </div></header>\n<main id=\"main\">\n{main}\n</main>\n\
         <footer class=\"foot\"><div class=\"wrap\"><p>TuraOffice: TuraWord, TuraPPT and TuraExcel, by Turacoz. One account for all three.</p></div></footer>\n</body>\n</html>\n",
        esc(title)
    )
}

pub(crate) fn notice(kind: &str, text: &str) -> String {
    let role = if kind == "error" { "alert" } else { "status" };
    format!("<p class=\"notice {kind}\" role=\"{role}\">{}</p>", esc(text))
}

/// Installers in the downloads folder: (app id, file name), newest name first within an app.
pub fn installers(dir: &FsPath) -> Vec<(&'static str, String)> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(&'static str, String)> = rd
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.'))
        .filter_map(|n| installer_app(&n).map(|a| (a, n)))
        .collect();
    out.sort_by(|a, b| a.0.cmp(b.0).then(b.1.cmp(&a.1)));
    out
}

/// Which app an installer's file name belongs to: `turappt…` is TuraPPT, `turaexcel…` TuraExcel,
/// `turaword…` and `wordcraft…` are TuraWord.
pub fn installer_app(name: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    let kind = [".dmg", ".pkg", ".msi", ".exe", ".zip", ".appimage", ".deb", ".rpm", ".tar.gz", ".flatpak"];
    if !kind.iter().any(|k| n.ends_with(k)) {
        return None;
    }
    // A browser version's zip (`turappt-web-…`, `wordcraft-web-…`) goes to /app/, not to the
    // installers.
    if n.contains("-web-") || n.contains("-web.") {
        return None;
    }
    if n.starts_with("turappt") {
        Some("turappt")
    } else if n.starts_with("turaexcel") {
        Some("turaexcel")
    } else if n.starts_with("turaword") || n.starts_with("wordcraft") {
        Some("turaword")
    } else {
        None
    }
}

/// What a download button says for an installer's file name: the system and the kind of package,
/// from the names the release builds use (`turappt-0.20.1-macos-universal.dmg`,
/// `turaword-0.20.1-windows-x64.msi`, `…-windows-x64-portable.zip`, `turaword-cli-…`).
pub fn installer_label(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    let cli = n.contains("-cli-");
    let system = if n.contains("macos") || n.ends_with(".dmg") || n.ends_with(".pkg") {
        if n.contains("universal") { "macOS (Apple silicon and Intel)" } else { "macOS" }
    } else if n.contains("windows") || n.ends_with(".msi") || n.ends_with(".exe") {
        "Windows"
    } else if n.contains("linux") || [".deb", ".rpm", ".appimage", ".flatpak"].iter().any(|k| n.ends_with(k)) {
        "Linux"
    } else {
        return format!("Download {name}");
    };
    let kind = if cli {
        "command-line tools"
    } else if n.ends_with(".msi") || n.ends_with(".exe") || n.ends_with(".pkg") {
        "installer"
    } else if n.ends_with(".dmg") {
        "disk image"
    } else if n.ends_with("-portable.zip") {
        "portable, no install"
    } else {
        return format!("Download for {system}");
    };
    format!("Download for {system}: {kind}")
}

/// A file name that names a file inside the folder: no separators, no parent, no hidden files.
fn plain_file_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\']) && !name.chars().any(char::is_control) && name.len() <= 200
}

/// What an app is for, and three things it does.
fn app_blurb(id: &str) -> (&'static str, [&'static str; 3]) {
    match id {
        "turappt" => (
            "Build and present slide decks: themes, layouts, animations and transitions, charts and tables, presenter view on a second screen, and export to PDF.",
            ["Opens and saves .pptx", "Presenter view and slide show", "Vector PDF export and printing"],
        ),
        "turaexcel" => (
            "Work with spreadsheets: formulas and functions, charts, tables, sorting and filters, pivot tables, and export to PDF.",
            ["Opens and saves .xlsx", "Formulas, charts and pivot tables", "PDF export and printing"],
        ),
        _ => (
            "Write, edit and share documents: styles, tables, track changes, comments, references, and export to PDF.",
            ["Opens and saves .docx", "Track changes and comments", "PDF export and printing"],
        ),
    }
}

/// A signed-in account's card for an app: open it in the browser and its installers, or why not.
fn app_card(id: &str, u: &User, downloads: &[(&'static str, String)]) -> String {
    let (blurb, points) = app_blurb(id);
    let mut li = String::new();
    for p in points {
        let _ = write!(li, "<li>{}</li>", esc(p));
    }
    let name = app_name(id);
    let (title, body) = if !u.may_use(id) {
        (
            format!("{}<span>{name}</span><span class=\"tag no\">No access</span>", mark(id)),
            format!("<p class=\"hint\">Your account can't use {name} yet. Ask an administrator for access.</p>"),
        )
    } else {
        let path = crate::web::app_path(id);
        let files: Vec<&String> = downloads.iter().filter(|(a, _)| *a == id).map(|(_, n)| n).collect();
        let installers = if files.is_empty() {
            "<p class=\"hint\">No installer is on this server yet. Ask an administrator.</p>".to_string()
        } else {
            let mut s = format!("<h4>Install {name}</h4><ul class=\"files\">");
            for f in files {
                let _ = write!(
                    s,
                    "<li><a class=\"button\" href=\"/downloads/{0}\" download>{1}</a> <span class=\"hint\">{0}</span></li>",
                    esc(f),
                    esc(&installer_label(f))
                );
            }
            s.push_str("</ul>");
            s
        };
        (
            format!("<a class=\"card-link\" href=\"{path}\">{}<span>{name}</span></a>", mark(id)),
            format!("<p><a class=\"button primary\" href=\"{path}\">Open {name} in the browser</a></p>{installers}"),
        )
    };
    format!("<article class=\"card app-card\" id=\"{id}\"><h3>{title}</h3><p>{}</p><ul class=\"points\">{li}</ul>{body}</article>", esc(blurb))
}

/// The signed-out introduction to an app: what it is, no links into it.
fn app_intro(id: &str) -> String {
    let (blurb, _) = app_blurb(id);
    format!("<article class=\"card app-card\" id=\"{id}\"><h3>{}<span>{}</span></h3><p>{}</p></article>", mark(id), app_name(id), esc(blurb))
}

async fn home<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap) -> Response {
    let v = match visitor(&app, &headers).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let main = match &v {
        None => {
            let mut intro = String::new();
            for (id, _) in APPS {
                intro.push_str(&app_intro(id));
            }
            format!(
                "<section class=\"hero\"><div class=\"wrap hero-row\"><div class=\"hero-text\">\
                 <p class=\"eyebrow\">Documents, presentations and spreadsheets</p>\
                 <h1>TuraOffice: one account for TuraWord, TuraPPT and TuraExcel.</h1>\
                 <p class=\"lead\">Write documents in TuraWord, build presentations in TuraPPT and work with spreadsheets in TuraExcel, on your computer or in the browser. Sign in once and every app knows you.</p>\
                 <div class=\"actions\"><a class=\"button primary big\" href=\"/signin\">Sign in</a><a class=\"button ghost big\" href=\"/signup\">Create your account</a></div>\
                 <p class=\"note\">Sign in to open the apps in the browser and to download the installers.</p></div>\
                 <div class=\"hero-art\" aria-hidden=\"true\"><div class=\"tile\">{WORD_MARK}<span>TuraWord</span></div><div class=\"tile\">{PPT_MARK}<span>TuraPPT</span></div><div class=\"tile\">{EXCEL_MARK}<span>TuraExcel</span></div></div>\
                 </div></section>\
                 <section class=\"apps\" id=\"apps\"><div class=\"wrap\"><h2>The apps</h2><div class=\"cards three\">{intro}</div></div></section>\
                 <section class=\"why\"><div class=\"wrap\"><h2>How accounts work</h2><div class=\"cards three\">\
                 <article class=\"card\"><h3>One sign-in</h3><p>The same email and password open every TuraOffice app, on the desktop and in the browser.</p></article>\
                 <article class=\"card\"><h3>Access by app</h3><p>Administrators choose which apps each person may use.</p></article>\
                 <article class=\"card\"><h3>Your files stay yours</h3><p>Documents are saved on your own computer, or on the TuraOffice server when you share them with people you choose.</p></article>\
                 </div></div></section>"
            )
        }
        Some(v) => {
            let downloads = app.downloads.as_deref().map(installers).unwrap_or_default();
            let mut cards = String::new();
            for (id, _) in APPS {
                cards.push_str(&app_card(id, &v.user, &downloads));
            }
            format!(
                "<section class=\"apps signed-in\" id=\"apps\"><div class=\"wrap\">\
                 <h1>Welcome, {}</h1><p class=\"lead\">Choose an app to open it in the browser, or download it for your computer.</p>\
                 <div class=\"cards three\">{cards}</div>\
                 <p class=\"documents-link\"><a class=\"button\" href=\"/documents\">Your shared documents</a> Documents, presentations and workbooks on the server: yours and those shared with you.</p>\
                 <p class=\"note\">Signed in as {}. <a href=\"/account\">Your account</a></p></div></section>",
                esc(&v.user.display_name),
                esc(&v.user.email)
            )
        }
    };
    html(StatusCode::OK, page("Home", v.as_ref().map(|v| (&v.user, v.csrf.as_str())), &main))
}

async fn style() -> Response {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8"), (header::CACHE_CONTROL, "public, max-age=3600")], STYLE).into_response()
}

#[derive(serde::Deserialize, Default)]
struct NextQuery {
    #[serde(default)]
    next: Option<String>,
}

fn signin_form(next: &str, email: &str, message: Option<&str>) -> String {
    format!(
        "<section class=\"narrow\"><h1>Sign in</h1>{}\
         <form method=\"post\" action=\"/signin\" class=\"stack\">\
         <input type=\"hidden\" name=\"next\" value=\"{}\">\
         <label for=\"email\">Email</label><input id=\"email\" name=\"email\" type=\"email\" autocomplete=\"username\" required value=\"{}\"{}>\
         <label for=\"password\">Password</label><input id=\"password\" name=\"password\" type=\"password\" autocomplete=\"current-password\" required>\
         <button class=\"button primary\" type=\"submit\">Sign in</button></form>\
         <p class=\"hint\">New here? <a href=\"/signup\">Create an account</a>.</p></section>",
        message.map(|m| notice("error", m)).unwrap_or_default(),
        esc(next),
        esc(email),
        if email.is_empty() { " autofocus" } else { "" }
    )
}

async fn signin_page<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Query(q): Query<NextQuery>) -> Response {
    let next = local_path(q.next.as_deref().unwrap_or("/")).to_string();
    match visitor(&app, &headers).await {
        Ok(Some(_)) => redirect(&next),
        Ok(None) => html(StatusCode::OK, page("Sign in", None, &signin_form(&next, "", None))),
        Err(r) => *r,
    }
}

async fn signin<S: Store>(
    State(app): State<Arc<App<S>>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(f): Form<Fields>,
) -> Response {
    if !same_site(&headers) {
        return forbidden_form();
    }
    let next = local_path(field(&f, "next")).to_string();
    let email = field(&f, "email").to_string();
    let refuse = |status: StatusCode, m: &str| html(status, page("Sign in", None, &signin_form(&next, &email, Some(m))));
    let user = match check_sign_in(&app, peer, &email, field(&f, "password").to_string(), None).await {
        SignIn::Ok(u) => u,
        SignIn::Blocked => {
            return refuse(StatusCode::TOO_MANY_REQUESTS, "Too many failed sign-ins. Wait a while and try again.");
        }
        SignIn::Wrong => return refuse(StatusCode::UNAUTHORIZED, WRONG_LOGIN),
        SignIn::Disabled => {
            return refuse(StatusCode::FORBIDDEN, "This account is disabled. Ask an administrator.");
        }
        SignIn::NoApp(m) => return refuse(StatusCode::FORBIDDEN, &m),
        SignIn::Failed(_) => {
            return refuse(StatusCode::SERVICE_UNAVAILABLE, "The account service is unavailable. Try again later.");
        }
    };
    match new_session(&app, &user).await {
        Ok(token) => redirect_with_cookie(&next, session_cookie(&token, &headers)),
        Err(_) => refuse(StatusCode::SERVICE_UNAVAILABLE, "The account service is unavailable. Try again later."),
    }
}

fn signup_form(mode: Signup, f: Option<&Fields>, message: Option<(&str, bool)>) -> String {
    if mode == Signup::Closed {
        return "<section class=\"narrow\"><h1>Sign up</h1><p>New accounts are made by an administrator. Ask yours for one.</p>\
                <p class=\"hint\">Have an account? <a href=\"/signin\">Sign in</a>.</p></section>"
            .to_string();
    }
    let get = |k: &str| f.map_or("", |f| field(f, k));
    let (msg, on_invite) = match message {
        Some((m, invite)) => (notice("error", m), invite),
        None => (String::new(), false),
    };
    let invite = if mode == Signup::Invite {
        format!(
            "<label for=\"invite\">Invite code</label><input id=\"invite\" name=\"invite_code\" autocomplete=\"off\" required placeholder=\"TURA-XXXX-XXXX-XXXX-XXXX\" value=\"{}\"{}{}>\
             <p class=\"hint\" id=\"invite-help\">An administrator gives you this code.</p>",
            esc(get("invite_code")),
            if on_invite { " autofocus aria-invalid=\"true\"" } else { "" },
            " aria-describedby=\"invite-help\""
        )
    } else {
        String::new()
    };
    format!(
        "<section class=\"narrow\"><h1>Create your account</h1><p>One account for TuraWord, TuraPPT and TuraExcel.</p>{msg}\
         <form method=\"post\" action=\"/signup\" class=\"stack\">\
         <label for=\"name\">Your name</label><input id=\"name\" name=\"display_name\" autocomplete=\"name\" required maxlength=\"100\" value=\"{}\"{}>\
         <label for=\"email\">Email</label><input id=\"email\" name=\"email\" type=\"email\" autocomplete=\"email\" required value=\"{}\">\
         <label for=\"password\">Password</label><input id=\"password\" name=\"password\" type=\"password\" autocomplete=\"new-password\" required minlength=\"8\" aria-describedby=\"pw-help\">\
         <p class=\"hint\" id=\"pw-help\">At least 8 characters.</p>\
         {invite}\
         <button class=\"button primary\" type=\"submit\">Create account</button></form>\
         <p class=\"hint\">Have an account? <a href=\"/signin\">Sign in</a>.</p></section>",
        esc(get("display_name")),
        if message.is_none() { " autofocus" } else { "" },
        esc(get("email")),
    )
}

async fn signup_page<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap) -> Response {
    match visitor(&app, &headers).await {
        Ok(Some(_)) => redirect("/account"),
        Ok(None) => html(StatusCode::OK, page("Sign up", None, &signup_form(app.signup, None, None))),
        Err(r) => *r,
    }
}

async fn signup<S: Store>(
    State(app): State<Arc<App<S>>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(f): Form<Fields>,
) -> Response {
    if !same_site(&headers) {
        return forbidden_form();
    }
    let code = Some(field(&f, "invite_code")).filter(|c| !c.trim().is_empty());
    let user = match do_register(&app, peer, field(&f, "email"), field(&f, "password").to_string(), field(&f, "display_name"), code).await {
        Ok(u) => u,
        Err(r) => {
            return html(r.status, page("Sign up", None, &signup_form(app.signup, Some(&f), Some((&r.message, r.bad_invite)))));
        }
    };
    match new_session(&app, &user).await {
        Ok(token) => redirect_with_cookie("/account?done=welcome", session_cookie(&token, &headers)),
        Err(_) => redirect("/signin"),
    }
}

async fn signout<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Form(f): Form<Fields>) -> Response {
    let v = match visitor(&app, &headers).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if let Some(v) = v {
        if !same_site(&headers) || field(&f, "csrf") != v.csrf {
            return forbidden_form();
        }
        if let Err(e) = app.store.delete_session(v.token_hash).await {
            return unavailable(e);
        }
    }
    redirect_with_cookie("/", clear_cookie(&headers))
}

#[derive(serde::Deserialize, Default)]
struct DoneQuery {
    #[serde(default)]
    done: Option<String>,
}

/// Fixed messages a redirect may ask a page to show (never text from the request).
fn done_text(key: &str) -> Option<&'static str> {
    Some(match key {
        "welcome" => "Your account is ready. Welcome!",
        "name" => "Your name is changed.",
        "password" => "Your password is changed. Other devices are signed out.",
        "apps" => "App access is changed.",
        "role" => "The role is changed.",
        "disabled" => "The account is disabled and signed out everywhere.",
        "enabled" => "The account is enabled.",
        "reset" => "The password is set and the account is signed out everywhere.",
        "deleted" => "The account is deleted.",
        "revoked" => "The invite is revoked.",
        "assist_key" => "Your API key is saved. It is stored encrypted and is never shown again.",
        "assist_removed" => "The API key is removed.",
        "assist_preferred" => "Your preferred AI provider is saved.",
        "assist_on" => "The AI assistant is turned on for the account.",
        "assist_off" => "The AI assistant is turned off for the account.",
        "assist_consent" => "Thank you: your consent is recorded. You can withdraw it here at any time.",
        "assist_withdrawn" => "Your consent is withdrawn. The AI assistant won't send anything for you until you agree again.",
        "assist_org" => "The AI assistant settings for everyone are saved.",
        "org_settings" => "The sharing and online resources settings are saved.",
        "template_manager_on" => "The account may now manage the organisation's templates.",
        "template_manager_off" => "The account no longer manages templates.",
        "canva_org" => "The Canva setting for everyone is saved.",
        "canva_credentials" => "The Canva credentials are saved. The client secret is stored encrypted and is never shown again.",
        "canva_credentials_removed" => "The saved Canva credentials are removed.",
        "canva_on" => "Canva is turned on for the account.",
        "canva_off" => "Canva is turned off for the account.",
        "canva_disconnected" => "Canva is disconnected from your account.",
        "connector_disconnected" => "Claude is disconnected from your account. Also remove the connector in Claude.",
        _ => return None,
    })
}

/// Checks that a post comes from this site with the visitor's form token; the visitor, or the
/// answer to give instead.
pub(crate) async fn posted<S: Store>(app: &App<S>, headers: &HeaderMap, f: &Fields, back: &str) -> Result<Visitor, Early> {
    let Some(v) = visitor(app, headers).await? else {
        return Err(Box::new(redirect(&format!("/signin?next={back}"))));
    };
    if !same_site(headers) || field(f, "csrf") != v.csrf {
        return Err(Box::new(forbidden_form()));
    }
    Ok(v)
}

/// The account page with `message`, its AI assistant section read from the store.
pub(crate) async fn account_html<S: Store>(app: &App<S>, v: &Visitor, status: StatusCode, message: Option<String>) -> Response {
    let manager = crate::templates::manages(&app.store, &v.user).await.unwrap_or(false);
    let link = if manager {
        "<h2>Templates</h2><p>You manage the organisation's templates. <a href=\"/admin/templates\">Open the template library</a>.</p>"
    } else {
        ""
    };
    let canva = match crate::canva::account_section(app, v).await {
        Ok(c) => c,
        Err(r) => return *r,
    };
    match crate::assist::account_section(app, v).await.map(|a| format!("{link}{a}{canva}")) {
        Ok(assist) => html(status, page("Your account", Some((&v.user, &v.csrf)), &account_page_body(v, message, &assist))),
        Err(r) => *r,
    }
}

fn account_page_body(v: &Visitor, message: Option<String>, assist: &str) -> String {
    let u = &v.user;
    let mut apps = String::new();
    for (id, _) in APPS {
        let ok = u.may_use(id);
        let _ = write!(
            apps,
            "<li class=\"{}\">{}{}<span class=\"tag\">{}</span></li>",
            if ok { "yes" } else { "no" },
            mark(id),
            app_name(id),
            if ok { "Allowed" } else { "No access" }
        );
    }
    let csrf = esc(&v.csrf);
    format!(
        "<section class=\"narrow wide\"><h1>Your account</h1>{}\
         <dl class=\"facts\"><dt>Name</dt><dd>{}</dd><dt>Email</dt><dd>{}</dd><dt>Role</dt><dd>{}</dd></dl>\
         <h2>Apps</h2><ul class=\"apps-list\">{apps}</ul>\
         <h2>Change your name</h2>\
         <form method=\"post\" action=\"/account/name\" class=\"stack\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
         <label for=\"name\">Name</label><input id=\"name\" name=\"display_name\" required maxlength=\"100\" value=\"{}\">\
         <button class=\"button\" type=\"submit\">Save name</button></form>\
         <h2>Change your password</h2>\
         <form method=\"post\" action=\"/account/password\" class=\"stack\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
         <label for=\"old\">Current password</label><input id=\"old\" name=\"old\" type=\"password\" autocomplete=\"current-password\" required>\
         <label for=\"new\">New password</label><input id=\"new\" name=\"new\" type=\"password\" autocomplete=\"new-password\" required minlength=\"8\">\
         <button class=\"button\" type=\"submit\">Change password</button></form>{assist}</section>",
        message.unwrap_or_default(),
        esc(&u.display_name),
        esc(&u.email),
        u.role.label(),
        esc(&u.display_name),
    )
}

async fn account_page<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Query(q): Query<DoneQuery>) -> Response {
    let v = match visitor(&app, &headers).await {
        Ok(Some(v)) => v,
        Ok(None) => return redirect("/signin?next=/account"),
        Err(r) => return *r,
    };
    let message = q.done.as_deref().and_then(done_text).map(|t| notice("ok", t));
    account_html(&app, &v, StatusCode::OK, message).await
}

async fn account_name<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Form(f): Form<Fields>) -> Response {
    let v = match posted(&app, &headers, &f, "/account").await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let name = match validate::display_name(field(&f, "display_name")) {
        Ok(n) => n,
        Err(m) => return account_html(&app, &v, StatusCode::BAD_REQUEST, Some(notice("error", m))).await,
    };
    match app.store.set_display_name(v.user.id, &name).await {
        Ok(_) => redirect("/account?done=name"),
        Err(e) => unavailable(e),
    }
}

async fn account_password<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Form(f): Form<Fields>) -> Response {
    let v = match posted(&app, &headers, &f, "/account").await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let new = field(&f, "new").to_string();
    if let Err(m) = validate::password(&new) {
        return account_html(&app, &v, StatusCode::BAD_REQUEST, Some(notice("error", m))).await;
    }
    let stored = match app.store.password_hash(v.user.id).await {
        Ok(Some(h)) => h,
        Ok(None) => return redirect("/signin"),
        Err(e) => return unavailable(e),
    };
    let old = field(&f, "old").to_string();
    let ok = tokio::task::spawn_blocking(move || crypto::verify_password(&old, &stored)).await.unwrap_or(false);
    if !ok {
        return account_html(&app, &v, StatusCode::FORBIDDEN, Some(notice("error", "The current password is wrong."))).await;
    }
    let Ok(h) = hash(new).await else {
        return account_html(&app, &v, StatusCode::INTERNAL_SERVER_ERROR, Some(notice("error", "Something went wrong. Try again."))).await;
    };
    match app.store.set_password(v.user.id, &h, Some(v.token_hash)).await {
        Ok(_) => redirect("/account?done=password"),
        Err(e) => unavailable(e),
    }
}

fn app_checkboxes(name_prefix: &str, chosen: &[String], disabled: bool) -> String {
    let mut s = String::new();
    for (id, _) in APPS {
        let on = chosen.iter().any(|c| c == id);
        let _ = write!(
            s,
            "<label class=\"check\"><input type=\"checkbox\" name=\"apps\" value=\"{id}\" id=\"{name_prefix}-{id}\"{}{}> {}</label>",
            if on { " checked" } else { "" },
            if disabled { " disabled" } else { "" },
            app_name(id)
        );
    }
    s
}

fn user_row(me: &User, a: &Account, csrf: &str, template_manager: bool, canva_off: bool) -> String {
    let u = &a.user;
    let id = u.id;
    let can = me.may_manage(u) && u.id != me.id;
    let status = if a.disabled { "<span class=\"tag no\">Disabled</span>" } else { "<span class=\"tag yes\">Active</span>" };
    let last = a.last_login_at.map_or_else(|| "never".to_string(), when);
    let hidden = format!("<input type=\"hidden\" name=\"csrf\" value=\"{}\">", esc(csrf));
    let apps = if u.is_superadmin() {
        "<span class=\"hint\">Every app</span>".to_string()
    } else if me.may_manage(u) {
        format!(
            "<form method=\"post\" action=\"/admin/users/{id}/apps\" class=\"inline\">{hidden}{}<button class=\"button small\" type=\"submit\" aria-label=\"Save app access for {}\">Save</button></form>",
            app_checkboxes(&format!("u{id}"), &u.apps, false),
            esc(&u.email)
        )
    } else {
        app_checkboxes(&format!("u{id}"), &u.apps, true)
    };
    let ai = if me.may_manage(u) {
        let (to, label) = if a.assist_disabled { ("yes", "Turn AI on") } else { ("no", "Turn AI off") };
        format!(
            "<form method=\"post\" action=\"/admin/users/{id}/assist\" class=\"inline\">{hidden}<input type=\"hidden\" name=\"enabled\" value=\"{to}\">\
             <span class=\"tag {}\">AI {}</span><button class=\"button small\" type=\"submit\" aria-label=\"{label} for {}\">{label}</button></form>",
            if a.assist_disabled { "no" } else { "yes" },
            if a.assist_disabled { "off" } else { "on" },
            esc(&u.email)
        )
    } else if a.assist_disabled {
        "<span class=\"tag no\">AI off</span>".to_string()
    } else {
        String::new()
    };
    let consent = match a.assist_consent {
        Some(c) if c.version == crate::assist::NOTICE_VERSION => format!("<span class=\"hint\">AI consent: {}</span>", esc(&when(c.at))),
        Some(c) => format!("<span class=\"hint\">AI consent: {} (to an earlier notice)</span>", esc(&when(c.at))),
        None => "<span class=\"hint\">AI consent: not given</span>".to_string(),
    };
    let templates = if u.is_superadmin() {
        String::new()
    } else if me.is_superadmin() {
        let (to, label) = if template_manager { ("no", "Stop managing templates") } else { ("yes", "Make template manager") };
        format!(
            "<br><form method=\"post\" action=\"/admin/users/{id}/templates\" class=\"inline\">{hidden}<input type=\"hidden\" name=\"enabled\" value=\"{to}\">\
             {}<button class=\"button small\" type=\"submit\" aria-label=\"{label}: {}\">{label}</button></form>",
            if template_manager { "<span class=\"tag yes\">Template manager</span>" } else { "" },
            esc(&u.email)
        )
    } else if template_manager {
        "<br><span class=\"tag yes\">Template manager</span>".to_string()
    } else {
        String::new()
    };
    let canva = if me.may_manage(u) {
        let (to, label) = if canva_off { ("yes", "Turn Canva on") } else { ("no", "Turn Canva off") };
        format!(
            "<br><form method=\"post\" action=\"/admin/users/{id}/canva\" class=\"inline\">{hidden}<input type=\"hidden\" name=\"enabled\" value=\"{to}\">\
             <span class=\"tag {}\">Canva {}</span> <button class=\"button small\" type=\"submit\" aria-label=\"{label}: {}\">{label}</button></form>",
            if canva_off { "no" } else { "yes" },
            if canva_off { "off" } else { "on" },
            esc(&u.email)
        )
    } else if canva_off {
        "<br><span class=\"tag no\">Canva off</span>".to_string()
    } else {
        String::new()
    };
    let apps = format!("{apps}<br>{ai}<br>{consent}{templates}{canva}");
    let role = if me.is_superadmin() && u.id != me.id {
        let mut opts = String::new();
        for r in Role::ALL {
            let _ = write!(opts, "<option value=\"{}\"{}>{}</option>", r.name(), if r == u.role { " selected" } else { "" }, r.label());
        }
        format!(
            "<form method=\"post\" action=\"/admin/users/{id}/role\" class=\"inline\">{hidden}<label class=\"sr\" for=\"role{id}\">Role of {}</label>\
             <select id=\"role{id}\" name=\"role\">{opts}</select><button class=\"button small\" type=\"submit\">Set</button></form>",
            esc(&u.email)
        )
    } else {
        u.role.label().to_string()
    };
    let mut actions = String::new();
    if can {
        let (path, label) = if a.disabled { ("enable", "Enable") } else { ("disable", "Disable") };
        let _ = write!(
            actions,
            "<form method=\"post\" action=\"/admin/users/{id}/{path}\" class=\"inline\">{hidden}<button class=\"button small\" type=\"submit\" aria-label=\"{label} {}\">{label}</button></form>",
            esc(&u.email)
        );
        let _ = write!(
            actions,
            "<form method=\"post\" action=\"/admin/users/{id}/password\" class=\"inline\">{hidden}<label class=\"sr\" for=\"pw{id}\">New password for {0}</label>\
             <input id=\"pw{id}\" name=\"password\" type=\"password\" autocomplete=\"new-password\" minlength=\"8\" required placeholder=\"New password\">\
             <button class=\"button small\" type=\"submit\" aria-label=\"Set the password of {0}\">Set password</button></form>",
            esc(&u.email)
        );
        if me.is_superadmin() {
            let _ = write!(
                actions,
                "<form method=\"post\" action=\"/admin/users/{id}/delete\" class=\"inline\">{hidden}\
                 <label class=\"check\"><input type=\"checkbox\" name=\"confirm\" value=\"yes\" required> Sure</label>\
                 <button class=\"button small danger\" type=\"submit\" aria-label=\"Delete {}\">Delete</button></form>",
                esc(&u.email)
            );
        }
    } else if u.id == me.id {
        actions.push_str("<span class=\"hint\">You</span>");
    }
    format!(
        "<tr><td><strong>{}</strong><br><span class=\"hint\">{}</span></td><td>{role}</td><td>{apps}</td><td>{status}</td><td>{}</td><td class=\"actions-cell\">{actions}</td></tr>",
        esc(&u.display_name),
        esc(&u.email),
        esc(&last)
    )
}

fn invite_row(i: &Invite, csrf: &str) -> String {
    let apps: Vec<&str> = i.apps.iter().map(|a| app_name(a)).collect();
    let revoke = if i.status() == "active" {
        format!(
            "<form method=\"post\" action=\"/admin/invites/{}/revoke\" class=\"inline\"><input type=\"hidden\" name=\"csrf\" value=\"{}\">\
             <button class=\"button small\" type=\"submit\" aria-label=\"Revoke invite {}\">Revoke</button></form>",
            i.id,
            esc(csrf),
            i.id
        )
    } else {
        String::new()
    };
    format!(
        "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}/{}</td><td>{}</td><td>{}</td><td>{revoke}</td></tr>",
        i.id,
        esc(&i.label),
        i.status(),
        i.uses,
        i.max_uses,
        i.expires_at.map_or_else(|| "never".to_string(), when),
        esc(&apps.join(", "))
    )
}

async fn admin_body<S: Store>(app: &App<S>, v: &Visitor, message: Option<String>) -> Result<String, Early> {
    let ai = crate::assist::admin_section(app, v).await?;
    let ai = format!("{ai}{}", crate::site_docs::admin_section(app, v).await?);
    let accounts = app.store.list_accounts().await.map_err(|e| Box::new(unavailable(e)))?;
    let invites = app.store.list_invites().await.map_err(|e| Box::new(unavailable(e)))?;
    let managers = app.store.template_managers().await.map_err(|e| Box::new(unavailable(e)))?;
    let canva_off = app.store.canva_disabled_accounts().await.map_err(|e| Box::new(unavailable(e)))?;
    let canva = crate::canva::admin_section(app, v).await?;
    let templates = crate::site_templates::admin_section(app, v).await?;
    let mut counts = BTreeMap::new();
    for a in &accounts {
        *counts.entry(a.user.role).or_insert(0usize) += 1;
    }
    let mut users = String::new();
    for a in &accounts {
        users.push_str(&user_row(&v.user, a, &v.csrf, managers.contains(&a.user.id), canva_off.contains(&a.user.id)));
    }
    let mut inv = String::new();
    for i in &invites {
        inv.push_str(&invite_row(i, &v.csrf));
    }
    if inv.is_empty() {
        inv.push_str("<tr><td colspan=\"7\" class=\"hint\">No invites yet.</td></tr>");
    }
    let csrf = esc(&v.csrf);
    let scope = if v.user.is_superadmin() {
        "As a superadmin you control every account: roles, app access, passwords and deleting accounts."
    } else {
        "As an administrator you manage the accounts of users and make invites. A superadmin manages administrators."
    };
    Ok(format!(
        "<section class=\"wrap admin\"><h1>Administration</h1><p>{scope}</p>{}\
         <p class=\"stats\"><span>Accounts: {}</span><span>Superadmins: {}</span><span>Administrators: {}</span><span>Sign-up: {}</span></p>\
         <h2>Accounts</h2><div class=\"table-wrap\"><table><thead><tr><th scope=\"col\">Account</th><th scope=\"col\">Role</th><th scope=\"col\">Apps</th>\
         <th scope=\"col\">Status</th><th scope=\"col\">Last sign-in</th><th scope=\"col\">Actions</th></tr></thead><tbody>{users}</tbody></table></div>\
         {templates}{ai}{canva}<h2>Invites</h2>\
         <form method=\"post\" action=\"/admin/invites\" class=\"row-form\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
         <label>Uses <input name=\"uses\" type=\"number\" min=\"1\" max=\"1000\" value=\"1\"></label>\
         <label>Expires in days <input name=\"expires_days\" type=\"number\" min=\"0\" max=\"365\" value=\"7\"></label>\
         <label>Label <input name=\"label\" maxlength=\"100\" placeholder=\"Who it is for\"></label>\
         <fieldset><legend>Apps</legend>{}</fieldset>\
         <button class=\"button primary\" type=\"submit\">Make invite</button></form>\
         <div class=\"table-wrap\"><table><thead><tr><th scope=\"col\">#</th><th scope=\"col\">Label</th><th scope=\"col\">Status</th><th scope=\"col\">Uses</th>\
         <th scope=\"col\">Expires</th><th scope=\"col\">Apps</th><th scope=\"col\"><span class=\"sr\">Actions</span></th></tr></thead><tbody>{inv}</tbody></table></div></section>",
        message.unwrap_or_default(),
        accounts.len(),
        counts.get(&Role::Superadmin).unwrap_or(&0),
        counts.get(&Role::Admin).unwrap_or(&0),
        app.signup.name(),
        app_checkboxes("inv", &crate::all_apps(), false),
    ))
}

async fn admin_visitor<S: Store>(app: &App<S>, headers: &HeaderMap) -> Result<Visitor, Early> {
    match visitor(app, headers).await? {
        Some(v) if v.user.is_admin() => Ok(v),
        Some(v) => Err(Box::new(html(
            StatusCode::FORBIDDEN,
            page(
                "Administration",
                Some((&v.user, &v.csrf)),
                "<section class=\"narrow\"><h1>Administrators only</h1><p>This page is for administrators.</p></section>",
            ),
        ))),
        None => Err(Box::new(redirect("/signin?next=/admin"))),
    }
}

async fn admin_page<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Query(q): Query<DoneQuery>) -> Response {
    let v = match admin_visitor(&app, &headers).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let message = q.done.as_deref().and_then(done_text).map(|t| notice("ok", t));
    match admin_body(&app, &v, message).await {
        Ok(body) => html(StatusCode::OK, page("Administration", Some((&v.user, &v.csrf)), &body)),
        Err(r) => *r,
    }
}

/// The administration page again with an error.
pub(crate) async fn admin_error<S: Store>(app: &App<S>, v: &Visitor, status: StatusCode, m: &str) -> Response {
    match admin_body(app, v, Some(notice("error", m))).await {
        Ok(body) => html(status, page("Administration", Some((&v.user, &v.csrf)), &body)),
        Err(r) => *r,
    }
}

/// An administrator's post: the visitor (an administrator, with a valid form token).
async fn admin_post<S: Store>(app: &App<S>, headers: &HeaderMap, f: &Fields) -> Result<Visitor, Early> {
    let v = posted(app, headers, f, "/admin").await?;
    if !v.user.is_admin() {
        return Err(admin_visitor(app, headers).await.err().unwrap_or_else(|| Box::new(forbidden_form())));
    }
    Ok(v)
}

/// The account `id` if `v` may manage it, or the page with the reason.
async fn target<S: Store>(app: &App<S>, v: &Visitor, id: i64) -> Result<Account, Early> {
    match app.store.account(id).await {
        Ok(Some(a)) if v.user.may_manage(&a.user) => Ok(a),
        Ok(Some(_)) => Err(Box::new(admin_error(app, v, StatusCode::FORBIDDEN, "Only a superadmin can change an administrator's account.").await)),
        Ok(None) => Err(Box::new(admin_error(app, v, StatusCode::NOT_FOUND, "There is no such account.").await)),
        Err(e) => Err(Box::new(unavailable(e))),
    }
}

async fn store_refusal<S: Store>(app: &App<S>, v: &Visitor, e: StoreError) -> Response {
    match e {
        StoreError::LastSuperadmin => admin_error(app, v, StatusCode::CONFLICT, crate::LAST_SUPERADMIN).await,
        e => unavailable(e),
    }
}

async fn admin_user_action<S: Store>(
    State(app): State<Arc<App<S>>>,
    headers: HeaderMap,
    Path((id, action)): Path<(i64, String)>,
    Form(f): Form<Fields>,
) -> Response {
    let v = match admin_post(&app, &headers, &f).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match action.as_str() {
        "apps" => set_apps_action(&app, &v, id, &f).await,
        "role" => set_role_action(&app, &v, id, &f).await,
        "disable" => set_disabled_action(&app, &v, id, true).await,
        "enable" => set_disabled_action(&app, &v, id, false).await,
        "password" => set_password_action(&app, &v, id, &f).await,
        "delete" => delete_action(&app, &v, id, &f).await,
        "assist" => set_assist_action(&app, &v, id, &f).await,
        "templates" => set_template_manager_action(&app, &v, id, &f).await,
        "canva" => set_canva_action(&app, &v, id, &f).await,
        _ => crate::not_found().await,
    }
}

async fn set_apps_action<S: Store>(app: &App<S>, v: &Visitor, id: i64, f: &Fields) -> Response {
    let apps = match normalize_apps(&fields(f, "apps")) {
        Ok(a) => a,
        Err(m) => return admin_error(app, v, StatusCode::BAD_REQUEST, &m).await,
    };
    if let Err(r) = target(app, v, id).await {
        return *r;
    }
    match app.store.set_apps(id, &apps).await {
        Ok(_) => {
            log::info!("account {id} may use {apps:?}, set by account {}", v.user.id);
            redirect("/admin?done=apps")
        }
        Err(e) => store_refusal(app, v, e).await,
    }
}

async fn set_role_action<S: Store>(app: &App<S>, v: &Visitor, id: i64, f: &Fields) -> Response {
    if !v.user.is_superadmin() {
        return admin_error(app, v, StatusCode::FORBIDDEN, "Only a superadmin can change roles.").await;
    }
    if id == v.user.id {
        return admin_error(app, v, StatusCode::CONFLICT, "You can't change your own role here.").await;
    }
    let Some(role) = Role::parse(field(f, "role")) else {
        return admin_error(app, v, StatusCode::BAD_REQUEST, "Choose a role.").await;
    };
    match app.store.set_role(id, role).await {
        Ok(Some(_)) => {
            log::info!("account {id} is now {}, set by account {}", role.name(), v.user.id);
            redirect("/admin?done=role")
        }
        Ok(None) => admin_error(app, v, StatusCode::NOT_FOUND, "There is no such account.").await,
        Err(e) => store_refusal(app, v, e).await,
    }
}

async fn set_assist_action<S: Store>(app: &App<S>, v: &Visitor, id: i64, f: &Fields) -> Response {
    let enabled = match field(f, "enabled") {
        "yes" => true,
        "no" => false,
        _ => return admin_error(app, v, StatusCode::BAD_REQUEST, "Choose on or off.").await,
    };
    if let Err(r) = target(app, v, id).await {
        return *r;
    }
    match app.store.set_assist_disabled(id, !enabled).await {
        Ok(_) => {
            if !enabled {
                crate::connector::disconnect_all(app, id, "AI turned off for the account").await;
            }
            log::info!("account {id}: AI assistant {} by account {}", if enabled { "on" } else { "off" }, v.user.id);
            redirect(if enabled { "/admin?done=assist_on" } else { "/admin?done=assist_off" })
        }
        Err(e) => unavailable(e),
    }
}

async fn set_canva_action<S: Store>(app: &App<S>, v: &Visitor, id: i64, f: &Fields) -> Response {
    let enabled = match field(f, "enabled") {
        "yes" => true,
        "no" => false,
        _ => return admin_error(app, v, StatusCode::BAD_REQUEST, "Choose yes or no.").await,
    };
    match app.store.account(id).await {
        Ok(Some(a)) if v.user.may_manage(&a.user) => {}
        Ok(Some(_)) => return admin_error(app, v, StatusCode::FORBIDDEN, "You can't change this account.").await,
        Ok(None) => return admin_error(app, v, StatusCode::NOT_FOUND, "There is no such account.").await,
        Err(e) => return unavailable(e),
    }
    match app.store.set_canva_disabled(id, !enabled).await {
        Ok(true) => {
            log::info!("account {id}: Canva {} by account {}", if enabled { "on" } else { "off" }, v.user.id);
            redirect(if enabled { "/admin?done=canva_on" } else { "/admin?done=canva_off" })
        }
        Ok(false) => admin_error(app, v, StatusCode::NOT_FOUND, "There is no such account.").await,
        Err(e) => unavailable(e),
    }
}

async fn set_template_manager_action<S: Store>(app: &App<S>, v: &Visitor, id: i64, f: &Fields) -> Response {
    if !v.user.is_superadmin() {
        return admin_error(app, v, StatusCode::FORBIDDEN, "Only a superadmin can choose who manages templates.").await;
    }
    let enabled = match field(f, "enabled") {
        "yes" => true,
        "no" => false,
        _ => return admin_error(app, v, StatusCode::BAD_REQUEST, "Choose yes or no.").await,
    };
    match app.store.set_template_manager(id, enabled).await {
        Ok(true) => {
            log::info!("account {id} template manager: {enabled}, set by account {}", v.user.id);
            redirect(if enabled { "/admin?done=template_manager_on" } else { "/admin?done=template_manager_off" })
        }
        Ok(false) => admin_error(app, v, StatusCode::NOT_FOUND, "There is no such account.").await,
        Err(e) => unavailable(e),
    }
}

async fn set_disabled_action<S: Store>(app: &App<S>, v: &Visitor, id: i64, disable: bool) -> Response {
    if disable && id == v.user.id {
        return admin_error(app, v, StatusCode::CONFLICT, "You can't disable your own account.").await;
    }
    if let Err(r) = target(app, v, id).await {
        return *r;
    }
    match app.store.set_disabled(id, disable).await {
        Ok(_) => {
            log::info!("account {id} {} by account {}", if disable { "disabled" } else { "enabled" }, v.user.id);
            redirect(if disable { "/admin?done=disabled" } else { "/admin?done=enabled" })
        }
        Err(e) => store_refusal(app, v, e).await,
    }
}

async fn set_password_action<S: Store>(app: &App<S>, v: &Visitor, id: i64, f: &Fields) -> Response {
    if id == v.user.id {
        return redirect("/account");
    }
    let password = field(f, "password").to_string();
    if let Err(m) = validate::password(&password) {
        return admin_error(app, v, StatusCode::BAD_REQUEST, m).await;
    }
    if let Err(r) = target(app, v, id).await {
        return *r;
    }
    let Ok(h) = hash(password).await else {
        return admin_error(app, v, StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong. Try again.").await;
    };
    match app.store.set_password(id, &h, None).await {
        Ok(_) => {
            log::info!("password of account {id} set by account {}", v.user.id);
            redirect("/admin?done=reset")
        }
        Err(e) => store_refusal(app, v, e).await,
    }
}

async fn delete_action<S: Store>(app: &App<S>, v: &Visitor, id: i64, f: &Fields) -> Response {
    if !v.user.is_superadmin() {
        return admin_error(app, v, StatusCode::FORBIDDEN, "Only a superadmin can delete accounts.").await;
    }
    if id == v.user.id {
        return admin_error(app, v, StatusCode::CONFLICT, "You can't delete your own account.").await;
    }
    if field(f, "confirm") != "yes" {
        return admin_error(app, v, StatusCode::BAD_REQUEST, "Tick Sure to delete an account.").await;
    }
    match app.store.delete_user(id).await {
        Ok(true) => {
            log::info!("account {id} deleted by account {}", v.user.id);
            redirect("/admin?done=deleted")
        }
        Ok(false) => admin_error(app, v, StatusCode::NOT_FOUND, "There is no such account.").await,
        Err(e) => store_refusal(app, v, e).await,
    }
}

async fn admin_invite_create<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Form(f): Form<Fields>) -> Response {
    let v = match admin_post(&app, &headers, &f).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let num = |k: &str| field(&f, k).trim().parse::<i64>().ok();
    let uses = num("uses").map(|n| i32::try_from(n).unwrap_or(i32::MAX));
    let days = num("expires_days").map(|n| u32::try_from(n.max(0)).unwrap_or(u32::MAX));
    let (max_uses, expires_in, label) = match invite_settings(uses, days, Some(field(&f, "label"))) {
        Ok(s) => s,
        Err(m) => return admin_error(&app, &v, StatusCode::BAD_REQUEST, m).await,
    };
    let apps = match normalize_apps(&fields(&f, "apps")) {
        Ok(a) if !a.is_empty() => a,
        Ok(_) => {
            return admin_error(&app, &v, StatusCode::BAD_REQUEST, "Choose at least one app for the invite.").await;
        }
        Err(m) => return admin_error(&app, &v, StatusCode::BAD_REQUEST, &m).await,
    };
    let Ok((code, code_hash)) = crypto::new_invite_code() else {
        return admin_error(&app, &v, StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong. Try again.").await;
    };
    match app.store.create_invite(NewInvite { code_hash, label, created_by: Some(v.user.id), expires_in, max_uses, apps }).await {
        Ok(i) => {
            log::info!("invite {} created by account {}", i.id, v.user.id);
            // Shown in this answer only: the server keeps the code's hash.
            let shown = format!(
                "<div class=\"notice ok code\" role=\"status\"><p>Invite {} is ready. Send this code to the person you invite; it is shown only now:</p>\
                 <p><output class=\"code-value\">{}</output></p></div>",
                i.id,
                esc(&code)
            );
            match admin_body(&app, &v, Some(shown)).await {
                Ok(body) => html(StatusCode::CREATED, page("Administration", Some((&v.user, &v.csrf)), &body)),
                Err(r) => *r,
            }
        }
        Err(e) => store_refusal(&app, &v, e).await,
    }
}

async fn admin_invite_revoke<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(id): Path<i64>, Form(f): Form<Fields>) -> Response {
    let v = match admin_post(&app, &headers, &f).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match app.store.revoke_invite(id).await {
        Ok(Some(_)) => {
            log::info!("invite {id} revoked by account {}", v.user.id);
            redirect("/admin?done=revoked")
        }
        Ok(None) => admin_error(&app, &v, StatusCode::NOT_FOUND, "There is no such invite.").await,
        Err(e) => store_refusal(&app, &v, e).await,
    }
}

async fn download<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Path(name): Path<String>) -> Response {
    let v = match visitor(&app, &headers).await {
        Ok(Some(v)) => v,
        Ok(None) => return redirect("/signin?next=/%23apps"),
        Err(r) => return *r,
    };
    let (Some(dir), Some(for_app)) = (app.downloads.as_deref(), installer_app(&name)) else {
        return crate::not_found().await;
    };
    if !plain_file_name(&name) {
        return crate::not_found().await;
    }
    if !v.user.may_use(for_app) {
        let body = format!(
            "<section class=\"narrow\"><h1>No access</h1><p>Your account can't use {}. Ask an administrator for access.</p></section>",
            app_name(for_app)
        );
        return html(StatusCode::FORBIDDEN, page("No access", Some((&v.user, &v.csrf)), &body));
    }
    let path: PathBuf = dir.join(&name);
    let file = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(_) => return crate::not_found().await,
    };
    let len = file.metadata().await.map(|m| m.len()).ok();
    log::info!("account {} downloads {name}", v.user.id);
    let mut r = Body::from_stream(tokio_util::io::ReaderStream::new(file)).into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", name.replace('"', ""))) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    if let Some(len) = len {
        h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    }
    r
}

/// The website's routes.
pub fn routes<S: Store>() -> Router<Arc<App<S>>> {
    Router::new()
        .route("/", get(home::<S>))
        .route("/style.css", get(style))
        .route("/signin", get(signin_page::<S>).post(signin::<S>))
        .route("/signup", get(signup_page::<S>).post(signup::<S>))
        .route("/signout", post(signout::<S>))
        .route("/account", get(account_page::<S>))
        .route("/account/name", post(account_name::<S>))
        .route("/account/password", post(account_password::<S>))
        .route("/admin", get(admin_page::<S>))
        .route("/admin/users/{id}/{action}", post(admin_user_action::<S>))
        .route("/admin/invites", post(admin_invite_create::<S>))
        .route("/admin/invites/{id}/revoke", post(admin_invite_revoke::<S>))
        .route("/downloads/{name}", get(download::<S>))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_is_escaped() {
        assert_eq!(esc("<a href=\"x\">'&'</a>"), "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;");
    }

    #[test]
    fn only_local_paths_are_followed_after_sign_in() {
        assert_eq!(local_path("/admin"), "/admin");
        for bad in ["https://evil.example", "//evil.example", "/\\evil", "javascript:x", "", "/a\nb"] {
            assert_eq!(local_path(bad), "/", "{bad:?}");
        }
    }

    #[test]
    fn download_buttons_name_the_system_and_the_package() {
        assert_eq!(installer_label("turappt-0.20.1-macos-universal.dmg"), "Download for macOS (Apple silicon and Intel): disk image");
        assert_eq!(installer_label("turaword-0.20.1-windows-x64.msi"), "Download for Windows: installer");
        assert_eq!(installer_label("turaword-0.20.1-windows-x64-portable.zip"), "Download for Windows: portable, no install");
        assert_eq!(installer_label("turaword-cli-0.20.1-macos-universal.zip"), "Download for macOS (Apple silicon and Intel): command-line tools");
        assert_eq!(installer_label("turappt-0.20.1-linux-x86_64.deb"), "Download for Linux");
        assert_eq!(installer_label("turaexcel-0.21.0-windows-x64-portable.zip"), "Download for Windows: portable, no install");
        assert_eq!(installer_label("turappt-setup.zip"), "Download turappt-setup.zip");
    }

    #[test]
    fn installers_belong_to_their_app_and_names_stay_in_the_folder() {
        assert_eq!(installer_app("turappt-0.20.0-macos-universal.dmg"), Some("turappt"));
        assert_eq!(installer_app("turaexcel-0.21.0-windows-x64.msi"), Some("turaexcel"));
        assert_eq!(installer_app("turaexcel-cli-0.21.0-macos-universal.zip"), Some("turaexcel"));
        assert_eq!(installer_app("turaexcel-web-0.21.0.zip"), None);
        assert_eq!(installer_app("TuraWord-1.0.msi"), Some("turaword"));
        assert_eq!(installer_app("wordcraft-cli-0.20.0-macos-universal.zip"), Some("turaword"));
        assert_eq!(installer_app("turappt-notes.txt"), None);
        assert_eq!(installer_app("other.dmg"), None);
        // Browser versions go to /app/, never to the installers.
        assert_eq!(installer_app("turappt-web-0.20.0.zip"), None);
        assert_eq!(installer_app("wordcraft-web-0.20.0.zip"), None);
        assert!(plain_file_name("turappt.dmg"));
        for bad in ["../turappt.dmg", "a/turappt.dmg", ".turappt.dmg", "a\\b.dmg", ""] {
            assert!(!plain_file_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn the_session_cookie_is_read_among_others() {
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, HeaderValue::from_static("a=1; tura_session=abc ; b=2"));
        assert_eq!(cookie_token(&h).as_deref(), Some("abc"));
        assert_eq!(cookie_token(&HeaderMap::new()), None);
    }

    #[test]
    fn posts_from_other_sites_are_refused() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_static("accounts.example.com"));
        assert!(same_site(&h));
        h.insert(header::ORIGIN, HeaderValue::from_static("https://accounts.example.com"));
        assert!(same_site(&h));
        h.insert(header::ORIGIN, HeaderValue::from_static("https://evil.example"));
        assert!(!same_site(&h));
        let mut h2 = HeaderMap::new();
        h2.insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        assert!(!same_site(&h2));
    }

    #[test]
    fn form_tokens_follow_the_session() {
        assert_eq!(csrf_token("a"), csrf_token("a"));
        assert_ne!(csrf_token("a"), csrf_token("b"));
    }

    #[test]
    fn the_cookie_is_secure_behind_https() {
        let mut h = HeaderMap::new();
        assert!(!session_cookie("t", &h).contains("Secure"));
        h.insert("x-forwarded-proto", HeaderValue::from_static("https"));
        let c = session_cookie("t", &h);
        assert!(c.contains("Secure") && c.contains("HttpOnly") && c.contains("SameSite=Lax"));
    }
}
