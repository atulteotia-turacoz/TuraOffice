//! Reading the organization policy, and what it does to the app.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use egui_kittest::kittest::Queryable as _;
use serde_json::json;
use turappt_engine::Session;

use super::*;
use crate::test_harness::harness;
use crate::{Services, SlideApp};

fn no_file(path: &Path) -> Result<Vec<u8>, String> {
    Err(format!("{} not found", path.display()))
}

fn folder(path: &Path) -> Result<Vec<PathBuf>, String> {
    if path == Path::new("/org/templates") {
        Ok(["Quarterly Review.potx", "notes.txt", "All Hands.pptx", "Board.turappt"].iter().map(|name| path.join(name)).collect())
    } else {
        Err("no such folder".into())
    }
}

fn parse(text: &str) -> Policy {
    Policy::parse(text, Path::new("/org"), &no_file, &folder)
}

#[test]
fn a_policy_locks_settings_turns_off_commands_and_lists_templates() {
    let policy = parse(
        r#"{
            "organization": " Turacoz ",
            "settings": {"language": "de", "units": "centimeters", "smartQuotes": false},
            "disable": ["file.print", "insert.*"],
            "templates": "templates",
            "updateChecks": false
        }"#,
    );
    assert!(policy.problems.is_empty(), "{:?}", policy.problems);
    assert_eq!(policy.organization, "Turacoz");
    assert!(policy.locks("language") && policy.locks("smartQuotes") && !policy.locks("dark"));
    assert!(!policy.allows("file.print"));
    assert!(!policy.allows("insert.textBox"), "a prefix rule covers the group");
    assert!(policy.allows("file.save") && policy.allows("format.bold"));
    assert!(!policy.update_checks && policy.agents);
    assert!(!policy.allows("app.checkUpdates"), "no update checks means Check for Updates is off too");
    let names: Vec<String> = policy.templates.iter().map(|path| template_name(path)).collect();
    assert_eq!(names, ["All Hands", "Board", "Quarterly Review"], "presentations only, by name");
}

#[test]
fn the_variable_never_replaces_the_systems_policy() {
    let system = Some(PathBuf::from("/Library/Application Support/TuraPPT/policy.json"));
    let mine = Some(std::ffi::OsString::from("/Users/me/empty.json"));
    assert_eq!(chosen_path(system.clone(), mine.clone()), system, "a user's file can't step around the organization's");
    assert_eq!(chosen_path(None, mine), Some(PathBuf::from("/Users/me/empty.json")), "without one, the variable tries a policy out");
    assert_eq!(chosen_path(None, Some(std::ffi::OsString::new())), None);
}

#[test]
fn what_a_policy_cannot_apply_is_reported_and_left_out() {
    let policy = parse(
        r#"{
            "settings": {"uiScale": 9, "language": "xx", "dark": "yes", "undoLimit": 3, "author": "Design Team"},
            "disable": ["", "file print"],
            "logo": "logo.png",
            "colour": "red"
        }"#,
    );
    assert_eq!(policy.settings.keys().collect::<Vec<_>>(), ["author"], "only the valid setting is locked");
    assert!(policy.disable.is_empty());
    let problems = policy.problems.join("\n");
    for expected in ["uiScale", "language", "dark", "undoLimit", "file print", "logo", "unknown key `colour`"] {
        assert!(problems.contains(expected), "{expected} is reported:\n{problems}");
    }
    let broken = parse("{ not json");
    assert!(broken.problems[0].contains("not valid JSON"));
    assert!(broken.settings.is_empty() && broken.disable.is_empty() && broken.update_checks);
}

fn with_policy(policy: Policy) -> egui_kittest::Harness<'static, SlideApp> {
    let mut h = harness(Session::with_new(), Services::default());
    let mut policy = policy;
    policy.source = Some(PathBuf::from("/org/policy.json"));
    h.state_mut().set_policy(policy);
    h.run();
    h
}

