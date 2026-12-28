#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use serde_json::json;

use crate::fake::FakeZotero;
use crate::{Zotero, ZoteroError, check_key, record};

fn zotero() -> (FakeZotero, Zotero) {
    let fake = FakeZotero::new();
    fake.add_article("ABCD2345", &[("Rivera", "Alex B."), ("Mei", "Chris")], "Sleep and memory in older adults", "Journal of Sleep Research", "2019");
    fake.add_article("WXYZ6789", &[("Okafor", "Ngozi")], "Statins and the heart", "N Engl J Med", "2020");
    fake.add_item(json!({"key": "NOTE0001", "data": {"key": "NOTE0001", "itemType": "note", "note": "sleep notes"}}));
    let z = Zotero::new(Arc::new(fake.clone()));
    (fake, z)
}

#[test]
fn search_returns_records_with_keys_and_encodes_the_query() {
    let (fake, z) = zotero();
    z.ping().unwrap();
    let found = z.search("rivera sleep & co").unwrap();
    assert!(found.is_empty(), "every word must match");
    let found = z.search("sleep").unwrap();
    assert_eq!(found.len(), 1, "the note is left out");
    let r = &found[0];
    assert_eq!(r.zotero_key, "ABCD2345");
    assert_eq!(r.authors, vec!["Rivera, Alex B.".to_string(), "Mei, Chris".to_string()]);
    assert_eq!((r.year.as_str(), r.volume.as_str(), r.pages.as_str()), ("2019", "12", "100-110"));
    assert_eq!(r.ref_type, "Journal Article");
    assert!(fake.requests().iter().any(|p| p.contains("q=rivera%20sleep%20%26%20co")), "{:?}", fake.requests());
    assert!(fake.requests().iter().all(|p| p == "/connector/ping" || p.starts_with("/api/users/0/items/top?")));
}

#[test]
fn item_by_key_and_bad_keys() {
    let (_, z) = zotero();
    assert_eq!(z.item("WXYZ6789").unwrap().title, "Statins and the heart");
    assert_eq!(z.item("../x").unwrap_err().kind(), "rejected");
    assert_eq!(z.item("NOPE0000").unwrap_err().kind(), "rejected");
    assert_eq!(z.item("NOTE0001").unwrap_err().kind(), "rejected", "a note can't be cited");
    assert!(check_key("ABCD2345") && !check_key("ABC") && !check_key("ABCD234/"));
}

#[test]
fn not_running_and_api_off_are_told_apart() {
    let (fake, z) = zotero();
    fake.set_api(false);
    assert_eq!(z.search("sleep").unwrap_err(), ZoteroError::ApiOff);
    assert!(ZoteroError::ApiOff.to_string().contains("Allow other applications"));
    fake.set_running(false);
    assert_eq!(z.ping().unwrap_err(), ZoteroError::NotRunning);
    assert_eq!(z.search("sleep").unwrap_err(), ZoteroError::NotRunning);
    let web = Zotero::new(Arc::new(crate::Unavailable));
    assert!(web.search("x").unwrap_err().to_string().contains("browser"));
}

#[test]
fn item_fields_map_to_the_record() {
    let item = json!({"key": "KEYK3Y00", "data": {
        "itemType": "bookSection", "title": "Trials", "bookTitle": "Clinical Research",
        "creators": [{"creatorType": "author", "name": "WHO Study Group"}, {"creatorType": "editor", "lastName": "Lee", "firstName": "Dana"}],
        "date": "March 2021", "publisher": "Example Press", "place": "Boston", "ISBN": "978-0-00-000000-0",
        "DOI": "https://doi.org/10.1000/x.1", "url": "https://example.org/t", "extra": "PMID: 31234567\nother: x",
        "tags": [{"tag": "trials"}], "abstractNote": "Short."
    }});
    let r = record(&item).unwrap();
    assert_eq!(r.ref_type, "Book Section");
    assert_eq!(r.authors, vec!["WHO Study Group".to_string()]);
    assert_eq!(r.editors, vec!["Lee, Dana".to_string()]);
    assert_eq!((r.journal.as_str(), r.year.as_str(), r.date.as_str()), ("Clinical Research", "2021", "March"));
    assert_eq!((r.doi.as_str(), r.accession.as_str()), ("10.1000/x.1", "31234567"));
    assert_eq!(r.keywords, vec!["trials".to_string()]);
    assert_eq!(r.urls, vec!["https://example.org/t".to_string()]);
    assert!(record(&json!({"data": {"itemType": "journalArticle"}})).is_none(), "nothing to cite");
    assert!(record(&json!("junk")).is_none());
}
