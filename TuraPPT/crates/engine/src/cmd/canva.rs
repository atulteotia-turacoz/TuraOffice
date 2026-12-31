//! Canva (`crate::canva`, `docs/canva.md`) as commands, so the CLI and MCP can do what the Canva
//! pane does. Everything but `canva.place` only talks to the TuraOffice server and is a query (not
//! journaled: replaying one would send or fetch again); `canva.place` puts a fetched design into the
//! presentation as one undoable step. In the window the requests run in the background
//! (`{started: true}`) and `canva.tick` reports how they ended; elsewhere they finish first.

use serde_json::{Value, json};

use super::{CommandSpec, always, bad, bool_param, cmd, has_doc, str_param};
use crate::canva::{self, As, Job};
use crate::{EngineError, Result, Session};

/// Pixels per point of a Canva design made the size of the slide (96 per inch).
const PX_PER_PT: f64 = 96.0 / 72.0;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(query "canva.status", "Connection to Canva", [], None,
            "{refresh?: bool (ask the server; default only when nothing is known yet)} → {loaded, available, reason (not_configured|organisation|account|no_apps), message, connected, consentGiven, noticeVersion, notice (what is sent to Canva: show it before canva.consent), busy, error: {code, message}, opened (the design the active presentation was opened in Canva as), ready: [{result, design, title, as, purpose, files}]}",
            always, status),
        cmd!(query "canva.consent", "Agree to Send Content to Canva", [], None,
            "{accept: bool (true agrees to the notice canva.status shows; false withdraws, which also disconnects Canva)} → like canva.status",
            always, consent),
        cmd!(query "canva.connect", "Connect to Canva", ["Insert", "Canva"], None,
            "{} → {url} (the address of Canva's sign-in: open it in a browser; when the person has allowed TuraOffice there, canva.status says connected)",
            always, connect),
        cmd!(query "canva.disconnect", "Disconnect from Canva", ["Insert", "Canva"], None,
            "{} → like canva.status (the server revokes the connection at Canva)",
            always, disconnect),
        cmd!(query "canva.designs", "Insert from Canva", ["Insert", "Canva"], None,
            "{query?: text (search; default your designs, last changed first), more?: bool (the next page of the last list)} → {query, designs: [{id, title, pages, updatedAt, editUrl, viewUrl, thumbnail: bool}], more, busy}",
            always, designs),
        cmd!(query "canva.create", "Create a Design in Canva", ["Insert", "Canva"], None,
            "{title?, width?: px, height?: px (default the slide's size at 96 pixels per inch)} → {design: {id, title, editUrl, …}} (an empty Canva design: open editUrl in a browser)",
            always, create),
        cmd!(query "canva.open", "Open in Canva", ["Insert", "Canva"], None,
            "{} → {design: {id, title, editUrl, …}} (sends the active presentation to Canva as .pptx, where it becomes a new design; open editUrl in a browser. canva.bringBack later brings it back)",
            has_doc, open),
        cmd!(query "canva.fetch", "Get a Design from Canva", [], None,
            "{design: id, as: pictures|slides, pages?: [n from 1] (pictures: default page 1; slides: default all)} → {result, design, title, as, purpose, files} (exports the design, as PNG pictures or as .pptx slides, and keeps it for canva.place)",
            always, fetch),
        cmd!(query "canva.bringBack", "Bring Back from Canva", ["Insert", "Canva"], None,
            "{design?: id (default the design the active presentation was opened in Canva as)} → like canva.fetch, as slides (then canva.place with mode replace or append)",
            has_doc, bring_back),
        cmd!(
            "canva.place",
            "Place a Design from Canva",
            [],
            None,
            "{result (from canva.fetch or canva.bringBack), mode: picture|append|replace (picture: the pictures on the current slide; append: the slides after the last slide; replace: the slides instead of every slide of the presentation)} → {placed, ids? (pictures), slides? (added), removed? (replaced)} (one undoable step)",
            has_doc,
            place
        ),
        cmd!(query "canva.drop", "Drop a Design from Canva", [], None,
            "{result} → {dropped: bool} (forgets a fetched design without placing it)",
            always, drop),
        cmd!(query "canva.tick", "Check Requests to Canva", [], None,
            "{} → {events: [{kind: status|connect|listed|created|opened|ready|failed, …}], busy} (applies requests that finished in the background)",
            always, tick),
    ]
}

