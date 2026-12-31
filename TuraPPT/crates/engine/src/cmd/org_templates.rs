//! File › New › Organisation: the organisation's template library on the TuraOffice server
//! (`crate::org_templates`), as commands, so the CLI and MCP can do what the New page does. None
//! is journaled or undoable: they talk to the server, and replaying one would download or publish
//! again. In the window and the browser the requests run in the background (`{started: true}`)
//! and `templates.org.tick` reports how they ended; elsewhere they finish first.

use serde_json::{Value, json};
use turappt_account::templates::Publish;

use super::{CommandSpec, always, bad, bool_or, cmd, has_doc, str_param};
use crate::org_templates::{self, Job};
use crate::{EngineError, Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(query "templates.org.list", "Organisation Templates", ["File", "New"], None,
            "{refresh?: bool (ask the server again; default only when nothing is loaded yet)} → {loaded, templates: [{id, name, client, category, description, fileName, kind: template|document, version, size, thumbnail: bool, cached: bool}], clients, canManage, offline (the list is the copy kept from the last visit: the server can't be reached or you're signed out), busy, error} (the TuraPPT templates your organisation shares with you, by client then name)",
            always, list),
        cmd!(query "templates.org.new", "New from Template", ["File", "New"], None,
            "{id (from templates.org.list)} → {document, slides, template, fromCache, missingFonts} (downloads the template, or uses the copy kept here when it hasn't changed or the server can't be reached, and starts a new untitled presentation from it: the template itself is never saved over)",
            always, new),
        cmd!(query "templates.org.publish", "Publish to Organisation Templates", ["File", "Export"], None,
            "{name, client?, category?, description?, people?: [email] (only them; default everyone in the organisation who may use TuraPPT), thumbnail?: bool (default true: a picture of the first slide, or of the first layout when there are no slides)} → {published, template: {id, name, client, version}} (template managers and superadmins: uploads the active presentation as a .potx template to the organisation's library)",
            has_doc, publish),
        cmd!(query "templates.org.tick", "Templates Tick", [], None,
            "{} → {events: [{kind: listed|opened|published|failed, …}], busy} (applies requests that finished in the background)",
            always, tick),
    ]
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    let refresh = bool_or(p, "refresh", false) || s.org_templates.library().is_none();
    if refresh && !s.org_templates.busy(Some("list")) {
        let out = org_templates::start(s, Job::List)?;
        if out.get("started").is_some() {
            let mut status = s.org_templates.status();
            status["started"] = json!(true);
            return Ok(status);
        }
        return Ok(out);
    }
    Ok(s.org_templates.status())
}

fn new(s: &mut Session, p: &Value) -> Result<Value> {
    let id = str_param(p, "id").filter(|i| !i.trim().is_empty()).ok_or_else(|| bad("templates.org.new", "missing `id`"))?;
    let job = org_templates::fetch_job(s, id.trim());
    org_templates::start(s, job)
}

/// The width of the thumbnail picture, in pixels.
const THUMBNAIL_WIDTH: f64 = 480.0;

/// A picture of the first slide, or of a slide on the first layout when there are none.
pub(crate) fn thumbnail_png(doc: &turappt_model::Presentation) -> Option<Vec<u8>> {
    let scale = THUMBNAIL_WIDTH / doc.slide_size.width.max(1.0);
    if !doc.slides.is_empty() {
        return Some(super::file::render_png(doc, 0, scale, false).0);
    }
    let mut copy = doc.clone();
    let layout = copy.masters.first().and_then(|m| m.layouts.first()).map(|l| l.id)?;
    let slide = turappt_model::defaults::new_slide(&mut copy, layout)?;
    copy.slides.push(std::sync::Arc::new(slide));
    Some(super::file::render_png(&copy, 0, scale, true).0)
}

fn text(p: &Value, key: &str) -> String {
    str_param(p, key).map(str::trim).unwrap_or_default().to_string()
}

fn publish(s: &mut Session, p: &Value) -> Result<Value> {
    let name = text(p, "name");
    if name.is_empty() {
        return Err(bad("templates.org.publish", "missing `name`"));
    }
    if s.org_templates.library().is_some_and(|l| !l.can_manage) {
        return Err(EngineError::Other("Only template managers and superadmins can publish templates.".into()));
    }
    let people: Vec<String> = match p.get("people") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(|e| e.trim().to_string()).filter(|e| !e.is_empty()).collect(),
        Some(_) => return Err(bad("templates.org.publish", "`people` is a list of emails")),
    };
    let doc = s.doc()?.doc.clone();
    let bytes = turappt_pptx::export_as(&doc, "potx").map_err(|e| EngineError::Other(e.to_string()))?;
    let thumbnail = if bool_or(p, "thumbnail", true) { thumbnail_png(&doc) } else { None };
    let meta = Publish {
        file_name: format!("{}.potx", crate::cmd::file::safe_file_stem(&name)),
        name,
        client: text(p, "client"),
        category: text(p, "category"),
        description: text(p, "description"),
        everyone: people.is_empty(),
        people,
    };
    org_templates::start(s, Job::Publish { meta: Box::new(meta), bytes, thumbnail })
}

fn tick(s: &mut Session, _p: &Value) -> Result<Value> {
    org_templates::tick(s)
}

#[cfg(test)]
mod tests;
