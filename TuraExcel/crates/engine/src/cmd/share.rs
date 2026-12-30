//! File › Share, File › Open › TuraOffice and File › Info › Version history: workbooks kept on
//! the TuraOffice server (`crate::cloud`), as commands, so the CLI and MCP can do what the panels
//! do. None of them is journaled or undoable: they talk to the server, and replaying one would
//! upload or save again. In the window and the browser the requests run in the background
//! (`{started: true}`) and `share.tick` reports how they ended; elsewhere they finish first.

use serde_json::{Value, json};
use turaexcel_account::docs::{DocRole, LinkScope};

use super::{CommandSpec, always, bad, bool_param, cmd, has_doc, str_param};
use crate::cloud;
use crate::{Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(query "share.status", "Share Status", ["File", "Share"], None,
            "{document?: uid (else the active workbook)} → {available, unavailableReason, busy: [request], error, errorOp, errorKind, server: {id, name, version, base, role: owner|editor|viewer, link, owner, updatedAt, updatedBy, lock, holdsLock, readOnly: {kind: viewer|editedBy|lockLost|oldVersion, message, name?, email?, version?}|null, problem: {kind: conflict|lockLost|offline|failed, message, needsCopy}|null, saving, sharing: {scope: people|org|anyone, role, expiresAt}, newer: {version, by}|null (a newer version someone saved while this one is read-only)}|null, people, anyoneLinks, versions, list} (what the TuraOffice server last said; never a token)",
            always, status),
        cmd!(query "share.upload", "Share", ["File", "Share"], None,
            "{name? (the name on the server; .xlsx is added; default: the title with .xlsx)} → {document: server} (uploads the active workbook as .xlsx to the TuraOffice server, takes its edit lock and makes it the workbook's file: Save goes to the server from now on; in the app it runs in the background)",
            can_upload, upload),
        cmd!(query "share.people", "People", ["File", "Share"], None,
            "{} → {people: [{user_id, name, email, role: owner|editor|viewer, via_link (opened the link rather than being added by name)}], anyoneLinks} (who the active server workbook is shared with, the owner first)",
            on_server, people),
        cmd!(query "share.add", "Share with", ["File", "Share"], None,
            "{email, role: viewer|editor} → {people} (owner only: shares the active server workbook with that TuraOffice account, or changes their role; fails with errorKind noAccount or noAppAccess)",
            on_server, add),
        cmd!(query "share.remove", "Stop Sharing", ["File", "Share"], None,
            "{userId (from share.people)} → {people} (owner only)",
            on_server, remove),
        cmd!(query "share.link", "Link Settings", ["File", "Share"], None,
            "{scope: people|org|anyone (who the link opens it for besides the people it is shared with: only them, everyone in the organisation, or also people without an account, view only, when the organisation allows it), role?: viewer|editor (default editor; what people who come through the link may do), expiresInDays?: 1-366 (default: no end)} → {sharing: {scope, role, expiresAt}} (owner only; fails with errorKind forbidden for anyone while the organisation doesn't allow it)",
            on_server, link),
        cmd!(query "share.stop", "Stop Sharing Everyone", ["File", "Share"], None,
            "{} → {people, anyoneLinks} (owner only: removes everyone it is shared with, the link opens it for nobody else and anyone else's edit lock ends)",
            on_server, stop),
        cmd!(query "share.openLink", "Open a Link", ["File", "Open"], None,
            "{link (https://…/d/<id>, …?doc=<id> or the id)} → as share.open (opens the workbook someone sent a link to; the server records that you came through the link, so it shows under Shared with me; fails with errorKind notFound when the link doesn't open it for you, or noAppAccess)",
            can_reach, open_link),
        cmd!(query "share.list", "TuraOffice Documents", ["File", "Open"], None,
            "{} → {owned: [document], shared: [document]} (My documents and Shared with me, newest first; a document is {id, name, version, size, owner: {name, email}, role, updated_at, updated_by, lock, link})",
            can_reach, list),
        cmd!(query "share.open", "Open from TuraOffice", ["File", "Open"], None,
            "{id, version? (an earlier version, opened read-only beside the others)} → {document: index, server} (downloads the workbook; an editor takes the edit lock; when someone else holds it, or for a viewer, it opens read-only)",
            can_reach, open),
        cmd!(query "share.reopen", "Open Again", ["File", "Share"], None,
            "{discard?: bool (throw away unsaved changes)} → as share.open (downloads the active server workbook's current version again and tries the edit lock: the read-only bar's Open again)",
            on_server, reopen),
        cmd!(query "share.save", "Save to TuraOffice", ["File", "Share"], None,
            "{document?: uid} → {saved, version} (uploads a new version with If-Match and the lock token; never overwrites a newer version: a conflict or a lost lock fails and asks for share.saveCopy or Save As to this computer; offline it keeps the changes and the next Save tries again; File › Save does this for a server workbook)",
            on_server, save),
        cmd!(query "share.saveCopy", "Save a Copy on the Server", ["File", "Share"], None,
            "{name? (default: the name with (copy))} → {document: server} (uploads the workbook as a new server document, which it becomes; the original's lock is released)",
            on_server, save_copy),
        cmd!(query "share.detach", "Stop Saving to TuraOffice", [], None,
            "{document?: uid} → {detached} (the workbook stops being a server workbook and its lock is released; Save As to this computer does this)",
            has_doc, detach),
        cmd!(query "share.versions", "Version History", ["File", "Info"], None,
            "{} → {versions: [{version, size, sha256, author: {name, email}, created_at}]} (the active server workbook's versions, newest first)",
            on_server, versions),
        cmd!(query "share.versions.open", "Open Version", ["File", "Info"], None,
            "{version} → as share.open (opens that version read-only beside the others)",
            on_server, open_version),
        cmd!(query "share.restore", "Restore Version", ["File", "Info"], None,
            "{version, discard?: bool (throw away unsaved changes)} → {restored, version} (editors: the server stores that version's contents as a new version, which the workbook then shows)",
            on_server, restore),
        cmd!(query "review.showChanges", "Show Changes", ["Review", "Changes"], None,
            "{refresh?: bool, sheet?: name, range?: \"A1:D20\"} → {versions: [{version, author: {name, email}, createdAt, first, changes: [{sheet, cell, old, new}], more, sheetsAdded, sheetsRemoved}]} ({versions: [], shared: false, note} for a workbook not on the server) (what each of the newest versions of the active server workbook changed, newest first, found by comparing each version with the one before it; a cell shows its formula or its value as shown; only cells on `sheet` and in `range` are listed. The versions are downloaded the first time and with `refresh`; in the app that runs in the background ({started: true}) and share.tick reports `changes` when it is done)",
            has_doc, show_changes),
        cmd!(query "share.release", "Release Edit Locks", [], None,
            "{wait?: bool (the desktop waits for the server)} → {released} (gives back every edit lock this session holds; the app does this when it quits)",
            always, release),
        cmd!(query "share.tick", "Documents Tick", [], None,
            "{} → {events: [{kind: saved|saveFailed|opened|uploaded|restored|shared|newer|lockLost|failed, document?: uid, message?, ...}]} (applies requests that finished in the background, renews edit locks every 30 seconds and gives up those that ran out; the app runs it while anything is pending)",
            always, tick),
    ]
}