fn active_uid(s: &Session) -> Option<u64> {
    s.active().map(|d| d.uid)
}

fn summary_after(s: &mut Session, out: Value) -> Value {
    if out.get("started").is_some() {
        let mut v = s.canva.summary(active_uid(s));
        v["started"] = json!(true);
        return v;
    }
    out
}

fn status(s: &mut Session, p: &Value) -> Result<Value> {
    let refresh = bool_param(p, "refresh").unwrap_or(false) || s.canva.status().is_none();
    if refresh && !s.canva.busy(Some("status")) {
        let out = canva::start(s, Job::Status)?;
        return Ok(summary_after(s, out));
    }
    Ok(s.canva.summary(active_uid(s)))
}

fn consent(s: &mut Session, p: &Value) -> Result<Value> {
    let accept = bool_param(p, "accept").ok_or_else(|| bad("canva.consent", "missing `accept` (true or false)"))?;
    let version = if accept {
        match s.canva.status().map(|st| st.notice_version) {
            Some(v) if v > 0 => Some(v),
            _ => return Err(EngineError::Other("Read the Canva notice first (canva.status).".into())),
        }
    } else {
        None
    };
    let out = canva::start(s, Job::Consent(version))?;
    Ok(summary_after(s, out))
}

fn connect(s: &mut Session, _p: &Value) -> Result<Value> {
    canva::start(s, Job::Connect)
}

fn disconnect(s: &mut Session, _p: &Value) -> Result<Value> {
    let out = canva::start(s, Job::Disconnect)?;
    Ok(summary_after(s, out))
}

fn designs(s: &mut Session, p: &Value) -> Result<Value> {
    let more = bool_param(p, "more").unwrap_or(false);
    let job = if more {
        let Some(c) = canva::continuation(s) else { return Ok(s.canva.list_json()) };
        Job::List { query: s.canva.list_json()["query"].as_str().unwrap_or_default().to_string(), more: Some(c) }
    } else {
        let query = str_param(p, "query").map(str::trim).unwrap_or_default().to_string();
        if query.chars().count() > 255 {
            return Err(bad("canva.designs", "the search is longer than 255 characters"));
        }
        canva::set_query(s, &query);
        Job::List { query, more: None }
    };
    let out = canva::start(s, job)?;
    if out.get("started").is_some() {
        let mut v = s.canva.list_json();
        v["started"] = json!(true);
        return Ok(v);
    }
    Ok(out)
}

fn px(p: &Value, key: &str, default: f64) -> Result<u32> {
    let v = match p.get(key) {
        None | Some(Value::Null) => default,
        Some(v) => v.as_f64().ok_or_else(|| bad("canva.create", format!("`{key}` is a number of pixels")))?,
    };
    let v = v.round();
    if !(40.0..=8000.0).contains(&v) {
        return Err(bad("canva.create", "Canva designs are 40 to 8000 pixels on each side"));
    }
    Ok(v as u32)
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    let (w, h, title) = match s.active() {
        Some(d) => (d.doc.slide_size.width * PX_PER_PT, d.doc.slide_size.height * PX_PER_PT, d.title.clone()),
        None => (1280.0, 720.0, String::from("TuraPPT design")),
    };
    let width = px(p, "width", w.clamp(40.0, 8000.0))?;
    let height = px(p, "height", h.clamp(40.0, 8000.0))?;
    if u64::from(width) * u64::from(height) > 25_000_000 {
        return Err(bad("canva.create", "Canva designs are at most 25,000,000 pixels in area"));
    }
    let title = str_param(p, "title").map(str::trim).filter(|t| !t.is_empty()).map_or(title, str::to_string);
    canva::start(s, Job::Create { title, width, height })
}

fn open(s: &mut Session, _p: &Value) -> Result<Value> {
    let (doc, title, uid) = {
        let d = s.doc()?;
        (d.doc.clone(), d.title.clone(), d.uid)
    };
    let bytes = turappt_pptx::export(&doc).map_err(|e| EngineError::Other(e.to_string()))?;
    let title = title.trim_end_matches(".pptx").to_string();
    canva::start(s, Job::Open { title, bytes, uid })
}

fn pages(p: &Value, cmd: &str) -> Result<Vec<u32>> {
    match p.get("pages") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(a)) => a
            .iter()
            .map(|v| v.as_u64().filter(|n| (1..=500).contains(n)).map(|n| n as u32).ok_or_else(|| bad(cmd, "`pages` are page numbers from 1")))
            .collect(),
        Some(_) => Err(bad(cmd, "`pages` is a list of page numbers")),
    }
}

