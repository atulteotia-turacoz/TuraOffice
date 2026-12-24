//! The TuraOffice landing page and the browser versions under `/app/<app id>/`, over real HTTP
//! against memory.

use std::path::{Path, PathBuf};

use serde_json::json;
use turaoffice_server::{MemoryStore, Signup, start_with_web};

use super::roles_site::{Browser, agent, json_call, login, roomy, token_of};
use super::{ROOT, ROOT_PASSWORD, seed};

/// A folder of its own under the system's temporary folder, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("turaoffice-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A web folder with TuraPPT's and TuraExcel's browser versions (no TuraWord), and a file beside it
/// that must stay private.
fn web_folder(root: &Path) -> PathBuf {
    let web = root.join("web");
    let ppt = web.join("turappt");
    write(&ppt.join("index.html"), "<!doctype html><title>TuraPPT web</title>");
    write(&ppt.join("turappt-web-0123abcd.js"), "export default 1;");
    write(&ppt.join("turappt-web-0123abcd_bg.wasm"), "\0asm");
    write(&ppt.join("sub/index.html"), "sub page");
    write(&ppt.join(".hidden"), "HIDDEN-FILE");
    write(&web.join("turaexcel/index.html"), "<!doctype html><html><head><title>TuraExcel web</title></head><body></body></html>");
    write(&web.join("secret.txt"), "SECRET-FILE");
    write(&root.join("outside.txt"), "OUTSIDE-FILE");
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("outside.txt"), ppt.join("link.txt")).unwrap();
    web
}

/// The app's start page says who is signed in, for the app's title bar and its Sign out.
fn names_who_is_signed_in(ada: &mut Browser, body: &str) {
    assert!(body.starts_with("<!doctype html><meta name=\"tura-user-name\" content=\""), "{body}");
    assert!(body.contains("<meta name=\"tura-user-email\" content=\"ada@example.com\">"), "{body}");
    assert!(body.contains("<meta name=\"tura-csrf\" content=\"") && body.ends_with("<title>TuraPPT web</title>"), "{body}");
    assert_eq!(ada.get("/app/turappt/index.html").2, body);
}

/// TuraExcel's start page names who is signed in, like the others', inside its `<head>`.
fn turaexcel_names_who_is_signed_in(ada: &mut Browser) {
    let (s, _, kind, page) = ada.get_with_headers("/app/turaexcel/");
    assert_eq!((s, kind.as_str()), (200, "text/html; charset=utf-8|no-cache"));
    assert!(page.contains("<meta name=\"tura-user-email\" content=\"ada@example.com\"><meta name=\"tura-csrf\" content=\""), "{page}");
    assert!(page.find("tura-user-name").is_some_and(|at| page.find("</head>").is_some_and(|head| at < head)), "{page}");
}

fn downloads_folder(root: &Path) -> PathBuf {
    let d = root.join("downloads");
    write(&d.join("turappt-1.0-macos.dmg"), "ppt installer");
    write(&d.join("turaword-1.0-macos.dmg"), "word installer");
    write(&d.join("turaexcel-1.0-windows-x64.msi"), "excel installer");
    // A browser version's zip is not an installer, wherever it is.
    write(&d.join("turappt-web-1.0.zip"), "web zip");
    write(&d.join("turaexcel-web-1.0.zip"), "web zip");
    d
}