fn can_reach(s: &Session) -> std::result::Result<(), String> {
    cloud::available(s)
}

fn can_upload(s: &Session) -> std::result::Result<(), String> {
    has_doc(s)?;
    cloud::available(s)
}

fn on_server(s: &Session) -> std::result::Result<(), String> {
    has_doc(s)?;
    match s.active() {
        Some(d) if s.cloud.doc(d.uid).is_some() => Ok(()),
        _ => Err("the workbook isn't on the TuraOffice server".into()),
    }
}

fn status(s: &mut Session, p: &Value) -> Result<Value> {
    let uid = cloud::target(s, p).ok();
    Ok(cloud::status(s, uid))
}

fn upload(s: &mut Session, p: &Value) -> Result<Value> {
    let uid = cloud::target(s, p)?;
    cloud::upload(s, uid, str_param(p, "name"), false)
}

fn save_copy(s: &mut Session, p: &Value) -> Result<Value> {
    let uid = cloud::target(s, p)?;
    cloud::upload(s, uid, str_param(p, "name"), true)
}

fn people(s: &mut Session, p: &Value) -> Result<Value> {
    let uid = cloud::target(s, p)?;
    cloud::people(s, uid, None)
}

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "share.add";
    let uid = cloud::target(s, p)?;
    let email = str_param(p, "email").map(str::trim).filter(|e| !e.is_empty()).ok_or_else(|| bad(ID, "`email` (text) is required"))?;
    turaexcel_account::check_email(email).map_err(|e| bad(ID, e.to_string()))?;
    let role = match str_param(p, "role").unwrap_or("viewer") {
        "viewer" => DocRole::Viewer,
        "editor" => DocRole::Editor,
        other => return Err(bad(ID, format!("`role` must be viewer or editor, not `{other}`"))),
    };
    cloud::people(s, uid, Some(Ok((email.to_string(), role))))
}

fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    let uid = cloud::target(s, p)?;
    let user = p.get("userId").and_then(Value::as_i64).ok_or_else(|| bad("share.remove", "`userId` (a number from share.people) is required"))?;
    cloud::people(s, uid, Some(Err(user)))
}

