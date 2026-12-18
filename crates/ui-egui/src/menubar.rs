//! The macOS menu bar: PowerPoint for Mac's menus (File, Edit, View, Insert, Format, Arrange,
//! Tools, Slide Show, Window, Help) over the app's own commands.
//!
//! - Every item runs a command the ribbon, a dialog or the palette already runs, with the same
//!   parameters, so a menu choice and its ribbon button do the same thing.
//! - Shortcuts come from the app's keymap, the user's changes included, so the menus show the keys
//!   that work. Only ⌘ and ⌃ shortcuts become key equivalents (craft-menu leaves tool keys like F5
//!   and Tab to the window); a key equivalent reaches the window as the key press it was.
//! - Enabled and checked follow the command states the ribbon shows, read each frame. A modal
//!   dialog greys every item, as the ribbon's commands are refused then.
//! - The desktop app installs it ([`SlideApp::install_menu_bar`]); off macOS, and in tests and the
//!   browser, nothing is installed and nothing here runs.

use craft::keymap::CommandRef;
use craft::menu::{
    Document, Gate, Item, ItemRole, ItemState, LayoutOptions, Menu, MenuBar, MenuRole, NativeMenu, Node, apply_keymap, apply_state, mac_layout,
};
use craft::ui::contract::Tracked;
use craft::ui::runtime::commands::{self, FirePhase, FireSource, Fired};
use serde_json::{Value, json};

use crate::SlideApp;
use crate::i18n::t;

/// The app's name in the app menu (About, Hide, Quit).
const APP_NAME: &str = "TuraPPT";

/// The menu bar while one is installed: the platform's driver and the menus it shows.
pub(crate) struct NativeMenus {
    menu: NativeMenu,
    model: Tracked<MenuBar>,
    /// What the menus were last built from: the language, the recent files and the open documents.
    built: Option<Inputs>,
    /// The keymap generation the shortcuts were last read from.
    keys: Option<u64>,
}

/// What the menus' structure depends on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Inputs {
    lang: &'static str,
    recent: Vec<String>,
    documents: Vec<(String, bool)>,
}

impl NativeMenus {
    /// A driver for `menu`, with no menus built yet.
    pub(crate) fn new(menu: NativeMenu) -> NativeMenus {
        NativeMenus { menu, model: Tracked::new(MenuBar::new(Vec::new())), built: None, keys: None }
    }
}

fn label(english: &str) -> String {
    t(english).to_owned()
}

fn item(id: &'static str, english: &'static str) -> Node {
    Node::Item(Item::new(CommandRef::new(id), label(english)).english(english))
}

fn with(id: &'static str, params: Value, english: &'static str) -> Node {
    Node::Item(Item::new(CommandRef::with_params(id, params), label(english)).english(english))
}

fn dialog(id: &'static str, english: &'static str) -> Node {
    with("app.dialog", json!({ "id": id }), english)
}

fn pane(pane: &'static str, english: &'static str) -> Node {
    with("view.pane", json!({ "pane": pane }), english)
}

fn submenu(english: &'static str, children: Vec<Node>) -> Node {
    Node::submenu(label(english), children).english(english)
}

fn menu(english: &'static str, role: MenuRole, children: Vec<Node>) -> Menu {
    Menu::new(label(english), children).english(english).role(role)
}

/// The file name a recent path shows in File › Open Recent.
fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or(path).to_owned()
}

