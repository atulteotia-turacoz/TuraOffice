//! TuraPPT's presentation frontend over the engine and Craft's window shell.
//!
//! Ribbon actions, shortcuts, the palette and automation share [`SlideApp::run`].
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

/// Interface text in the current language: `tl!("Insert")`. See [`i18n`].
#[macro_export]
macro_rules! tl {
    ($s:expr) => {
        $crate::i18n::t($s)
    };
}

/// TuraPPT's identity for the update prompt and installed application menu.
#[cfg(not(target_arch = "wasm32"))]
pub const UPDATE_APP: craft::update::app::App = craft::update::app::App {
    icon_png: Some(include_bytes!("../../../assets/app-icon/hicolor/128x128/apps/com.turacoz.turappt.png")),
    accent: Some([0xf0, 0x7a, 0x1e]),
    developer: "Turacoz",
    bundle_id_override: Some("com.turacoz.turappt"),
    // TuraOffice releases every app from one repository: TuraPPT's are tagged `turappt-v<version>`.
    tag_stem: Some("turappt"),
    ..craft::update::app::App::new("turappt", "TuraPPT", "Presentations and slide shows", "atulteotia-turacoz/TuraOffice")
};

/// Agents in the open window while Use with Claude Desktop is on (desktop).
#[cfg(not(target_arch = "wasm32"))]
pub mod agents;
pub mod backstage;
pub mod canvas;
/// Use with Claude Desktop: the entry in its configuration, the TuraOffice gate, Stop (desktop).
#[cfg(not(target_arch = "wasm32"))]
pub mod claude_desktop;
pub mod confined_files;
pub mod control;
pub mod dialogs;
pub mod doc_window;
pub mod eyedropper;
pub mod flavor;
pub mod i18n;
pub mod icons;
pub mod media;
pub mod menus;
pub mod opening;
pub mod os_window;
pub mod panels;
/// Platform choices supplied by native and browser entry points.
pub mod platform;
pub mod policy;
pub mod presenter;
/// Presenter content shared with the browser popup.
pub mod presenter_view;
pub mod ribbon;
pub mod settings;
pub mod show;
pub mod sorter;
pub mod status;
pub mod textures;
pub mod theme;
/// Document thumbnail sources shared by the editor and show views.
pub mod thumb_source;
pub mod toast;
pub mod uifonts;

mod account_ui;
mod app;
mod cloud_ui;
mod gate;
mod icon_sheet;
mod menubar;
mod org_templates_ui;
mod services;
mod state;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use turappt_engine::{Session, Target, UiRequest};
use turappt_model::{LayoutId, MasterId, SlideId};

#[cfg(test)]
use app::web_image_files;
pub use app::{AppError, key_name};
use canvas::preview;
pub use canvas::squiggles;
#[cfg(not(target_arch = "wasm32"))]
use dialogs::updates_ui;
pub use panels as panes;
pub use panels::{animtimeline, fillui, notes, selpane, thumbs};
pub use platform::Platform;
pub use ribbon::qat;
pub use services::Services;
use state::FilePlace;
pub use state::{Brightness, RECENT_MAX, UiState, ViewMode, ZOOM_RANGE};

/// The presentation and stable place captured when a file request started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileTarget {
    Absent,
    Document { doc: u64, place: FilePlace },
}

/// A ticket keeps its operation and destination even when the active document changes.
struct PendingFile {
    ticket: craft::host::PickId,
    operation: app::FileOperation,
    target: FileTarget,
}

/// Measurements exposed by the window's performance display.
pub struct Perf {
    /// Time spent laying out and painting the app, in milliseconds.
    pub frame_ms: f64,
    /// Time spent rendering the slide picture, in milliseconds.
    pub render_ms: f64,
}

/// Playhead for the in-canvas animation preview.
struct AnimPreview {
    uid: u64,
    slide: usize,
    /// Editing replaces this slide and ends its preview.
    slide_ptr: usize,
    started: Option<f64>,
    from: f64,
    elapsed: f64,
    held: Option<f64>,
    /// AutoPreview of the effects just applied stops after them, not at the end of the slide.
    until: Option<f64>,
    timeline: turappt_anim::Timeline,
}

