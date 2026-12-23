//! The host bridge, for pages that embed TuraPPT and keep its files (a Nextcloud app, a personal
//! file server). The messages and the two transports are `craft::web_host`'s
//! (storytold/craft-libs), the same contract as the other Craft apps' bridges, with the
//! `turappt:` prefix. This module is TuraPPT's part of it.
//!
//! - `?host=parent` (an `<iframe>`) talks to the same-origin parent over `postMessage`;
//!   `data-host="page"` on the canvas (the page's own document, no iframe) uses DOM
//!   `CustomEvent`s on the canvas instead. `?host=parent` wins when both are present. With no
//!   parent, or a parent on another origin, there is no bridge: the normal app with downloads.
//! - `turappt:ready` (to the host): sent once the app is running and listening; send a file now. TuraPPT
//!   reads bytes, so it says `file: false` and a host sends `bytes`.
//! - `turappt:open` (from the host): `{ name, bytes }`, bytes an `ArrayBuffer` or
//!   `Uint8Array`, name a bare file name. It opens like a file picked with File › Open on the
//!   desktop: a presentation sent with its name (.pptx, .potx, .ppsx, .turappt) has that name
//!   as its file, so Save goes back to it; an outline (.txt, .md, .rtf), a file without a name and
//!   a damaged file open untitled.
//! - `turappt:save` (to the host): `{ name, saveAs, bytes }` (with the bytes as a transferred `ArrayBuffer` over `postMessage`) for
//!   every file delivered through `Files::save` or `Files::write`. The host stores it and reports failures
//!   itself. `saveAs` says whether the file becomes the presentation's file:
//!   - Save: `false`. It writes the opened file under its own name and format (a .pptx stays a
//!     .pptx), as the desktop app does. A name the parent never sent (an untitled presentation, an
//!     outline, a file sent without a name, a repaired copy of a damaged file, a file the user
//!     picked or dropped) is a new file: `true`, as for Save As, named `<title>.pptx` as
//!     Save suggests on the desktop.
//!   - Save As (File › Save As as .pptx, .potx, .ppsx or .turappt, Ctrl+Shift+S): `true`. The presentation is
//!     now that file; the next Save sends its name with `false`.
//!   - Export (PDF, pictures, outline, GIF, handouts, a Save As type that isn't a presentation)
//!     and Print: `false`. They are copies; the presentation's file stays the same.
//! - `turappt:dirty` whenever unsaved changes appear or go away, `turappt:failed` when the
//!   app couldn't start or refused a file of 2 GiB or larger.
//!
//! In host mode the app starts with an empty presentation instead of the sample, which gives way to
//! the first file the host sends; the host guards leaving the page, and `?author=` names the user
//! for comments.

use std::cell::RefCell;
use std::rc::Rc;

use craft::web_host::web::{FileData, Host, Message};
use turappt_ui_egui::SlideApp;

/// The app id in the host messages (`turappt:ready`).
const APP: &str = "turappt";

/// The largest file a host may send. File › Open on the desktop refuses anything over 2 GiB.
/// On wasm32 a `Vec` cannot hold 2 GiB (`isize::MAX` is one byte less), so a file of exactly
/// 2 GiB is refused too, before its bytes are copied.
const MAX_OPEN_BYTES: f64 = 2_147_483_648.0;

/// The embedding page's connection and files waiting for the app to open them.
#[derive(Clone)]
pub struct Bridge {
    host: Rc<Host>,
    /// Files the host sent (the name, if it sent one), waiting for the next frame.
    opened: Rc<RefCell<Vec<(Option<String>, Vec<u8>)>>>,
}

impl Bridge {
    /// The bridge for this page, or `None` when TuraPPT isn't hosted: no `?host=parent` and no
    /// `data-host="page"` on the canvas, an unframed `?host=parent` page (it stays the normal app
    /// with downloads), or a parent on another origin.
    pub fn detect(canvas: &web_sys::HtmlCanvasElement) -> Option<Self> {
        Host::connect(APP, canvas).map(|host| Self { host: Rc::new(host), opened: Rc::default() })
    }

    /// `?author=`: the host's name for the user signs new comments (`comment.author`, as the
    /// signed-in account's name: a name the person typed in Preferences stays).
    pub fn set_author(app: &mut SlideApp, author: &str) {
        let author = author.trim();
        if !author.is_empty()
            && let Err(error) = app.run("comment.author", serde_json::json!({ "name": author }))
        {
            log::warn!("comment author: {error}");
        }
    }

    /// Tell the embedding page it can send files after the runner has started.
    pub fn post_ready(&self) {
        let _ = self.host.post_ready(env!("CARGO_PKG_VERSION"), false);
    }

    /// The app couldn't start (no WebGPU or WebGL2, for example): let the host say so.
    pub fn post_failed(&self, error: &str) {
        let _ = self.host.post_failed(error, None);
    }

    /// Opens the files the page sent since the last call.
    pub fn open_files(&self, app: &mut SlideApp) {
        let opened = std::mem::take(&mut *self.opened.borrow_mut());
        for (name, bytes) in opened {
            app.open_from_host(name.as_deref(), &bytes);
        }
    }

    /// After each frame: tell the host when unsaved changes appear or go away (the crate does not
    /// repeat a state it already reported).
    pub fn report_dirty(&self, app: &SlideApp) {
        self.host.post_dirty(app.session.documents().iter().any(|d| d.is_dirty()));
    }

    /// Hear `turappt:open` and queue the file for the next frame.
    pub fn listen(&self, ctx: egui::Context) {
        let opened = self.opened.clone();
        let host = self.host.clone();
        self.host.listen(move |message| {
            let Message::Open { name, data } = message else { return };
            if data.size() >= MAX_OPEN_BYTES {
                let label = name.as_deref().unwrap_or("a file");
                log::warn!("host file {label} is 2 GiB or larger; not opened");
                let _ = host.post_failed(&format!("{label} is 2 GiB or larger, which TuraPPT's web build cannot open"), None);
                return;
            }
            let FileData::Bytes(array) = data else {
                log::warn!("host file {} came as a File; TuraPPT reads bytes only; not opened", name.as_deref().unwrap_or("a file"));
                return;
            };
            opened.borrow_mut().push((name, array.to_vec()));
            ctx.request_repaint();
        });
    }
}
