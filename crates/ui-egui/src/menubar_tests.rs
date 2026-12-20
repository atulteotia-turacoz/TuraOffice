//! The macOS menu bar over a fake platform menu: what it lists, the states it shows and what a
//! choice runs. AppKit itself is tested in craft-menu.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use craft::menu::{Backend, Dispatch, Event};
use serde_json::json;
use turappt_engine::Session;

use super::*;
use crate::Services;
use crate::test_harness::harness;

type Shared<T> = Arc<Mutex<Vec<T>>>;

/// Stands in for AppKit: keeps what it was asked to show and hands out queued choices.
#[derive(Default)]
struct Fake {
    synced: Shared<MenuBar>,
    events: Shared<Event>,
}

impl Backend for Fake {
    fn sync(&mut self, bar: &MenuBar) {
        self.synced.lock().unwrap().push(bar.clone());
    }
    fn drain(&mut self) -> Vec<Event> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }
    fn attach(&mut self, _: Dispatch) {}
}

/// The app with a fake menu bar installed, what the bar was asked to show, and its event queue.
fn installed(session: Session) -> (egui_kittest::Harness<'static, SlideApp>, Shared<MenuBar>, Shared<Event>) {
    let fake = Fake::default();
    let (synced, events) = (fake.synced.clone(), fake.events.clone());
    let mut h = harness(session, Services::default());
    h.state_mut().menu_bar = Some(NativeMenus::new(NativeMenu::new(Box::new(fake))));
    h.run();
    (h, synced, events)
}

fn shown(synced: &Shared<MenuBar>) -> MenuBar {
    synced.lock().unwrap().last().cloned().expect("the menus were shown")
}

fn find<'a>(bar: &'a MenuBar, command: &CommandRef) -> &'a Item {
    bar.find(command).unwrap_or_else(|| panic!("{command} is in the menus"))
}

/// The dialogs `app.dialog` opens: the hosted forms and the typed dialogs.
fn known_dialog(id: &str) -> bool {
    crate::dialogs::FORMS.iter().any(|(form, _)| *form == id)
        || ["paragraph", "tabs", "hyperlink", "customShow", "spelling", "accessibility", "find", "about", "preferences", "autocorrect"].contains(&id)
}

#[test]
fn every_item_runs_a_command_the_app_knows() {
    let session = Session::with_new();
    let engine: Vec<&str> = session.commands().iter().map(|row| row.id).collect();
    let zoom = ZoomTargets { slides: vec!["1. Plan".into(), "2".into()], sections: vec!["Intro".into()] };
    let bar = model(&["/decks/Plan.pptx".into()], &[("Plan".into(), true)], &["Title Slide".into(), "Blank".into()], &zoom);
    let items = bar.items();
    assert!(items.len() > 150, "PowerPoint's menus are long: {}", items.len());
    for it in items {
        let id = it.command.id.as_str();
        let known = crate::app::catalog::is_ui_command(id) || engine.contains(&crate::app::catalog::edit_command_of(id));
        assert!(known, "{id} ({}) is no command", it.label);
        if id == "app.dialog" {
            let dialog = it.command.params["id"].as_str().unwrap();
            assert!(known_dialog(dialog), "no dialog {dialog}");
        }
        if let Some(row) = session.commands().into_iter().find(|row| row.id == id)
            && it.command.params.is_null()
        {
            assert!(!turappt_engine::cmd::needs_arguments(row.params), "{id} needs parameters the menu doesn't give");
        }
    }
    let titles: Vec<&str> = bar.menus.iter().map(|m| m.english.as_deref().unwrap_or(&m.title)).collect();
    assert_eq!(titles, ["File", "Edit", "View", "Insert", "Format", "Arrange", "Tools", "Slide Show", "Window", "Help"]);
}

