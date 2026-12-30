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
//! - Galleries are submenus over the same commands their ribbon galleries run: Format › Theme,
//!   Theme Variants, Slide Layout, Shape Style, Picture Style, Table Style, Chart Type, Chart Style,
//!   Chart Colors and Diagram Style; Insert › New Slide with Layout, Decorative Text and Zoom; Slide
//!   Show › Transition and Animation. Slide Layout follows the open presentation's layouts, Insert ›
//!   Zoom its slides and sections. Table Style, the chart submenus and Diagram Style are greyed
//!   unless a table, chart or diagram is selected.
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
    /// Insert › Zoom's slides and sections, and the presentation and revision they were read from,
    /// so a large deck's titles are not read every frame.
    zoom: Option<((u64, u64), ZoomTargets)>,
}

/// What the menus' structure depends on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Inputs {
    lang: &'static str,
    recent: Vec<String>,
    documents: Vec<(String, bool)>,
    /// The front presentation's slide layouts, by name, for the layout submenus.
    layouts: Vec<String>,
    /// The front presentation's slides and sections, for Insert › Zoom.
    zoom: ZoomTargets,
}

/// What Insert › Zoom offers: the front presentation's slides (numbered, with their titles) and
/// its sections, by name.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ZoomTargets {
    pub(crate) slides: Vec<String>,
    pub(crate) sections: Vec<String>,
}