#[test]
fn the_landing_page_shows_three_app_cards_after_sign_in() {
    let tmp = Scratch::new("cards");
    let (web, downloads) = (web_folder(&tmp.0), downloads_folder(&tmp.0));
    let server = start_with_web(|| async { seed(MemoryStore::new()).await }, roomy(), Signup::Open, Some(downloads), Some(web)).unwrap();
    let mut ada = Browser::new(&server.url());

    // Signed out: TuraOffice and the three apps, with their icons, but nothing to open or download.
    let (s, _, home) = ada.get("/");
    assert_eq!(s, 200);
    for want in ["TuraOffice", "id=\"turaword\"", "id=\"turappt\"", "id=\"turaexcel\"", "href=\"/signin\"", "href=\"/signup\""] {
        assert!(home.contains(want), "{want}");
    }
    assert!(home.matches("<svg class=\"mark\"").count() >= 6, "the icons");
    assert!(!home.contains("/downloads/") && !home.contains("href=\"/app/") && !home.contains("Coming soon"), "{home}");

    // Signed in (open sign-up gives every app): a card per app, each with its icon.
    let form = [("display_name", "Ada"), ("email", "ada@example.com"), ("password", "long enough")];
    assert_eq!(ada.post("/signup", &form, None).0, 303);
    let (_, _, home) = ada.get("/");
    let cards: Vec<&str> = home.split("<article class=\"card app-card\"").skip(1).map(|c| c.split("</article>").next().unwrap_or("")).collect();
    assert_eq!(cards.len(), 3, "{home}");
    for card in &cards {
        assert!(card.contains("<svg class=\"mark\""), "{card}");
    }
    let card = |id: &str| *cards.iter().find(|c| c.starts_with(&format!(" id=\"{id}\""))).unwrap();
    assert!(card("turaword").contains("href=\"/app/turaword/\"") && card("turaword").contains("/downloads/turaword-1.0-macos.dmg"));
    assert!(card("turappt").contains("href=\"/app/turappt/\"") && card("turappt").contains("/downloads/turappt-1.0-macos.dmg"));
    assert!(!home.contains("turappt-web-1.0.zip"), "a web zip is not offered as an installer");
    let excel = card("turaexcel");
    assert!(excel.contains("href=\"/app/turaexcel/\"") && excel.contains("/downloads/turaexcel-1.0-windows-x64.msi"), "{excel}");
    assert!(excel.contains("Download for Windows: installer") && !excel.contains("Coming soon"), "{excel}");
    assert!(!home.contains("turaexcel-web-1.0.zip"), "a web zip is not offered as an installer");
    // Signed in, the web zip still isn't served as an installer.
    assert_eq!(ada.get("/downloads/turappt-web-1.0.zip").0, 404);
}

#[test]
fn browser_versions_need_a_session_with_access() {
    let tmp = Scratch::new("app");
    let web = web_folder(&tmp.0);
    let server = start_with_web(|| async { seed(MemoryStore::new()).await }, roomy(), Signup::Open, None, Some(web)).unwrap();
    let base = server.url();
    let mut ada = Browser::new(&base);

    // Signed out: to the sign-in page, which comes back to the app; never the files.
    for path in ["/app/turappt/", "/app/turappt/turappt-web-0123abcd_bg.wasm", "/app/turaexcel/"] {
        let (s, loc, body) = ada.get(path);
        assert_eq!(s, 303, "{path}");
        assert!(loc.starts_with("/signin?next=/app/"), "{path} {loc}");
        assert!(!body.contains("asm") && !body.contains("TuraPPT web"));
    }
    assert_eq!(ada.get("/app/turappt/").1, "/signin?next=/app/turappt/");
    assert_eq!(ada.get("/app/turappt").1, "/app/turappt/");
    assert_eq!(ada.get("/app/nothing/").0, 404);
    assert_eq!(ada.get("/app/TuraPPT/").0, 404);

    // Signing up, then signing in with the return path, lands in the app.
    let form = [("display_name", "Ada"), ("email", "ada@example.com"), ("password", "long enough")];
    assert_eq!(ada.post("/signup", &form, None).0, 303);
    let csrf = Browser::csrf(&ada.get("/account").2);
    ada.post("/signout", &[("csrf", &csrf)], None);
    let (_, _, page) = ada.get("/signin?next=/app/turappt/");
    assert!(page.contains("value=\"/app/turappt/\""));
    let signin = [("email", "ada@example.com"), ("password", "long enough"), ("next", "/app/turappt/")];
    let (s, loc, _) = ada.post("/signin", &signin, None);
    assert_eq!((s, loc.as_str()), (303, "/app/turappt/"));
    // Another site as the return path goes home instead.
    ada.cookie = None;
    let away = [("email", "ada@example.com"), ("password", "long enough"), ("next", "//evil.example/app/")];
    assert_eq!(ada.post("/signin", &away, None).1, "/");

    // With access: the files, with their types and caching.
    let (s, _, kind, body) = ada.get_with_headers("/app/turappt/");
    assert_eq!((s, kind.as_str()), (200, "text/html; charset=utf-8|no-cache"));
    names_who_is_signed_in(&mut ada, &body);
    let (s, _, kind, _) = ada.get_with_headers("/app/turappt/turappt-web-0123abcd_bg.wasm");
    assert_eq!((s, kind.as_str()), (200, "application/wasm|public, max-age=31536000, immutable"));
    let (s, _, kind, _) = ada.get_with_headers("/app/turappt/turappt-web-0123abcd.js");
    assert_eq!((s, kind.as_str()), (200, "text/javascript; charset=utf-8|public, max-age=31536000, immutable"));
    let (s, loc, _) = ada.get("/app/turappt/sub");
    assert_eq!((s, loc.as_str()), (303, "/app/turappt/sub/"));
    assert_eq!(ada.get("/app/turappt/sub/").2, "sub page");

    // Nothing outside the app's folder, and no hidden files.
    for bad in [
        "/app/turappt/../secret.txt",
        "/app/turappt/..%2Fsecret.txt",
        "/app/turappt/%2e%2e/secret.txt",
        "/app/turappt/sub/..%2F..%2Fsecret.txt",
        "/app/turappt/%2E%2E%2F%2E%2E%2Foutside.txt",
        "/app/turappt/.hidden",
        "/app/turappt/link.txt",
        "/app/turappt/sub%5C..%5C..%5Csecret.txt",
        "/app/turappt/missing.js",
    ] {
        let (s, _, body) = ada.get(bad);
        assert_eq!(s, 404, "{bad}");
        assert!(!body.contains("SECRET-FILE") && !body.contains("OUTSIDE-FILE") && !body.contains("HIDDEN-FILE"), "{bad}: {body}");
    }

    // A browser version that isn't on the server says so.
    let (s, _, page) = ada.get("/app/turaword/");
    assert_eq!(s, 404);
    assert!(page.contains("not published yet") && page.contains("TuraWord"), "{page}");
    turaexcel_names_who_is_signed_in(&mut ada);

    // Without access: refused, and the card says so instead of linking.
    let a = agent();
    let (_, root) = login(&a, &base, ROOT, ROOT_PASSWORD, None);
    let root = token_of(&root);
    let (_, users) = json_call(&a, "GET", &format!("{base}/v1/admin/users"), Some(&root), None);
    let id = users["users"].as_array().unwrap().iter().find(|u| u["email"] == "ada@example.com").unwrap()["id"].as_i64().unwrap();
    let (s, _) = json_call(&a, "POST", &format!("{base}/v1/admin/users/{id}/apps"), Some(&root), Some(json!({"apps": ["turaword"]})));
    assert_eq!(s, 200);
    let (s, _, page) = ada.get("/app/turappt/");
    assert_eq!(s, 403);
    assert!(page.contains("can't use TuraPPT") && !page.contains("TuraPPT web"));
    assert_eq!(ada.get("/app/turappt/turappt-web-0123abcd_bg.wasm").0, 403);
    let (_, _, home) = ada.get("/");
    assert!(!home.contains("href=\"/app/turappt/\"") && home.contains("can't use TuraPPT"));
    assert_eq!(ada.get("/app/turaexcel/").0, 403);
    assert!(!home.contains("href=\"/app/turaexcel/\"") && home.contains("can't use TuraExcel"));
}

