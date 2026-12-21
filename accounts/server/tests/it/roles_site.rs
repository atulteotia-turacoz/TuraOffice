//! Roles, app access and the website, over real HTTP against memory.

use std::time::Duration;

use serde_json::{Value, json};
use turaoffice_server::{Limits, MemoryStore, Signup, start_with};

use super::{ROOT, ROOT_PASSWORD, seed};

pub(super) fn roomy() -> Limits {
    let quarter = Duration::from_secs(900);
    Limits { per_email: (100, quarter), per_address: (1000, quarter), registrations: (1000, quarter) }
}

/// An agent that hands back every status and follows no redirect.
pub(super) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().http_status_as_error(false).max_redirects(0).build().into()
}

pub(super) fn json_call(a: &ureq::Agent, method: &str, url: &str, token: Option<&str>, body: Option<Value>) -> (u16, Value) {
    let auth = token.map(|t| format!("Bearer {t}"));
    let mut r = match (method, body) {
        ("GET", _) => {
            let mut req = a.get(url);
            if let Some(h) = &auth {
                req = req.header("Authorization", h);
            }
            req.call().unwrap()
        }
        (_, body) => {
            let mut req = a.post(url);
            if let Some(h) = &auth {
                req = req.header("Authorization", h);
            }
            req.header("Content-Type", "application/json").send(body.unwrap_or_else(|| json!({})).to_string()).unwrap()
        }
    };
    let status = r.status().as_u16();
    let text = r.body_mut().read_to_string().unwrap_or_default();
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

pub(super) fn login(a: &ureq::Agent, base: &str, email: &str, password: &str, app: Option<&str>) -> (u16, Value) {
    let mut body = json!({ "email": email, "password": password });
    if let Some(app) = app {
        body["app"] = json!(app);
    }
    json_call(a, "POST", &format!("{base}/v1/login"), None, Some(body))
}

pub(super) fn token_of(v: &Value) -> String {
    v["token"].as_str().unwrap().to_string()
}

#[test]
fn a_superadmin_controls_roles_and_app_access() {
    let server = start_with(|| async { seed(MemoryStore::new()).await }, roomy(), Signup::Open, None).unwrap();
    roles_and_apps(&server.url());
}

/// Roles and app access through the API: the scenario every store must pass (on a server seeded
/// with the superadmin, with open sign-up).
pub(super) fn roles_and_apps(base: &str) {
    let (base, a) = (base.to_string(), agent());
    let (s, root) = login(&a, &base, ROOT, ROOT_PASSWORD, Some("turappt"));
    assert_eq!(s, 200, "{root}");
    assert_eq!(root["user"]["role"], "superadmin");
    assert_eq!(root["user"]["apps"], json!(["turaword", "turappt", "turaexcel"]));
    let root = token_of(&root);

    for (email, name) in [("ada@example.com", "Ada"), ("bob@example.com", "Bob")] {
        let (s, v) = json_call(
            &a,
            "POST",
            &format!("{base}/v1/register"),
            None,
            Some(json!({"email": email, "password": "long enough", "display_name": name})),
        );
        assert_eq!(s, 201, "{v}");
        assert_eq!(v["user"]["role"], "user");
    }
    let (_, users) = json_call(&a, "GET", &format!("{base}/v1/admin/users"), Some(&root), None);
    let id = |email: &str| users["users"].as_array().unwrap().iter().find(|u| u["email"] == email).unwrap()["id"].as_i64().unwrap();
    let (ada, bob, root_id) = (id("ada@example.com"), id("bob@example.com"), id(ROOT));

    // The superadmin makes Bob an administrator.
    let (s, v) = json_call(&a, "POST", &format!("{base}/v1/admin/users/{bob}/role"), Some(&root), Some(json!({"role": "admin"})));
    assert_eq!((s, v["user"]["role"].as_str()), (200, Some("admin")), "{v}");
    let (_, b) = login(&a, &base, "bob@example.com", "long enough", None);
    let bob_token = token_of(&b);

    // An administrator manages users' app access, but not roles nor the superadmin's account.
    let (s, v) = json_call(&a, "POST", &format!("{base}/v1/admin/users/{ada}/apps"), Some(&bob_token), Some(json!({"apps": ["TuraPPT"]})));
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["user"]["apps"], json!(["turappt"]));
    let (s, _) = json_call(&a, "POST", &format!("{base}/v1/admin/users/{root_id}/apps"), Some(&bob_token), Some(json!({"apps": []})));
    assert_eq!(s, 403);
    let (s, _) = json_call(&a, "POST", &format!("{base}/v1/admin/users/{ada}/role"), Some(&bob_token), Some(json!({"role": "admin"})));
    assert_eq!(s, 403);
    let (s, _) = json_call(&a, "POST", &format!("{base}/v1/admin/users/{root_id}/disable"), Some(&bob_token), None);
    assert_eq!(s, 403);
    let (s, _) = json_call(&a, "POST", &format!("{base}/v1/admin/users/{ada}/apps"), Some(&bob_token), Some(json!({"apps": ["excel"]})));
    assert_eq!(s, 400);

    // Ada may now use TuraPPT only.
    let (s, v) = login(&a, &base, "ada@example.com", "long enough", Some("turaword"));
    assert_eq!((s, v["code"].as_str()), (403, Some("no_app_access")), "{v}");
    assert!(v["error"].as_str().unwrap().contains("TuraWord"));
    let (s, v) = login(&a, &base, "ada@example.com", "long enough", Some("turappt"));
    assert_eq!(s, 200, "{v}");
    let (s, _) = login(&a, &base, "ada@example.com", "long enough", Some("excel"));
    assert_eq!(s, 400);
    turaexcel_is_an_app_like_the_others(&a, &base, &bob_token, ada);
    // A wrong password still says only that, whatever the app.
    let (s, _) = login(&a, &base, "ada@example.com", "wrong horse", Some("turaword"));
    assert_eq!(s, 401);

    // The last superadmin can't be demoted; an administrator's password is the superadmin's to set.
    let (s, _) = json_call(&a, "POST", &format!("{base}/v1/admin/users/{root_id}/role"), Some(&root), Some(json!({"role": "user"})));
    assert_eq!(s, 409);
    let (s, _) = json_call(&a, "POST", &format!("{base}/v1/admin/users/{bob}/password"), Some(&root), Some(json!({"password": "new password"})));
    assert_eq!(s, 204);
    assert_eq!(login(&a, &base, "bob@example.com", "new password", None).0, 200);
    // Bob's sessions ended with the reset.
    assert_eq!(json_call(&a, "GET", &format!("{base}/v1/me"), Some(&bob_token), None).0, 401);

    // Only a superadmin deletes, and never themself.
    let (_, b) = login(&a, &base, "bob@example.com", "new password", None);
    let bob_token = token_of(&b);
    assert_eq!(json_call(&a, "POST", &format!("{base}/v1/admin/users/{ada}/delete"), Some(&bob_token), None).0, 403);
    assert_eq!(json_call(&a, "POST", &format!("{base}/v1/admin/users/{root_id}/delete"), Some(&root), None).0, 409);
    assert_eq!(json_call(&a, "POST", &format!("{base}/v1/admin/users/{ada}/delete"), Some(&root), None).0, 204);
    assert_eq!(login(&a, &base, "ada@example.com", "long enough", None).0, 401);
    assert_eq!(json_call(&a, "POST", &format!("{base}/v1/admin/users/{ada}/delete"), Some(&root), None).0, 404);

    // Invites carry their apps to the accounts they make.
    let (s, v) = json_call(&a, "POST", &format!("{base}/v1/admin/invites"), Some(&root), Some(json!({"apps": ["turaword"]})));
    assert_eq!((s, &v["invite"]["apps"]), (201, &json!(["turaword"])), "{v}");
}

