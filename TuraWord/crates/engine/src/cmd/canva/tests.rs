//! Canva against the in-memory Canva API of the server: consent before connecting, Canva's
//! sign-in address, designs with search and thumbnails, a design page inserted as a picture (one
//! undo), the document sent to Canva as .docx or PDF, and the organisation's switch.
#![cfg(not(target_arch = "wasm32"))]

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use turaword_account::canva::{DOCX, PDF};
use turaword_account::fake_canva::{FakeCanva, PIXEL_PNG};

use crate::Session;
use crate::server_docs::{TransportFactory, set_transport};

fn session(fake: &FakeCanva) -> Session {
    let f = fake.clone();
    let factory: TransportFactory = Arc::new(move || Box::new(f.clone()));
    let mut s = Session::new(crate::blank_document(&Default::default()));
    set_transport(&mut s, Some(factory));
    super::set_poll(&mut s, Duration::ZERO);
    s
}

#[test]
fn consent_comes_before_connecting() {
    let fake = FakeCanva::new();
    let mut s = session(&fake);
    let st = s.run("canva.status", &json!({})).unwrap();
    assert_eq!((st["available"].as_bool(), st["connected"].as_bool(), st["consentGiven"].as_bool()), (Some(true), Some(false), Some(false)));
    assert!(s.run("canva.connect", &json!({})).is_err());
    assert_eq!(super::error(&s).unwrap().0, "consent_required");
    assert_eq!(s.run("canva.consent", &json!({"accept": true})).unwrap()["consentGiven"], true);
    let url = s.run("canva.connect", &json!({})).unwrap()["url"].as_str().unwrap().to_string();
    assert!(url.starts_with("https://www.canva.com/api/oauth/authorize"));
    assert_eq!(super::take_urls(&mut s), [url], "the window opens Canva's sign-in");
    assert!(s.run("canva.designs", &json!({})).is_err(), "not connected until the browser comes back");
    fake.finish_connect();
    assert_eq!(s.run("canva.status", &json!({"refresh": true})).unwrap()["connected"], true);
    let st = s.run("canva.consent", &json!({"accept": false})).unwrap();
    assert_eq!((st["consentGiven"].as_bool(), st["connected"].as_bool()), (Some(false), Some(false)));
}

#[test]
fn turned_off_by_the_organisation_says_so() {
    let fake = FakeCanva::new();
    fake.set_enabled(false);
    let mut s = session(&fake);
    let st = s.run("canva.status", &json!({})).unwrap();
    assert_eq!((st["available"].as_bool(), st["reason"].as_str()), (Some(false), Some("organisation")));
}

#[test]
fn a_design_page_goes_in_as_a_picture_and_undo_takes_it_out() {
    let fake = FakeCanva::new();
    fake.ready();
    fake.set_slow_polls(2);
    fake.add_design("DAF1", "Conference poster", &[("png", vec![PIXEL_PNG.to_vec(), PIXEL_PNG.to_vec()])]);
    fake.add_design("DAF2", "Sales one-pager", &[]);
    let mut s = session(&fake);
    let v = s.run("canva.designs", &json!({"query": "poster"})).unwrap();
    assert_eq!(v["designs"].as_array().unwrap().len(), 1);
    assert_eq!(super::thumbnail(&s, "DAF1").as_deref().map(Vec::as_slice), Some(PIXEL_PNG));
    let before = s.doc.clone();
    let v = s.run("canva.insert", &json!({"design": "DAF1", "page": 2})).unwrap();
    assert_eq!(v["inserted"], true);
    assert_eq!(fake.exported(), vec![("DAF1".to_string(), "png".to_string(), vec![2])]);
    assert_ne!(s.doc, before);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.doc, before, "one undo takes the picture out");
    // A design Canva can't export: the job's failure is the error, and nothing changes.
    assert!(s.run("canva.insert", &json!({"design": "DAF2"})).is_err());
    assert_eq!(s.doc, before);
}

#[test]
fn open_in_canva_sends_the_document_as_docx_or_pdf() {
    let fake = FakeCanva::new();
    fake.ready();
    let mut s = session(&fake);
    s.run("text.insert", &json!({"text": "Example Pharma summary"})).unwrap();
    let v = s.run("canva.open", &json!({})).unwrap();
    let url = v["design"]["editUrl"].as_str().unwrap().to_string();
    assert!(url.starts_with("https://www.canva.com/design/"));
    assert_eq!(super::take_urls(&mut s), [url], "the window opens the new design");
    s.run("canva.open", &json!({"format": "pdf"})).unwrap();
    let sent = fake.imported();
    assert_eq!(sent.iter().map(|i| i.mime.as_str()).collect::<Vec<_>>(), [DOCX, PDF]);
    assert!(sent[0].bytes.starts_with(b"PK"), "a real .docx");
    assert!(sent[1].bytes.starts_with(b"%PDF"), "a real PDF");
    assert!(s.run("canva.open", &json!({"format": "rtf"})).is_err());
}

#[test]
fn signed_out_says_sign_in() {
    let mut s = Session::new(crate::blank_document(&Default::default()));
    let e = s.run("canva.status", &json!({})).unwrap_err().to_string();
    assert!(e.contains("Sign in") || e.contains("server"), "{e}");
}