#[test]
fn the_mac_layout_adds_the_app_menu_with_about_preferences_and_quit() {
    let (_h, synced, _) = installed(Session::with_new());
    let bar = shown(&synced);
    let app = &bar.menus[0];
    assert_eq!(app.title, "TuraPPT");
    let ids: Vec<String> =
        app.children.iter().filter_map(|node| if let Node::Item(it) = node { Some(it.command.id.clone()) } else { None }).collect();
    assert!(ids.iter().any(|id| id == "app.about"), "{ids:?}");
    assert!(ids.iter().any(|id| id == "app.preferences"), "{ids:?}");
    assert!(bar.menus.iter().any(|m| m.title == "Slide Show"));
    // Shortcuts come from the keymap: Save shows ⌘S, Bold ⌘B.
    assert!(find(&bar, &CommandRef::new("file.save")).shortcut.is_some());
    assert!(find(&bar, &CommandRef::new("format.bold")).shortcut.is_some());
}

#[test]
fn items_follow_the_commands_states() {
    let (mut h, synced, _) = installed(Session::with_new());
    let bar = shown(&synced);
    // Nothing is selected: nothing to group, and nothing to undo yet.
    assert!(!find(&bar, &CommandRef::new("arrange.group")).enabled);
    assert!(!find(&bar, &CommandRef::new("edit.undo")).enabled);
    assert!(find(&bar, &CommandRef::new("slide.new")).enabled);
    assert!(find(&bar, &CommandRef::with_params("app.dialog", json!({"id": "headerFooter"}))).enabled);
    h.state_mut().run("slide.new", json!({})).unwrap();
    h.run();
    assert!(find(&shown(&synced), &CommandRef::new("edit.undo")).enabled, "undo is offered after an edit");
}

#[test]
fn choosing_an_item_runs_its_command() {
    let (mut h, synced, events) = installed(Session::with_new());
    let slides = |h: &egui_kittest::Harness<'static, SlideApp>| h.state().session.active().unwrap().doc.slides.len();
    let before = slides(&h);
    events.lock().unwrap().push(Event::Click(CommandRef::new("slide.new")));
    h.run();
    assert_eq!(slides(&h), before + 1, "Insert › New Slide added a slide");
    events.lock().unwrap().push(Event::Click(CommandRef::with_params("view.pane", json!({"pane": "selection"}))));
    h.run();
    assert_eq!(h.state().ui.pane.as_deref(), Some("selection"), "View › Selection Pane opened the pane");
    events.lock().unwrap().push(Event::Click(CommandRef::new("edit.select_all")));
    h.run();
    assert!(find(&shown(&synced), &CommandRef::new("edit.undo")).enabled);
}

#[test]
fn open_recent_lists_the_recent_files_and_opens_only_those() {
    let (mut h, synced, _) = installed(Session::with_new());
    let recent = shown(&synced)
        .menus
        .iter()
        .flat_map(|m| m.children.iter())
        .find_map(|node| match node {
            Node::Submenu { english: Some(english), children, .. } if english == "Open Recent" => Some(children.clone()),
            _ => None,
        })
        .expect("File › Open Recent");
    assert!(matches!(&recent[..], [Node::Item(it)] if !it.enabled), "an empty list shows one greyed row");
    h.state_mut().ui.recent = vec!["/decks/Q3 Plan.pptx".into()];
    h.run();
    let item = find(&shown(&synced), &CommandRef::with_params("app.openRecent", json!({"path": "/decks/Q3 Plan.pptx"}))).clone();
    assert_eq!(item.label, "Q3 Plan.pptx");
    let refused = h.state_mut().run("app.openRecent", json!({"path": "/elsewhere/other.pptx"}));
    assert!(refused.unwrap_err().contains("not in the Recent list"));
}

/// The submenu titled `english` anywhere in the menus.
fn submenu_items(bar: &MenuBar, english: &str) -> Vec<Node> {
    fn walk(nodes: &[Node], english: &str) -> Option<Vec<Node>> {
        nodes.iter().find_map(|node| match node {
            Node::Submenu { english: Some(e), children, .. } if e == english => Some(children.clone()),
            Node::Submenu { children, .. } => walk(children, english),
            _ => None,
        })
    }
    bar.menus.iter().find_map(|m| walk(&m.children, english)).unwrap_or_else(|| panic!("no submenu {english}"))
}