/// PowerPoint for Mac's menus over this app's commands. `recent` lists the recent files, newest
/// first; `documents` the open presentations by name, the one in front marked.
pub(crate) fn model(recent: &[String], documents: &[(String, bool)]) -> MenuBar {
    let recent_items: Vec<Node> = if recent.is_empty() {
        vec![Node::Item(Item::new(CommandRef::new("app.openRecent"), label("No Recent Files")).english("No Recent Files").enabled(false))]
    } else {
        recent.iter().map(|path| Node::Item(Item::new(CommandRef::with_params("app.openRecent", json!({ "path": path })), file_name(path)))).collect()
    };
    let file = menu(
        "File",
        MenuRole::File,
        vec![
            item("file.new", "New Presentation"),
            with("app.backstage", json!({"page": "new"}), "New from Template…"),
            item("app.openDialog", "Open…"),
            submenu("Open Recent", recent_items),
            Node::Separator,
            item("app.closePresentation", "Close"),
            item("file.save", "Save"),
            item("app.saveAsDialog", "Save As…"),
            Node::Separator,
            item("app.exportDialog", "Export…"),
            with("picture.compress", json!({"all": true}), "Reduce File Size"),
            Node::Separator,
            dialog("slideSize", "Page Setup…"),
            with("app.backstage", json!({"page": "print"}), "Print…"),
            Node::Separator,
            with("app.backstage", json!({"page": "info"}), "Properties…"),
        ],
    );
    let edit = menu(
        "Edit",
        MenuRole::Edit,
        vec![
            item("edit.undo", "Undo"),
            item("edit.redo", "Redo"),
            Node::Separator,
            item("edit.cut", "Cut"),
            item("edit.copy", "Copy"),
            item("edit.paste", "Paste"),
            item("app.pasteSpecial", "Paste Special…"),
            item("edit.pasteText", "Paste and Match Formatting"),
            item("edit.delete", "Clear"),
            Node::Separator,
            item("edit.select_all", "Select All"),
            item("edit.duplicate", "Duplicate"),
            item("slide.delete", "Delete Slide"),
            Node::Separator,
            item("app.find", "Find…"),
            item("app.replace", "Replace…"),
            dialog("replaceFonts", "Replace Fonts…"),
            Node::Separator,
            item("app.palette", "Command Palette"),
        ],
    );
    let view = menu(
        "View",
        MenuRole::View,
        vec![
            item("view.normal", "Normal"),
            item("view.outline", "Outline View"),
            item("view.sorter", "Slide Sorter"),
            item("view.notesPage", "Notes Page"),
            item("view.reading", "Reading View"),
            Node::Separator,
            submenu(
                "Master",
                vec![
                    item("view.slideMaster", "Slide Master"),
                    item("view.handoutMaster", "Handout Master"),
                    item("view.notesMaster", "Notes Master"),
                ],
            ),
            item("view.closeMaster", "Close Master View"),
            Node::Separator,
            item("view.ruler", "Ruler"),
            item("view.gridlines", "Gridlines"),
            item("view.guides", "Guides"),
            item("view.gridOptions", "Grid Options…"),
            item("view.notes", "Notes"),
            Node::Separator,
            pane("format", "Format Pane"),
            pane("selection", "Selection Pane"),
            pane("animation", "Animation Pane"),
            pane("comments", "Comments"),
            pane("designer", "Designer"),
            item("review.thesaurusPane", "Thesaurus"),
            Node::Separator,
            item("view.zoomDialog", "Zoom…"),
            item("view.zoomIn", "Zoom In"),
            item("view.zoomOut", "Zoom Out"),
            item("view.fit", "Fit to Window"),
            Node::Separator,
            item("view.grayscale", "Grayscale"),
            item("view.dark", "Dark Mode"),
            item("view.collapseRibbon", "Collapse the Ribbon"),
        ],
    );
    let insert = menu(
        "Insert",
        MenuRole::Other,
        vec![
            item("slide.new", "New Slide"),
            item("slide.duplicate", "Duplicate Slide"),
            item("app.reuseSlidesDialog", "Reuse Slides…"),
            dialog("outline", "Slides from Outline…"),
            submenu(
                "Section",
                vec![
                    item("section.add", "Add Section"),
                    dialog("renameSection", "Rename Section…"),
                    item("section.removeAll", "Remove All Sections"),
                ],
            ),
            Node::Separator,
            item("insert.textBox", "Text Box"),
            submenu(
                "Shape",
                vec![
                    with("tool.set", json!({"kind": "shape", "preset": "rect"}), "Rectangle"),
                    with("tool.set", json!({"kind": "shape", "preset": "roundRect"}), "Rounded Rectangle"),
                    with("tool.set", json!({"kind": "shape", "preset": "ellipse"}), "Oval"),
                    with("tool.set", json!({"kind": "shape", "preset": "triangle"}), "Triangle"),
                    with("tool.set", json!({"kind": "shape", "preset": "line"}), "Line"),
                    with("tool.set", json!({"kind": "shape", "preset": "rightArrow"}), "Arrow"),
                ],
            ),
            dialog("table", "Table…"),
            item("insert.chart", "Chart"),
            dialog("smartart", "SmartArt…"),
            Node::Separator,
            item("app.insertPictureDialog", "Picture from File…"),
            item("insert.photoAlbum", "Photo Album…"),
            item("app.insertAudioDialog", "Audio from File…"),
            item("app.insertVideoDialog", "Video from File…"),
            Node::Separator,
            dialog("headerFooter", "Header and Footer…"),
            item("insert.slideNumber", "Slide Number"),
            dialog("dateTime", "Date & Time…"),
            dialog("symbol", "Symbol…"),
            dialog("equation", "Equation…"),
            with("insert.wordArt", json!({"style": 0}), "WordArt"),
            Node::Separator,
            dialog("hyperlink", "Hyperlink…"),
            dialog("action", "Action…"),
            dialog("comment", "New Comment"),
        ],
    );
    let format = menu(
        "Format",
        MenuRole::Other,
        vec![
            item("format.fontDialog", "Font…"),
            item("format.paragraphDialog", "Paragraph…"),
            dialog("bullets", "Bullets and Numbering…"),
            dialog("columns", "Columns…"),
            item("format.tabs", "Tabs…"),
            Node::Separator,
            submenu(
                "Font Style",
                vec![
                    item("format.bold", "Bold"),
                    item("format.italic", "Italic"),
                    item("format.underline", "Underline"),
                    item("format.strikethrough", "Strikethrough"),
                    item("format.superscript", "Superscript"),
                    item("format.subscript", "Subscript"),
                    item("format.textShadow", "Text Shadow"),
                ],
            ),
            submenu(
                "Change Case",
                vec![
                    with("format.case", json!({"mode": "sentence"}), "Sentence case."),
                    with("format.case", json!({"mode": "lower"}), "lowercase"),
                    with("format.case", json!({"mode": "upper"}), "UPPERCASE"),
                    with("format.case", json!({"mode": "title"}), "Capitalize Each Word"),
                    with("format.case", json!({"mode": "toggle"}), "tOGGLE cASE"),
                ],
            ),
            submenu(
                "Align Text",
                vec![
                    item("format.alignLeft", "Align Left"),
                    item("format.alignCenter", "Center"),
                    item("format.alignRight", "Align Right"),
                    item("format.justify", "Justify"),
                ],
            ),
            submenu(
                "Line Spacing",
                vec![
                    with("format.lineSpacing", json!({"lines": 1.0}), "1.0"),
                    with("format.lineSpacing", json!({"lines": 1.5}), "1.5"),
                    with("format.lineSpacing", json!({"lines": 2.0}), "2.0"),
                ],
            ),
            item("format.bullets", "Bullets"),
            item("format.numbering", "Numbering"),
            item("format.grow", "Increase Font Size"),
            item("format.shrink", "Decrease Font Size"),
            item("format.indent", "Increase List Level"),
            item("format.outdent", "Decrease List Level"),
            item("format.clear", "Clear All Formatting"),
            item("format.painter", "Format Painter"),
            Node::Separator,
            pane("format", "Shape…"),
            item("shape.sizePosition", "Size and Position…"),
            dialog("altText", "Alt Text…"),
            Node::Separator,
            item("slide.reset", "Reset Slide"),
            pane("background", "Slide Background…"),
            item("design.hideBackgroundGraphics", "Hide Background Graphics"),
            dialog("themeColors", "Theme Colors…"),
            dialog("themeFonts", "Theme Fonts…"),
            dialog("slideSize", "Slide Size…"),
        ],
    );
    let arrange = menu(
        "Arrange",
        MenuRole::Other,
        vec![
            item("arrange.bringToFront", "Bring to Front"),
            item("arrange.bringForward", "Bring Forward"),
            item("arrange.sendBackward", "Send Backward"),
            item("arrange.sendToBack", "Send to Back"),
            Node::Separator,
            submenu(
                "Align",
                vec![
                    with("arrange.align", json!({"edge": "left"}), "Align Left"),
                    with("arrange.align", json!({"edge": "center"}), "Align Center"),
                    with("arrange.align", json!({"edge": "right"}), "Align Right"),
                    Node::Separator,
                    with("arrange.align", json!({"edge": "top"}), "Align Top"),
                    with("arrange.align", json!({"edge": "middle"}), "Align Middle"),
                    with("arrange.align", json!({"edge": "bottom"}), "Align Bottom"),
                    Node::Separator,
                    with("arrange.distribute", json!({"dir": "horizontal"}), "Distribute Horizontally"),
                    with("arrange.distribute", json!({"dir": "vertical"}), "Distribute Vertically"),
                ],
            ),
            submenu(
                "Rotate or Flip",
                vec![
                    item("arrange.rotateRight", "Rotate Right 90°"),
                    item("arrange.rotateLeft", "Rotate Left 90°"),
                    item("arrange.flipVertical", "Flip Vertical"),
                    item("arrange.flipHorizontal", "Flip Horizontal"),
                ],
            ),
            Node::Separator,
            item("arrange.group", "Group"),
            item("arrange.ungroup", "Ungroup"),
            item("arrange.regroup", "Regroup"),
            submenu(
                "Merge Shapes",
                vec![
                    with("shape.merge", json!({"op": "union"}), "Union"),
                    with("shape.merge", json!({"op": "combine"}), "Combine"),
                    with("shape.merge", json!({"op": "fragment"}), "Fragment"),
                    with("shape.merge", json!({"op": "intersect"}), "Intersect"),
                    with("shape.merge", json!({"op": "subtract"}), "Subtract"),
                ],
            ),
            Node::Separator,
            pane("selection", "Selection Pane…"),
            item("shape.lock", "Lock"),
            item("shape.editPoints", "Edit Points"),
            item("shape.setDefault", "Set as Default Shape"),
        ],
    );
    let tools = menu(
        "Tools",
        MenuRole::Other,
        vec![
            item("review.spelling", "Spelling…"),
            item("review.thesaurusPane", "Thesaurus…"),
            dialog("language", "Language…"),
            dialog("autocorrect", "AutoCorrect Options…"),
            dialog("accessibility", "Check Accessibility"),
            Node::Separator,
            submenu(
                "Comments",
                vec![
                    dialog("comment", "New Comment"),
                    item("comment.next", "Next Comment"),
                    item("comment.prev", "Previous Comment"),
                    item("comment.delete", "Delete Comment"),
                ],
            ),
            item("app.compareDialog", "Compare…"),
            item("review.endCompare", "End Review"),
            Node::Separator,
            item("draw.inkToShape", "Ink to Shape"),
            with("app.qat", json!({"reset": true}), "Reset Quick Access Toolbar"),
            item("app.preferences", "Preferences…"),
        ],
    );
    let show = menu(
        "Slide Show",
        MenuRole::Other,
        vec![
            item("show.fromStart", "Play from Start"),
            item("show.fromCurrent", "Play from Current Slide"),
            with("show.start", json!({"rehearse": true}), "Rehearse Timings"),
            dialog("customShow", "Custom Slide Show…"),
            Node::Separator,
            item("show.presenter", "Presenter View"),
            dialog("setupShow", "Set Up Slide Show…"),
            item("slide.hide", "Hide Slide"),
            item("show.keepCursor", "Keep Mouse Cursor Visible"),
            item("show.swapDisplays", "Swap Displays"),
            item("show.end", "End Show"),
            Node::Separator,
            item("transition.applyAll", "Apply Transition to All Slides"),
            item("animation.preview", "Preview Animations"),
            item("animation.painter", "Animation Painter"),
            item("animation.clear", "Remove All Animations"),
        ],
    );
    let window = menu("Window", MenuRole::Window, vec![item("window.next", "Next Window"), item("view.newWindow", "New Window")]);
    let help = menu(
        "Help",
        MenuRole::Help,
        vec![
            item("app.palette", "Search Commands"),
            item("app.links", "Community Links"),
            item("app.checkUpdates", "Check for Updates…"),
            item("app.about", "About TuraPPT"),
        ],
    );
    let documents = documents
        .iter()
        .enumerate()
        .map(|(index, (name, front))| Document::new(CommandRef::with_params("window.next", json!({ "index": index })), name.clone()).active(*front))
        .collect();
    let mut bar = MenuBar::new(vec![file, edit, view, insert, format, arrange, tools, show, window, help]).documents(documents);
    bar.tag_item(&CommandRef::new("app.about"), ItemRole::About);
    bar.tag_item(&CommandRef::new("app.preferences"), ItemRole::Settings);
    bar
}

