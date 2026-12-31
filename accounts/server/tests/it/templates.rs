//! The organisation's template library (`docs/templates.md`) over real HTTP: who may upload,
//! change and delete (superadmins and template managers), who sees what (the app, everyone or the
//! people named), the content checks, downloads with ETags, thumbnails, the website's page with
//! multipart uploads and the command line. The core scenario runs against memory always and
//! against PostgreSQL when a test database is given (see `main.rs`). Every template here is a
//! synthetic one made in the test.

use std::io::Write as _;

use serde_json::{Value, json};
use turaoffice_server::templates::Library;
use turaoffice_server::{Blobs, MemoryStore, Store, cli};

use super::documents::{Client, account, call, root, server_with};
use super::roles_site::Browser;
use super::seed;

const POTX: &str = "application/vnd.openxmlformats-officedocument.presentationml.template.main+xml";
const PPTX: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml";
const POTM: &str = "application/vnd.ms-powerpoint.template.macroEnabled.main+xml";
const DOTX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml";

/// A synthetic package whose main part has content type `main`, with a filler part of `filler`
/// bytes (so it is larger than the other routes' 16 KiB limit).
pub(super) fn package(main: &str, filler: usize, extra: &[&str]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    w.start_file("[Content_Types].xml", o).unwrap();
    write!(
        w,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/ppt/presentation.xml\" ContentType=\"{main}\"/></Types>"
    )
    .unwrap();
    w.start_file("ppt/presentation.xml", o).unwrap();
    w.write_all(b"<p:presentation xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"/>").unwrap();
    w.start_file("filler.bin", o).unwrap();
    w.write_all(&(0..filler).map(|i| (i % 251) as u8).collect::<Vec<u8>>()).unwrap();
    for e in extra {
        w.start_file(*e, o).unwrap();
        w.write_all(b"x").unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// A tiny PNG header (enough for the server's check).
pub(super) fn png(seed: u8) -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x10\0\0\0\x10\x08\x06\0\0\0".to_vec();
    v.extend([seed; 32]);
    v
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'.' { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn upload(c: &Client, query: &str, bytes: &[u8]) -> super::documents::Res {
    c.req("POST", &format!("/v1/templates?{query}"), &[("Content-Type", "application/octet-stream")], Some(bytes.to_vec()))
}

fn names(v: &Value) -> Vec<String> {
    v["templates"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
}

/// The accounts of the scenario.
struct Cast {
    base: String,
    root: Client,
    mia: Client,
    mia_id: i64,
    uma: Client,
    olaf: Client,
    nia: Client,
    deck: Vec<u8>,
}

/// The scenario every store must pass, on a server seeded with the superadmin and open sign-up.
pub(super) fn template_library(base: &str) {
    let c = cast(base);
    let (org_id, uma_id, sha) = uploads(&c);
    content_checks(&c);
    who_sees_what(&c, &org_id, &uma_id);
    downloads(&c, &org_id, &sha);
    thumbnails(&c, &org_id);
    editing(&c, &uma_id);
    replacing_and_deleting(&c, &uma_id);
    superadmins_and_revoked(&c, &org_id);
}

fn cast(base: &str) -> Cast {
    let root = root(base);
    let (mia, mia_id) = account(base, "mia@example.com", "Mia Manager");
    let (uma, _) = account(base, "uma@example.com", "Uma User");
    let (olaf, _) = account(base, "olaf@example.com", "Olaf Other");
    let (nia, nia_id) = account(base, "nia@example.com", "Nia NoPPT");
    assert_eq!(root.json("POST", &format!("/v1/admin/users/{nia_id}/apps"), json!({"apps": ["turaword"]})).status, 200);
    let deck = package(POTX, 20_000, &[]);

    // Only managers upload; only a superadmin makes managers.
    let r = upload(&mia, "app=turappt&name=Deck", &deck);
    assert_eq!((r.status, r.json()["code"].as_str()), (403, Some("not_manager")));
    let r = mia.json("POST", &format!("/v1/admin/users/{mia_id}/template-manager"), json!({"enabled": true}));
    assert_eq!(r.status, 403);
    let r = root.json("POST", &format!("/v1/admin/users/{mia_id}/template-manager"), json!({"enabled": true}));
    assert_eq!((r.status, r.json()["template_manager"].as_bool()), (200, Some(true)));
    let r = mia.get("/v1/templates?app=turappt");
    assert_eq!((r.status, r.json()["can_manage"].as_bool()), (200, Some(true)));
    assert_eq!(uma.get("/v1/templates").json()["can_manage"], false);

    Cast { base: base.to_string(), root, mia, mia_id, uma, olaf, nia, deck }
}

/// Uploads: (the organisation-wide template, Uma's, the first one's SHA-256).
fn uploads(c: &Cast) -> (String, String, String) {
    let (mia, deck) = (&c.mia, &c.deck);
    // An organisation-wide template, then one only Uma sees.
    let q = format!(
        "app=turappt&name={}&client={}&category=Presentation&description={}",
        enc("Example Pharma deck"),
        enc("Example Pharma"),
        enc("Masters and layouts")
    );
    let r = upload(mia, &q, deck);
    assert_eq!(r.status, 201, "{}", String::from_utf8_lossy(&r.body));
    let t = r.json()["template"].clone();
    let org_id = t["id"].as_str().unwrap().to_string();
    assert_eq!(t["file_name"], "Example Pharma deck.potx");
    assert_eq!((t["kind"].as_str(), t["version"].as_i64(), t["visibility"].as_str()), (Some("template"), Some(1), Some("org")));
    assert_eq!(t["client"], "Example Pharma");
    assert_eq!(t["created_by"]["email"], "mia@example.com");
    let q = format!(
        "app=turappt&name={}&client={}&visibility=people&people={}&file_name={}",
        enc("Uma only"),
        enc("Acme Labs"),
        enc("uma@example.com"),
        enc("Uma.pptx")
    );
    let r = upload(mia, &q, &package(PPTX, 100, &[]));
    assert_eq!(r.status, 201, "{}", String::from_utf8_lossy(&r.body));
    let uma_id = r.json()["template"]["id"].as_str().unwrap().to_string();
    assert_eq!(r.json()["template"]["kind"], "document");
    assert_eq!(r.json()["template"]["people"][0]["email"], "uma@example.com");

    (org_id, uma_id, t["sha256"].as_str().unwrap().to_string())
}

fn content_checks(c: &Cast) {
    let (mia, root, deck) = (&c.mia, &c.root, &c.deck);
    // Content checks: the wrong app, a name that lies, macros off, an unknown person, bad fields.
    let r = upload(mia, "app=turappt&name=W", &package(DOTX, 10, &[]));
    assert_eq!((r.status, r.json()["code"].as_str()), (400, Some("bad_type")));
    let r = upload(mia, "app=turappt&name=W&file_name=W.pptx", deck);
    assert_eq!((r.status, r.json()["code"].as_str()), (400, Some("bad_type")));
    let r = upload(mia, "app=turappt&name=W", b"PK\x03\x04 not really a zip");
    assert_eq!((r.status, r.json()["code"].as_str()), (400, Some("bad_type")));
    let r = upload(mia, "app=turappt&name=M", &package(POTM, 10, &[]));
    assert_eq!((r.status, r.json()["code"].as_str()), (400, Some("macro_off")));
    let r = upload(mia, "app=turappt&name=M", &package(POTX, 10, &["ppt/vbaProject.bin"]));
    assert_eq!((r.status, r.json()["code"].as_str()), (400, Some("macro_off")));
    let r = upload(mia, &format!("app=turappt&name=P&visibility=people&people={}", enc("ghost@example.com")), deck);
    assert_eq!((r.status, r.json()["code"].as_str()), (400, Some("no_account")));
    assert_eq!(upload(mia, "app=turappt&name=", deck).status, 400);
    assert_eq!(upload(mia, "app=turappt&name=P&visibility=people", deck).status, 400);
    assert_eq!(upload(mia, "app=paint&name=P", deck).status, 400);
    // Macros once a superadmin allows them (and only a superadmin may).
    assert_eq!(mia.json("PUT", "/v1/admin/template-settings", json!({"allow_macros": true})).status, 403);
    assert_eq!(root.json("PUT", "/v1/admin/template-settings", json!({"allow_macros": true})).json()["allow_macros"], true);
    let r = upload(mia, "app=turappt&name=Macro", &package(POTM, 10, &[]));
    assert_eq!((r.status, r.json()["template"]["macro_enabled"].as_bool()), (201, Some(true)));
    let macro_id = r.json()["template"]["id"].as_str().unwrap().to_string();
    assert_eq!(root.json("PUT", "/v1/admin/template-settings", json!({"allow_macros": false})).status, 200);
    assert_eq!(root.get("/v1/admin/template-settings").json()["allow_macros"], false);
    assert_eq!(mia.req("DELETE", &format!("/v1/templates/{macro_id}"), &[], None).status, 204);
}

fn who_sees_what(c: &Cast, org_id: &str, uma_id: &str) {
    let (uma, olaf, nia) = (&c.uma, &c.olaf, &c.nia);
    // Who sees what.
    let v = uma.get("/v1/templates?app=turappt").json();
    assert_eq!(names(&v), ["Uma only", "Example Pharma deck"]);
    assert_eq!(v["clients"], json!(["Acme Labs", "Example Pharma"]));
    assert_eq!(v["templates"][0]["people"], json!([]), "people are for managers only");
    assert_eq!(names(&olaf.get("/v1/templates?app=turappt").json()), ["Example Pharma deck"]);
    assert_eq!(names(&uma.get(&format!("/v1/templates?app=turappt&client={}", enc("example pharma"))).json()), ["Example Pharma deck"]);
    assert_eq!(names(&uma.get("/v1/templates?q=layouts").json()), ["Example Pharma deck"]);
    assert!(names(&nia.get("/v1/templates").json()).is_empty());
    assert_eq!(nia.get(&format!("/v1/templates/{org_id}")).status, 404);
    assert_eq!(olaf.get(&format!("/v1/templates/{uma_id}")).status, 404);
    assert_eq!(olaf.get(&format!("/v1/templates/{uma_id}/file")).status, 404);
    assert_eq!(uma.get("/v1/templates/not-an-id").status, 404);
}

fn downloads(c: &Cast, org_id: &str, sha: &str) {
    let (uma, deck) = (&c.uma, &c.deck);
    // Downloads: the bytes, the type, the ETag and 304.
    let r = uma.get(&format!("/v1/templates/{org_id}/file"));
    assert_eq!(r.status, 200);
    assert_eq!(&r.body, deck);
    assert_eq!(r.headers["content-type"], "application/vnd.openxmlformats-officedocument.presentationml.template");
    assert!(r.headers["content-disposition"].contains("Example Pharma deck.potx") || r.headers["content-disposition"].contains("Example%20Pharma"));
    let etag = r.headers["etag"].clone();
    assert_eq!(etag, format!("\"{}\"", sha));
    let r = uma.req("GET", &format!("/v1/templates/{org_id}/file"), &[("If-None-Match", &etag)], None);
    assert_eq!((r.status, r.body.len()), (304, 0));
}

fn thumbnails(c: &Cast, org_id: &str) {
    let (mia, uma) = (&c.mia, &c.uma);
    // Thumbnails.
    assert_eq!(uma.get(&format!("/v1/templates/{org_id}/thumbnail")).status, 404);
    let r = mia.req("PUT", &format!("/v1/templates/{org_id}/thumbnail"), &[], Some(png(1)));
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    assert!(r.json()["template"]["thumbnail_url"].as_str().unwrap().ends_with("/thumbnail"));
    let r = uma.get(&format!("/v1/templates/{org_id}/thumbnail"));
    assert_eq!((r.status, r.headers["content-type"].as_str(), r.body.clone()), (200, "image/png", png(1)));
    let r = mia.req("PUT", &format!("/v1/templates/{org_id}/thumbnail"), &[], Some(b"GIF89a not a png at all......".to_vec()));
    assert_eq!((r.status, r.json()["code"].as_str()), (400, Some("bad_type")));
    assert_eq!(uma.req("PUT", &format!("/v1/templates/{org_id}/thumbnail"), &[], Some(png(2))).status, 403);
    assert_eq!(mia.req("PUT", &format!("/v1/templates/{org_id}/thumbnail"), &[], Some(png(3))).status, 200);
    assert_eq!(uma.get(&format!("/v1/templates/{org_id}/thumbnail")).body, png(3));
}

fn editing(c: &Cast, uma_id: &str) {
    let (mia, uma, olaf) = (&c.mia, &c.uma, &c.olaf);
    // Editing: fields and people; only managers.
    let r = uma.json("PATCH", &format!("/v1/templates/{uma_id}"), json!({"name": "Mine"}));
    assert_eq!(r.status, 403);
    let r = mia.json("PATCH", &format!("/v1/templates/{uma_id}"), json!({"people": ["olaf@example.com"]}));
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(olaf.get(&format!("/v1/templates/{uma_id}")).status, 200);
    assert_eq!(uma.get(&format!("/v1/templates/{uma_id}")).status, 404);
    let r = mia.json("PATCH", &format!("/v1/templates/{uma_id}"), json!({"name": "Acme deck", "visibility": "org", "category": "Pitch"}));
    assert_eq!((r.json()["template"]["name"].as_str(), r.json()["template"]["visibility"].as_str()), (Some("Acme deck"), Some("org")));
    assert_eq!(uma.get(&format!("/v1/templates/{uma_id}")).status, 200);
    assert_eq!(mia.json("PATCH", &format!("/v1/templates/{uma_id}"), json!({"name": ""})).status, 400);
}

fn replacing_and_deleting(c: &Cast, uma_id: &str) {
    let (mia, uma) = (&c.mia, &c.uma);
    // Replacing the file: one version more, a new hash; the old type's extension may switch.
    let newer = package(POTX, 30_000, &[]);
    let r = mia.req("PUT", &format!("/v1/templates/{uma_id}/file"), &[], Some(newer.clone()));
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let t2 = r.json()["template"].clone();
    assert_eq!((t2["version"].as_i64(), t2["file_name"].as_str(), t2["kind"].as_str()), (Some(2), Some("Uma.potx"), Some("template")));
    assert_eq!(uma.get(&format!("/v1/templates/{uma_id}/file")).body, newer);
    assert_eq!(mia.req("PUT", &format!("/v1/templates/{uma_id}/file"), &[], Some(package(DOTX, 1, &[]))).json()["code"], "bad_type");

    // Deleting; then it is gone for everyone.
    assert_eq!(uma.req("DELETE", &format!("/v1/templates/{uma_id}"), &[], None).status, 403);
    assert_eq!(mia.req("DELETE", &format!("/v1/templates/{uma_id}"), &[], None).status, 204);
    assert_eq!(uma.get(&format!("/v1/templates/{uma_id}")).status, 404);
    assert_eq!(names(&uma.get("/v1/templates").json()), ["Example Pharma deck"]);
}

fn superadmins_and_revoked(c: &Cast, org_id: &str) {
    let (root, mia, mia_id, deck, base) = (&c.root, &c.mia, c.mia_id, &c.deck, &c.base);
    // A superadmin manages without the permission; a manager whose permission is taken can't.
    assert_eq!(root.json("PATCH", &format!("/v1/templates/{org_id}"), json!({"description": "By root"})).status, 200);
    assert_eq!(root.json("POST", &format!("/v1/admin/users/{mia_id}/template-manager"), json!({"enabled": false})).status, 200);
    assert_eq!(upload(mia, "app=turappt&name=Late", deck).json()["code"], "not_manager");
    assert_eq!(root.json("POST", "/v1/admin/users/999999/template-manager", json!({"enabled": true})).status, 404);
    // Signed out: nothing.
    assert_eq!(call("GET", &format!("{base}/v1/templates"), &[], None).status, 401);
}

#[test]
fn the_template_library_in_memory() {
    let server = server_with(|app| app);
    template_library(&server.url());
}

#[test]
fn templates_past_the_size_limit_are_refused() {
    let server = server_with(|app| app.with_max_template(64 * 1024));
    let root = root(&server.url());
    let r = upload(&root, "app=turappt&name=Big", &package(POTX, 70 * 1024, &[]));
    assert_eq!((r.status, r.json()["code"].as_str()), (413, Some("too_large")));
    assert_eq!(upload(&root, "app=turappt&name=Small", &package(POTX, 1024, &[])).status, 201);
}

/// A multipart body with text `fields` and `files` (name, file name, bytes).
fn multipart(fields: &[(&str, &str)], files: &[(&str, &str, &[u8])]) -> (String, Vec<u8>) {
    let b = "tplBoundary7MA4YWxkTrZu0gW";
    let mut body = Vec::new();
    for (k, v) in fields {
        body.extend(format!("--{b}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
    }
    for (k, name, data) in files {
        body.extend(
            format!("--{b}\r\nContent-Disposition: form-data; name=\"{k}\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n")
                .as_bytes(),
        );
        body.extend_from_slice(data);
        body.extend(b"\r\n");
    }
    body.extend(format!("--{b}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={b}"), body)
}

#[test]
fn the_website_uploads_edits_and_deletes_templates() {
    let server = server_with(|app| app);
    let base = server.url();
    let mut web = Browser::new(&base);
    let (s, _, _) = web.post("/signin", &[("email", super::ROOT), ("password", super::ROOT_PASSWORD), ("next", "/admin")], None);
    assert_eq!(s, 303);
    let (s, _, page) = web.get("/admin");
    assert_eq!(s, 200);
    assert!(page.contains("Open the template library"));
    let (s, _, page) = web.get("/admin/templates");
    assert_eq!(s, 200);
    assert!(page.contains("Add a template") && page.contains("Allow macro-enabled templates"));
    let csrf = Browser::csrf(&page);
    let cookie = web.cookie.clone().unwrap();
    let deck = package(POTX, 5000, &[]);
    let (kind, body) = multipart(
        &[("csrf", &csrf), ("app", "turappt"), ("name", "Example Pharma web"), ("client", "Example Pharma"), ("visibility", "org")],
        &[("file", "Example.potx", &deck), ("thumbnail", "t.png", &png(9))],
    );
    let send =
        |path: &str, kind: &str, body: Vec<u8>| call("POST", &format!("{base}{path}"), &[("Cookie", &cookie), ("Content-Type", kind)], Some(body));
    let r = send("/admin/templates", &kind, body);
    assert_eq!(r.status, 303, "{}", String::from_utf8_lossy(&r.body));
    let (_, _, page) = web.get("/admin/templates?done=added");
    assert!(page.contains("Example Pharma web") && page.contains("Example.potx") && page.contains("/thumbnail?v="));
    let list = root(&base).get("/v1/templates").json();
    let id = list["templates"][0]["id"].as_str().unwrap().to_string();
    assert!(list["templates"][0]["thumbnail_sha256"].is_string());
    // Without the form token: refused.
    let (kind2, body2) = multipart(&[("csrf", "wrong"), ("app", "turappt"), ("name", "X")], &[("file", "X.potx", &deck)]);
    assert_eq!(send("/admin/templates", &kind2, body2).status, 403);
    // A file of the wrong type: the page with the reason.
    let (kind3, body3) = multipart(&[("csrf", &csrf), ("app", "turaword"), ("name", "X")], &[("file", "X.potx", &deck)]);
    let r = send("/admin/templates", &kind3, body3);
    assert_eq!(r.status, 400);
    assert!(String::from_utf8_lossy(&r.body).contains("is for TuraPPT, not TuraWord"));
    // Edit, replace, delete.
    let (s, loc, _) = web.post(&format!("/admin/templates/{id}/edit"), &[("csrf", &csrf), ("name", "Renamed"), ("visibility", "org")], None);
    assert_eq!((s, loc.as_str()), (303, "/admin/templates?done=edited"));
    let (kind4, body4) = multipart(&[("csrf", &csrf)], &[("file", "v2.potx", &package(POTX, 6000, &[]))]);
    assert_eq!(send(&format!("/admin/templates/{id}/file"), &kind4, body4).status, 303);
    let t = root(&base).get(&format!("/v1/templates/{id}")).json();
    assert_eq!((t["template"]["name"].as_str(), t["template"]["version"].as_i64()), (Some("Renamed"), Some(2)));
    let (s, _, _) = web.post(&format!("/admin/templates/{id}/delete"), &[("csrf", &csrf)], None);
    assert_eq!(s, 400, "deleting needs the Sure box");
    let (s, _, _) = web.post(&format!("/admin/templates/{id}/delete"), &[("csrf", &csrf), ("confirm", "yes")], None);
    assert_eq!(s, 303);
    assert!(root(&base).get("/v1/templates").json()["templates"].as_array().unwrap().is_empty());
    // A plain user can't open the page; a template manager can.
    let (_, uid) = account(&base, "pat@example.com", "Pat");
    let mut pat = Browser::new(&base);
    pat.post("/signin", &[("email", "pat@example.com"), ("password", "long enough"), ("next", "/")], None);
    assert_eq!(pat.get("/admin/templates").0, 403);
    let (s, _, _) = web.post(&format!("/admin/users/{uid}/templates"), &[("csrf", &csrf), ("enabled", "yes")], None);
    assert_eq!(s, 303);
    let (s, _, page) = pat.get("/admin/templates");
    assert_eq!(s, 200);
    assert!(!page.contains("Allow macro-enabled templates"), "settings are for superadmins");
    assert!(pat.get("/account").2.contains("Open the template library"));
}

/// The command line's template commands against `store`.
pub(super) async fn command_line_templates<S: Store>(store: &S) {
    seed_root(store).await;
    let blobs = Blobs::memory();
    let lib = Library { store, blobs: &blobs, max: 10 * 1024 * 1024 };
    let dir = std::env::temp_dir().join(format!("tura-tpl-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Example.potx");
    std::fs::write(&file, package(POTX, 100, &[])).unwrap();
    let run = |args: String| {
        let lib = &lib;
        async move {
            let args: Vec<String> = args.split('|').map(str::to_string).collect();
            let mut out = Vec::new();
            let mut ask = |_: &str, _: bool| Err::<String, String>("no passwords here".into());
            cli::run_with(store, Some(lib), cli::Server::default(), &args, &mut ask, &mut out).await.map(|()| String::from_utf8(out).unwrap())
        }
    };
    let out = run(format!("template|add|--app|turappt|--file|{}|--name|Example Pharma CLI|--client|Example Pharma", file.display())).await.unwrap();
    assert!(out.starts_with("Added template "), "{out}");
    let list = run("template|list|--app|turappt".into()).await.unwrap();
    assert!(list.contains("Example Pharma | Example Pharma CLI | Example.potx"), "{list}");
    let id = list.lines().nth(1).unwrap().split_whitespace().next().unwrap().to_string();
    assert!(
        run(format!("template|add|--app|turaword|--file|{}|--name|W", file.display())).await.unwrap_err().contains("is for TuraPPT, not TuraWord")
    );
    assert!(run(format!("template|replace|{id}|--file|{}", file.display())).await.unwrap().contains("version 2"));
    assert!(run("template|settings|--allow-macros|yes".into()).await.unwrap().contains("allowed"));
    assert!(store.template_settings().await.unwrap().allow_macros);
    assert!(run(format!("template|manager|grant|--email|{}", super::ROOT)).await.unwrap().contains("may now manage"));
    assert_eq!(run("template|managers".into()).await.unwrap().trim(), super::ROOT);
    assert!(run(format!("template|delete|{id}")).await.unwrap().contains("deleted"));
    assert!(store.templates().await.unwrap().is_empty());
    // Without the folder, the commands that store files say so.
    let mut out = Vec::new();
    let mut ask = |_: &str, _: bool| Err::<String, String>("no".into());
    let e = cli::run(store, &["template".into(), "delete".into(), id], &mut ask, &mut out).await.unwrap_err();
    assert!(e.contains("TURAOFFICE_TEMPLATES_DIR"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

async fn seed_root<S: Store>(store: &S) {
    if store.find_account(super::ROOT).await.unwrap().is_none() {
        let h = turaoffice_server::crypto::hash_password(super::ROOT_PASSWORD).unwrap();
        let root = turaoffice_server::NewUser {
            email: super::ROOT.into(),
            display_name: "Root".into(),
            password_hash: h,
            invite: None,
            role: turaoffice_server::Role::Superadmin,
            apps: turaoffice_server::all_apps(),
        };
        store.create_user(root).await.unwrap();
    }
}

#[test]
fn the_template_command_line_in_memory() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let store = seed(MemoryStore::new()).await.unwrap();
        command_line_templates(&store).await;
    });
}
