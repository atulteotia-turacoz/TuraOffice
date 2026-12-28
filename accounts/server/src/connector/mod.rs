//! The Claude connector (`docs/claude-connector.md`): TuraOffice as a remote MCP server that people
//! add to Claude (claude.ai, the Claude apps, Claude Code) as a custom connector, at
//! `https://<site>/mcp`.
//!
//! - [`oauth`]: an OAuth 2.1 authorization server. Claude registers itself (Dynamic Client
//!   Registration, or a Client ID Metadata Document), sends the person to `/oauth/authorize`, where
//!   they sign in to TuraOffice and allow the connection on a consent page that shows the AI notice,
//!   and exchanges the code for short-lived access tokens and rotating refresh tokens (PKCE S256,
//!   tokens kept only as SHA-256).
//! - [`mcp`]: `POST /mcp`, MCP over Streamable HTTP (JSON answers, no sessions): `initialize`,
//!   `tools/list`, `tools/call`.
//! - [`tools`]: list, read, search and create documents, and add a version to a `.docx`, only among
//!   the documents the person may open.
//!
//! Every tool call checks again that the server, the organisation, the `claude_connector` mode and
//! the person's own switch allow the AI assistant, that they may use an app, and that they agreed to
//! the current notice: turning any of these off stops the connector at the next call. Withdrawing
//! consent, or an administrator turning the assistant off for the account, also disconnects every
//! Claude client of the account. Only metadata reaches the log (account, client, tool, document id,
//! sizes, time taken), never document text.

pub mod extract;
pub mod generate;
pub mod mcp;
pub mod oauth;
pub mod tools;

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{Form, State};
use axum::http::HeaderMap;
use axum::response::Response;

use crate::assist::{Off, View};
use crate::limiter::Limiter;
use crate::site::{self, Fields, Visitor, esc, field};
use crate::{App, Store, User};

/// The scope to read documents.
pub const SCOPE_READ: &str = "documents.read";
/// The scope to create documents and add versions.
pub const SCOPE_WRITE: &str = "documents.write";
/// The scopes Claude asks for.
pub const SCOPES: &str = "documents.read documents.write";
/// Access tokens last an hour.
pub const ACCESS_TTL: Duration = Duration::from_secs(60 * 60);
/// Refresh tokens last 30 days (each use gives a new one).
pub const REFRESH_TTL: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Authorisation codes last 5 minutes.
pub const CODE_TTL: Duration = Duration::from_secs(5 * 60);
/// Tool calls per account per minute.
pub const CALLS_PER_MINUTE: u32 = 120;
/// Client registrations per address per hour.
pub const REGISTRATIONS_PER_HOUR: u32 = 30;

/// The connector's settings.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    /// The site's public address (`TURAOFFICE_PUBLIC_URL`, `https://turaoffice.turacoz.com`): the
    /// issuer and the MCP server's identity. Without it, each request's proxy headers say.
    pub public_url: Option<String>,
    /// Tests only: client metadata documents may be plain HTTP on loopback.
    pub allow_http_cimd: bool,
}

/// The connector as the server runs it.
pub struct Connector {
    pub settings: Settings,
    pub(crate) calls: Limiter,
    pub(crate) registrations: Limiter,
}

impl Connector {
    pub fn new(settings: Settings) -> Connector {
        Connector {
            settings,
            calls: Limiter::new(CALLS_PER_MINUTE, Duration::from_secs(60)),
            registrations: Limiter::new(REGISTRATIONS_PER_HOUR, Duration::from_secs(60 * 60)),
        }
    }

    /// The site's address for this request: the setting, else the proxy's headers; `None` when
    /// neither gives one.
    pub fn base(&self, headers: &HeaderMap) -> Option<String> {
        match &self.settings.public_url {
            Some(u) => Some(u.clone()),
            None => Some(crate::documents::public_base(headers)).filter(|b| !b.is_empty()),
        }
    }
}

/// Reads `TURAOFFICE_PUBLIC_URL`: `https://HOST[:PORT]` without a path (`http://` only for
/// loopback); a trailing `/` is dropped.
pub fn parse_public_url(s: &str) -> Result<String, String> {
    let s = s.trim().trim_end_matches('/');
    let bad = || format!("TURAOFFICE_PUBLIC_URL must be like https://turaoffice.example.com (no path), not `{s}`");
    let u = url::Url::parse(s).map_err(|_| bad())?;
    let loopback = matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let ok = (u.scheme() == "https" || (u.scheme() == "http" && loopback))
        && u.host_str().is_some()
        && u.path() == "/"
        && u.query().is_none()
        && u.fragment().is_none()
        && u.username().is_empty()
        && u.password().is_none();
    if ok { Ok(s.to_string()) } else { Err(bad()) }
}

/// Why the connector can't be used by an account now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The assistant is off (the server, the organisation, the account, or no app).
    Off(Off),
    /// The organisation doesn't allow the connector.
    ModeOff,
    /// The person hasn't agreed to the current notice.
    NoConsent,
}

impl Refusal {
    pub fn message(self) -> &'static str {
        match self {
            Refusal::Off(o) => o.message(),
            Refusal::ModeOff => {
                "Claude in the browser (the TuraOffice connector) is turned off by your TuraOffice administrator. Ask them to allow it."
            }
            Refusal::NoConsent => {
                "You have not agreed to the current AI notice. Agree to it on the TuraOffice website (Your account > AI assistant), \
                 then try again."
            }
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Refusal::Off(o) => o.code(),
            Refusal::ModeOff => "connector_off",
            Refusal::NoConsent => "consent_required",
        }
    }
}