impl SlideApp {
    /// Show PowerPoint's menus in the macOS menu bar. Call once, from the app creator, on the main
    /// thread. Does nothing on other platforms or when AppKit refuses the menus; the ribbon stays
    /// either way.
    pub fn install_menu_bar(&mut self, ctx: &egui::Context) {
        if self.menu_bar.is_some() {
            return;
        }
        let bar = mac_layout(&model(&self.ui.recent, &self.document_names()), &LayoutOptions::new(APP_NAME)).bar;
        if let Some(menu) = craft::menu::mac::install(ctx, &bar) {
            self.menu_bar = Some(NativeMenus::new(menu));
        }
    }

    /// The open presentations' names and which is in front, for the Window menu.
    fn document_names(&self) -> Vec<(String, bool)> {
        let front = self.session.active_index();
        self.session.documents().iter().enumerate().map(|(i, doc)| (doc.title(), Some(i) == front)).collect()
    }

    /// Before the frame: key equivalents go to the window as key presses, and the items chosen
    /// since the last frame run, as a click on their ribbon button would.
    pub(crate) fn menu_bar_input(&mut self, ctx: &egui::Context) {
        let Some(menus) = self.menu_bar.as_mut() else { return };
        menus.menu.poll(ctx);
        menus.menu.set_gate(Gate::default().text_editing(ctx.egui_wants_keyboard_input()));
        let chosen = menus.menu.take_clicks(ctx);
        let time = ctx.input(|i| i.time);
        for command in chosen {
            // A modal dialog may have opened since the menu showed the item enabled.
            if !commands::resolve(ctx, command.clone()).enabled {
                continue;
            }
            self.fire(ctx, &Fired::new(command, FireSource::Menu, FirePhase::Press, time));
        }
    }

