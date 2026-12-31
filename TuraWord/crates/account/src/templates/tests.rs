//! The template library client against the in-memory library (synthetic "Example Pharma" files).
//! Desktop only: the tests drive the client with `block_on`.
#![cfg(not(target_arch = "wasm32"))]

use super::{Client, Download, Publish};
use crate::documents::{DocError, block_on};
use crate::fake::FakeApi;
use crate::fake_templates::{FakeTemplates, fake_sha};
use crate::{Api as _, Token};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really a picture";

fn signed_in(api: &FakeApi, email: &str) -> Token {
    api.add_user(email, "pass-word-1234", "Someone", false);
    api.set_apps(email, &["turaword", "turappt"]);
    api.login(email, "pass-word-1234").expect("login").0
}

#[test]
fn lists_filters_downloads_and_says_when_a_copy_is_current() {
    let api = FakeApi::new();
    let lib = FakeTemplates::new(api.clone());
    let token = signed_in(&api, "writer@example.com");
    let a = lib.add("turaword", "Report", "Example Pharma", "Report.dotx", b"PK report", Some(PNG));
    lib.add("turaword", "Memo", "Other Client", "Memo.dotx", b"PK memo", None);
    lib.add("turappt", "Deck", "Example Pharma", "Deck.potx", b"PK deck", None);
    let t = lib.transport(Some(token));
    let c = Client::new(&t);

    let all = block_on(c.list("turaword", None, None)).unwrap();
    assert_eq!(all.templates.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Report", "Memo"]);
    assert_eq!(all.clients, ["Example Pharma", "Other Client"]);
    assert!(!all.can_manage);
    let one = block_on(c.list("turaword", Some("example pharma"), None)).unwrap();
    assert_eq!(one.templates.len(), 1);
    assert_eq!(block_on(c.list("turaword", None, Some("mem"))).unwrap().templates[0].name, "Memo");

    let report = &all.templates[0];
    assert_eq!(report.sha256, fake_sha(b"PK report"));
    assert_eq!(block_on(c.file(&a, None)).unwrap(), Download::Bytes(b"PK report".to_vec()));
    assert_eq!(block_on(c.file(&a, Some(&report.sha256))).unwrap(), Download::Unchanged);
    lib.replace(&a, b"PK report v2");
    assert_eq!(block_on(c.file(&a, Some(&report.sha256))).unwrap(), Download::Bytes(b"PK report v2".to_vec()));
    assert_eq!(block_on(c.thumbnail(&a)).unwrap().as_deref(), Some(PNG));
    let memo = &all.templates[1].id;
    assert_eq!(block_on(c.thumbnail(memo)).unwrap(), None);
    // An unknown id says so in words about templates.
    let e = block_on(c.file("nope", None)).unwrap_err();
    assert!(e.to_string().contains("template"), "{e}");
    lib.set_down(true);
    assert!(block_on(c.list("turaword", None, None)).unwrap_err().is_offline());
}

#[test]
fn only_managers_publish_and_a_thumbnail_follows() {
    let api = FakeApi::new();
    let lib = FakeTemplates::new(api.clone());
    let writer = signed_in(&api, "writer@example.com");
    let manager = signed_in(&api, "manager@example.com");
    lib.add_manager("manager@example.com");
    let meta = Publish {
        name: "Example Pharma report".into(),
        client: "Example Pharma".into(),
        category: "Report".into(),
        file_name: "Example Pharma report.dotx".into(),
        everyone: true,
        ..Publish::default()
    };
    let wt = lib.transport(Some(writer));
    let e = block_on(Client::new(&wt).publish("turaword", &meta, b"PK x".to_vec())).unwrap_err();
    assert!(matches!(e, DocError::Forbidden(_)), "{e:?}");

    let mt = lib.transport(Some(manager));
    let c = Client::new(&mt);
    assert!(block_on(c.list("turaword", None, None)).unwrap().can_manage);
    let t = block_on(c.publish("turaword", &meta, b"PK x".to_vec())).unwrap();
    assert_eq!(
        (t.name.as_str(), t.client.as_str(), t.kind.as_str(), t.visibility.as_str()),
        ("Example Pharma report", "Example Pharma", "template", "org")
    );
    assert_eq!(t.thumbnail_sha256, None);
    let t = block_on(c.set_thumbnail(&t.id, PNG.to_vec())).unwrap();
    assert!(t.thumbnail_sha256.is_some());
    // The writer sees it now.
    assert_eq!(block_on(Client::new(&wt).list("turaword", None, None)).unwrap().templates.len(), 1);

    // Checked before anything is sent.
    for bad in [Publish { name: " ".into(), ..meta.clone() }, Publish { everyone: false, people: Vec::new(), ..meta.clone() }] {
        assert!(matches!(block_on(c.publish("turaword", &bad, b"PK x".to_vec())), Err(DocError::Rejected(_))));
    }
    assert!(block_on(c.set_thumbnail(&t.id, b"GIF89a".to_vec())).is_err());
    // A file that isn't a template of the app.
    let e = block_on(c.publish("turaword", &Publish { file_name: "x.pptx".into(), ..meta.clone() }, b"PK x".to_vec())).unwrap_err();
    assert!(matches!(e, DocError::Rejected(_)), "{e:?}");
}
