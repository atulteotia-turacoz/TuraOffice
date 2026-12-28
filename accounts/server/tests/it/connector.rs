//! The Claude connector (`docs/claude-connector.md`) over real HTTP, as Claude would use it: the
//! metadata, client registration (and a client metadata document served here), sign-in, the
//! consent page, PKCE, tokens, refresh and revocation, the MCP handshake, every tool over .docx,
//! .pptx and .xlsx fixtures made here (no personal data), and the switches that stop it. Nothing
//! reaches the internet; real claude.ai is not tested.

use std::io::{Cursor, Read as _, Write as _};
use std::net::TcpListener;

use serde_json::{Value, json};
use turaoffice_server::{Running, assist};

use super::documents::{Res, call, server_with};
use super::roles_site::{Browser, agent, json_call, login, token_of};
use super::{ROOT, ROOT_PASSWORD};

const REDIRECT: &str = "http://127.0.0.1/callback";
/// RFC 7636's example verifier and its challenge.
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

// Fixtures: small Office files written here.

fn zip_of(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (name, body) in parts {
        w.start_file(*name, opts).unwrap();
        w.write_all(body.as_bytes()).unwrap();
    }
    w.finish().unwrap().into_inner()
}

const W: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";

pub(super) fn docx_fixture() -> Vec<u8> {
    let body = format!(
        "<w:document {W}><w:body>\
         <w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:t>Protocol Synopsis</w:t></w:r></w:p>\
         <w:p><w:r><w:t xml:space=\"preserve\">The primary endpoint is </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>change in HbA1c</w:t></w:r><w:r><w:t> at week 24.</w:t></w:r></w:p>\
         <w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr><w:r><w:t>Adults aged 18 to 75</w:t></w:r></w:p>\
         <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Arm</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Dose</w:t></w:r></w:p></w:tc></w:tr>\
         <w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>10 mg</w:t></w:r></w:p></w:tc></w:tr></w:tbl>\
         <w:p><w:r><w:t>Fish &amp; chips</w:t></w:r></w:p>\
         </w:body></w:document>"
    );
    let styles = format!("<w:styles {W}><w:style w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/></w:style></w:styles>");
    let comments = format!(
        "<w:comments {W}><w:comment w:id=\"0\" w:author=\"Reviewer\"><w:p><w:r><w:t>Check the dose.</w:t></w:r></w:p></w:comment></w:comments>"
    );
    zip_of(&[
        ("[Content_Types].xml", "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>"),
        ("word/document.xml", &body),
        ("word/styles.xml", &styles),
        ("word/comments.xml", &comments),
    ])
}

const P: &str = "xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";
const RELS: &str = "xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"";

fn slide(title: &str, body: &str) -> String {
    format!(
        "<p:sld {P}><p:cSld><p:spTree>\
         <p:sp><p:nvSpPr><p:nvPr><p:ph type=\"title\"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>{title}</a:t></a:r></a:p></p:txBody></p:sp>\
         <p:sp><p:nvSpPr><p:nvPr><p:ph idx=\"1\"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>{body}</a:t></a:r></a:p></p:txBody></p:sp>\
         <p:sp><p:nvSpPr><p:nvPr><p:ph type=\"sldNum\"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>99</a:t></a:r></a:p></p:txBody></p:sp>\
         </p:spTree></p:cSld></p:sld>"
    )
}

pub(super) fn pptx_fixture() -> Vec<u8> {
    // The second slide in the list is slide1.xml: order comes from presentation.xml.
    let pres = format!(
        "<p:presentation {P}><p:sldIdLst><p:sldId id=\"256\" r:id=\"rId2\"/><p:sldId id=\"257\" r:id=\"rId1\"/></p:sldIdLst></p:presentation>"
    );
    let pres_rels = format!(
        "<Relationships {RELS}><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide1.xml\"/>\
         <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide2.xml\"/></Relationships>"
    );
    let notes_rels = format!(
        "<Relationships {RELS}><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide\" Target=\"../notesSlides/notesSlide1.xml\"/></Relationships>"
    );
    let notes = format!(
        "<p:notes {P}><p:cSld><p:spTree><p:sp><p:nvSpPr><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr></p:nvSpPr>\
         <p:txBody><a:p><a:r><a:t>Mention the safety signal.</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:notes>"
    );
    zip_of(&[
        ("ppt/presentation.xml", &pres),
        ("ppt/_rels/presentation.xml.rels", &pres_rels),
        ("ppt/slides/slide1.xml", &slide("Results", "Response rate 42%")),
        ("ppt/slides/slide2.xml", &slide("Study Design", "Randomised, double-blind")),
        ("ppt/slides/_rels/slide1.xml.rels", &notes_rels),
        ("ppt/notesSlides/notesSlide1.xml", &notes),
    ])
}

