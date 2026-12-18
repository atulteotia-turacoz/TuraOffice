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
    let bar = model(&["/decks/Plan.pptx".into()], &[("Plan".into(), true)]);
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