/// TuraExcel is known everywhere an app is, and refused until the account may use it (Ada may use
/// TuraPPT only when this starts; Bob is an administrator).
fn turaexcel_is_an_app_like_the_others(a: &ureq::Agent, base: &str, bob_token: &str, ada: i64) {
    let (s, v) = login(a, base, "ada@example.com", "long enough", Some("turaexcel"));
    assert_eq!((s, v["code"].as_str()), (403, Some("no_app_access")), "{v}");
    assert!(v["error"].as_str().unwrap().contains("TuraExcel"));
    let (s, v) = json_call(a, "POST", &format!("{base}/v1/admin/users/{ada}/apps"), Some(bob_token), Some(json!({"apps": ["turappt", "TuraExcel"]})));
    assert_eq!((s, &v["user"]["apps"]), (200, &json!(["turappt", "turaexcel"])), "{v}");
    assert_eq!(login(a, base, "ada@example.com", "long enough", Some("turaexcel")).0, 200);
}

/// A browser: keeps the session cookie between requests.
pub(super) struct Browser {
    a: ureq::Agent,
    base: String,
    pub(super) cookie: Option<String>,
}

impl Browser {
    pub(super) fn new(base: &str) -> Browser {
        Browser { a: agent(), base: base.to_string(), cookie: None }
    }