/// The app identity to which the runtime's injected input belongs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct InputTarget {
    documents: usize,
    active: Option<u64>,
    slide: Option<usize>,
    view: ViewMode,
    zoom: Option<u32>,
    canvas: Option<[u32; 4]>,
    canvas_scale: u32,
    dialog: Option<craft::ui::dialog::DialogId>,
    palette_open: bool,
    palette_state: Option<egui::Id>,
    backstage: Option<egui::Id>,
    ribbon_tab: egui::Id,
    ribbon_collapsed: bool,
    ribbon_scroll: u64,
    show: Option<show::ShowInputState>,
    opening: Option<u64>,
    /// The interface language the window is drawn in: translated labels have other widths, so
    /// the ribbon's buttons move under a click when it changes.
    language: &'static str,
}

/// Presentation sessions and the transient state of their window.
/// Who signed in on the TuraOffice website that serves the browser version: the title bar shows
/// them and their Sign out (the page's own session; the desktop sign-in isn't used there).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserAccount {
    pub name: String,
    pub email: String,
}

impl BrowserAccount {
    /// Up to two letters: the first of the first two words of the name, else of the email.
    pub fn initials(&self) -> String {
        let words: Vec<&str> = self.name.split_whitespace().take(2).collect();
        let from = if words.is_empty() { vec![self.email.as_str()] } else { words };
        from.iter().filter_map(|w| w.chars().next()).flat_map(char::to_uppercase).collect()
    }
}

