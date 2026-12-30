//! Right-click menus close once an item is chosen, on Escape and on a click outside (#review).

use egui::PointerButton;
use egui_kittest::kittest::{NodeT, Queryable};

use super::window_rig::*;
use super::*;

/// The page's right-click menu goes away once an item is chosen (a command row, a submenu's row), on Escape and on a
/// click outside it; the item's action runs.
#[test]
fn the_page_menu_closes_after_an_item_is_chosen_or_outside_is_clicked() {
    let mut h = window("Lanterns glow at dusk");
    let open_menu = |h: &mut H| {
        h.state_mut().run("select.all", json!({})).unwrap();
        steps(h, 2);
        let at = h.state().canvas.shown.rect.center();
        // On the selected text (the first line, inside the margins): the menu acts on the selection.
        let text = crate::canvas::page_to_screen(h.state_mut(), 0, 110.0, 80.0).unwrap_or(at);
        click(h, text, PointerButton::Secondary);
        steps(h, 4);
        assert!(h.state().canvas.context_menu_open, "a right click opened the menu");
    };
    let menu_row = |h: &H, name: &str| h.query_all_by_label(name).find(|n| menu_role(n.accesskit_node().role())).map(|n| n.rect());
    open_menu(&mut h);
    let nc = menu_row(&h, "New Comment").expect("New Comment").center();
    click(&mut h, nc, PointerButton::Primary);
    steps(&mut h, 4);
    assert!(!h.state().canvas.context_menu_open, "choosing New Comment closed the menu");
    assert_eq!(h.state().session.doc.comments.len(), 1, "and made the comment");
    h.key_press(egui::Key::Escape);
    steps(&mut h, 3);
    // A command row: Copy runs and the menu closes.
    open_menu(&mut h);
    let copy = menu_row(&h, "Copy").expect("the menu has Copy").center();
    click(&mut h, copy, PointerButton::Primary);
    steps(&mut h, 4);
    assert!(!h.state().canvas.context_menu_open, "choosing Copy closed the menu");
    assert!(menu_row(&h, "Paste Special…").is_none(), "no menu row is left on screen");
    // A row that opens a dialog closes the menu too.
    open_menu(&mut h);
    let font = menu_row(&h, "Font…").expect("the menu has Font…").center();
    click(&mut h, font, PointerButton::Primary);
    steps(&mut h, 4);
    assert!(!h.state().canvas.context_menu_open, "choosing Font… closed the menu");
    assert!(menu_row(&h, "Copy").is_none());
    h.key_press(egui::Key::Escape);
    steps(&mut h, 3);
    // A click outside the menu, on the page, closes it.
    open_menu(&mut h);
    let outside = crate::canvas::page_to_screen(h.state_mut(), 0, 400.0, 600.0).unwrap();
    click(&mut h, outside, PointerButton::Primary);
    steps(&mut h, 4);
    assert!(!h.state().canvas.context_menu_open, "a click outside closed the menu");
    assert!(menu_row(&h, "Copy").is_none());
    // A second right click elsewhere moves the menu rather than stacking another.
    open_menu(&mut h);
    let again = crate::canvas::page_to_screen(h.state_mut(), 0, 300.0, 300.0).unwrap();
    click(&mut h, again, PointerButton::Secondary);
    steps(&mut h, 4);
    assert_eq!(h.query_all_by_label("Copy").filter(|n| menu_role(n.accesskit_node().role())).count(), 1, "one menu");
    h.key_press(egui::Key::Escape);
    steps(&mut h, 3);
    assert!(!h.state().canvas.context_menu_open, "Escape closed it");
}

/// A spelling suggestion chosen from the right-click menu replaces the word and closes the menu.
#[test]
fn a_spelling_suggestion_closes_the_menu() {
    let mut h = window("The lantren glows");
    h.state_mut().run("review.proofing", json!({"value": true})).unwrap();
    h.state_mut().run("select.text", json!({"text": "lantren"})).unwrap();
    steps(&mut h, 3);
    h.state_mut().run("ui.contextMenu", json!({})).unwrap();
    steps(&mut h, 4);
    assert!(h.state().canvas.context_menu_open);
    let row =
        h.query_all_by_label("lantern").find(|n| menu_role(n.accesskit_node().role())).map(|n| n.rect().center()).expect("the suggestion lantern");
    click(&mut h, row, PointerButton::Primary);
    steps(&mut h, 4);
    assert!(!h.state().canvas.context_menu_open, "choosing a suggestion closed the menu");
    assert!(h.state().session.doc.plain_text(turaword_doc::StoryRef::Body).contains("lantern glows"));
}

/// The status bar's word count menu (a right click on the count) closes once a unit is chosen.
#[test]
fn the_status_bar_menu_closes_after_a_choice() {
    let mut h = window("Lanterns glow at dusk");
    let count = h
        .query_all_by_label_contains("words")
        .filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
        .map(|n| n.rect())
        .find(|r| r.min.y > 800.0)
        .expect("the status bar's word count");
    click(&mut h, count.center(), PointerButton::Secondary);
    steps(&mut h, 4);
    let row = h
        .query_all_by_label_contains("Characters")
        .find(|n| menu_role(n.accesskit_node().role()))
        .map(|n| n.rect().center())
        .expect("the count menu's rows");
    click(&mut h, row, PointerButton::Primary);
    steps(&mut h, 4);
    assert!(h.query_all_by_label_contains("Characters").all(|n| !menu_role(n.accesskit_node().role())), "the menu closed after the choice");
    assert_ne!(h.state().ui.status_count, crate::StatusCount::Words, "the choice ran");
}