fn link(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "share.link";
    let uid = cloud::target(s, p)?;
    let scope = str_param(p, "scope").and_then(LinkScope::parse).ok_or_else(|| bad(ID, "`scope` must be people, org or anyone"))?;
    let role = match str_param(p, "role").unwrap_or("editor") {
        "viewer" => DocRole::Viewer,
        "editor" => DocRole::Editor,
        other => return Err(bad(ID, format!("`role` must be viewer or editor, not `{other}`"))),
    };
    let days = match p.get("expiresInDays") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_i64().filter(|d| (1..=cloud::MAX_LINK_DAYS).contains(d)).ok_or_else(|| bad(ID, "`expiresInDays` must be 1 to 366"))?),
    };
    cloud::set_link(s, uid, scope, role, days)
}

fn stop(s: &mut Session, p: &Value) -> Result<Value> {
    let uid = cloud::target(s, p)?;
    cloud::stop_sharing(s, uid)
}

fn open_link(s: &mut Session, p: &Value) -> Result<Value> {
    let link = str_param(p, "link").map(str::trim).filter(|l| !l.is_empty()).ok_or_else(|| bad("share.openLink", "`link` (text) is required"))?;
    cloud::open_link(s, link)
}

fn list(s: &mut Session, _: &Value) -> Result<Value> {
    cloud::list(s)
}

fn version_param(cmd: &str, p: &Value) -> Result<i64> {
    p.get("version").and_then(Value::as_i64).filter(|v| *v >= 1).ok_or_else(|| bad(cmd, "`version` (a number from 1) is required"))
}

fn open(s: &mut Session, p: &Value) -> Result<Value> {
    let id = str_param(p, "id").map(str::trim).filter(|i| !i.is_empty()).ok_or_else(|| bad("share.open", "`id` (text) is required"))?;
    let version = match p.get("version") {
        None | Some(Value::Null) => None,
        Some(_) => Some(version_param("share.open", p)?),
    };
    cloud::open(s, id, version)
}

fn reopen(s: &mut Session, p: &Value) -> Result<Value> {
    let uid = cloud::target(s, p)?;
    cloud::reopen(s, uid, bool_or(p, "discard", false))
}

fn save(s: &mut Session, p: &Value) -> Result<Value> {
    let uid = cloud::target(s, p)?;
    cloud::save(s, uid)
}

fn detach(s: &mut Session, p: &Value) -> Result<Value> {
    let uid = cloud::target(s, p)?;
    cloud::detach(s, uid)
}

fn versions(s: &mut Session, p: &Value) -> Result<Value> {
    let uid = cloud::target(s, p)?;
    cloud::versions(s, uid)
}

fn open_version(s: &mut Session, p: &Value) -> Result<Value> {
    let uid = cloud::target(s, p)?;
    let n = version_param("share.versions.open", p)?;
    cloud::open_version(s, uid, n)
}

fn restore(s: &mut Session, p: &Value) -> Result<Value> {
    let uid = cloud::target(s, p)?;
    let n = version_param("share.restore", p)?;
    cloud::restore(s, uid, n, bool_or(p, "discard", false))
}

fn show_changes(s: &mut Session, p: &Value) -> Result<Value> {
    let uid = cloud::target(s, p)?;
    let range = match str_param(p, "range") {
        Some(r) => Some(turaexcel_core::RangeRef::parse(r).ok_or_else(|| bad("review.showChanges", format!("'{r}' is not a range")))?),
        None => None,
    };
    // A workbook that isn't on the server has no versions: an empty list says why (the key tip
    // and the pane ask without checking first).
    let Some(id) = s.cloud.doc(uid).map(|d| d.document.id.clone()) else {
        return Ok(json!({"versions": [], "shared": false, "note": "this workbook isn't on the TuraOffice server: share it first"}));
    };
    if bool_or(p, "refresh", false) || s.cloud.changes(&id).is_none() {
        let started = cloud::fetch_changes(s, uid)?;
        if started.get("started").is_some() {
            return Ok(started);
        }
    }
    let list = s.cloud.changes(&id).unwrap_or_default();
    Ok(cloud::changes::json(list, str_param(p, "sheet"), range))
}

fn release(s: &mut Session, p: &Value) -> Result<Value> {
    cloud::release_all(s, bool_or(p, "wait", false))
}

fn tick(s: &mut Session, _: &Value) -> Result<Value> {
    cloud::tick(s)
}

/// A flag param, `default` when missing.
fn bool_or(p: &Value, key: &str, default: bool) -> bool {
    bool_param(p, key).unwrap_or(default)
}