pub(super) fn xlsx_fixture() -> Vec<u8> {
    let main = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";
    let book = format!("<workbook {main}><sheets><sheet name=\"Visits\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>");
    let rels = format!(
        "<Relationships {RELS}><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>"
    );
    let strings = format!("<sst {main}><si><t>Site</t></si><si><t>Patients</t></si><si><r><t>Site </t></r><r><t>North</t></r></si></sst>");
    let sheet = format!(
        "<worksheet {main}><sheetData>\
         <row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\" t=\"s\"><v>1</v></c></row>\
         <row r=\"2\"><c r=\"A2\" t=\"s\"><v>2</v></c><c r=\"B2\"><v>17</v></c><c r=\"D2\"><f>B2*2</f><v>34</v></c></row>\
         </sheetData></worksheet>"
    );
    zip_of(&[
        ("xl/workbook.xml", &book),
        ("xl/_rels/workbook.xml.rels", &rels),
        ("xl/sharedStrings.xml", &strings),
        ("xl/worksheets/sheet1.xml", &sheet),
    ])
}

// People and documents.

struct Person {
    browser: Browser,
    token: String,
    id: i64,
}

fn person(base: &str, email: &str) -> Person {
    let mut browser = Browser::new(base);
    let form = [("display_name", "Writer"), ("email", email), ("password", "long enough")];
    assert_eq!(browser.post("/signup", &form, None).0, 303);
    let (s, v) = login(&agent(), base, email, "long enough", None);
    assert_eq!(s, 200, "{v}");
    Person { browser, token: token_of(&v), id: v["user"]["id"].as_i64().unwrap() }
}

fn root_token(base: &str) -> String {
    token_of(&login(&agent(), base, ROOT, ROOT_PASSWORD, None).1)
}

fn upload(base: &str, token: &str, app: &str, name: &str, bytes: Vec<u8>) -> String {
    let r = call("POST", &format!("{base}/v1/documents?app={app}&name={}", enc(name)), &[("Authorization", &format!("Bearer {token}"))], Some(bytes));
    assert_eq!(r.status, 201, "{}", String::from_utf8_lossy(&r.body));
    r.json()["document"]["id"].as_str().unwrap().to_string()
}

fn switch(base: &str, enabled: bool, modes: &[&str]) {
    let mut root = Browser::new(base);
    assert_eq!(root.post("/signin", &[("email", ROOT), ("password", ROOT_PASSWORD)], None).0, 303);
    let csrf = Browser::csrf(&root.get("/admin").2);
    let mut fields = vec![("csrf", csrf.as_str()), ("enabled", if enabled { "yes" } else { "no" })];
    fields.extend(modes.iter().map(|m| ("modes", *m)));
    assert_eq!(root.post("/admin/assist", &fields, None).0, 303);
}

const ALL_MODES: [&str; 3] = ["chatgpt_signin", "claude_connector", "claude_desktop"];

// OAuth.

fn form_post(url: &str, fields: &[(&str, &str)]) -> Res {
    let body = fields.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&");
    call("POST", url, &[("Content-Type", "application/x-www-form-urlencoded")], Some(body.into_bytes()))
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn query_of(url: &str) -> std::collections::HashMap<String, String> {
    let q = url.split_once('?').map_or("", |(_, q)| q);
    q.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_string(), percent_decode(&v.replace('+', " ")))).collect()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

fn register(base: &str) -> String {
    let r = call(
        "POST",
        &format!("{base}/oauth/register"),
        &[("Content-Type", "application/json")],
        Some(json!({"client_name": "Claude", "redirect_uris": [REDIRECT], "token_endpoint_auth_method": "none"}).to_string().into_bytes()),
    );
    assert_eq!(r.status, 201, "{}", String::from_utf8_lossy(&r.body));
    r.json()["client_id"].as_str().unwrap().to_string()
}

fn authorize_path(client: &str, scope: &str) -> String {
    format!(
        "/oauth/authorize?response_type=code&client_id={}&redirect_uri={}&code_challenge={CHALLENGE}&code_challenge_method=S256&state=st4te&scope={}",
        enc(client),
        enc(REDIRECT),
        enc(scope)
    )
}