#[test]
fn gallery_submenus_list_themes_layouts_transitions_animations_and_styles() {
    let (mut h, synced, events) = installed(Session::with_new());
    let bar = shown(&synced);
    // Themes: every built-in theme, by name.
    for theme in turappt_model::theme::builtin_themes() {
        find(&bar, &CommandRef::with_params("design.theme", json!({"name": theme.name})));
    }
    // The open presentation's layouts, in Format › Slide Layout and Insert › New Slide with Layout.
    let layouts: Vec<String> = h.state().session.active().unwrap().doc.masters[0].layouts.iter().map(|l| l.name.clone()).collect();
    assert!(!layouts.is_empty());
    for name in &layouts {
        find(&bar, &CommandRef::with_params("slide.layout", json!({"layout": name})));
        find(&bar, &CommandRef::with_params("slide.new", json!({"layout": name})));
    }
    // Transitions by category, animations by class, quick styles, picture styles and WordArt.
    let transitions = submenu_items(&bar, "Transition");
    assert!(transitions.iter().any(|n| matches!(n, Node::Submenu { english: Some(e), .. } if e == "Exciting")));
    for t in turappt_model::anim::TRANSITIONS {
        find(&bar, &CommandRef::with_params("transition.set", json!({"kind": t.0})));
    }
    for class in ["Entrance", "Emphasis", "Exit", "Motion Paths"] {
        assert!(!submenu_items(&bar, class).is_empty(), "{class}");
    }
    let fade = turappt_model::anim::ANIMATIONS.iter().find(|a| a.0 == "fade").unwrap();
    find(&bar, &CommandRef::with_params("animation.add", json!({"effect": "fade", "class": fade.2.xml()})));
    find(&bar, &CommandRef::with_params("shape.quickStyle", json!({"index": 41})));
    find(&bar, &CommandRef::with_params("picture.style", json!({"style": "metalFrame"})));
    find(&bar, &CommandRef::with_params("insert.wordArt", json!({"style": 5})));
    find(&bar, &CommandRef::with_params("design.variant", json!({"index": 3})));

    // Choosing them runs the gallery's command.
    let theme = turappt_model::theme::builtin_themes().into_iter().last().unwrap().name;
    events.lock().unwrap().push(Event::Click(CommandRef::with_params("design.theme", json!({"name": theme}))));
    h.run();
    assert_eq!(h.state().session.active().unwrap().doc.masters[0].theme.name, theme, "Format › Theme applied the theme");
    events.lock().unwrap().push(Event::Click(CommandRef::with_params("transition.set", json!({"kind": "push"}))));
    h.run();
    let kind = h.state().session.active().unwrap().doc.slides[0].transition.as_ref().map(|t| t.kind.clone());
    assert_eq!(kind.as_deref(), Some("push"), "Slide Show › Transition set the slide's transition");
    let before = h.state().session.active().unwrap().doc.slides.len();
    let last = layouts.last().unwrap().clone();
    events.lock().unwrap().push(Event::Click(CommandRef::with_params("slide.new", json!({"layout": last}))));
    h.run();
    assert_eq!(h.state().session.active().unwrap().doc.slides.len(), before + 1, "Insert › New Slide with Layout added a slide");
}

#[test]
fn layout_submenus_follow_the_front_presentation() {
    // No presentation: the layout submenus show one greyed row.
    let bar = model(&[], &[], &[], &ZoomTargets::default());
    let rows = submenu_items(&bar, "Slide Layout");
    assert!(matches!(&rows[..], [Node::Item(it)] if !it.enabled), "{rows:?}");
    // No slides or sections: Insert › Zoom's lists show one greyed row each, Summary Zoom is greyed.
    for list in ["Section Zoom", "Slide Zoom"] {
        let rows = submenu_items(&bar, list);
        assert!(matches!(&rows[..], [Node::Item(it)] if !it.enabled), "{list}: {rows:?}");
    }
    assert!(!find(&bar, &CommandRef::with_params("insert.zoom", json!({"kind": "summary", "unavailable": true}))).enabled);
}

