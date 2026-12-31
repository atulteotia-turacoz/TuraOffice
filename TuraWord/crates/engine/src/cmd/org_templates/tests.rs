//! The organisation's template library against the in-memory library: listing with a client
//! filter and search, thumbnails, New from template (downloaded, then from the offline cache),
//! the cached list when the server can't be reached, and publishing (template managers).
//! Templates are synthetic ("Example Pharma", made-up colours).
#![cfg(not(target_arch = "wasm32"))]

use std::sync::Arc;

use serde_json::{Value, json};
use turaword_account::Api as _;
use turaword_account::fake::FakeApi;
use turaword_account::fake_templates::FakeTemplates;
use turaword_doc::StoryRef;

use crate::Session;
use crate::server_docs::{TransportFactory, set_transport};

const WRITER: &str = "writer@example.com";
const MANAGER: &str = "manager@example.com";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nthumbnail";

fn library() -> (FakeApi, FakeTemplates) {
    let api = FakeApi::new();
    for email in [WRITER, MANAGER] {
        api.add_user(email, "correct horse", "Someone", false);
        api.set_apps(email, &["turaword"]);
    }
    let lib = FakeTemplates::new(api.clone());
    lib.add_manager(MANAGER);
    (api, lib)
}

fn session_as(api: &FakeApi, lib: &FakeTemplates, email: &str, cache: Option<&std::path::Path>) -> Session {
    let token = api.login(email, "correct horse").unwrap().0;
    let lib = lib.clone();
    let factory: TransportFactory = Arc::new(move || Box::new(lib.transport(Some(token.clone()))));
    let mut s = Session::new(crate::blank_document(&Default::default()));
    set_transport(&mut s, Some(factory));
    super::set_cache_dir(&mut s, cache.map(std::path::Path::to_path_buf));
    s
}

fn template_bytes(text: &str) -> Vec<u8> {
    let mut t = Session::new(turaword_doc::Document::from_text(text));
    t.run("styles.modify", &json!({"style": "Heading1", "chr": {"color": "1F5A7A"}})).unwrap();
    crate::io::save_bytes("t.dotx", &t.doc).unwrap()
}