#[test]
fn locked_settings_hold_whatever_changes_them() {
    let mut h = with_policy(parse(r#"{"organization": "Turacoz", "settings": {"smartQuotes": false, "author": "Turacoz Team"}}"#));
    assert!(!h.state().session.prefs.smart_quotes);
    assert_eq!(h.state().session.prefs.author, "Turacoz Team");
    // Something else (an agent, an old settings file) turns it back on: the next frame undoes it.
    h.state_mut().session.prefs.smart_quotes = true;
    h.run();
    assert!(!h.state().session.prefs.smart_quotes);
}

#[test]
fn an_organisation_can_turn_off_online_pictures_and_icons() {
    let mut h = with_policy(parse(r#"{"organization": "Turacoz", "settings": {"onlineResources": false}}"#));
    h.state_mut().session.online.fetch = Some(std::sync::Arc::new(turappt_account::online::FakeFetch::default()));
    h.state_mut().session.prefs.online_notice_seen = true;
    assert!(!h.state().session.prefs.online_resources);
    let status = h.state_mut().run("online.status", json!({})).unwrap();
    assert_eq!(status["enabled"], false);
    assert!(status["reason"].as_str().unwrap().contains("organisation"), "{status}");
    let refused = h.state_mut().run("online.search", json!({"provider": "openverse", "query": "cells"})).unwrap_err();
    assert!(refused.contains("organisation"), "{refused}");
    // Preferences can't turn it back on.
    h.state_mut().session.prefs.online_resources = true;
    h.run();
    assert!(!h.state().session.prefs.online_resources);
    // The pane opens and says why instead of searching.
    h.state_mut().run("view.pane", json!({"pane": "online"})).unwrap();
    h.run();
    assert!(h.query_all_by_label_contains("turned off online pictures").next().is_some());
}

#[test]
fn turned_off_commands_are_refused_and_greyed() {
    let mut h = with_policy(parse(r#"{"organization": "Turacoz", "disable": ["slide.new", "app.exportDialog"]}"#));
    let slides = h.state().session.active().unwrap().doc.slides.len();
    let refused = h.state_mut().run("slide.new", json!({})).unwrap_err();
    assert!(refused.contains("Turacoz"), "{refused}");
    assert_eq!(h.state().session.active().unwrap().doc.slides.len(), slides);
    assert!(!craft::ui::runtime::commands::resolve(&h.ctx, "slide.new").enabled);
    assert!(!craft::ui::runtime::commands::resolve(&h.ctx, "app.exportDialog").enabled);
    assert!(craft::ui::runtime::commands::resolve(&h.ctx, "slide.duplicate").enabled);
    let described = h.state_mut().run("app.policy", json!({})).unwrap();
    assert_eq!(described["organization"], "Turacoz");
    assert_eq!(described["disable"], json!(["slide.new", "app.exportDialog"]));
}

#[test]
fn without_a_policy_nothing_is_locked() {
    let mut h = harness(Session::with_new(), Services::default());
    h.run();
    let described = h.state_mut().run("app.policy", json!({})).unwrap();
    assert_eq!(described["active"], false);
    assert!(h.state_mut().run("slide.new", json!({})).is_ok());
}

#[test]
fn preferences_shows_a_locked_setting_greyed_and_refuses_it() {
    use craft::automation::control::{ControlRequest, Reply};
    use egui_kittest::kittest::{NodeT as _, Queryable};
    let mut h = with_policy(parse(r#"{"organization": "Turacoz", "settings": {"smartQuotes": false}}"#));
    h.state_mut().open_dialog("preferences", json!({}));
    h.run_steps(3);
    let row = h.query_all_by_label("Replace straight quotes with smart quotes").find(|node| node.accesskit_node().is_disabled());
    assert!(row.is_some(), "the locked row is greyed");
    assert!(h.query_all_by_label_contains("Set by Turacoz").next().is_some(), "it says who locked it");
    let (request, _reply) = ControlRequest::new("ui.dialog.set", json!({"dialog": "top", "field": "smartQuotes", "value": true}));
    let ctx = h.ctx.clone();
    let Reply::Done(answer) = crate::control::handle(h.state_mut(), &ctx, &request) else { panic!("ui.dialog.set replies") };
    assert_ne!(answer["ok"], true, "a locked setting can't be set: {answer}");
    h.run_steps(2);
    assert!(!h.state().session.prefs.smart_quotes);
}

#[test]
fn an_organization_template_on_the_new_page_opens_untitled() {
    use egui_kittest::kittest::Queryable;
    let dir = std::env::temp_dir().join(format!("turappt-policy-templates-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let template = dir.join("Quarterly Review.potx");
    let mut maker = Session::with_new();
    maker.execute("slide.new", &json!({"title": "Agenda"})).unwrap();
    maker.execute("file.saveAs", &json!({"path": template.to_str().unwrap()})).unwrap();
    let mut policy = Policy::none();
    policy.organization = "Turacoz".into();
    policy.templates = vec![template.clone()];
    let mut h = with_policy(policy);
    let documents = h.state().session.documents().len();
    h.state_mut().run("app.backstage", json!({"page": "new"})).unwrap();
    h.run_steps(3);
    assert!(h.query_all_by_label("Turacoz templates").next().is_some(), "the organization's templates have their heading");
    h.get_by_label("Quarterly Review").click();
    h.run_steps(3);
    assert_eq!(h.state().session.documents().len(), documents + 1);
    let doc = h.state().session.active().unwrap();
    assert_eq!(doc.path, None, "untitled, so the template is never saved over");
    assert_eq!(doc.doc.slides.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_setting_notes_and_the_guide_list_every_value_a_policy_accepts() {
    let guide = include_str!("../../../docs/admin-policy.md");
    let note = |key: &str| LOCKABLE.iter().find(|(lockable, _)| *lockable == key).map(|(_, note)| *note).unwrap();
    let row = |key: &str| guide.lines().find(|line| line.starts_with(&format!("| `{key}` |"))).unwrap();
    let languages: Vec<&str> = std::iter::once(crate::i18n::AUTO).chain(crate::i18n::Lang::all().map(crate::i18n::Lang::code)).collect();
    let units = ["inches", "centimeters", "points", "pixels"];
    for (key, values) in [("language", &languages[..]), ("units", &units[..])] {
        for value in values {
            assert!(check_setting(key, &json!(value)).is_ok(), "a policy accepts {key} {value}");
            assert!(note(key).split([' ', ',']).any(|word| word == *value), "the {key} note names {value}: {}", note(key));
            assert!(row(key).contains(&format!("`\"{value}\"`")), "the guide's {key} row names {value}");
        }
    }
}