#[test]
fn insert_zoom_lists_the_slides_and_sections_and_inserts_the_zoom_chosen() {
    let mut session = Session::with_new();
    for _ in 0..2 {
        session.execute("slide.new", &json!({})).unwrap();
    }
    let (mut h, synced, events) = installed(session);
    let bar = shown(&synced);
    // Three slides, each a Slide Zoom; no sections yet, so no summary.
    for index in 0..3 {
        find(&bar, &CommandRef::with_params("insert.zoom", json!({"kind": "slide", "slides": [index]})));
    }
    assert!(!find(&bar, &CommandRef::with_params("insert.zoom", json!({"kind": "summary", "unavailable": true}))).enabled);
    // A section appears in Section Zoom and turns Summary Zoom on.
    h.state_mut().run("section.add", json!({"name": "Results", "at": 1})).unwrap();
    h.run();
    let bar = shown(&synced);
    let sections = h.state().session.active().unwrap().doc.sections.len();
    let results = (0..sections).find(|i| h.state().session.active().unwrap().doc.sections[*i].name == "Results").unwrap();
    let section = find(&bar, &CommandRef::with_params("insert.zoom", json!({"kind": "section", "sections": [results]}))).clone();
    assert_eq!(section.label, "Results");
    assert!(find(&bar, &CommandRef::with_params("insert.zoom", json!({"kind": "summary"}))).enabled);
    // A slide's title shows in its row once typed.
    let shapes = |h: &egui_kittest::Harness<'static, SlideApp>| {
        let state = h.state().session.active().unwrap();
        state.doc.slides[state.selection.slide].shapes.len()
    };
    let before = shapes(&h);
    events.lock().unwrap().push(Event::Click(CommandRef::with_params("insert.zoom", json!({"kind": "slide", "slides": [2]}))));
    h.run();
    assert_eq!(shapes(&h), before + 1, "Insert › Zoom › Slide Zoom › 3 inserted one zoom");
}