fn names(v: &Value) -> Vec<String> {
    v["templates"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
}

fn scratch(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tw-org-templates-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

#[test]
fn the_list_filters_by_client_and_search_and_brings_thumbnails() {
    let (api, lib) = library();
    lib.add("turaword", "Report", "Example Pharma", "Report.dotx", &template_bytes("Report body"), Some(PNG));
    lib.add("turaword", "Meeting minutes", "Other Client", "Minutes.dotx", &template_bytes("Minutes body"), None);
    lib.add("turappt", "Deck", "Example Pharma", "Deck.potx", b"PK deck", None);
    let mut s = session_as(&api, &lib, WRITER, None);
    let all = s.run("file.orgTemplates", &json!({})).unwrap();
    assert_eq!(names(&all), ["Report", "Meeting minutes"], "TuraWord's only");
    assert_eq!(all["clients"], json!(["Example Pharma", "Other Client"]));
    assert_eq!(all["canManage"], json!(false));
    assert_eq!(all["offline"], json!(false));
    let report = &all["templates"][0];
    assert_eq!(report["thumbnail"], json!(true));
    assert_eq!(super::thumbnail(&s, report["id"].as_str().unwrap()).as_deref().map(Vec::as_slice), Some(PNG));
    assert_eq!(names(&s.run("file.orgTemplates", &json!({"client": "other client"})).unwrap()), ["Meeting minutes"]);
    assert_eq!(names(&s.run("file.orgTemplates", &json!({"q": "pharma rep"})).unwrap()), ["Report"]);
    assert!(names(&s.run("file.orgTemplates", &json!({"q": "nothing like it"})).unwrap()).is_empty());
}

#[test]
fn new_from_a_library_template_opens_an_untitled_attached_document_and_then_works_offline() {
    let (api, lib) = library();
    let id = lib.add("turaword", "Report", "Example Pharma", "Report.dotx", &template_bytes("Report body"), None);
    let cache = scratch("cache");
    let mut s = session_as(&api, &lib, WRITER, Some(&cache));
    s.run("file.orgTemplates", &json!({})).unwrap();
    let r = s.run("file.newFromOrgTemplate", &json!({"id": id})).unwrap();
    assert_eq!(r["opened"], json!(true));
    assert_eq!(s.documents().len(), 2);
    assert_eq!(s.path, None, "never the template itself");
    assert!(s.doc.plain_text(StoryRef::Body).contains("Report body"));
    let attached = s.doc.settings.attached_template.clone().unwrap();
    assert!(attached.starts_with(&*cache.to_string_lossy()) && attached.ends_with(".dotx"), "{attached}");
    assert_eq!(lib.downloads(), 1);

    // Again: the cached copy is current, so nothing is downloaded.
    s.run("file.newFromOrgTemplate", &json!({"id": id})).unwrap();
    assert_eq!(lib.downloads(), 1);
    assert_eq!(s.documents().len(), 3);

    // Offline: a new session shows the cached list and opens the cached copy.
    lib.set_down(true);
    let mut off = session_as(&api, &lib, WRITER, Some(&cache));
    let listed = off.run("file.orgTemplates", &json!({})).unwrap();
    assert_eq!(listed["offline"], json!(true));
    assert_eq!(names(&listed), ["Report"]);
    assert_eq!(listed["templates"][0]["cached"], json!(true));
    off.run("file.newFromOrgTemplate", &json!({"id": id})).unwrap();
    assert!(off.doc.plain_text(StoryRef::Body).contains("Report body"));
    assert!(off.run("file.orgTemplates", &json!({})).unwrap()["notice"].as_str().is_some_and(|n| n.contains("kept on this computer")));

    // A template replaced on the server: the stale copy isn't used.
    lib.set_down(false);
    lib.replace(&id, &template_bytes("Second edition"));
    let mut again = session_as(&api, &lib, WRITER, Some(&cache));
    again.run("file.orgTemplates", &json!({})).unwrap();
    again.run("file.newFromOrgTemplate", &json!({"id": id})).unwrap();
    assert!(again.doc.plain_text(StoryRef::Body).contains("Second edition"));
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn offline_with_nothing_cached_says_so_and_unknown_ids_are_refused() {
    let (api, lib) = library();
    lib.set_down(true);
    let mut s = session_as(&api, &lib, WRITER, None);
    let r = s.run("file.orgTemplates", &json!({})).unwrap();
    assert!(r["error"].as_str().is_some_and(|e| e.contains("server")), "{r}");
    assert!(names(&r).is_empty());
    assert!(s.run("file.newFromOrgTemplate", &json!({"id": "nope"})).is_err());
    assert_eq!(s.documents().len(), 1);
}

#[test]
fn a_manager_publishes_the_active_document_as_a_template_with_a_page_picture() {
    let (api, lib) = library();
    let mut writer = session_as(&api, &lib, WRITER, None);
    writer.run("text.insert", &json!({"text": "Example Pharma template body"})).unwrap();
    let e = writer.run("file.publishTemplate", &json!({"name": "Example Pharma report"})).unwrap_err();
    assert!(e.to_string().contains("manager"), "{e}");

    let mut m = session_as(&api, &lib, MANAGER, None);
    m.run("text.insert", &json!({"text": "Example Pharma template body"})).unwrap();
    let r = m.run("file.publishTemplate", &json!({"name": "Example Pharma report", "client": "Example Pharma", "category": "Report"})).unwrap();
    assert_eq!(names(&r), ["Example Pharma report"]);
    assert!(r["notice"].as_str().is_some_and(|n| n.contains("Published")));
    let id = r["templates"][0]["id"].as_str().unwrap().to_string();
    let (meta, bytes, thumb) = lib.stored(&id).unwrap();
    assert_eq!(meta["file_name"], json!("Example Pharma report.dotx"));
    assert_eq!(meta["kind"], json!("template"));
    assert!(thumb.is_some_and(|png| png.starts_with(b"\x89PNG")), "page 1's picture");
    let back = crate::io::open_bytes("x.dotx", &bytes).unwrap();
    assert!(back.plain_text(StoryRef::Body).contains("Example Pharma template body"));

    // Everyone with TuraWord sees it now, and can start from it.
    let listed = writer.run("file.orgTemplates", &json!({"refresh": true})).unwrap();
    assert_eq!(names(&listed), ["Example Pharma report"]);
    writer.run("file.newFromOrgTemplate", &json!({"id": id})).unwrap();
    assert!(writer.doc.plain_text(StoryRef::Body).contains("Example Pharma template body"));
    // Bad people lists are refused before anything is sent.
    assert!(m.run("file.publishTemplate", &json!({"name": "x", "people": ["not an email"]})).is_err());
}

/// Nobody signed in: the library says so in its own words, and nothing is asked.
#[test]
fn signed_out_the_library_says_to_sign_in() {
    let mut s = Session::new(crate::blank_document(&Default::default()));
    let e = s.run("file.orgTemplates", &json!({})).unwrap_err().to_string();
    assert!(e.contains("Sign in") && e.contains("organisation's templates"), "{e}");
    assert!(super::library(&s).is_none());
}
