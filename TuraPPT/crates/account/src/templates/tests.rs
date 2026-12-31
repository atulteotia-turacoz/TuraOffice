#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use super::{Download, Publish, Templates};
use crate::docs::{DocError, block_on};
use crate::fake_templates::{FakeTemplates, fake_sha};

const DECK: &[u8] = b"PK\x03\x04 an Example Pharma deck";
const PNG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\n rest";

fn client(fake: &FakeTemplates) -> Templates {
    Templates::new(Arc::new(fake.clone()))
}

#[test]
fn lists_downloads_and_answers_unchanged() {
    let fake = FakeTemplates::new();
    let a = fake.add("Quarterly", "Example Pharma", "Quarterly.potx", DECK, Some(PNG_BYTES));
    fake.add("Plain", "", "Plain.pptx", b"PK\x03\x04 plain", None);
    let t = client(&fake);
    let lib = block_on(t.list()).unwrap();
    assert_eq!(lib.templates.len(), 2);
    assert_eq!(lib.clients, vec!["Example Pharma".to_string()]);
    assert!(!lib.can_manage);
    let first = lib.templates.iter().find(|x| x.id == a).unwrap();
    assert_eq!((first.kind.as_str(), first.sha256.clone()), ("template", fake_sha(DECK)));

    assert_eq!(block_on(t.file(&a, None)).unwrap(), Download::Bytes(DECK.to_vec()));
    assert_eq!(block_on(t.file(&a, Some(&fake_sha(DECK)))).unwrap(), Download::Unchanged);
    assert_eq!(fake.downloads(), 1);
    fake.replace(&a, b"PK\x03\x04 version two");
    assert_eq!(block_on(t.file(&a, Some(&fake_sha(DECK)))).unwrap(), Download::Bytes(b"PK\x03\x04 version two".to_vec()));
    assert_eq!(block_on(t.thumbnail(&a)).unwrap(), Some(PNG_BYTES.to_vec()));
    let plain = lib.templates.iter().find(|x| x.id != a).unwrap();
    assert_eq!(block_on(t.thumbnail(&plain.id)).unwrap(), None);
    match block_on(t.file("tpl9999999999999999999", None)) {
        Err(DocError::Rejected(m)) => assert!(m.contains("isn't in the library"), "{m}"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(block_on(t.file("../etc", None)), Err(DocError::Invalid(_))));
    fake.set_down(true);
    assert!(block_on(t.list()).unwrap_err().is_offline());
}

#[test]
fn only_managers_publish_and_fields_are_checked() {
    let fake = FakeTemplates::new();
    let t = client(&fake);
    let meta = Publish {
        name: "Example Pharma deck".into(),
        client: "Example Pharma".into(),
        category: "Presentation".into(),
        file_name: "Example Pharma deck.potx".into(),
        everyone: true,
        ..Default::default()
    };
    assert!(matches!(block_on(t.publish(&meta, DECK.to_vec())), Err(DocError::Forbidden(_))));
    fake.set_manager(true);
    let made = block_on(t.publish(&meta, DECK.to_vec())).unwrap();
    assert_eq!((made.name.as_str(), made.client.as_str(), made.category.as_str()), ("Example Pharma deck", "Example Pharma", "Presentation"));
    let with = block_on(t.set_thumbnail(&made.id, PNG_BYTES.to_vec())).unwrap();
    assert_eq!(with.thumbnail_sha256, Some(fake_sha(PNG_BYTES)));
    assert_eq!(fake.stored(&made.id).unwrap().2, Some(PNG_BYTES.to_vec()));

    assert!(matches!(block_on(t.set_thumbnail(&made.id, b"GIF89a".to_vec())), Err(DocError::Invalid(_))));
    let nameless = Publish { name: " ".into(), ..meta.clone() };
    assert!(matches!(block_on(t.publish(&nameless, DECK.to_vec())), Err(DocError::Invalid(_))));
    let nobody = Publish { everyone: false, ..meta.clone() };
    assert!(matches!(block_on(t.publish(&nobody, DECK.to_vec())), Err(DocError::Invalid(_))));
    assert!(matches!(block_on(t.publish(&meta, Vec::new())), Err(DocError::Invalid(_))));
    assert_eq!(fake.ids().len(), 1);
}