    fn keep_cookie(&mut self, r: &ureq::http::Response<ureq::Body>) {
        if let Some(c) = r.headers().get("set-cookie").and_then(|v| v.to_str().ok()) {
            let pair = c.split(';').next().unwrap_or("").to_string();
            self.cookie = if pair.ends_with('=') { None } else { Some(pair) };
        }
    }

    pub(super) fn get(&mut self, path: &str) -> (u16, String, String) {
        let (s, loc, _, body) = self.get_with_headers(path);
        (s, loc, body)
    }

    /// A GET: the status, the Location, the Content-Type and Cache-Control (joined by `|`), and the
    /// body.
    pub(super) fn get_with_headers(&mut self, path: &str) -> (u16, String, String, String) {
        let mut req = self.a.get(format!("{}{path}", self.base));
        if let Some(c) = &self.cookie {
            req = req.header("Cookie", c);
        }
        let mut r = req.call().unwrap();
        self.keep_cookie(&r);
        let header = |n: &str| r.headers().get(n).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let loc = header("location");
        let kind = format!("{}|{}", header("content-type"), header("cache-control"));
        (r.status().as_u16(), loc, kind, r.body_mut().read_to_string().unwrap_or_default())
    }

    pub(super) fn post(&mut self, path: &str, fields: &[(&str, &str)], origin: Option<&str>) -> (u16, String, String) {
        let mut req = self.a.post(format!("{}{path}", self.base));
        if let Some(c) = &self.cookie {
            req = req.header("Cookie", c);
        }
        if let Some(o) = origin {
            req = req.header("Origin", o);
        }
        let mut r = req.send_form(fields.iter().copied()).unwrap();
        self.keep_cookie(&r);
        let loc = r.headers().get("location").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        (r.status().as_u16(), loc, r.body_mut().read_to_string().unwrap_or_default())
    }

    /// The form token on the last page that had one.
    pub(super) fn csrf(page: &str) -> String {
        page.split("name=\"csrf\" value=\"").nth(1).and_then(|r| r.split('"').next()).unwrap_or("").to_string()
    }
}

#[test]
fn the_website_signs_up_signs_in_and_administers() {
    let downloads = std::env::temp_dir().join(format!("tura-downloads-{}", std::process::id()));
    std::fs::create_dir_all(&downloads).unwrap();
    std::fs::write(downloads.join("turappt-1.0-macos.dmg"), b"ppt installer").unwrap();
    std::fs::write(downloads.join("turaword-1.0-macos.dmg"), b"word installer").unwrap();
    let server = start_with(|| async { seed(MemoryStore::new()).await }, roomy(), Signup::Open, Some(downloads.clone())).unwrap();
    let base = server.url();

    // The landing page has Sign in and Sign up in its header and the three apps.
    let mut ada = Browser::new(&base);
    let (s, _, home) = ada.get("/");
    assert_eq!(s, 200);
    for want in ["href=\"/signin\"", "href=\"/signup\"", "TuraOffice", "TuraWord", "TuraPPT", "TuraExcel"] {
        assert!(home.contains(want), "{want}");
    }
    assert_eq!(ada.get("/style.css").0, 200);
    // Installers need an account.
    assert!(ada.get("/downloads/turappt-1.0-macos.dmg").1.starts_with("/signin"));

    // Sign up from another site is refused; from this one it signs in at once.
    let form = [("display_name", "Ada <b>Lovelace</b>"), ("email", "ada@example.com"), ("password", "long enough")];
    assert_eq!(ada.post("/signup", &form, Some("https://evil.example")).0, 403);
    let (s, loc, _) = ada.post("/signup", &form, None);
    assert_eq!((s, loc.as_str()), (303, "/account?done=welcome"));
    let (s, _, page) = ada.get("/account?done=welcome");
    assert_eq!(s, 200);
    assert!(page.contains("Your account is ready") && page.contains("ada@example.com"));
    // What people type is shown as text, never as markup.
    assert!(page.contains("Ada &lt;b&gt;Lovelace&lt;/b&gt;") && !page.contains("<b>Lovelace"));
    let (_, _, home) = ada.get("/");
    assert!(home.contains("Sign out") && home.contains("/downloads/turappt-1.0-macos.dmg"));
    let (s, _, bytes) = ada.get("/downloads/turappt-1.0-macos.dmg");
    assert_eq!((s, bytes.as_str()), (200, "ppt installer"));
    for bad in ["/downloads/..%2Fsecret.dmg", "/downloads/notes.txt", "/downloads/turappt-2.dmg"] {
        assert_eq!(ada.get(bad).0, 404, "{bad}");
    }
    // Users don't see the administration page.
    assert_eq!(ada.get("/admin").0, 403);

    // A form without the session's token is refused.
    assert_eq!(ada.post("/account/name", &[("display_name", "Mallory"), ("csrf", "nope")], None).0, 403);
    let csrf = Browser::csrf(&page);
    let (s, loc, _) = ada.post("/account/name", &[("display_name", "Ada King"), ("csrf", &csrf)], None);
    assert_eq!((s, loc.as_str()), (303, "/account?done=name"));

    superadmin_takes_an_app_away(&base, &mut ada);

    // Signing out ends the session.
    let (_, _, page) = ada.get("/account");
    let csrf = Browser::csrf(&page);
    let (s, loc, _) = ada.post("/signout", &[("csrf", &csrf)], None);
    assert_eq!((s, loc.as_str()), (303, "/"));
    assert!(ada.cookie.is_none());
    assert!(ada.get("/account").1.starts_with("/signin"));
    let _ = std::fs::remove_dir_all(&downloads);
}