fn fetch(s: &mut Session, p: &Value) -> Result<Value> {
    let design = str_param(p, "design").map(str::trim).filter(|d| !d.is_empty()).ok_or_else(|| bad("canva.fetch", "missing `design`"))?;
    let kind = str_param(p, "as").and_then(As::parse).ok_or_else(|| bad("canva.fetch", "`as` is pictures or slides"))?;
    let mut pages = pages(p, "canva.fetch")?;
    if kind == As::Pictures && pages.is_empty() {
        pages.push(1);
    }
    let title = s.canva.designs().iter().find(|d| d.id == design).map(|d| d.title.clone()).unwrap_or_else(|| "Canva design".into());
    canva::start(s, Job::Fetch { design: design.to_string(), title, kind, pages, purpose: "insert" })
}

fn bring_back(s: &mut Session, p: &Value) -> Result<Value> {
    let uid = s.doc()?.uid;
    let (design, title) = match str_param(p, "design").map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => (d.to_string(), "Canva design".to_string()),
        None => match s.canva.opened(uid) {
            Some(d) => (d.id.clone(), d.title.clone()),
            None => {
                return Err(EngineError::Other(
                    "This presentation wasn't opened in Canva in this session. Choose the design in Insert from Canva.".into(),
                ));
            }
        },
    };
    canva::start(s, Job::Fetch { design, title, kind: As::Slides, pages: pages(p, "canva.bringBack")?, purpose: "bringBack" })
}

fn result_id(p: &Value, cmd: &str) -> Result<u64> {
    p.get("result").and_then(Value::as_u64).ok_or_else(|| bad(cmd, "missing `result` (from canva.fetch)"))
}

fn place(s: &mut Session, p: &Value) -> Result<Value> {
    let id = result_id(p, "canva.place")?;
    let mode = str_param(p, "mode").ok_or_else(|| bad("canva.place", "missing `mode` (picture, append or replace)"))?;
    let Some(ready) = s.canva.ready().iter().find(|r| r.id == id).cloned() else {
        return Err(EngineError::Other("That Canva design isn't waiting to be placed any more. Get it again.".into()));
    };
    let out = match (mode, ready.kind) {
        ("picture", As::Pictures) => {
            let mut ids = Vec::new();
            for (n, png) in ready.files.iter().enumerate() {
                let name = if ready.files.len() > 1 { format!("{} {}.png", ready.title, n + 1) } else { format!("{}.png", ready.title) };
                let v = s.execute("insert.picture", &json!({"data": crate::cmd::base64_encode(png), "name": name}))?;
                ids.push(v["id"].clone());
            }
            json!({"placed": true, "ids": ids})
        }
        ("append" | "replace", As::Slides) => {
            let file = ready.files.first().ok_or_else(|| EngineError::Other("Canva gave no slides.".into()))?;
            let before: Vec<u32> = s.doc()?.doc.slides.iter().map(|sl| sl.id.0).collect();
            let name = format!("{}.pptx", ready.title);
            let added = s.execute(
                "slide.reuse",
                &json!({"data": crate::cmd::base64_encode(file), "name": name, "keepFormatting": true, "at": before.len()}),
            )?;
            let mut v = json!({"placed": true, "slides": added["slides"].clone()});
            if mode == "replace" && !before.is_empty() && added["slides"].as_u64().unwrap_or(0) > 0 {
                s.execute("slide.delete", &json!({"ids": before}))?;
                v["removed"] = json!(before.len());
            }
            v
        }
        ("picture", As::Slides) | ("append" | "replace", As::Pictures) => {
            return Err(bad("canva.place", format!("this design was fetched as {}; get it again as the other kind", ready.kind.name())));
        }
        _ => return Err(bad("canva.place", "`mode` is picture, append or replace")),
    };
    s.canva.take_ready(id);
    Ok(out)
}

fn drop(s: &mut Session, p: &Value) -> Result<Value> {
    let id = result_id(p, "canva.drop")?;
    Ok(json!({"dropped": s.canva.take_ready(id).is_some()}))
}

fn tick(s: &mut Session, _p: &Value) -> Result<Value> {
    canva::tick(s)
}

#[cfg(test)]
mod tests;
