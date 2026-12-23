//! The documents API in the browser: `fetch` to the website that served the page, with its
//! session cookie, and the page's `<meta name="tura-csrf">` token on every request that changes
//! something.

use js_sys::Uint8Array;
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::Error;
use crate::docs::{Pending, Request, Response, Transport};

/// The documents API of the website that served this page.
#[derive(Clone, Copy, Debug, Default)]
pub struct WebDocs;

/// The page's CSRF token (`<meta name="tura-csrf" content="…">`).
fn csrf() -> Option<String> {
    let doc = web_sys::window()?.document()?;
    let meta = doc.query_selector("meta[name=\"tura-csrf\"]").ok().flatten()?;
    meta.get_attribute("content").filter(|v| !v.trim().is_empty())
}

fn failed(e: JsValue) -> Error {
    Error::Unreachable(e.as_string().unwrap_or_else(|| format!("{e:?}")))
}

async fn fetch(request: Request) -> Result<Response, Error> {
    let window = web_sys::window().ok_or(Error::Unavailable)?;
    let init = web_sys::RequestInit::new();
    init.set_method(request.method.name());
    init.set_credentials(web_sys::RequestCredentials::SameOrigin);
    let headers = web_sys::Headers::new().map_err(failed)?;
    headers.set("Accept", "application/json").map_err(failed)?;
    for (k, v) in &request.headers {
        headers.set(k, v).map_err(failed)?;
    }
    if request.method.changes() {
        let token = csrf().ok_or_else(|| Error::Invalid("This page has no TuraOffice session. Sign in on the website again.".into()))?;
        headers.set("X-CSRF-Token", &token).map_err(failed)?;
    }
    init.set_headers(&headers);
    if let Some(body) = &request.body {
        let array = Uint8Array::from(body.as_slice());
        init.set_body(&array);
    }
    let answer = JsFuture::from(window.fetch_with_str_and_init(&request.path, &init)).await.map_err(failed)?;
    let resp: web_sys::Response = answer.dyn_into().map_err(failed)?;
    let status = resp.status();
    let mut out = Vec::new();
    for name in ["Content-Type", "X-Document-Version", "Content-Disposition"] {
        if let Ok(Some(v)) = resp.headers().get(name) {
            out.push((name.to_string(), v));
        }
    }
    let buffer = JsFuture::from(resp.array_buffer().map_err(failed)?).await.map_err(failed)?;
    let body = Uint8Array::new(&buffer).to_vec();
    Ok(Response { status, headers: out, body })
}

/// Sends `requests` while the page goes away (`pagehide`): `fetch` with `keepalive`, so the browser
/// finishes them after the tab has closed. Nothing waits for the answers. Each carries the page's
/// CSRF token; without one (no website session) nothing is sent.
pub fn send_on_leave(requests: &[Request]) {
    let (Some(window), Some(token)) = (web_sys::window(), csrf()) else { return };
    for request in requests {
        let init = web_sys::RequestInit::new();
        init.set_method(request.method.name());
        init.set_credentials(web_sys::RequestCredentials::SameOrigin);
        // `keepalive` isn't in web-sys's RequestInit: set as the plain property fetch reads.
        if js_sys::Reflect::set(&init, &JsValue::from_str("keepalive"), &JsValue::TRUE).is_err() {
            continue;
        }
        let Ok(headers) = web_sys::Headers::new() else { continue };
        let mut ok = headers.set("X-CSRF-Token", &token).is_ok();
        for (k, v) in &request.headers {
            ok &= headers.set(k, v).is_ok();
        }
        if !ok {
            continue;
        }
        init.set_headers(&headers);
        // The promise is dropped: the page is leaving and nothing is left to tell.
        let _ = window.fetch_with_str_and_init(&request.path, &init);
    }
}

impl Transport for WebDocs {
    fn send(&self, request: Request) -> Pending<'_, Result<Response, Error>> {
        Box::pin(fetch(request))
    }
}