/// The superadmin signs in on the website, takes TuraPPT away from Ada and makes an invite.
fn superadmin_takes_an_app_away(base: &str, ada: &mut Browser) {
    let mut root = Browser::new(base);
    assert_eq!(root.post("/signin", &[("email", ROOT), ("password", "wrong horse"), ("next", "/admin")], None).0, 401);
    let (s, loc, _) = root.post("/signin", &[("email", ROOT), ("password", ROOT_PASSWORD), ("next", "/admin")], None);
    assert_eq!((s, loc.as_str()), (303, "/admin"));
    let (s, _, admin) = root.get("/admin");
    assert_eq!(s, 200);
    assert!(admin.contains("Ada King") && admin.contains("superadmin") && admin.contains("Delete"));
    let csrf = Browser::csrf(&admin);
    let ada_id =
        admin.split("/admin/users/").filter_map(|r| r.split('/').next()).find(|id| admin.contains(&format!("pw{id}\""))).unwrap().to_string();
    let (s, loc, _) = root.post(&format!("/admin/users/{ada_id}/apps"), &[("csrf", &csrf), ("apps", "turaword")], None);
    assert_eq!((s, loc.as_str()), (303, "/admin?done=apps"));
    let (s, _, made) =
        root.post("/admin/invites", &[("csrf", &csrf), ("uses", "2"), ("expires_days", "7"), ("label", "Team"), ("apps", "turappt")], None);
    assert_eq!(s, 201);
    assert!(made.contains("TURA-") && made.contains("shown only now"));

    // Ada lost TuraPPT: no installer for it, and the website says so.
    assert_eq!(ada.get("/downloads/turappt-1.0-macos.dmg").0, 403);
    let (_, _, home) = ada.get("/");
    assert!(home.contains("can't use TuraPPT"));
    assert_eq!(ada.get("/downloads/turaword-1.0-macos.dmg").0, 200);
}

#[test]
fn invite_only_sign_up_on_the_website_asks_for_the_code() {
    let server = start_with(|| async { seed(MemoryStore::new()).await }, roomy(), Signup::Invite, None).unwrap();
    let mut b = Browser::new(&server.url());
    let (_, _, page) = b.get("/signup");
    assert!(page.contains("Invite code"));
    let (s, _, page) = b.post(
        "/signup",
        &[("display_name", "Eve"), ("email", "eve@example.com"), ("password", "long enough"), ("invite_code", "TURA-ZZZZ-ZZZZ-ZZZZ-ZZZZ")],
        None,
    );
    assert_eq!(s, 403);
    assert!(page.contains("invite code isn") && page.contains("aria-invalid=\"true\""));
    assert!(b.cookie.is_none());

    let closed = start_with(|| async { Ok(MemoryStore::new()) }, roomy(), Signup::Closed, None).unwrap();
    let (_, _, page) = Browser::new(&closed.url()).get("/signup");
    assert!(page.contains("made by an administrator") && !page.contains("<form method=\"post\" action=\"/signup\""));
}