/// The consent form's fields, from the page.
fn consent_fields(page: &str) -> Vec<(String, String)> {
    page.split("<input type=\"hidden\" name=\"")
        .skip(1)
        .filter_map(|r| {
            let (name, rest) = r.split_once('"')?;
            let value = rest.split("value=\"").nth(1)?.split('"').next()?;
            Some((name.to_string(), value.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'")))
        })
        .collect()
}

struct Tokens {
    access: String,
    refresh: String,
    scope: String,
}

/// Allows `client` on the consent page (agreeing to the notice if asked), returning the redirect's
/// query.
fn allow(base: &str, p: &mut Person, client: &str, write: bool) -> std::collections::HashMap<String, String> {
    let (s, _, page) = p.browser.get(&authorize_path(client, "documents.read documents.write"));
    assert_eq!(s, 200, "{page}");
    let mut fields = consent_fields(&page);
    fields.push(("decision".into(), "allow".into()));
    fields.push(("agree".into(), "yes".into()));
    if write {
        fields.push(("write".into(), "yes".into()));
    }
    let f: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, loc, page) = p.browser.post("/oauth/authorize", &f, None);
    assert_eq!(s, 303, "{page}");
    assert!(loc.starts_with(REDIRECT), "{loc}");
    let q = query_of(&loc);
    assert_eq!((q["state"].as_str(), q["iss"].as_str()), ("st4te", base));
    q
}

fn exchange(base: &str, client: &str, code: &str) -> Res {
    form_post(
        &format!("{base}/oauth/token"),
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", client),
            ("redirect_uri", REDIRECT),
            ("code_verifier", VERIFIER),
            ("resource", &format!("{base}/mcp")),
        ],
    )
}

fn tokens(r: &Res) -> Tokens {
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let v = r.json();
    assert_eq!(v["token_type"], "Bearer");
    Tokens {
        access: v["access_token"].as_str().unwrap().into(),
        refresh: v["refresh_token"].as_str().unwrap().into(),
        scope: v["scope"].as_str().unwrap().into(),
    }
}

/// The whole connection of `p`'s account: registration, consent, tokens.
fn connect(base: &str, p: &mut Person, write: bool) -> Tokens {
    let client = register(base);
    let q = allow(base, p, &client, write);
    tokens(&exchange(base, &client, &q["code"]))
}

// MCP.

fn mcp(base: &str, access: &str, body: Value) -> Res {
    call(
        "POST",
        &format!("{base}/mcp"),
        &[
            ("Authorization", &format!("Bearer {access}")),
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
            ("MCP-Protocol-Version", "2025-06-18"),
        ],
        Some(body.to_string().into_bytes()),
    )
}

