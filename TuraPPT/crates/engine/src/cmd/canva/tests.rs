#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use turappt_account::docs::Transport;
use turappt_account::fake_canva::{FakeCanva, PIXEL_PNG};

use crate::Session;

/// A synthetic three-slide deck, as Canva would export one.
fn three_slides() -> Vec<u8> {
    let mut s = Session::with_new();
    for t in ["Example Pharma one", "Example Pharma two"] {
        s.execute("slide.new", &json!({"title": t})).unwrap();
    }
    turappt_pptx::export(&s.doc().unwrap().doc).unwrap()
}

fn session(fake: &FakeCanva) -> Session {
    let mut s = Session::with_new();
    let f = fake.clone();
    s.canva.set_transport(Some(Arc::new(move || Arc::new(f.clone()) as Arc<dyn Transport>)));
    s.canva.set_poll(Duration::ZERO);
    s
}

#[test]
fn consent_comes_before_connecting_and_connecting_gives_canvas_address() {
    let fake = FakeCanva::new();
    let mut s = session(&fake);
    let st = s.execute("canva.status", &json!({})).unwrap();
    assert_eq!((st["available"].as_bool(), st["connected"].as_bool(), st["consentGiven"].as_bool()), (Some(true), Some(false), Some(false)));
    assert!(st["notice"].as_str().unwrap().contains("What is sent"));
    let e = s.execute("canva.connect", &json!({})).unwrap_err().to_string();
    assert!(e.contains("notice"), "{e}");
    assert_eq!(s.canva.error().unwrap().0, "consent_required");
    let st = s.execute("canva.consent", &json!({"accept": true})).unwrap();
    assert_eq!(st["consentGiven"], true);
    let url = s.execute("canva.connect", &json!({})).unwrap()["url"].as_str().unwrap().to_string();
    assert!(url.starts_with("https://www.canva.com/api/oauth/authorize"));
    assert_eq!(fake.connect_started(), 1);
    // Not connected until the browser comes back from Canva.
    assert!(s.execute("canva.designs", &json!({})).is_err());
    assert_eq!(s.canva.error().unwrap().0, "not_connected");
    fake.finish_connect();
    assert_eq!(s.execute("canva.status", &json!({"refresh": true})).unwrap()["connected"], true);
    // Withdrawing disconnects too.
    let st = s.execute("canva.consent", &json!({"accept": false})).unwrap();
    assert_eq!((st["consentGiven"].as_bool(), st["connected"].as_bool()), (Some(false), Some(false)));
    assert!(!fake.connected());
}

#[test]
fn turned_off_by_the_organisation_says_so() {
    let fake = FakeCanva::new();
    fake.set_enabled(false);
    let mut s = session(&fake);
    let st = s.execute("canva.status", &json!({})).unwrap();
    assert_eq!((st["available"].as_bool(), st["reason"].as_str()), (Some(false), Some("organisation")));
}

#[test]
fn designs_with_search_and_thumbnails() {
    let fake = FakeCanva::new();
    fake.ready();
    fake.add_design("DAF1", "Conference poster", &[]);
    fake.add_design("DAF2", "Sales one-pager", &[]);
    let mut s = session(&fake);
    let v = s.execute("canva.designs", &json!({})).unwrap();
    assert_eq!(v["designs"].as_array().unwrap().len(), 2);
    assert_eq!(s.canva.thumbnail("DAF1").as_deref().map(Vec::as_slice), Some(PIXEL_PNG));
    let v = s.execute("canva.designs", &json!({"query": "poster"})).unwrap();
    assert_eq!((v["query"].as_str(), v["designs"][0]["id"].as_str()), (Some("poster"), Some("DAF1")));
    assert_eq!(v["designs"].as_array().unwrap().len(), 1);
}

#[test]
fn a_design_the_size_of_the_slide() {
    let fake = FakeCanva::new();
    fake.ready();
    let mut s = session(&fake);
    let v = s.execute("canva.create", &json!({"title": "Example Pharma banner"})).unwrap();
    assert!(v["design"]["editUrl"].as_str().unwrap().starts_with("https://www.canva.com/design/"));
    // 960 x 540 points at 96 pixels per inch.
    assert_eq!(fake.created(), vec![("Example Pharma banner".to_string(), 1280, 720)]);
    assert!(s.execute("canva.create", &json!({"width": 20})).is_err());
    assert_eq!(fake.created().len(), 1, "a size Canva refuses is never sent");
}

