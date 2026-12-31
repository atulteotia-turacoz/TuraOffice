#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Read;
use std::sync::Arc;

use serde_json::json;
use turappt_account::docs::Transport;
use turappt_account::fake_templates::FakeTemplates;

use crate::Session;

/// A synthetic two-slide template of a made-up client.
fn example_template() -> Vec<u8> {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"title": "Example Pharma agenda"})).unwrap();
    turappt_pptx::export_as(&s.doc().unwrap().doc, "potx").unwrap()
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("turappt-org-templates-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn session(fake: &FakeTemplates, cache: Option<std::path::PathBuf>) -> Session {
    let mut s = Session::default();
    let f = fake.clone();
    s.org_templates.set_transport(Some(Arc::new(move || Arc::new(f.clone()) as Arc<dyn Transport>)));
    s.org_templates.set_cache_dir(cache);
    s
}

#[test]
fn lists_by_client_and_starts_untitled_presentations() {
    let fake = FakeTemplates::new();
    let png = crate::cmd::org_templates::thumbnail_png(&Session::with_new().doc().unwrap().doc).unwrap();
    let a = fake.add("Quarterly review", "Example Pharma", "Quarterly review.potx", &example_template(), Some(&png));
    fake.add("Plain", "", "Plain.potx", &example_template(), None);
    let cache = scratch("list");
    let mut s = session(&fake, Some(cache.clone()));

    let v = s.execute("templates.org.list", &json!({})).unwrap();
    assert_eq!(v["loaded"], true);
    assert_eq!(v["clients"], json!(["Example Pharma"]));
    assert_eq!(v["templates"].as_array().unwrap().len(), 2);
    assert_eq!(v["canManage"], false);
    assert_eq!(v["offline"], false);
    assert_eq!(s.org_templates.thumbnail(&a).as_deref(), Some(&png));

    let made = s.execute("templates.org.new", &json!({"id": a})).unwrap();
    assert_eq!((made["slides"].as_u64(), made["fromCache"].as_bool()), (Some(2), Some(false)));
    let doc = s.active().unwrap();
    assert_eq!(doc.path, None, "untitled: Save asks where");
    assert!(doc.title.starts_with("Presentation"));
    assert_eq!(fake.downloads(), 1);

    // Unchanged: the copy kept here, no second download.
    let again = s.execute("templates.org.new", &json!({"id": a})).unwrap();
    assert_eq!(again["fromCache"], true);
    assert_eq!(fake.downloads(), 1);
    let listed = s.execute("templates.org.list", &json!({"refresh": true})).unwrap();
    assert_eq!(listed["templates"].as_array().unwrap().iter().find(|t| t["id"] == json!(a)).unwrap()["cached"], true);

    // A new version downloads again.
    let mut v2 = Session::with_new();
    v2.execute("slide.new", &json!({})).unwrap();
    v2.execute("slide.new", &json!({})).unwrap();
    fake.replace(&a, &turappt_pptx::export_as(&v2.doc().unwrap().doc, "potx").unwrap());
    s.execute("templates.org.list", &json!({"refresh": true})).unwrap();
    let newer = s.execute("templates.org.new", &json!({"id": a})).unwrap();
    assert_eq!((newer["slides"].as_u64(), newer["fromCache"].as_bool()), (Some(3), Some(false)));
    assert_eq!(fake.downloads(), 2);

    // Offline: the list and the kept template still work, in a new session.
    fake.set_down(true);
    let mut later = session(&fake, Some(cache.clone()));
    let offline = later.execute("templates.org.list", &json!({})).unwrap();
    assert_eq!((offline["offline"].as_bool(), offline["templates"].as_array().map(Vec::len)), (Some(true), Some(2)));
    assert!(later.org_templates.thumbnail(&a).is_some(), "thumbnails come from the cache");
    let kept = later.execute("templates.org.new", &json!({"id": a})).unwrap();
    assert_eq!((kept["slides"].as_u64(), kept["fromCache"].as_bool()), (Some(3), Some(true)));
    let other = offline["templates"].as_array().unwrap().iter().find(|t| t["id"] != json!(a)).unwrap()["id"].as_str().unwrap().to_string();
    assert!(later.execute("templates.org.new", &json!({"id": other})).is_err(), "never downloaded: not offline");

    // Without a cache, offline is an error.
    let mut bare = session(&fake, None);
    assert!(bare.execute("templates.org.list", &json!({})).is_err());
    assert!(bare.org_templates.error().is_some());
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn a_removed_template_is_not_opened_from_the_cache() {
    let fake = FakeTemplates::new();
    let a = fake.add("Example", "Example Pharma", "Example.potx", &example_template(), None);
    let cache = scratch("removed");
    let mut s = session(&fake, Some(cache.clone()));
    s.execute("templates.org.list", &json!({})).unwrap();
    s.execute("templates.org.new", &json!({"id": a})).unwrap();
    // Another server (where the template doesn't exist) answers 404 for the same id.
    let elsewhere = FakeTemplates::new();
    let f = elsewhere.clone();
    s.org_templates.set_transport(Some(Arc::new(move || Arc::new(f.clone()) as Arc<dyn Transport>)));
    let docs = s.documents().len();
    let err = s.execute("templates.org.new", &json!({"id": a})).unwrap_err().to_string();
    assert!(err.contains("isn't in the library"), "{err}");
    assert_eq!(s.documents().len(), docs);
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn managers_publish_the_presentation_as_a_template_with_a_thumbnail() {
    let fake = FakeTemplates::new();
    let mut s = session(&fake, None);
    s.execute("file.new", &json!({})).unwrap();
    let refused = s.execute("templates.org.publish", &json!({"name": "Example Pharma deck"})).unwrap_err().to_string();
    assert!(refused.contains("template managers"), "{refused}");
    assert!(s.execute("templates.org.publish", &json!({"name": " "})).is_err());

    fake.set_manager(true);
    let done =
        s.execute("templates.org.publish", &json!({"name": "Example Pharma deck", "client": "Example Pharma", "category": "Presentation"})).unwrap();
    assert_eq!(done["published"], true);
    let id = done["template"]["id"].as_str().unwrap();
    let (meta, bytes, thumb) = fake.stored(id).unwrap();
    assert_eq!(meta["file_name"], "Example Pharma deck.potx");
    assert_eq!(meta["client"], "Example Pharma");
    assert!(thumb.unwrap().starts_with(b"\x89PNG"));
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut types = String::new();
    zip.by_name("[Content_Types].xml").unwrap().read_to_string(&mut types).unwrap();
    assert!(types.contains("presentationml.template.main+xml"), "{types}");

    // Only some people.
    let some = s.execute("templates.org.publish", &json!({"name": "Team only", "people": ["a@example.com"], "thumbnail": false})).unwrap();
    let (meta, _, thumb) = fake.stored(some["template"]["id"].as_str().unwrap()).unwrap();
    assert_eq!((meta["visibility"].as_str(), thumb), (Some("people"), None));
}

#[test]
fn in_the_window_requests_finish_on_the_next_tick() {
    let fake = FakeTemplates::new();
    let a = fake.add("Example", "Example Pharma", "Example.potx", &example_template(), None);
    let mut s = session(&fake, None);
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let tx = std::sync::Mutex::new(tx);
    s.org_templates.set_background(Some(Arc::new(move || {
        let _ = tx.lock().unwrap().send(());
    })));
    let v = s.execute("templates.org.list", &json!({})).unwrap();
    assert_eq!(v["started"], true);
    rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    assert!(s.org_templates.wants_tick());
    let t = s.execute("templates.org.tick", &json!({})).unwrap();
    assert_eq!(t["events"][0]["kind"], "listed");
    assert_eq!(s.org_templates.library().unwrap().templates.len(), 1);

    let before = s.documents().len();
    assert_eq!(s.execute("templates.org.new", &json!({"id": a})).unwrap()["started"], true);
    rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    let t = s.execute("templates.org.tick", &json!({})).unwrap();
    assert_eq!(t["events"][0]["kind"], "opened");
    assert_eq!(s.documents().len(), before + 1);
}
