//! The window's side of the account (`wordcraft_engine::account`): account requests run on a
//! thread that repaints the window, the saved sign-in is tried once, the user name follows the
//! account, and a sign-in or sign-out that happened away from the focus is announced.

use std::sync::Arc;

use wordcraft_engine::account;

use crate::WordApp;

/// What the window last saw of the account.
#[derive(Default)]
pub(crate) struct Runtime {
    /// Requests run on a thread from now on.
    background: bool,
    /// The account change last seen ([`account::generation`]).
    generation: u64,
    /// Who was signed in then.
    signed_in: Option<String>,
}

/// Once per frame.
pub(crate) fn tick(app: &mut WordApp, ctx: &egui::Context) {
    if !app.account_rt.background {
        app.account_rt.background = true;
        let repaint = ctx.clone();
        account::set_background(Some(Arc::new(move || repaint.request_repaint())));
    }
    let Ok(server) = account::server(&app.session) else { return };
    account::restore_once(&server);
    let generation = account::generation();
    if generation != app.account_rt.generation {
        app.account_rt.generation = generation;
        let now = account::user(&server).map(|u| u.display_name);
        let message = match (&app.account_rt.signed_in, &now) {
            (Some(_), None) => Some(tl!("Signed out").to_string()),
            (None, Some(name)) => Some(crate::i18n::fmt(tl!("Signed in as {name}"), &[("name", name)])),
            _ => None,
        };
        app.account_rt.signed_in = now;
        if let Some(m) = message {
            crate::announce::say(app, m, ctx);
        }
    }
    account::sync_author(&mut app.session);
}