#[test]
fn table_chart_and_diagram_style_submenus_run_their_gallery_commands() {
    let (mut h, synced, events) = installed(Session::with_new());
    let bar = shown(&synced);
    // Every table style, chart type and diagram style and colour is offered.
    for (id, _) in turappt_model::table::table_styles() {
        find(&bar, &CommandRef::with_params("table.style", json!({"style": id})));
    }
    for kind in turappt_model::chart::ChartType::MAIN {
        find(&bar, &CommandRef::with_params("chart.type", json!({"type": format!("{kind:?}")})));
    }
    for (id, _) in turappt_engine::cmd::smartart::STYLES {
        find(&bar, &CommandRef::with_params("smartArt.style", json!({"style": id})));
    }
    for (id, _) in turappt_engine::cmd::smartart::COLORS {
        find(&bar, &CommandRef::with_params("smartArt.colors", json!({"colors": id})));
    }
    // Nothing selected: the styles are greyed.
    let banded = CommandRef::with_params("table.style", json!({"style": "medium2-accent2"}));
    let pie = CommandRef::with_params("chart.type", json!({"type": "Pie"}));
    let outline = CommandRef::with_params("smartArt.style", json!({"style": "outline"}));
    assert!(!find(&bar, &banded).enabled && !find(&bar, &pie).enabled && !find(&bar, &outline).enabled);

    // A table: Table Style applies to it.
    let table = h.state_mut().run("insert.table", json!({"rows": 2, "cols": 2})).unwrap()["id"].as_u64().unwrap();
    h.run();
    assert!(find(&shown(&synced), &banded).enabled);
    assert!(!find(&shown(&synced), &pie).enabled, "no chart selected");
    events.lock().unwrap().push(Event::Click(banded));
    h.run();
    let shape = |h: &egui_kittest::Harness<'static, SlideApp>, id: u64| {
        let state = h.state().session.active().unwrap();
        state.doc.slides[state.selection.slide].shapes.iter().find(|s| u64::from(s.id.0) == id).cloned().unwrap()
    };
    assert!(matches!(&shape(&h, table).kind, turappt_model::ShapeKind::Table(t) if t.style == "medium2-accent2"), "Format › Table Style");

    // A chart: Chart Type changes it.
    let chart = h.state_mut().run("insert.chart", json!({"type": "Column"})).unwrap()["id"].as_u64().unwrap();
    h.run();
    assert!(find(&shown(&synced), &pie).enabled);
    events.lock().unwrap().push(Event::Click(pie));
    h.run();
    assert!(
        matches!(&shape(&h, chart).kind, turappt_model::ShapeKind::Chart(c) if c.kind == turappt_model::chart::ChartType::Pie),
        "Format › Chart Type"
    );

    // A diagram: Diagram Style and Change Colors restyle it.
    let diagram = h.state_mut().run("insert.smartArt", json!({"kind": "process", "items": ["Plan", "Build"]})).unwrap()["id"].as_u64().unwrap();
    h.run();
    assert!(find(&shown(&synced), &outline).enabled);
    events.lock().unwrap().push(Event::Click(outline));
    events.lock().unwrap().push(Event::Click(CommandRef::with_params("smartArt.colors", json!({"colors": "accent2"}))));
    h.run();
    let d = shape(&h, diagram).diagram.unwrap();
    assert_eq!((d.style.as_str(), d.colors.as_str()), ("outline", "accent2"), "Format › Diagram Style");
}

#[test]
fn chart_style_and_chart_colors_submenus_restyle_the_selected_chart() {
    let (mut h, synced, events) = installed(Session::with_new());
    let bar = shown(&synced);
    // Every look and every palette is offered, beside Chart Type.
    for (n, _) in turappt_model::chart_style::STYLES {
        find(&bar, &CommandRef::with_params("chart.style", json!({"style": n})));
    }
    for (key, _) in turappt_model::chart_style::PALETTES {
        find(&bar, &CommandRef::with_params("chart.colors", json!({"palette": key})));
    }
    let gradient = CommandRef::with_params("chart.style", json!({"style": 5}));
    let mono = CommandRef::with_params("chart.colors", json!({"palette": "monochrome2"}));
    assert!(!find(&bar, &gradient).enabled && !find(&bar, &mono).enabled, "greyed with nothing selected");

    // A table is not a chart: still greyed.
    h.state_mut().run("insert.table", json!({"rows": 2, "cols": 2})).unwrap();
    h.run();
    assert!(!find(&shown(&synced), &gradient).enabled && !find(&shown(&synced), &mono).enabled, "greyed for a table");

    // A chart: the look and the palette apply to it.
    let chart = h.state_mut().run("insert.chart", json!({"type": "Column"})).unwrap()["id"].as_u64().unwrap();
    h.run();
    assert!(find(&shown(&synced), &gradient).enabled && find(&shown(&synced), &mono).enabled);
    events.lock().unwrap().push(Event::Click(gradient));
    events.lock().unwrap().push(Event::Click(mono));
    h.run();
    let state = h.state().session.active().unwrap();
    let c = state.doc.slides[state.selection.slide]
        .shapes
        .iter()
        .find(|s| u64::from(s.id.0) == chart)
        .and_then(|s| if let turappt_model::ShapeKind::Chart(c) = &s.kind { Some(c.as_ref().clone()) } else { None })
        .unwrap();
    assert_eq!((c.chart_style, c.palette.as_str()), (Some(5), "monochrome2"), "Format › Chart Style and Chart Colors");
}