pub struct SlideApp {
    /// Shared services also installed on the window context.
    pub(crate) host: craft::host::Host,
    /// Who signed in on the website, in the browser version ([`SlideApp::with_browser_account`]).
    pub(crate) browser_account: Option<BrowserAccount>,
    /// Set by `app.browserSignOut`; the browser version takes it ([`SlideApp::take_browser_sign_out`])
    /// and signs out of the website.
    pub(crate) browser_sign_out: bool,
    control: Option<craft::automation::control::ControlChannel>,
    /// The folders the control channel's requests may read and write: the agent folders while the
    /// channel is the agents link's ([`agents`]), `None` (anywhere) for `--control`.
    control_roots: Option<std::sync::Arc<turappt_engine::file_access::AutomationRoots>>,
    /// The agent folders kept in force while input an agent queued is still to be handled: the
    /// commands its keys and clicks fire run in later passes ([`SlideApp::agent_scope`]).
    agent_input: Option<app::AgentInput>,
    /// The agents link, listening while Use with Claude Desktop is on ([`SlideApp::with_agents`]).
    #[cfg(not(target_arch = "wasm32"))]
    agents: Option<Box<agents::Agents>>,
    /// Use with Claude Desktop ([`SlideApp::with_claude_desktop`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) claude: claude_desktop::ClaudeDesktop,
    autosave: Option<craft::platform::autosave::Autosave>,
    notices: craft::ui::notices::NoticeCenter,
    palette_open: bool,
    palette_recents: Vec<craft::ui::runtime::commands::CommandRef>,
    palette_state: craft::ui::patterns::panels::PaletteState,
    /// Guide selection scoped to the active document and its guide list.
    pub(crate) guide_selection: canvas::guides::GuideSelection,
    catalog: craft::ui::runtime::commands::AppCatalog,
    injected_target: Option<InputTarget>,
    /// The frame a trackpad twist last turned the selection in; a repeat pass of that frame carries no
    /// twist and must not end the gesture.
    twist_frame: Option<u64>,
    /// The slide text editor that already asked for the keyboard; it asks once per edit session, so a
    /// later click on a ribbon control keeps its focus.
    clock: craft::platform::clock::Clock,
    /// The token-size configuration keeps one identity across frames.
    root: craft::ui::runtime::env::RootEnv,
    #[cfg(not(target_arch = "wasm32"))]
    opening_jobs: opening::OpeningJobs,
    /// Dialog requests and their active operations.
    pub(crate) dialogs: dialogs::DialogState,
    /// Format pane's transient expansion and focus state.
    pub format_pane: panels::format_shape::FormatPaneState,
    /// Animation pane's transient selection and focus state.
    pub anim_pane: panels::animation::AnimPaneState,
    /// Fill editor's active popover and stop selection.
    pub fill_editor: panels::fillui::FillEditorState,
    /// Comments pane's transient editing state.
    pub comments_pane: craft::review::ui::CommentsPanelState,
    pane_menu: Option<(String, u64)>,
    smartart_focus: Option<usize>,
    slide_reveal: Option<SlideId>,
    /// Slide zoom insertion's pending choices.
    pub(crate) insert_zoom: ribbon::ZoomPick,
    /// Shape corner adjustments awaiting their command gesture.
    pub(crate) smooth_corners: HashMap<turappt_model::ShapeId, (f64, f64)>,
    /// Answers to colour menus' host requests.
    pub host_answers: Vec<craft::ui::runtime::requests::HostAnswer>,
    /// The open icon sheet's filter.
    pub(crate) icon_sheet: Option<String>,
    /// The editor canvas's authoritative view and geometry.
    pub canvas_view: craft::behavior::CanvasView,
    /// The document picture and its rendered region.
    pub picture: canvas::picture::SlidePicture,
    /// Alignment of the next tab stop inserted with the ruler.
    pub ruler_tab_kind: craft::text::ui::ruler::TabAlign,
    /// The open canvas context menu.
    pub(crate) canvas_menu: Option<canvas::context_menu::CanvasMenu>,
    /// Optional motion-mode request for the text editor host: `Some(false)` turns the caret blink off.
    pub(crate) caret_blink: Option<bool>,
    /// The input method context of the selected shape the canvas composes for (`text_host::show_selection_ime`).
    pub(crate) selection_ime: egui::ime_context::ImeContextTracker,
    /// Shape Fill's last command colour, initially Accent 1.
    pub last_fill: Value,
    /// Shape Outline's last command colour, initially Text 1.
    pub last_outline: Value,
    /// Table border pen parameters for `table.borders`.
    pub table_pen: Value,
    /// The open presentations and their engine state.
    pub session: Session,
    /// The browser presenter connection.
    pub services: Services,
    /// Persisted window preferences.
    pub ui: UiState,
    /// Spelling marks checked through the installed host's job service.
    pub squiggles: squiggles::Squiggles,
    /// Grammar marks from the organisation's LanguageTool (`turappt_engine::grammar`).
    pub grammar: canvas::grammar_marks::GrammarMarks,
    /// The word looked up in the Thesaurus pane.
    pub thesaurus_query: String,
    /// The AI assistant pane's state (`panels::assistant`).
    pub assist_ui: panels::assistant::AssistUi,
    /// The Citations pane's state (`panels::citations`).
    pub cite_ui: panels::citations::CiteUi,
    /// The Meeting Minutes pane's state (`panels::minutes`).
    pub minutes_ui: panels::minutes::MinutesUi,
    /// The Online Pictures and Icons pane.
    pub online_ui: panels::online::OnlineUi,
    /// The Canva pane ([`panels::canva`]).
    pub canva_ui: panels::canva::CanvaUi,
    /// The running slide show.
    pub show: Option<show::Show>,
    anim_preview: Option<AnimPreview>,
    reuse_target: Option<FileTarget>,
    /// Audio and video playback for editor and show commands.
    pub media: media::MediaHost,
    /// A transient status message and its monotonic timestamp in milliseconds.
    pub status: Option<(String, f64)>,
    /// A presentation being read in the background.
    pub opening: Option<opening::Opening>,
    fonts_noted: std::collections::HashSet<u64>,
    /// Frame and picture rendering measurements.
    pub perf: Perf,
    show_instance: u64,
    /// An eyedropper waiting for a sample from the slide.
    pub eyedropper: Option<eyedropper::Armed>,
    /// Whether the platform integrates its window controls into the title bar.
    pub integrated_titlebar: bool,
    /// Whether the window has the macOS inset frame, where the status bar also moves the window.
    pub inset_titlebar: bool,
    /// File view, or the start page when no presentation is open.
    pub backstage: Option<backstage::Backstage>,
    pending_urls: Vec<String>,
    #[cfg(not(target_arch = "wasm32"))]
    print_previews: craft::platform::temp::TempFiles,
    /// The Print page lists the system's printers and sends jobs straight to one
    /// ([`SlideApp::enable_direct_printing`]); off, it prints through the PDF viewer only. Off by
    /// default, so a window made in a test never reaches a real printer.
    pub(crate) direct_printing: bool,
    /// Where the main window goes back to once the show that moved it to another display ends.
    pub(crate) show_restore: Option<show::screens::Restore>,
    /// The macOS menu bar, once the desktop app installed it ([`SlideApp::install_menu_bar`]).
    pub(crate) menu_bar: Option<menubar::NativeMenus>,
    /// The organization policy ([`SlideApp::set_policy`]): locked settings, turned-off commands,
    /// the organization's templates, name and logo.
    pub(crate) policy: policy::Policy,
    /// The account's window side ([`account_ui`]): requests on a thread, File › Account's drafts.
    pub(crate) account: account_ui::AccountUi,
    /// The sign-in gate ([`gate`]): off unless the desktop app requires a sign-in.
    pub(crate) gate: gate::Gate,
    /// Presentations on the TuraOffice server ([`cloud_ui`]): requests off the UI thread, File ›
    /// Share's drafts.
    pub(crate) cloud: cloud_ui::CloudUi,
    /// The organisation template library's requests wake the window (set on the first frame).
    pub(crate) org_templates_background: bool,
    #[cfg(not(target_arch = "wasm32"))]
    updates_rt: updates_ui::Runtime,
    /// Selection pane: folded groups and the Shift-run anchor.
    pub selpane: selpane::State,
    pub(crate) align_to: Option<(Vec<turappt_model::ShapeId>, bool)>,
    /// The second document window, while open.
    pub doc_window: Option<doc_window::DocWindow>,
    /// Slide Sorter's folded sections and inline editing state.
    pub sorter: sorter::State,
    recent_checked: HashMap<String, bool>,
    pending_files: Vec<PendingFile>,
    host_start: Option<u64>,
    store: craft::settings::SettingsStore<settings::DeckSettings>,
    intake: Option<craft::platform::open::FileIntake>,
    at_exit: Option<Box<dyn FnOnce()>>,
    left: bool,
}