    /// After the frame: the menus follow the language, the recent files, the open presentations,
    /// the keymap and the commands' enabled and checked states.
    pub(crate) fn menu_bar_sync(&mut self, ctx: &egui::Context) {
        if self.menu_bar.is_none() {
            return;
        }
        let inputs = Inputs { lang: crate::i18n::current().code(), recent: self.ui.recent.clone(), documents: self.document_names() };
        let Some(menus) = self.menu_bar.as_mut() else { return };
        if menus.built.as_ref() != Some(&inputs) {
            menus.model = Tracked::new(model(&inputs.recent, &inputs.documents));
            menus.built = Some(inputs);
            menus.keys = None;
        }
        let generation = commands::keymap_generation(ctx);
        if menus.keys != Some(generation)
            && let Some(keymap) = commands::keymap(ctx)
        {
            apply_keymap(&mut menus.model, &keymap);
            menus.keys = Some(generation);
        }
        apply_state(&mut menus.model, |command| {
            // Open Recent's "No Recent Files" row opens nothing.
            if command.id == "app.openRecent" && command.params.is_null() {
                return ItemState::default().enabled(false);
            }
            let resolved = commands::resolve(ctx, command.clone());
            ItemState::default().enabled(resolved.enabled).checked(resolved.checked)
        });
        let translate = |english: &'static str| label(english);
        let holder = |chord: &craft::keymap::Chord| commands::holder(ctx, chord);
        let options = LayoutOptions::new(APP_NAME).label(&translate).keys(&holder);
        let lang = crate::i18n::current().code();
        for clash in menus.menu.sync_with(&(&menus.model, lang), || mac_layout(&menus.model, &options)) {
            log::info!("menu bar: {} keeps {:?}; {} {}", clash.command.id, clash.shortcut, clash.system, clash.resolution);
        }
    }
}

#[cfg(test)]
#[path = "menubar_tests.rs"]
mod tests;