/// A tool call's (text, isError).
fn tool(base: &str, access: &str, name: &str, args: Value) -> (String, bool) {
    let r = mcp(base, access, json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": name, "arguments": args}}));
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let v = r.json();
    let res = &v["result"];
    (res["content"][0]["text"].as_str().unwrap_or("").to_string(), res["isError"].as_bool().unwrap_or(true))
}

fn server() -> Running {
    server_with(|app| app)
}

#[test]
fn metadata_registration_and_the_challenge() {
    let server = server();
    let base = server.url();
    let a = agent();
    for path in ["/.well-known/oauth-protected-resource", "/.well-known/oauth-protected-resource/mcp"] {
        let (s, v) = json_call(&a, "GET", &format!("{base}{path}"), None, None);
        assert_eq!(s, 200);
        assert_eq!(v["resource"], format!("{base}/mcp"));
        assert_eq!(v["authorization_servers"], json!([base]));
        assert!(!v["scopes_supported"].as_array().unwrap().contains(&json!("offline_access")));
    }
    let (s, v) = json_call(&a, "GET", &format!("{base}/.well-known/oauth-authorization-server"), None, None);
    assert_eq!(s, 200);
    assert_eq!(v["issuer"], base);
    assert_eq!(v["code_challenge_methods_supported"], json!(["S256"]));
    assert_eq!(v["token_endpoint_auth_methods_supported"], json!(["none"]));
    assert_eq!(v["client_id_metadata_document_supported"], json!(true));
    assert_eq!(v["authorization_response_iss_parameter_supported"], json!(true));
    assert!(v["scopes_supported"].as_array().unwrap().contains(&json!("offline_access")));
    assert_eq!(v["registration_endpoint"], format!("{base}/oauth/register"));

    // No token: 401 with the challenge Claude follows.
    let r = call("POST", &format!("{base}/mcp"), &[("Content-Type", "application/json")], Some(b"{}".to_vec()));
    assert_eq!(r.status, 401);
    let challenge = r.headers.get("www-authenticate").cloned().unwrap_or_default();
    assert!(challenge.contains(&format!("resource_metadata=\"{base}/.well-known/oauth-protected-resource/mcp\"")), "{challenge}");
    assert!(challenge.contains("scope=\"documents.read documents.write\""), "{challenge}");
    let r = mcp(&base, &"x".repeat(43), json!({}));
    assert_eq!(r.status, 401);
    assert!(r.headers["www-authenticate"].contains("invalid_token"));
    assert_eq!(call("GET", &format!("{base}/mcp"), &[], None).status, 405);

    registration_and_sign_in(&base);
}

fn registration_and_sign_in(base: &str) {
    // Registration: public clients with allowed redirects only.
    let client = register(base);
    assert!(client.starts_with("tura-"));
    let reg =
        |body: Value| call("POST", &format!("{base}/oauth/register"), &[("Content-Type", "application/json")], Some(body.to_string().into_bytes()));
    let r = reg(json!({"redirect_uris": ["https://evil.example.com/callback"]}));
    assert_eq!((r.status, r.json()["error"].as_str()), (400, Some("invalid_redirect_uri")));
    let r = reg(json!({"redirect_uris": [REDIRECT], "token_endpoint_auth_method": "client_secret_post"}));
    assert_eq!(r.status, 400);
    assert_eq!(reg(json!({"redirect_uris": []})).status, 400);
    assert_eq!(call("POST", &format!("{base}/oauth/register"), &[], Some(b"nope".to_vec())).status, 400);

    // A bad client or redirect is shown on a page, never redirected to.
    let mut b = Browser::new(base);
    let (s, loc, page) = b.get("/oauth/authorize?response_type=code&client_id=tura-00000000000000000000000000000000");
    assert_eq!((s, loc.as_str()), (400, ""));
    assert!(page.contains("not registered"), "{page}");
    let path = authorize_path(&client, "documents.read").replace(&enc(REDIRECT), &enc("https://claude.ai/api/mcp/auth_callback"));
    let (s, loc, _) = b.get(&path);
    assert_eq!((s, loc.as_str()), (400, ""));
    // A good client without PKCE goes back with an error.
    let (s, loc, _) = b.get(&authorize_path(&client, "documents.read").replace("code_challenge_method=S256", "code_challenge_method=plain"));
    assert_eq!(s, 303);
    assert_eq!(query_of(&loc)["error"], "invalid_request");
    // Not signed in: to Sign in, and back here afterwards.
    let (s, loc, _) = b.get(&authorize_path(&client, "documents.read"));
    assert_eq!(s, 303);
    assert!(loc.starts_with("/signin?next=%2Foauth%2Fauthorize%3F"), "{loc}");
    let next = percent_decode(loc.trim_start_matches("/signin?next="));
    assert_eq!(b.get(&format!("/signin?next={}", enc(&next))).0, 200);
    let (s, back, _) = b.post("/signin", &[("email", ROOT), ("password", ROOT_PASSWORD), ("next", &next)], None);
    assert_eq!((s, back.as_str()), (303, next.as_str()));
    let (s, _, page) = b.get(&next);
    assert_eq!(s, 200);
    assert!(page.contains("Connect Claude to your TuraOffice documents?") && page.contains("127.0.0.1") && page.contains("localhost"), "{page}");
}

#[test]
fn consent_pkce_tokens_refresh_and_revocation() {
    let server = server();
    let base = server.url();
    let mut p = person(&base, "writer@example.com");
    let client = register(&base);

    // The consent page shows the notice to someone who hasn't agreed; Allow without agreeing
    // shows it again; Deny goes back with access_denied.
    let (s, _, page) = p.browser.get(&authorize_path(&client, "documents.read documents.write"));
    assert_eq!(s, 200);
    assert!(page.contains("patient-identifiable") && page.contains("name=\"agree\""), "{page}");
    let fields = consent_fields(&page);
    let mut f: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    f.push(("decision", "allow"));
    let (s, _, again) = p.browser.post("/oauth/authorize", &f, None);
    assert_eq!(s, 200);
    assert!(again.contains("name=\"agree\""));
    f.pop();
    f.push(("decision", "deny"));
    let (s, loc, _) = p.browser.post("/oauth/authorize", &f, None);
    assert_eq!(s, 303);
    assert_eq!(query_of(&loc)["error"], "access_denied");
    // A form from another site is refused.
    assert_eq!(p.browser.post("/oauth/authorize", &f, Some("https://evil.example.com")).0, 403);

    // Allow, agreeing: the consent is recorded like the assistant's.
    let q = allow(&base, &mut p, &client, true);
    let st = call("GET", &format!("{base}/v1/assist"), &[("Authorization", &format!("Bearer {}", p.token))], None).json();
    assert_eq!(st["consent"]["given"], json!(true));
    assert_eq!(st["claude_connector"], json!(true));
    assert!(st["modes"].as_array().unwrap().contains(&json!("claude_desktop")));
    // A wrong verifier spends the code; a code works once.
    let bad = form_post(
        &format!("{base}/oauth/token"),
        &[("grant_type", "authorization_code"), ("code", &q["code"]), ("client_id", &client), ("code_verifier", &"x".repeat(43))],
    );
    assert_eq!((bad.status, bad.json()["error"].as_str()), (400, Some("invalid_grant")));
    let q = allow(&base, &mut p, &client, true);
    let other = register(&base);
    let r = form_post(
        &format!("{base}/oauth/token"),
        &[("grant_type", "authorization_code"), ("code", &q["code"]), ("client_id", &other), ("code_verifier", VERIFIER)],
    );
    assert_eq!(r.json()["error"], "invalid_grant");
    let q = allow(&base, &mut p, &client, true);
    let t = tokens(&exchange(&base, &client, &q["code"]));
    assert_eq!(t.scope, "documents.read documents.write");
    assert_eq!(exchange(&base, &client, &q["code"]).json()["error"], "invalid_grant");
    assert_eq!(form_post(&format!("{base}/oauth/token"), &[("grant_type", "client_credentials")]).json()["error"], "unsupported_grant_type");

    handshake_refresh_and_disconnect(&base, &mut p, &client, &t);
}

fn handshake_refresh_and_disconnect(base: &str, p: &mut Person, client: &str, t: &Tokens) {
    // The handshake.
    let r = mcp(
        base,
        &t.access,
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}}),
    );
    assert_eq!(r.status, 200);
    let v = r.json();
    assert_eq!(v["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(v["result"]["serverInfo"]["name"], "turaoffice");
    assert!(v["result"]["capabilities"]["tools"].is_object());
    let r = mcp(base, &t.access, json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "1999-01-01"}}));
    assert_eq!(r.json()["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(mcp(base, &t.access, json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).status, 202);
    let r = mcp(base, &t.access, json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    assert_eq!(r.json()["result"]["tools"].as_array().unwrap().len(), 5);
    assert_eq!(mcp(base, &t.access, json!({"jsonrpc": "2.0", "id": 3, "method": "nope"})).json()["error"]["code"], -32601);
    assert_eq!(mcp(base, &t.access, json!({"jsonrpc": "2.0", "id": 3, "method": "ping"})).json()["result"], json!({}));
    let r = call(
        "POST",
        &format!("{base}/mcp"),
        &[("Authorization", &format!("Bearer {}", t.access)), ("MCP-Protocol-Version", "2024-01-01")],
        Some(b"{}".to_vec()),
    );
    assert_eq!(r.status, 400);
    let r = call(
        "POST",
        &format!("{base}/mcp"),
        &[("Authorization", &format!("Bearer {}", t.access)), ("Origin", "https://evil.example.com")],
        Some(b"{}".to_vec()),
    );
    assert_eq!(r.status, 403);
    // A browser session token is not an access token.
    assert_eq!(mcp(base, &p.token, json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})).status, 401);

    // Refresh: new tokens; the old refresh token is spent.
    let refresh =
        |rt: &str| form_post(&format!("{base}/oauth/token"), &[("grant_type", "refresh_token"), ("refresh_token", rt), ("client_id", client)]);
    let t2 = tokens(&refresh(&t.refresh));
    assert_ne!(t2.access, t.access);
    assert_eq!(refresh(&t.refresh).json()["error"], "invalid_grant");
    assert_eq!(mcp(base, &t2.access, json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})).status, 200);
    // Revoking the refresh token ends the connection.
    assert_eq!(form_post(&format!("{base}/oauth/revoke"), &[("token", &t2.refresh)]).status, 200);
    assert_eq!(mcp(base, &t2.access, json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})).status, 401);
    assert_eq!(refresh(&t2.refresh).json()["error"], "invalid_grant");
    assert_eq!(form_post(&format!("{base}/oauth/revoke"), &[("token", "unknown")]).status, 200);

    // The account page lists connections and disconnects them.
    let t3 = connect(base, p, false);
    assert_eq!(t3.scope, "documents.read");
    let (_, _, page) = p.browser.get("/account");
    assert!(page.contains("Claude in the browser") && page.contains("Disconnect Claude"), "{page}");
    let grant = page.split("name=\"grant\" value=\"").nth(1).and_then(|r| r.split('"').next()).unwrap().to_string();
    let csrf = Browser::csrf(&page);
    let (s, loc, _) = p.browser.post("/account/connector/disconnect", &[("csrf", &csrf), ("grant", &grant)], None);
    assert_eq!((s, loc.as_str()), (303, "/account?done=connector_disconnected#claude"));
    assert_eq!(mcp(base, &t3.access, json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})).status, 401);
}