#[cfg(test)]
mod account_tests;
#[cfg(test)]
mod animpane_tests;
#[cfg(test)]
mod assist_tests;
#[cfg(test)]
mod browsetheme_tests;
#[cfg(test)]
mod cloud_tests;
#[cfg(test)]
mod collection_scroll_tests;
#[cfg(test)]
mod compare_tests;
#[cfg(test)]
#[path = "datetime_tests.rs"]
mod datetime_tests;
#[cfg(test)]
mod eyedropper_tests;
#[cfg(test)]
mod field_frame_tests;
#[cfg(test)]
mod gpu_lock;
#[cfg(test)]
mod host_save_tests;
#[cfg(test)]
mod huge_deck_tests;
#[cfg(test)]
mod ime_tests;
#[cfg(test)]
mod inbox_tests;
#[cfg(test)]
mod last_color_tests;
#[cfg(test)]
mod org_templates_tests;
#[cfg(test)]
mod presenter_tests;
#[cfg(test)]
mod reflection_pane_tests;
#[cfg(test)]
mod replacefonts_tests;
#[cfg(test)]
mod reuse_picker_tests;
#[cfg(test)]
mod ribbon_names_tests;
#[cfg(test)]
mod slide_size_tests;
#[cfg(test)]
mod split_button_tests;
#[cfg(test)]
pub(crate) mod test_harness;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod texture_limit_tests;
#[cfg(test)]
mod thumb_source_tests;
#[cfg(test)]
mod ui_soak_tests;
#[cfg(test)]
mod units_tests;