#[test]
fn open_in_canva_sends_the_presentation_and_bring_back_replaces_or_appends_with_undo() {
    let fake = FakeCanva::new();
    fake.ready();
    fake.set_slow_polls(2);
    let mut s = session(&fake);
    s.execute("slide.new", &json!({"title": "Example Pharma original"})).unwrap();
    let before = s.doc().unwrap().doc.slides.len();
    assert!(s.execute("canva.bringBack", &json!({})).is_err(), "nothing was opened in Canva yet");

    let v = s.execute("canva.open", &json!({})).unwrap();
    let design = v["design"]["id"].as_str().unwrap().to_string();
    assert!(v["design"]["editUrl"].as_str().unwrap().contains(&design));
    let sent = fake.imported();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].mime, turappt_account::canva::PPTX);
    assert!(turappt_pptx::sniff(&sent[0].bytes), "a real .pptx went to Canva");
    assert_eq!(s.execute("canva.status", &json!({})).unwrap()["opened"]["id"], json!(design));

    // Canva has edited it: it now exports as a synthetic three-slide deck.
    fake.add_design(&design, "Edited", &[("pptx", vec![three_slides()])]);
    let ready = s.execute("canva.bringBack", &json!({})).unwrap();
    assert_eq!((ready["as"].as_str(), ready["purpose"].as_str()), (Some("slides"), Some("bringBack")));
    let result = ready["result"].as_u64().unwrap();
    let v = s.execute("canva.place", &json!({"result": result, "mode": "replace"})).unwrap();
    assert_eq!((v["slides"].as_u64(), v["removed"].as_u64()), (Some(3), Some(before as u64)));
    assert_eq!(s.doc().unwrap().doc.slides.len(), 3);
    // One undo puts every original slide back.
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.doc().unwrap().doc.slides.len(), before);
    // The result was used: placing it again is refused.
    assert!(s.execute("canva.place", &json!({"result": result, "mode": "append"})).is_err());

    // Append: after the last slide.
    let result = s.execute("canva.bringBack", &json!({})).unwrap()["result"].as_u64().unwrap();
    s.execute("canva.place", &json!({"result": result, "mode": "append"})).unwrap();
    let doc = &s.doc().unwrap().doc;
    assert_eq!(doc.slides.len(), before + 3);
    assert_eq!(doc.slides[before - 1].title(), "Example Pharma original");
}

#[test]
fn insert_a_design_as_a_picture_or_as_slides() {
    let fake = FakeCanva::new();
    fake.ready();
    fake.add_design("DPIC", "Example Pharma badge", &[("png", vec![PIXEL_PNG.to_vec(), PIXEL_PNG.to_vec()]), ("pptx", vec![three_slides()])]);
    let mut s = session(&fake);
    s.execute("canva.designs", &json!({})).unwrap();
    let shapes = |s: &Session| s.doc().unwrap().current_slide().unwrap().shapes.len();
    let n = shapes(&s);
    let r = s.execute("canva.fetch", &json!({"design": "DPIC", "as": "pictures"})).unwrap();
    assert_eq!(fake.exported().last().unwrap(), &("DPIC".to_string(), "png".to_string(), vec![1]), "page 1 by default");
    assert_eq!(r["title"], "Example Pharma badge");
    // A picture result can't become slides.
    assert!(s.execute("canva.place", &json!({"result": r["result"], "mode": "append"})).is_err());
    let v = s.execute("canva.place", &json!({"result": r["result"], "mode": "picture"})).unwrap();
    assert_eq!(v["ids"].as_array().unwrap().len(), 1);
    assert_eq!(shapes(&s), n + 1);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(shapes(&s), n);

    let slides = s.doc().unwrap().doc.slides.len();
    let r = s.execute("canva.fetch", &json!({"design": "DPIC", "as": "slides"})).unwrap();
    s.execute("canva.place", &json!({"result": r["result"], "mode": "append"})).unwrap();
    assert_eq!(s.doc().unwrap().doc.slides.len(), slides + 3);

    // A design Canva can't export (premium content): the job's failure is the error.
    fake.add_design("DPREM", "Premium", &[]);
    let e = s.execute("canva.fetch", &json!({"design": "DPREM", "as": "slides"})).unwrap_err().to_string();
    assert!(e.contains("license_required") || e.contains("premium"), "{e}");
    // A fetched design can also be dropped.
    let r = s.execute("canva.fetch", &json!({"design": "DPIC", "as": "pictures"})).unwrap();
    assert_eq!(s.execute("canva.drop", &json!({"result": r["result"]})).unwrap()["dropped"], true);
}

#[test]
fn background_requests_finish_on_tick() {
    let fake = FakeCanva::new();
    fake.ready();
    fake.add_design("DAF1", "Poster", &[]);
    let mut s = session(&fake);
    s.canva.set_background(Some(Arc::new(|| {})));
    let v = s.execute("canva.designs", &json!({})).unwrap();
    assert_eq!(v["started"], true);
    let mut events = Vec::new();
    for _ in 0..500 {
        if s.canva.wants_tick() {
            events.extend(s.execute("canva.tick", &json!({})).unwrap()["events"].as_array().cloned().unwrap_or_default());
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(events.iter().any(|e| e["kind"] == "listed"), "{events:?}");
    assert_eq!(s.canva.designs().len(), 1);
}

#[test]
fn signed_out_says_sign_in() {
    let mut s = Session::with_new();
    let e = s.execute("canva.status", &json!({})).unwrap_err().to_string();
    assert!(e.contains("Sign in") || e.contains("server"), "{e}");
}