/// Whether `me` may use the connector now (`need_consent`: also their consent to the current
/// notice). `Err` when the database can't say.
pub(crate) async fn check<S: Store>(app: &App<S>, me: &User, need_consent: bool) -> Result<Result<(), Refusal>, crate::store::StoreError> {
    let rec = app.store.assist_of(me.id).await?;
    let org = app.store.assist_org().await?;
    let v = crate::assist::view(&app.assist.settings, &org, me, &rec);
    Ok(refusal(&v, need_consent).map_or(Ok(()), Err))
}

/// Why a [`View`] doesn't allow the connector, if it doesn't.
pub(crate) fn refusal(v: &View, need_consent: bool) -> Option<Refusal> {
    if let Some(off) = v.off {
        return Some(Refusal::Off(off));
    }
    if !v.connector {
        return Some(Refusal::ModeOff);
    }
    if need_consent && !v.consented {
        return Some(Refusal::NoConsent);
    }
    None
}

/// The connector's routes.
pub fn routes<S: Store>() -> Router<Arc<App<S>>> {
    oauth::routes::<S>().merge(mcp::routes::<S>()).route("/account/connector/disconnect", axum::routing::post(disconnect::<S>))
}

/// The "Claude in the browser" part of the account page's AI section: how to add the connector,
/// and the Claude clients connected, each with Disconnect.
pub(crate) async fn account_section<S: Store>(app: &App<S>, v: &Visitor, view: &View, allowed: bool) -> Result<String, crate::Early> {
    let grants = app.store.grants_of(v.user.id).await.map_err(|e| Box::new(site::unavailable(e)))?;
    let mut s = String::from("<h3 id=\"claude\">Claude in the browser</h3>");
    let url = match &app.connector.settings.public_url {
        Some(u) => format!("<code>{}/mcp</code>", esc(u)),
        None => "this website's address followed by <code>/mcp</code>".to_string(),
    };
    if !allowed {
        s.push_str("<p class=\"hint\">Connecting Claude (claude.ai) to your TuraOffice documents is turned off by your administrator.</p>");
    } else if view.off.is_none() {
        let _ = write!(
            s,
            "<p>With your own Claude plan (Free, Pro, Max, Team or Enterprise) you can let Claude read, search and create your TuraOffice \
             documents in a Claude conversation. In Claude, open Customize &gt; Connectors, choose Add custom connector and enter {url}. \
             On Team and Enterprise plans an Owner adds it once in Organization settings &gt; Connectors and then everyone chooses Connect. \
             Claude then sends you here to sign in and allow it; you must have agreed to the notice above. Claude sees only the documents you \
             can open, and only when it uses them to answer you.</p>"
        );
    }
    if grants.is_empty() {
        s.push_str("<p class=\"hint\">No Claude client is connected to your account.</p>");
        return Ok(s);
    }
    s.push_str("<p>Connected to your account (each one can use your documents until you disconnect it):</p><ul class=\"apps-list\">");
    let csrf = esc(&v.csrf);
    for g in grants {
        let used = g.last_used_at.map_or_else(|| "not used yet".to_string(), |t| format!("last used {}", crate::cli::when(t)));
        let can = if g.scope.split(' ').any(|x| x == SCOPE_WRITE) { "read and create documents" } else { "read documents" };
        let _ = write!(
            s,
            "<li class=\"yes\"><span><strong>{}</strong> (returns to {}) · may {can} · connected {} · {}</span>\
             <form method=\"post\" action=\"/account/connector/disconnect\" class=\"inline\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
             <input type=\"hidden\" name=\"grant\" value=\"{}\"><button class=\"button small danger\" type=\"submit\" aria-label=\"Disconnect {}\">Disconnect</button></form></li>",
            esc(&g.client_name),
            esc(&g.redirect_host),
            esc(&crate::cli::when(g.created_at)),
            esc(&used),
            g.id,
            esc(&g.client_name)
        );
    }
    s.push_str("</ul>");
    s.push_str(
        "<p class=\"hint\">Disconnecting stops that client at once. In Claude, also remove the connector (Customize &gt; Connectors, \
         the … menu, Remove) so that it stops asking.</p>",
    );
    Ok(s)
}

/// `POST /account/connector/disconnect`: revokes one of the account's Claude clients.
async fn disconnect<S: Store>(State(app): State<Arc<App<S>>>, headers: HeaderMap, Form(f): Form<Fields>) -> Response {
    let v = match site::posted(&app, &headers, &f, "/account").await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Ok(id) = field(&f, "grant").parse::<i64>() else {
        return crate::not_found().await;
    };
    match app.store.revoke_grant(v.user.id, id).await {
        Ok(true) => {
            log::info!("connector: account {} disconnected grant {id}", v.user.id);
            site::redirect("/account?done=connector_disconnected#claude")
        }
        Ok(false) => site::redirect("/account#claude"),
        Err(e) => site::unavailable(e),
    }
}

/// Disconnects every Claude client of an account (consent withdrawn, AI turned off for it),
/// logging how many.
pub(crate) async fn disconnect_all<S: Store>(app: &App<S>, user_id: i64, why: &str) {
    match app.store.revoke_grants_of(user_id).await {
        Ok(0) => {}
        Ok(n) => log::info!("connector: account {user_id}: {n} Claude connections revoked ({why})"),
        Err(e) => log::warn!("connector: couldn't revoke the connections of account {user_id}: {e:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_urls() {
        assert_eq!(parse_public_url(" https://turaoffice.example.com/ ").unwrap(), "https://turaoffice.example.com");
        assert_eq!(parse_public_url("http://127.0.0.1:8787").unwrap(), "http://127.0.0.1:8787");
        for bad in ["http://turaoffice.example.com", "https://x.example.com/app", "ftp://x", "https://u:p@x.example.com", "nonsense"] {
            assert!(parse_public_url(bad).is_err(), "{bad}");
        }
    }
}