impl NativeMenus {
    /// A driver for `menu`, with no menus built yet.
    pub(crate) fn new(menu: NativeMenu) -> NativeMenus {
        NativeMenus { menu, model: Tracked::new(MenuBar::new(Vec::new())), built: None, keys: None, zoom: None }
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

/// A gallery entry: `english` is a name from the app's own lists (a theme, a transition, an effect),
/// shown in the interface language when the catalog has it.
fn named(id: &'static str, params: Value, english: &str) -> Node {
    Node::Item(Item::new(CommandRef::with_params(id, params), label(english)).english(english))
}

/// Format › Theme: the built-in themes, then Browse for Themes….
fn themes_submenu() -> Node {
    let mut items: Vec<Node> =
        turappt_model::theme::builtin_themes().iter().map(|theme| named("design.theme", json!({"name": theme.name}), &theme.name)).collect();
    items.push(Node::Separator);
    items.push(item("app.browseThemeDialog", "Browse for Themes…"));
    submenu("Theme", items)
}

/// The theme's four colour variants (Design › Variants).
fn variants_submenu() -> Node {
    let items = (0..4)
        .map(|index| {
            let english = format!("Variant {}", index + 1);
            let shown = crate::i18n::fmt(&label("Variant {n}"), &[("n", (index + 1).to_string().as_str())]);
            Node::Item(Item::new(CommandRef::with_params("design.variant", json!({ "index": index })), shown).english(english))
        })
        .collect();
    submenu("Theme Variants", items)
}

/// A slide layout submenu running `command` with each of the front presentation's layouts.
fn layouts_submenu(english: &'static str, command: &'static str, layouts: &[String]) -> Node {
    let items: Vec<Node> = if layouts.is_empty() {
        vec![Node::Item(
            Item::new(CommandRef::with_params(command, json!({"noLayouts": true})), label("No Layouts")).english("No Layouts").enabled(false),
        )]
    } else {
        // A layout's name is the presentation's own text: shown as written, never translated.
        layouts.iter().map(|name| Node::Item(Item::new(CommandRef::with_params(command, json!({ "layout": name })), name.clone()))).collect()
    };
    submenu(english, items)
}

/// Shape Style: the theme's quick styles, as the ribbon's Shape Styles gallery numbers them.
fn shape_styles_submenu() -> Node {
    let items = (0..42)
        .map(|index| {
            let english = format!("Quick Style {}", index + 1);
            let shown = crate::i18n::fmt(&label("Quick Style {n}"), &[("n", (index + 1).to_string().as_str())]);
            Node::Item(Item::new(CommandRef::with_params("shape.quickStyle", json!({ "index": index })), shown).english(english))
        })
        .collect();
    submenu("Shape Style", items)
}

/// Picture Style: the picture style gallery.
fn picture_styles_submenu() -> Node {
    let mut items: Vec<Node> =
        turappt_engine::cmd::picture_style::STYLES.iter().map(|(id, name)| named("picture.style", json!({ "style": id }), name)).collect();
    items.push(Node::Separator);
    items.push(with("picture.style", json!({"style": "none"}), "No Picture Style"));
    submenu("Picture Style", items)
}

/// Insert › Decorative Text: its styles.
fn word_art_submenu() -> Node {
    let items = (0..6)
        .map(|style| {
            let english = format!("Decorative Text style {}", style + 1);
            let shown = crate::i18n::fmt(&label("Decorative Text style {n}"), &[("n", (style + 1).to_string().as_str())]);
            Node::Item(Item::new(CommandRef::with_params("insert.wordArt", json!({ "style": style })), shown).english(english))
        })
        .collect();
    submenu("Decorative Text", items)
}

/// Slide Show › Transition: the transitions by category, as the Transitions gallery groups them.
fn transitions_submenu() -> Node {
    let list = turappt_model::anim::TRANSITIONS;
    let mut items: Vec<Node> = Vec::new();
    for category in ["Subtle", "Exciting", "Dynamic Content"] {
        let group: Vec<Node> = list.iter().filter(|t| t.2 == category).map(|t| named("transition.set", json!({"kind": t.0}), t.1)).collect();
        if !group.is_empty() {
            items.push(Node::submenu(label(category), group).english(category));
        }
    }
    submenu("Transition", items)
}

/// Slide Show › Animation: Add Animation's effects by class.
fn animations_submenu() -> Node {
    use turappt_model::anim::{ANIMATIONS, AnimClass};
    let mut items: Vec<Node> = Vec::new();
    for (class, english) in
        [(AnimClass::Entrance, "Entrance"), (AnimClass::Emphasis, "Emphasis"), (AnimClass::Exit, "Exit"), (AnimClass::Path, "Motion Paths")]
    {
        let group: Vec<Node> =
            ANIMATIONS.iter().filter(|a| a.2 == class).map(|a| named("animation.add", json!({"effect": a.0, "class": a.2.xml()}), a.1)).collect();
        if !group.is_empty() {
            items.push(Node::submenu(label(english), group).english(english));
        }
    }
    submenu("Animation", items)
}

/// A greyed row standing for an empty list (`english` says what is missing); `command` is the
/// list's command, marked so the menus never run it.
fn none_row(command: &'static str, english: &'static str) -> Node {
    Node::Item(Item::new(CommandRef::with_params(command, json!({"unavailable": true})), label(english)).english(english).enabled(false))
}

/// Insert › Zoom: Summary Zoom over the sections' first slides, Section Zoom › each section and
/// Slide Zoom › each slide, as the ribbon's Zoom picker inserts them.
fn zoom_submenu(zoom: &ZoomTargets) -> Node {
    let summary = if zoom.sections.is_empty() {
        // A summary zoom from the menu starts a part at each section: with none there is nothing
        // to summarize (the ribbon's picker chooses the slides instead).
        Node::Item(
            Item::new(CommandRef::with_params("insert.zoom", json!({"kind": "summary", "unavailable": true})), label("Summary Zoom"))
                .english("Summary Zoom")
                .enabled(false),
        )
    } else {
        with("insert.zoom", json!({"kind": "summary"}), "Summary Zoom")
    };
    let sections: Vec<Node> = if zoom.sections.is_empty() {
        vec![none_row("insert.zoom", "No Sections")]
    } else {
        // Section names and slide titles are the presentation's own text: shown as written.
        zoom.sections
            .iter()
            .enumerate()
            .map(|(index, name)| {
                Node::Item(Item::new(CommandRef::with_params("insert.zoom", json!({"kind": "section", "sections": [index]})), name.clone()))
            })
            .collect()
    };
    let slides: Vec<Node> = zoom
        .slides
        .iter()
        .enumerate()
        .map(|(index, name)| Node::Item(Item::new(CommandRef::with_params("insert.zoom", json!({"kind": "slide", "slides": [index]})), name.clone())))
        .collect();
    let slides = if slides.is_empty() { vec![none_row("insert.zoom", "No Slides")] } else { slides };
    submenu("Zoom", vec![summary, submenu("Section Zoom", sections), submenu("Slide Zoom", slides)])
}

/// Format › Table Style: the Table Styles gallery's styles, a submenu per family.
fn table_styles_submenu() -> Node {
    let styles = turappt_model::table::table_styles();
    let mut items: Vec<Node> = Vec::new();
    let mut families: Vec<(String, Vec<Node>)> = Vec::new();
    for (id, name) in &styles {
        let node = named("table.style", json!({ "style": id }), name);
        match id.split_once('-') {
            // `light1-accent2`: the family is the name before " - Accent".
            Some(_) => {
                let family = name.split(" - ").next().unwrap_or(name).to_string();
                match families.iter_mut().find(|(f, _)| *f == family) {
                    Some((_, nodes)) => nodes.push(node),
                    None => families.push((family, vec![node])),
                }
            }
            None => items.push(node),
        }
    }
    items.push(Node::Separator);
    for (family, nodes) in families {
        items.push(Node::submenu(label(&family), nodes).english(family));
    }
    submenu("Table Style", items)
}

/// Format › Chart Type: Change Chart Type's types, as the Chart Design tab lists them.
fn chart_types_submenu() -> Node {
    use turappt_model::chart::ChartType;
    let mut types: Vec<Node> = ChartType::MAIN.iter().map(|kind| named("chart.type", json!({ "type": format!("{kind:?}") }), kind.label())).collect();
    types.push(Node::Separator);
    types.extend(
        ChartType::OFFICE_2016
            .iter()
            .filter(|kind| !ChartType::MAIN.contains(kind))
            .map(|kind| named("chart.type", json!({ "type": format!("{kind:?}") }), kind.label())),
    );
    submenu("Chart Type", types)
}

/// Format › Chart Style: the looks of the Chart Design tab's Chart Styles gallery.
fn chart_styles_submenu() -> Node {
    let items = turappt_model::chart_style::STYLES.iter().map(|(n, name)| named("chart.style", json!({ "style": n }), name)).collect();
    submenu("Chart Style", items)
}

/// Format › Chart Colors: the Chart Design tab's Change Colors palettes, colourful then one accent each.
fn chart_colors_submenu() -> Node {
    let mut items: Vec<Node> = Vec::new();
    for (key, name) in turappt_model::chart_style::PALETTES {
        if key == "monochrome1" {
            items.push(Node::Separator);
        }
        items.push(named("chart.colors", json!({ "palette": key }), name));
    }
    submenu("Chart Colors", items)
}

/// Format › Diagram Style: the Diagram Styles and Change Colors menus of the Diagram tab.
fn diagram_styles_submenu() -> Node {
    use turappt_engine::cmd::smartart::{COLORS, STYLES};
    let mut items: Vec<Node> = STYLES.iter().map(|(id, name)| named("smartArt.style", json!({ "style": id }), name)).collect();
    items.push(Node::Separator);
    let colors = COLORS.iter().map(|(id, name)| named("smartArt.colors", json!({ "colors": id }), name)).collect();
    items.push(submenu("Change Colors", colors));
    submenu("Diagram Style", items)
}

/// The file name a recent path shows in File › Open Recent.
fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or(path).to_owned()
}

/// PowerPoint for Mac's menus over this app's commands. `recent` lists the recent files, newest
/// first; `documents` the open presentations by name, the one in front marked; `layouts` the front
/// presentation's slide layouts; `zoom` its slides and sections.
pub(crate) fn model(recent: &[String], documents: &[(String, bool)], layouts: &[String], zoom: &ZoomTargets) -> MenuBar {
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
            pane("designer", "Design Ideas"),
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
            layouts_submenu("New Slide with Layout", "slide.new", layouts),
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
            dialog("smartart", "Diagram…"),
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
            word_art_submenu(),
            Node::Separator,
            dialog("hyperlink", "Hyperlink…"),
            dialog("action", "Action…"),
            zoom_submenu(zoom),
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
            shape_styles_submenu(),
            picture_styles_submenu(),
            table_styles_submenu(),
            chart_types_submenu(),
            chart_styles_submenu(),
            chart_colors_submenu(),
            diagram_styles_submenu(),
            item("shape.sizePosition", "Size and Position…"),
            dialog("altText", "Alt Text…"),
            Node::Separator,
            layouts_submenu("Slide Layout", "slide.layout", layouts),
            item("slide.reset", "Reset Slide"),
            pane("background", "Slide Background…"),
            item("design.hideBackgroundGraphics", "Hide Background Graphics"),
            themes_submenu(),
            variants_submenu(),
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
            transitions_submenu(),
            item("transition.applyAll", "Apply Transition to All Slides"),
            animations_submenu(),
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
        let bar =
            mac_layout(&model(&self.ui.recent, &self.document_names(), &self.layout_names(), &zoom_targets(self)), &LayoutOptions::new(APP_NAME)).bar;
        if let Some(menu) = craft::menu::mac::install(ctx, &bar) {
            self.menu_bar = Some(NativeMenus::new(menu));
        }
    }

