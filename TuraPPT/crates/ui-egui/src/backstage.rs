//! The File tab replaces the editor until the user returns to the presentation.
//! With no document it is the start screen, showing the same Home page.
//!
//! A side menu on the left picks a page (Home, New, Open, Info, Save As, Print, Export, Account,
//! About);
//! Save, Close and Options act at once. Every action runs an existing command through
//! [`SlideApp::run`] or one of the app's file helpers ([`SlideApp::export_as`],
//! [`SlideApp::print_pdf`], [`SlideApp::save_as_dialog`]); the state here is UI-only and never
//! saved. Recent presentations are listed by path: nothing on disk is read until one is picked.

use craft::menu::ribbon::{BackLook, BackstageEntry, BackstageEvent, BackstageView};
use craft::ui::contract::{BodyCx, Show as _};
use craft::ui::display::Text;
use egui::Ui;
use serde_json::{Value, json};

use crate::SlideApp;
use crate::icons::Icon;

mod account;
mod files;
mod info;
pub(crate) mod print;
mod share;

pub use files::split_path;
pub(crate) use files::{OrgTile, show_org_tiles};
use files::{home, new_page, open_page};
pub use info::SAVE_TYPES;
use info::{PROPERTIES, about, commit_props, info, save_as};
use print::{export, print};
pub use print::{print_page_size, print_params, print_slides, printer_params};

/// A page of the File tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    /// Start page and recent presentations.
    Home,
    /// Blank presentations, themes and templates.
    New,
    /// File browsing and recent presentations.
    Open,
    /// Presentation metadata and properties.
    Info,
    /// A destination and format for saving.
    SaveAs,
    /// Print settings and page previews.
    Print,
    /// Copies in other formats.
    Export,
    /// Sharing the presentation with other TuraOffice accounts on the server.
    Share,
    /// Signing in to the Tura account server; Invites and users for administrators.
    Account,
    /// Product information and appearance settings.
    About,
}

impl Page {
    /// Every File page accepted by the automation command.
    pub const ALL: [Page; 10] =
        [Page::Home, Page::New, Page::Open, Page::Info, Page::SaveAs, Page::Print, Page::Share, Page::Export, Page::Account, Page::About];

    /// The id `app.backstage {page}` takes.
    pub fn id(self) -> &'static str {
        match self {
            Page::Home => "home",
            Page::New => "new",
            Page::Open => "open",
            Page::Info => "info",
            Page::SaveAs => "saveAs",
            Page::Print => "print",
            Page::Export => "export",
            Page::Share => "share",
            Page::Account => "account",
            Page::About => "about",
        }
    }

    /// Resolve a File page id, including its compatibility alias.
    pub fn parse(id: &str) -> Option<Page> {
        let id = id.trim();
        Page::ALL.into_iter().find(|p| p.id().eq_ignore_ascii_case(id))
    }

    /// Side-menu label and page heading.
    pub fn label(self) -> &'static str {
        match self {
            Page::Home => "Home",
            Page::New => "New",
            Page::Open => "Open",
            Page::Info => "Info",
            Page::SaveAs => "Save As",
            Page::Print => "Print",
            Page::Export => "Export",
            Page::Share => "Share",
            Page::Account => "Account",
            Page::About => "About",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Page::Home => Icon::Home,
            Page::New => Icon::NewFile,
            Page::Open => Icon::OpenFolder,
            Page::Info => Icon::Info,
            Page::SaveAs => Icon::SaveAs,
            Page::Print => Icon::Print,
            Page::Export => Icon::Export,
            Page::Share => Icon::Share,
            Page::Account => Icon::Account,
            Page::About => Icon::Help,
        }
    }

    /// Pages about the open presentation (hidden on the start screen).
    pub fn needs_doc(self) -> bool {
        matches!(self, Page::Info | Page::SaveAs | Page::Print | Page::Share | Page::Export)
    }
}

/// A side-menu entry: a page, or an action that runs at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Nav {
    /// Shows a File page.
    Page(Page),
    /// Saves the active presentation.
    Save,
    /// Requests closing the active presentation.
    Close,
    /// Opens preferences above the File view.
    Options,
}

impl Nav {
    fn label(self) -> &'static str {
        match self {
            Nav::Page(p) => p.label(),
            Nav::Save => "Save",
            Nav::Close => "Close",
            Nav::Options => "Options",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Nav::Page(p) => p.icon(),
            Nav::Save => Icon::Save,
            Nav::Close => Icon::File,
            Nav::Options => Icon::Settings,
        }
    }
}

/// The side menu's visual groups, in their keyboard order.
pub fn entries(has_doc: bool) -> (Vec<Nav>, Vec<Nav>, Vec<Nav>) {
    let first = vec![Nav::Page(Page::Home), Nav::Page(Page::New), Nav::Page(Page::Open)];
    let document = if has_doc {
        vec![
            Nav::Page(Page::Info),
            Nav::Save,
            Nav::Page(Page::SaveAs),
            Nav::Page(Page::Print),
            Nav::Page(Page::Share),
            Nav::Page(Page::Export),
            Nav::Close,
        ]
    } else {
        Vec::new()
    };
    (first, document, vec![Nav::Page(Page::Account), Nav::Page(Page::About), Nav::Options])
}