#[test]
fn tools_over_documents() {
    let server = server();
    let base = server.url();
    let mut p = person(&base, "writer@example.com");
    let other = person(&base, "other@example.com");
    let doc = upload(&base, &p.token, "turaword", "Synopsis", docx_fixture());
    let deck = upload(&base, &p.token, "turappt", "Deck", pptx_fixture());
    let book = upload(&base, &p.token, "turaexcel", "Visits", xlsx_fixture());
    let private = upload(&base, &other.token, "turaword", "Other private", docx_fixture());
    let t = connect(&base, &mut p, true);

    let (text, err) = tool(&base, &t.access, "list_documents", json!({}));
    assert!(!err, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["total"], 3);
    assert!(!text.contains("Other private") && !text.contains("other@example.com"), "{text}");
    let (text, _) = tool(&base, &t.access, "list_documents", json!({"app": "xlsx"}));
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["documents"][0]["name"], "Visits.xlsx");
    let (text, _) = tool(&base, &t.access, "list_documents", json!({"query": "DECK"}));
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["total"], 1);

    let (text, err) = tool(&base, &t.access, "read_document", json!({"id": doc}));
    assert!(!err, "{text}");
    for want in [
        "# Protocol Synopsis",
        "The primary endpoint is change in HbA1c at week 24.",
        "- Adults aged 18 to 75",
        "| Arm | Dose |",
        "| A | 10 mg |",
        "Fish & chips",
        "- Reviewer: Check the dose.",
    ] {
        assert!(text.contains(want), "{want:?} in {text}");
    }
    let (text, _) = tool(&base, &t.access, "read_document", json!({"id": deck}));
    let design = text.find("## Slide 1: Study Design").expect(&text);
    let results = text.find("## Slide 2: Results").expect(&text);
    assert!(design < results && text.contains("Notes: Mention the safety signal.") && !text.contains("99"), "{text}");
    let (text, _) = tool(&base, &t.access, "read_document", json!({"id": book}));
    assert!(text.contains("## Sheet: Visits (2 rows with data") && text.contains("Site\tPatients\nSite North\t17\t\t34"), "{text}");
    let (text, _) = tool(&base, &t.access, "read_document", json!({"id": doc, "offset": 10, "max_chars": 1000}));
    assert!(text.contains("Characters 11–"), "{text}");
    // Another person's document, or nonsense, is not there.
    let (text, err) = tool(&base, &t.access, "read_document", json!({"id": private}));
    assert!(err && text.contains("no document"), "{text}");
    assert!(tool(&base, &t.access, "read_document", json!({"id": "../../etc"})).1);
    assert!(tool(&base, &t.access, "read_document", json!({})).1);

    let (text, err) = tool(&base, &t.access, "search_documents", json!({"query": "hba1c"}));
    assert!(!err, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["results"].as_array().unwrap().len(), 1);
    assert!(v["results"][0]["passages"][0].as_str().unwrap().contains("HbA1c"));
    let (text, _) = tool(&base, &t.access, "search_documents", json!({"query": "safety signal"}));
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["results"][0]["name"], "Deck.pptx");
    assert!(tool(&base, &t.access, "search_documents", json!({"query": "x"})).1);

    writing(&base, &mut p, &t, &doc, &deck);
}

