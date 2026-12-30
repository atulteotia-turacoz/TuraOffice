//! Sharing by link (`docs/shared-documents.md`): what a document's link gives (only named people,
//! everyone in the organisation, anyone), as viewer or editor, until when; opening a link from an
//! app (`join`) and from the browser (`/d/<id>`); Manage access; Stop sharing; the organisation's
//! settings. The scenario runs against memory always and against PostgreSQL when a test database
//! is given (see `main.rs`).

use serde_json::json;

use super::ROOT;
use super::ROOT_PASSWORD;
use super::documents::{Client, account, root, server_with};
use super::roles_site::Browser;

fn link_of(c: &Client, id: &str) -> serde_json::Value {
    c.get(&format!("/v1/documents/{id}")).json()["document"]["sharing"].clone()
}

fn set_link(c: &Client, id: &str, body: serde_json::Value) -> super::documents::Res {
    c.json("PUT", &format!("/v1/documents/{id}/link"), body)
}

/// The date `days` from now, as an `<input type=date>` value (UTC).
fn in_days(days: i64) -> String {
    let z = (now() / 86_400 + days) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

/// The whole scenario on a fresh server with open sign-up.
pub(super) fn link_sharing(base: &str) {
    let (ada, _) = account(base, "lina@example.com", "Lina");
    let (bob, bob_id) = account(base, "lbob@example.com", "Bob");
    let (eve, eve_id) = account(base, "leve@example.com", "Eve");
    let admin = root(base);
    // Eve may use TuraPPT only.
    assert_eq!(admin.json("POST", &format!("/v1/admin/users/{eve_id}/apps"), json!({"apps": ["turappt"]})).status, 200);

    // A new document's link works for everyone in the organisation, who may edit.
    let r = ada.upload("turaword", "Plan", b"PK plan");
    assert_eq!(r.status, 201);
    let doc = r.json()["document"].clone();
    let id = doc["id"].as_str().unwrap().to_string();
    assert_eq!(doc["sharing"], json!({"scope": "org", "role": "editor", "expires_at": null}), "{doc}");
    assert!(doc["link"].as_str().unwrap().ends_with(&format!("/d/{id}")));

    // Bob has the link but isn't named: he may open and edit it; it isn't in his list until he
    // opens the link, then it is, and Manage access shows him as someone who came through it.
    assert_eq!(bob.get(&format!("/v1/documents/{id}")).json()["document"]["role"], "editor");
    assert!(bob.get("/v1/documents").json()["shared"].as_array().unwrap().is_empty());
    let r = bob.req("POST", &format!("/v1/documents/{id}/join"), &[], None);
    assert_eq!((r.status, r.json()["document"]["role"].as_str()), (200, Some("editor")), "{}", r.json());
    assert_eq!(bob.get("/v1/documents").json()["shared"][0]["id"].as_str(), Some(id.as_str()));
    let people = ada.get(&format!("/v1/documents/{id}/shares")).json();
    assert_eq!(people["people"][1]["email"], "lbob@example.com", "{people}");
    assert_eq!((people["people"][1]["via_link"].as_bool(), people["anyone_links"].as_bool()), (Some(true), Some(false)));
    assert_eq!(bob.lock(&id).status, 200);
    assert_eq!(bob.req("DELETE", &format!("/v1/documents/{id}/lock"), &[], None).status, 204);

    // Eve may not use TuraWord: the link refuses her with the reason.
    let r = eve.req("POST", &format!("/v1/documents/{id}/join"), &[], None);
    assert_eq!((r.status, r.json()["code"].as_str()), (403, Some("no_app_access")), "{}", r.json());

    roles_and_ends(&ada, &bob, &id);
    named_people_and_stop(&ada, &bob, &id);
    let _ = bob_id;

    // An upload may choose its link; "anyone" is refused while it is off.
    let r = ada.upload_with("turaword", "Private", b"PK p", "&link=people");
    assert_eq!(r.json()["document"]["sharing"]["scope"], "people");
    assert_eq!(ada.upload_with("turaword", "Open", b"PK o", "&link=anyone").status, 403);
    assert_eq!(ada.upload_with("turaword", "Odd", b"PK o", "&link=org&link_role=owner").status, 400);

    // The organisation's settings, for the apps.
    assert_eq!(bob.get("/v1/org").json(), json!({"anyone_links": false, "online_resources": true}));
}

/// Can view / Can edit, bad requests, "anyone" while it is off, and a link that ends.
fn roles_and_ends(ada: &Client, bob: &Client, id: &str) {
    let id = id.to_string();
    // Can view: Bob reads but no longer edits; only the owner changes the link.
    assert_eq!(set_link(bob, &id, json!({"scope": "org", "role": "viewer"})).status, 403);
    let r = set_link(ada, &id, json!({"scope": "org", "role": "viewer"}));
    assert_eq!((r.status, &r.json()["document"]["sharing"]["role"]), (200, &json!("viewer")));
    assert_eq!(bob.get(&format!("/v1/documents/{id}")).json()["document"]["role"], "viewer");
    assert_eq!(bob.lock(&id).status, 403);
    // Bad requests.
    for body in [
        json!({"scope": "world", "role": "viewer"}),
        json!({"scope": "org", "role": "owner"}),
        json!({"scope": "org", "role": "viewer", "expires_at": now() - 10}),
        json!({"scope": "org", "role": "viewer", "expires_at": now() + 400 * 86_400}),
    ] {
        assert_eq!(set_link(ada, &id, body.clone()).status, 400, "{body}");
    }
    // "Anyone" is off until a superadmin allows it.
    let r = set_link(ada, &id, json!({"scope": "anyone", "role": "viewer"}));
    assert_eq!((r.status, r.json()["code"].as_str()), (403, Some("anyone_off")));

    // An end in the future works; a link that ended gives nothing and drops out of Bob's list.
    let soon = now() + 2;
    assert_eq!(set_link(ada, &id, json!({"scope": "org", "role": "viewer", "expires_at": soon})).status, 200);
    assert_eq!(link_of(ada, &id)["expires_at"].as_i64(), Some(soon));
    assert_eq!(bob.get(&format!("/v1/documents/{id}")).status, 200);
    std::thread::sleep(std::time::Duration::from_millis(3200));
    assert_eq!(bob.get(&format!("/v1/documents/{id}")).status, 404);
    assert_eq!(bob.get(&format!("/v1/documents/{id}/content")).status, 404);
    assert!(bob.get("/v1/documents").json()["shared"].as_array().unwrap().is_empty());
    assert_eq!(bob.req("POST", &format!("/v1/documents/{id}/join"), &[], None).status, 404);
    assert_eq!(ada.get(&format!("/v1/documents/{id}/shares")).json()["people"].as_array().unwrap().len(), 1);
}

/// Only people I choose, a named role beating the link's, and Stop sharing.
fn named_people_and_stop(ada: &Client, bob: &Client, id: &str) {
    let id = id.to_string();
    // Only people I choose: the link is no use to Bob; naming him gives him access, whatever the
    // link says; Stop sharing takes everyone's away.
    assert_eq!(set_link(ada, &id, json!({"scope": "people", "role": "viewer"})).status, 200);
    assert_eq!(bob.get(&format!("/v1/documents/{id}")).status, 404);
    assert_eq!(ada.json("POST", &format!("/v1/documents/{id}/shares"), json!({"email": "lbob@example.com", "role": "editor"})).status, 200);
    assert_eq!(bob.get(&format!("/v1/documents/{id}")).json()["document"]["role"], "editor");
    assert_eq!(set_link(ada, &id, json!({"scope": "org", "role": "viewer"})).status, 200);
    assert_eq!(bob.get(&format!("/v1/documents/{id}")).json()["document"]["role"], "editor", "a named role beats the link's");
    assert_eq!(bob.lock(&id).status, 200);
    assert_eq!(bob.req("DELETE", &format!("/v1/documents/{id}/shares"), &[], None).status, 403);
    let r = ada.req("DELETE", &format!("/v1/documents/{id}/shares"), &[], None);
    assert_eq!((r.status, r.json()["people"].as_array().unwrap().len()), (200, 1), "{}", r.json());
    assert_eq!(link_of(ada, &id)["scope"], "people");
    assert_eq!(bob.get(&format!("/v1/documents/{id}")).status, 404);
    assert!(ada.get(&format!("/v1/documents/{id}")).json()["document"]["lock"].is_null(), "Bob's edit lock ends");
}

/// "Anyone with the link", allowed by a superadmin on the Admin page: people without an account
/// get a page with a download; signed-in people open it in the app. Turned off again, the link
/// no longer works without signing in.
fn anyone_links(base: &str) {
    let (ada, _) = account(base, "ada@example.com", "Ada");
    let mut admin = Browser::new(base);
    admin.post("/signin", &[("email", ROOT), ("password", ROOT_PASSWORD), ("next", "/admin")], None);
    let (_, _, page) = admin.get("/admin");
    let csrf = Browser::csrf(&page);
    assert!(page.contains("action=\"/admin/settings\""), "{page}");
    let (s, loc, _) = admin.post("/admin/settings", &[("csrf", &csrf), ("anyone_links", "yes"), ("online_resources", "yes")], None);
    assert_eq!((s, loc.as_str()), (303, "/admin?done=org_settings#sharing"));
    assert_eq!(ada.get("/v1/org").json()["anyone_links"], true);
    assert_eq!(ada.get("/v1/assist").json()["org"]["anyone_links"], true);

    let id = ada.upload("turappt", "Deck <x>", b"PK deck").json()["document"]["id"].as_str().unwrap().to_string();
    let link = format!("/d/{id}");
    let mut stranger = Browser::new(base);
    // Not "anyone" yet: sign in first.
    assert_eq!(stranger.get(&link).1, format!("/signin?next={link}"));
    assert_eq!(stranger.get(&format!("{link}/download")).0, 404);
    assert_eq!(set_link(&ada, &id, json!({"scope": "anyone", "role": "editor"})).status, 200);
    let (s, _, page) = stranger.get(&link);
    assert!(s == 200 && page.contains("Deck &lt;x&gt;.pptx") && page.contains(&format!("{link}/download")), "{s} {page}");
    let r = super::documents::call("GET", &format!("{base}{link}/download"), &[], None);
    assert_eq!((r.status, r.body.as_slice()), (200, b"PK deck".as_slice()));
    // Without signing in nothing else is open.
    assert_eq!(super::documents::call("GET", &format!("{base}/v1/documents/{id}"), &[], None).status, 401);

    // A superadmin turns it off: the link asks for sign-in again.
    let (_, _, page) = admin.get("/admin");
    let csrf = Browser::csrf(&page);
    admin.post("/admin/settings", &[("csrf", &csrf), ("online_resources", "yes")], None);
    assert_eq!(stranger.get(&link).1, format!("/signin?next={link}"));
    assert_eq!(stranger.get(&format!("{link}/download")).0, 404);
}

/// The website: the owner's link settings and Stop sharing; someone without the app is told why.
fn website(base: &str) {
    let (ada_api, _) = account(base, "wada@example.com", "Ada");
    let (_, eve_id) = account(base, "weve@example.com", "Eve");
    account(base, "wbob@example.com", "Bob");
    root(base).json("POST", &format!("/v1/admin/users/{eve_id}/apps"), json!({"apps": ["turappt"]}));
    let id = ada_api.upload("turaword", "Notes", b"PK n").json()["document"]["id"].as_str().unwrap().to_string();
    let link = format!("/d/{id}");

    let mut bob = Browser::new(base);
    bob.post("/signin", &[("email", "wbob@example.com"), ("password", "long enough"), ("next", "/")], None);
    // Bob opens the link: into the browser version; now in his list.
    assert_eq!(bob.get(&link).1, format!("/app/turaword/?doc={id}"));
    assert!(bob.get("/documents").2.contains("Notes.docx"));

    let mut eve = Browser::new(base);
    eve.post("/signin", &[("email", "weve@example.com"), ("password", "long enough"), ("next", "/")], None);
    let (s, _, page) = eve.get(&link);
    assert!(s == 403 && page.contains("can&#39;t use TuraWord") || s == 403 && page.contains("can't use TuraWord"), "{s} {page}");

    let mut ada = Browser::new(base);
    ada.post("/signin", &[("email", "wada@example.com"), ("password", "long enough"), ("next", "/")], None);
    let (_, _, page) = ada.get(&format!("/documents/{id}"));
    assert!(page.contains("Everyone in your organisation with the link can edit."), "{page}");
    assert!(page.contains("(opened the link)"));
    assert!(!page.contains("value=\"anyone\""), "anyone links are off");
    let csrf = Browser::csrf(&page);
    let (s, loc, _) =
        ada.post(&format!("/documents/{id}/link"), &[("csrf", &csrf), ("scope", "org"), ("role", "viewer"), ("until", &in_days(30))], None);
    assert_eq!((s, loc.as_str()), (303, format!("/documents/{id}?done=link#link").as_str()));
    let (s, _, _) =
        ada.post(&format!("/documents/{id}/link"), &[("csrf", &csrf), ("scope", "org"), ("role", "viewer"), ("until", "2020-01-01")], None);
    assert_eq!(s, 400);
    let (s, _, _) = ada.post(&format!("/documents/{id}/link"), &[("csrf", &csrf), ("scope", "org"), ("role", "viewer"), ("until", "")], None);
    assert_eq!(s, 303);
    let (s, loc, _) = ada.post(&format!("/documents/{id}/stop"), &[("csrf", &csrf)], None);
    assert_eq!((s, loc.as_str()), (303, format!("/documents/{id}?done=stopped#people").as_str()));
    assert_eq!(bob.get(&link).0, 404);
}

#[test]
fn link_sharing_in_memory() {
    let server = server_with(|app| app);
    link_sharing(&server.url());
}

#[test]
fn anyone_links_need_a_superadmin() {
    let server = server_with(|app| app);
    anyone_links(&server.url());
}

#[test]
fn link_settings_on_the_website() {
    let server = server_with(|app| app);
    website(&server.url());
}