/// Print page: which slides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrintScope {
    /// Every eligible slide.
    All,
    /// The active slide, including a hidden slide.
    Current,
    /// Slides named by the range field.
    Custom,
}

/// Export page: the chosen task on the left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportTask {
    /// A PDF copy of the presentation.
    Pdf,
    /// A PDF with several slides per page.
    Handouts,
    /// A copy in a selected presentation, text or picture format.
    FileType,
}

/// The File tab's state while it is open.
#[derive(Clone, Debug)]
pub struct Backstage {
    /// Identity of this File view, preserved across page changes.
    pub(crate) instance: std::sync::Arc<()>,
    /// The page displayed in this view.
    pub page: Page,
    /// The open presentations (count, active) when it opened: a change closes it.
    pub docs: (usize, Option<u64>),
    /// Requests focus on the shown entry for one pass; a second pass keeps only the resulting framework focus.
    pub(crate) focus_shown: bool,
    /// Search text on Home, New and Open.
    pub query: String,
    /// Info: property drafts while a field is being edited.
    props: Vec<String>,
    /// Which slides the print preview and output include.
    pub print_scope: PrintScope,
    /// A one-based slide range when the scope is custom.
    pub print_range: String,
    /// `slides`, `notes`, or `h1`…`h9` (handouts with that many slides a page).
    pub print_layout: &'static str,
    /// Includes hidden slides when printing a range or the whole deck.
    pub print_hidden: bool,
    /// Draws a frame around slides in printed output.
    pub print_frame: bool,
    /// Notes and handouts: a paper id from [`turappt_engine::cmd::file::PAPERS`] and its orientation.
    pub print_paper: &'static str,
    /// Uses landscape paper for notes and handouts.
    pub print_landscape: bool,
    /// The printer the job goes to; empty: open the PDF in the PDF viewer and choose it there.
    pub print_printer: String,
    /// Copies of the job (1-999).
    pub print_copies: u32,
    /// Copies come out as whole sets.
    pub print_collate: bool,
    /// `default` (the printer's own), `one`, `long` or `short` (two-sided, flipped on that edge).
    pub print_sides: &'static str,
    /// `color`, `grayscale` (shades of grey) or `bw` (Pure Black and White): a [`print::COLORS`] id.
    pub print_color: &'static str,
    /// Print Comments: a page of each slide's comments after it.
    pub print_comments: bool,
    /// Scale to Fit Paper: full-page slides on the chosen paper, as large as fits.
    pub print_scale_to_fit: bool,
    /// High Quality: soft effects at print resolution (300 dpi).
    pub print_high_quality: bool,
    /// The Pure Black and White deck the preview shows, kept while the presentation is unchanged
    /// (by the address of the presentation it was made from).
    pub(crate) print_bw_doc: Option<(usize, std::sync::Arc<turappt_model::Presentation>)>,
    /// The system's printers as `(name, label, default)`, read when the Print page first shows.
    pub(crate) printers: Option<Vec<(String, String, bool)>>,
    /// Zero-based page displayed by the print preview.
    pub preview_page: usize,
    /// The selected export task.
    pub export: ExportTask,
    /// Export › Change File Type / Save As: the chosen type (an [`SAVE_TYPES`] id).
    pub file_type: &'static str,
    /// Slides per page for an exported handout.
    pub handouts_per_page: u8,
    /// Includes hidden slides in exported PDFs.
    pub pdf_hidden: bool,
    /// Export › Create PDF: a page of each slide's comments after it (on by default).
    pub pdf_comments: bool,
    /// Export › Change File Type › PNG: leave the slide background out (#784).
    pub png_transparent: bool,
    /// File › New's organisation templates: the client filter and the thumbnails.
    pub(crate) org_templates: crate::org_templates_ui::OrgTemplatesView,
}

impl Backstage {
    /// Construct the Backstage view at a page with the current document identity, so a replaced deck
    /// can be detected.
    pub fn new(page: Page, docs: (usize, Option<u64>)) -> Backstage {
        Backstage {
            instance: std::sync::Arc::new(()),
            page,
            docs,
            focus_shown: false,
            query: String::new(),
            props: vec![String::new(); PROPERTIES.len()],
            print_scope: PrintScope::All,
            print_range: String::new(),
            print_layout: "slides",
            print_hidden: false,
            print_frame: true,
            print_paper: "letter",
            print_landscape: false,
            print_printer: String::new(),
            print_copies: 1,
            print_collate: true,
            print_sides: "default",
            print_color: "color",
            print_comments: false,
            print_scale_to_fit: false,
            print_high_quality: false,
            print_bw_doc: None,
            printers: None,
            preview_page: 0,
            export: ExportTask::Pdf,
            file_type: "pptx",
            handouts_per_page: 3,
            pdf_hidden: false,
            pdf_comments: true,
            png_transparent: false,
            org_templates: Default::default(),
        }
    }