    /// The front presentation's slide layouts (its first master's), for the layout submenus.
    fn layout_names(&self) -> Vec<String> {
        self.session
            .active()
            .and_then(|state| state.doc.masters.first().map(|master| master.layouts.iter().map(|layout| layout.name.clone()).collect()))
            .unwrap_or_default()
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
        let stamp = self.session.active().map(|state| (state.uid, state.revision));
        let cached = self.menu_bar.as_ref().and_then(|menus| menus.zoom.as_ref()).filter(|(at, _)| Some(*at) == stamp).map(|(_, zoom)| zoom.clone());
        let zoom = cached.unwrap_or_else(|| zoom_targets(self));
        let inputs = Inputs {
            lang: crate::i18n::current().code(),
            recent: self.ui.recent.clone(),
            documents: self.document_names(),
            layouts: self.layout_names(),
            zoom,
        };
        let selected = selected_kinds(self);
        let Some(menus) = self.menu_bar.as_mut() else { return };
        menus.zoom = stamp.map(|at| (at, inputs.zoom.clone()));
        if menus.built.as_ref() != Some(&inputs) {
            menus.model = Tracked::new(model(&inputs.recent, &inputs.documents, &inputs.layouts, &inputs.zoom));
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
            // A layout submenu's "No Layouts" row, and the other rows standing for an empty list,
            // run nothing.
            if command.params.get("noLayouts").is_some() || command.params.get("unavailable").is_some() {
                return ItemState::default().enabled(false);
            }
            // Table, chart and diagram styles apply to a selected table, chart or diagram only.
            if !selected.allows(&command.id) {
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

/// Insert › Zoom's slides ("3. Results", or "3" for a slide without a title) and sections of the
/// front presentation.
fn zoom_targets(app: &SlideApp) -> ZoomTargets {
    let Some(state) = app.session.active() else { return ZoomTargets::default() };
    let doc = &state.doc;
    let slides = doc
        .slides
        .iter()
        .enumerate()
        .map(|(index, slide)| {
            let title = slide.title();
            let title: String = title.lines().next().unwrap_or("").trim().chars().take(60).collect();
            if title.is_empty() { (index + 1).to_string() } else { format!("{}. {title}", index + 1) }
        })
        .collect();
    let sections = doc.sections.iter().map(|section| section.name.clone()).collect();
    ZoomTargets { slides, sections }
}

/// What kinds of object the selection holds, for the style submenus.
#[derive(Clone, Copy, Debug, Default)]
struct SelectedKinds {
    table: bool,
    chart: bool,
}

impl SelectedKinds {
    /// Whether the menus may offer `command` for this selection (diagram commands check their own).
    fn allows(self, command: &str) -> bool {
        match command {
            "table.style" => self.table,
            "chart.type" | "chart.style" | "chart.colors" => self.chart,
            _ => true,
        }
    }
}

fn selected_kinds(app: &SlideApp) -> SelectedKinds {
    let mut kinds = SelectedKinds::default();
    if let Some(state) = app.session.active() {
        for shape in state.selected_shapes() {
            match shape.kind {
                turappt_model::ShapeKind::Table(_) => kinds.table = true,
                turappt_model::ShapeKind::Chart(_) => kinds.chart = true,
                _ => {}
            }
        }
    }
    kinds
}

#[cfg(test)]
#[path = "menubar_tests.rs"]
mod tests;