fn writing(base: &str, p: &mut Person, t: &Tokens, doc: &str, deck: &str) {
    // Writing.
    let (text, err) = tool(
        base,
        &t.access,
        "create_document",
        json!({"name": "Summary", "content": "# Summary\n\n- One\n- Two\n\n| a | b |\n|---|---|\n| 1 | 2 |"}),
    );
    assert!(!err, "{text}");
    let new_id = text.split("id ").nth(1).and_then(|r| r.split(')').next()).unwrap().to_string();
    let (text, _) = tool(base, &t.access, "read_document", json!({"id": new_id}));
    assert!(text.contains("# Summary") && text.contains("- Two") && text.contains("| 1 | 2 |"), "{text}");
    let (text, err) = tool(base, &t.access, "create_document", json!({"name": "Counts", "format": "xlsx", "rows": [["Site", "N"], ["North", 5]]}));
    assert!(!err, "{text}");
    let (list, _) = tool(base, &t.access, "list_documents", json!({"app": "turaexcel"}));
    assert!(list.contains("Counts.xlsx"));
    assert!(tool(base, &t.access, "create_document", json!({"name": "Bad", "format": "pdf"})).1);
    assert!(tool(base, &t.access, "create_document", json!({"name": "Bad", "format": "xlsx", "rows": "no"})).1);

    let (text, err) = tool(base, &t.access, "add_document_version", json!({"id": doc, "content": "# New text", "base_version": 1}));
    assert!(!err, "{text}");
    assert!(text.contains("Saved version 2"), "{text}");
    let (text, _) = tool(base, &t.access, "read_document", json!({"id": doc}));
    assert!(text.contains("version 2") && text.contains("# New text"), "{text}");
    assert!(tool(base, &t.access, "add_document_version", json!({"id": doc, "content": "x", "base_version": 1})).1);
    assert!(tool(base, &t.access, "add_document_version", json!({"id": deck, "content": "x"})).1);
    // Someone holding the edit lock (the person themself, in TuraWord) stops it.
    let lock = call("POST", &format!("{base}/v1/documents/{doc}/lock"), &[("Authorization", &format!("Bearer {}", p.token))], None);
    assert_eq!(lock.status, 200, "{}", String::from_utf8_lossy(&lock.body));
    let (text, err) = tool(base, &t.access, "add_document_version", json!({"id": doc, "content": "x"}));
    assert!(err && text.contains("open for editing"), "{text}");

    // Read-only connection: no write tools; calling one is 403 insufficient_scope.
    let ro = connect(base, p, false);
    assert_eq!(
        mcp(base, &ro.access, json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).json()["result"]["tools"].as_array().unwrap().len(),
        3
    );
    let r = mcp(
        base,
        &ro.access,
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "create_document", "arguments": {"name": "x"}}}),
    );
    assert_eq!(r.status, 403);
    assert!(r.headers["www-authenticate"].contains("insufficient_scope"));
    let r = mcp(base, &ro.access, json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "rm_rf", "arguments": {}}}));
    assert_eq!(r.json()["error"]["code"], -32602);
}