    /// Show `page`, as a click in the side menu does.
    pub fn go(&mut self, page: Page) {
        if self.page != page {
            self.query.clear();
            self.preview_page = 0;
        }
        self.page = page;
    }
}

/// What a click asked for, applied after drawing.
#[derive(Default)]
struct Outcome {
    close: bool,
    page: Option<Page>,
}

/// Runs a side-menu action. Returns the page to show, or None to close the view (Some(current)
/// leaves it as it is).
fn act(app: &mut SlideApp, nav: Nav, current: Page) -> Option<Page> {
    match nav {
        Nav::Page(p) => Some(p),
        Nav::Save => {
            let files = app.host.files();
            let web = files.browser_saves() && !files.saves_to_page();
            // A presentation on the TuraOffice server saves there.
            let has_path = app.session.active().is_some_and(|d| d.path.is_some() || app.on_server(d.uid));
            if !has_path && !web {
                // An untitled presentation needs a destination before an in-place save is possible.
                return Some(Page::SaveAs);
            }
            app.save();
            let saved = app.session.active().is_some_and(|d| !d.is_dirty());
            if saved || web { None } else { Some(current) }
        }
        Nav::Close => {
            app.close_presentation();
            Some(current)
        }
        Nav::Options => {
            let _ = app.run("app.preferences", json!({}));
            Some(current)
        }
    }
}

/// The side menu's entries, captioned in the interface language each pass (the [`Nav`] keys stay English).
fn view_entries(group: Vec<Nav>) -> Vec<BackstageEntry<'static, Nav>> {
    group
        .into_iter()
        .map(|nav| match nav {
            Nav::Page(_) => BackstageEntry::page(nav, tl!(nav.label()), nav.icon().id()),
            _ => BackstageEntry::action(nav, tl!(nav.label()), nav.icon().id()),
        })
        .collect()
}

/// Shows the File view as the shell's page body.
pub(crate) fn page(app: &mut SlideApp, ui: &mut Ui, cx: &mut BodyCx<'_>) {
    let Some(mut bs) = app.backstage.take() else {
        return;
    };
    let has_doc = app.session.active().is_some();
    if !has_doc && bs.page.needs_doc() {
        bs.go(Page::Home);
    }
    let (first, document, bottom) = entries(has_doc);
    let first = view_entries(first);
    let document = view_entries(document);
    let bottom = view_entries(bottom);
    // Measuring does not consume the request: the real pass takes it once.
    let focus_shown = !craft::ui::runtime::measure::active(ui.ctx()) && std::mem::take(&mut bs.focus_shown);
    let mut view = BackstageView::new(Nav::Page(bs.page))
        .back(has_doc)
        .back_look(BackLook::Glyph)
        .group(&first)
        .group(&document)
        .bottom(&bottom)
        .focus_shown(focus_shown);
    if bs.page != Page::Home {
        view = view.heading(tl!(bs.page.label()));
    }
    let mut out = Outcome::default();
    let shown = view.show(ui, cx, |ui, cx| {
        if let Some(message) = app.fresh_status() {
            let _ = Text::new(message.to_owned()).tone(craft::theme::variant::Tone::Accent).show(ui);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        }
        match bs.page {
            Page::Home => home(app, ui, cx, &mut bs, &mut out),
            Page::New => new_page(app, ui, cx, &mut bs),
            Page::Open => open_page(app, ui, cx, &mut bs, &mut out),
            // PLAN: assumed info(app, ui, cx, bs) (shell-w8)
            Page::Info => info(app, ui, cx, &mut bs),
            // PLAN: assumed save_as(app, ui, cx, bs, out) (shell-w8)
            Page::SaveAs => save_as(app, ui, cx, &mut bs, &mut out),
            // PLAN: assumed print(app, ui, cx, bs) (shell-w8)
            Page::Print => print(app, ui, cx, &mut bs),
            // PLAN: assumed export(app, ui, cx, bs) (shell-w8)
            Page::Export => export(app, ui, cx, &mut bs),
            Page::Share => share::share(app, ui, cx),
            Page::Account => account::account(app, ui, cx),
            // PLAN: assumed about(app, ui, cx) (shell-w8)
            Page::About => about(app, ui, cx),
        }
    });
    match shown.event {
        Some(BackstageEvent::Show(Nav::Page(page))) => bs.go(page),
        Some(BackstageEvent::Act(nav)) => {
            commit_props(app, &bs);
            match act(app, nav, bs.page) {
                Some(page) => out.page = Some(page),
                None => out.close = true,
            }
        }
        Some(BackstageEvent::Back) => out.close = has_doc,
        _ => {}
    }
    if let Some(page) = out.page {
        bs.go(page);
    }
    // A page command can replace the deck or open another File view during the callback.
    if out.close && has_doc {
        if app.backstage.as_ref().is_none_or(|current| std::sync::Arc::ptr_eq(&current.instance, &bs.instance)) {
            app.close_backstage();
        }
    } else if app.backstage.is_none() && app.docs_key() == bs.docs {
        app.backstage = Some(bs);
    }
}

#[cfg(test)]
mod tests;
