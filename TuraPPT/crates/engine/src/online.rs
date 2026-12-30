//! Online pictures and icons (`turappt_account::online`): where searches go, and whether they may.
//!
//! Searches send their words to the named outside service, so three switches can stop them: the
//! person's Preferences (`Prefs::online_resources`), the organisation's policy file (the UI sets
//! [`Online::organisation`] from it, or locks the preference) and the account server
//! (`User::online_resources`, when the server sends it). The first search waits for the person to
//! acknowledge a notice naming the service (`Prefs::online_notice_seen`).
//!
//! No fetcher is installed by default: the desktop app installs the real one
//! ([`turappt_account::online::UreqFetch`]), tests a local fake. Without one, searching says so.

use std::sync::Arc;

use turappt_account::online::{Bases, Fetch};

/// The session's online-resources state.
#[derive(Clone, Default)]
pub struct Online {
    /// How searches and downloads are made; `None`: not available in this build or run.
    pub fetch: Option<Arc<dyn Fetch>>,
    /// The services' addresses (a local fake in tests).
    pub bases: Bases,
    /// The organisation's policy: `Some(false)` turns online resources off.
    pub organisation: Option<bool>,
}

impl std::fmt::Debug for Online {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Online").field("fetch", &self.fetch.is_some()).field("bases", &self.bases).field("organisation", &self.organisation).finish()
    }
}

/// Why online resources are off, or `None` when they may be used.
pub fn refusal(s: &crate::Session) -> Option<&'static str> {
    if s.online.organisation == Some(false) {
        return Some("Your organisation has turned off online pictures and icons.");
    }
    let server = crate::account::server(s).ok();
    if server.and_then(|server| crate::account::user(&server)).and_then(|u| u.online_resources) == Some(false) {
        return Some("Your organisation has turned off online pictures and icons.");
    }
    if !s.prefs.online_resources {
        return Some("Online pictures and icons are turned off in Preferences.");
    }
    if s.online.fetch.is_none() {
        return Some("Online pictures and icons are not available here.");
    }
    None
}