#[test]
fn turaexcel_installers_go_only_to_accounts_with_turaexcel() {
    let tmp = Scratch::new("excel-dl");
    let downloads = downloads_folder(&tmp.0);
    let server = start_with_web(|| async { seed(MemoryStore::new()).await }, roomy(), Signup::Open, Some(downloads), None).unwrap();
    let base = server.url();
    let mut ada = Browser::new(&base);
    let form = [("display_name", "Ada"), ("email", "ada@example.com"), ("password", "long enough")];
    assert_eq!(ada.post("/signup", &form, None).0, 303);
    assert_eq!(ada.get("/downloads/turaexcel-1.0-windows-x64.msi").0, 200);
    assert_eq!(ada.get("/downloads/turaexcel-web-1.0.zip").0, 404);

    let a = agent();
    let (_, root) = login(&a, &base, ROOT, ROOT_PASSWORD, None);
    let root = token_of(&root);
    let (_, users) = json_call(&a, "GET", &format!("{base}/v1/admin/users"), Some(&root), None);
    let id = users["users"].as_array().unwrap().iter().find(|u| u["email"] == "ada@example.com").unwrap()["id"].as_i64().unwrap();
    let (s, _) = json_call(&a, "POST", &format!("{base}/v1/admin/users/{id}/apps"), Some(&root), Some(json!({"apps": ["turaword", "turappt"]})));
    assert_eq!(s, 200);
    let (s, _, page) = ada.get("/downloads/turaexcel-1.0-windows-x64.msi");
    assert!(s == 403 && page.contains("can't use TuraExcel"), "{s}");
    assert!(!ada.get("/").2.contains("turaexcel-1.0-windows-x64.msi"));
}

#[test]
fn without_a_web_folder_every_app_is_not_published() {
    let server = start_with_web(|| async { seed(MemoryStore::new()).await }, roomy(), Signup::Open, None, None).unwrap();
    let mut b = Browser::new(&server.url());
    let form = [("display_name", "Bo"), ("email", "bo@example.com"), ("password", "long enough")];
    assert_eq!(b.post("/signup", &form, None).0, 303);
    let (s, _, page) = b.get("/app/turappt/");
    assert_eq!(s, 404);
    assert!(page.contains("not published yet"));
}