#[test]
fn the_switches_stop_the_connector() {
    let server = server();
    let base = server.url();
    let mut p = person(&base, "writer@example.com");
    let doc = upload(&base, &p.token, "turaword", "Synopsis", docx_fixture());
    let t = connect(&base, &mut p, true);
    let reads = |access: &str| tool(&base, access, "read_document", json!({"id": doc}));
    assert!(!reads(&t.access).1);

    // Off for everyone: tool calls refused at once, back when on again.
    switch(&base, false, &ALL_MODES);
    let (text, err) = reads(&t.access);
    assert!(err && text.contains("turned off for everyone"), "{text}");
    // The connector's mode off.
    switch(&base, true, &["chatgpt_signin", "claude_desktop"]);
    let (text, err) = reads(&t.access);
    assert!(err && text.contains("Claude in the browser"), "{text}");
    // ... and the consent page says so, with a way back to Claude.
    let client = register(&base);
    let (s, _, page) = p.browser.get(&authorize_path(&client, "documents.read"));
    assert_eq!(s, 403);
    assert!(page.contains("Return to Claude") && page.contains("error=access_denied"), "{page}");
    switch(&base, true, &ALL_MODES);
    assert!(!reads(&t.access).1);

    // No app access: refused.
    let root = root_token(&base);
    let (s, _) = json_call(&agent(), "POST", &format!("{base}/v1/admin/users/{}/apps", p.id), Some(&root), Some(json!({"apps": []})));
    assert_eq!(s, 200);
    let (text, err) = reads(&t.access);
    assert!(err && text.contains("may not use any TuraOffice app"), "{text}");
    let (s, _) = json_call(&agent(), "POST", &format!("{base}/v1/admin/users/{}/apps", p.id), Some(&root), Some(json!({"apps": ["turappt"]})));
    assert_eq!(s, 200);
    // An app taken away hides its documents.
    let (text, err) = reads(&t.access);
    assert!(err && text.contains("no document"), "{text}");
    json_call(
        &agent(),
        "POST",
        &format!("{base}/v1/admin/users/{}/apps", p.id),
        Some(&root),
        Some(json!({"apps": ["turaword", "turappt", "turaexcel"]})),
    );
    assert!(!reads(&t.access).1);

    // The administrator turns AI off for the account: its connections end.
    let mut admin = Browser::new(&base);
    admin.post("/signin", &[("email", ROOT), ("password", ROOT_PASSWORD)], None);
    let csrf = Browser::csrf(&admin.get("/admin").2);
    assert_eq!(admin.post(&format!("/admin/users/{}/assist", p.id), &[("csrf", &csrf), ("enabled", "no")], None).0, 303);
    assert_eq!(mcp(&base, &t.access, json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})).status, 401);
    // ... and it can't connect again until turned back on.
    let (s, _, page) = p.browser.get(&authorize_path(&client, "documents.read"));
    assert_eq!(s, 403, "{page}");
    assert_eq!(admin.post(&format!("/admin/users/{}/assist", p.id), &[("csrf", &csrf), ("enabled", "yes")], None).0, 303);

    // Withdrawing consent ends the connections too.
    let t = connect(&base, &mut p, true);
    let r = call(
        "POST",
        &format!("{base}/v1/assist/consent"),
        &[("Authorization", &format!("Bearer {}", p.token)), ("Content-Type", "application/json")],
        Some(json!({"accept": false}).to_string().into_bytes()),
    );
    assert_eq!(r.status, 200);
    assert_eq!(mcp(&base, &t.access, json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})).status, 401);
    // A connection made, then the notice not agreed to (an old consent): calls ask for consent.
    let t = connect(&base, &mut p, true);
    let r = call(
        "POST",
        &format!("{base}/v1/assist/consent"),
        &[("Authorization", &format!("Bearer {}", p.token)), ("Content-Type", "application/json")],
        Some(json!({"accept": true, "version": assist::NOTICE_VERSION}).to_string().into_bytes()),
    );
    assert_eq!(r.status, 200);
    assert!(!reads(&t.access).1);
}

/// A client metadata document served on loopback (tests allow plain HTTP for it).
fn serve_metadata() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/client.json", listener.local_addr().unwrap());
    let doc =
        json!({"client_id": url, "client_name": "Claude Code (test)", "redirect_uris": [REDIRECT], "token_endpoint_auth_method": "none"}).to_string();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{doc}", doc.len());
        }
    });
    url
}

#[test]
fn a_client_metadata_document_names_the_client() {
    let lenient = server_with(|app| app.with_connector(turaoffice_server::connector::Settings { public_url: None, allow_http_cimd: true }));
    let base = lenient.url();
    let mut p = person(&base, "writer@example.com");
    let client = serve_metadata();
    let (s, _, page) = p.browser.get(&authorize_path(&client, "documents.read documents.write"));
    assert_eq!(s, 200, "{page}");
    assert!(page.contains("Claude Code (test)") && page.contains(&client), "{page}");
    let q = allow(&base, &mut p, &client, true);
    let t = tokens(&exchange(&base, &client, &q["code"]));
    assert_eq!(mcp(&base, &t.access, json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})).status, 200);
    // Without the test setting, plain HTTP metadata isn't accepted.
    let strict = server();
    let mut b = Browser::new(&strict.url());
    let (s, loc, _) = b.get(&authorize_path(&client, "documents.read"));
    assert_eq!((s, loc.as_str()), (400, ""));
}

/// The scenario for PostgreSQL (see `main.rs`): a connection, refresh, a tool, revocation.
pub(super) fn connector_scenario(base: &str) {
    let mut p = person(base, "pg-writer@example.com");
    let doc = upload(base, &p.token, "turaword", "Synopsis", docx_fixture());
    let t = connect(base, &mut p, true);
    let (text, err) = tool(base, &t.access, "read_document", json!({"id": doc}));
    assert!(!err && text.contains("Protocol Synopsis"), "{text}");
    let client = register(base);
    let q = allow(base, &mut p, &client, false);
    let ro = tokens(&exchange(base, &client, &q["code"]));
    assert_eq!(ro.scope, "documents.read");
    assert_eq!(exchange(base, &client, &q["code"]).json()["error"], "invalid_grant");
    let refresh = |rt: &str| form_post(&format!("{base}/oauth/token"), &[("grant_type", "refresh_token"), ("refresh_token", rt)]);
    let t2 = tokens(&refresh(&t.refresh));
    assert_eq!(refresh(&t.refresh).json()["error"], "invalid_grant");
    let (text, err) = tool(base, &t2.access, "create_document", json!({"name": "Made by Claude", "content": "Hello"}));
    assert!(!err, "{text}");
    assert_eq!(form_post(&format!("{base}/oauth/revoke"), &[("token", &t2.refresh)]).status, 200);
    assert_eq!(mcp(base, &t2.access, json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})).status, 401);
    switch(base, true, &["chatgpt_signin"]);
    let (text, err) = tool(base, &ro.access, "list_documents", json!({}));
    assert!(err && text.contains("Claude in the browser"), "{text}");
    switch(base, true, &ALL_MODES);
    let r = call(
        "POST",
        &format!("{base}/v1/assist/consent"),
        &[("Authorization", &format!("Bearer {}", p.token)), ("Content-Type", "application/json")],
        Some(json!({"accept": false}).to_string().into_bytes()),
    );
    assert_eq!(r.status, 200);
    assert_eq!(mcp(base, &ro.access, json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})).status, 401);
}
