//! File › Share, File › Open › TuraOffice and File › Info › Version history: documents on the
//! TuraOffice server. The work is [`crate::server_docs`]'s. In the window each request runs in the
//! background and the command answers at once (`busy` names it); elsewhere it finishes first and
//! the command answers with what it found, or fails with the server's reason.

use serde_json::Value;
use turaword_account::documents::{LinkScope, Role};

use crate::server_docs;
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// The params doc of a command that answers with the status.
macro_rules! status {
    ($rest:literal) => {
        concat!($rest, " → ", r#"{"available", "onServer", "id", "name", "version", "role": "owner"|"editor"|"viewer", "link", "sharing": null | {"scope": "people"|"org"|"anyone", "role": "viewer"|"editor", "expiresAt"}, "anyoneLinks" (the organisation allows "anyone" links), "newer": null | {"version", "by"} (someone saved a newer version: Open again shows it), "editing" (holds the edit lock), "saving", "readOnly": null | {"reason": "viewer"|"editedBy"|"lockLost"|"oldVersion", "message", "name"?, "version"?}, "problem": null | "conflict"|"lockLost"|"offline", "dirty", "people": null | [{"userId", "name", "email", "role", "viaLink"}], "versions": null | [{"version", "size", "author": {"name", "email"}, "createdAt"}], "busy": [request], "error", "notice"}"#)
    };
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("file.serverStatus", "Server Document Status", "File › Share", |s, _| Ok(server_docs::status(s))).params(status!("{}")).pure(),
        CommandSpec::new("file.shareToServer", "Save to TuraOffice", "File › Share", |s, v| server_docs::share_to_server(s, p::str(v, "name")))
            .params(status!(r#"{"name"?: file name on the server (default the document's name; .docx is added)} — uploads the document unless it is on the server already; Save then saves there"#))
            .pure(),
        CommandSpec::new("file.saveCopyToServer", "Save a Copy on the Server", "File › Share", |s, v| server_docs::upload(s, p::str(v, "name")))
            .params(status!(r#"{"name"?: file name (default the document's name)} — a new server document with this document's content, which this document then saves to (after a conflict or a lost lock)"#))
            .pure(),
        CommandSpec::new("file.serverDocuments", "TuraOffice Documents", "File › Open", |s, _| server_docs::list(s))
            .params(r#"{} → {"owned": [document] | null (not fetched yet), "shared": [document] | null, "busy", "error"}; a document is {"id", "name", "version", "size", "role", "owner": {"name", "email"}, "updatedAt", "updatedBy", "editing": null | {"name", "email", "mine"}, "link"}"#)
            .pure(),
        CommandSpec::new("file.openFromServer", "Open from TuraOffice", "File › Open", open)
            .params(status!(r#"{"id": server document id, "version"?: n (that version, read-only, beside the open documents)} — an editor takes the edit lock; someone else's lock or a viewer's role opens it read-only"#))
            .pure(),
        CommandSpec::new("file.reopenFromServer", "Open Again", "File › Share", |s, _| server_docs::reopen(s))
            .params(status!("{} — downloads the current version into this read-only server document and tries the edit lock again"))
            .pure(),
        CommandSpec::new("file.sharePeople", "People with Access", "File › Share", |s, _| server_docs::people(s)).params(status!("{}")).pure(),
        CommandSpec::new("file.shareAdd", "Share with Someone", "File › Share", share_add)
            .params(status!(r#"{"email": a TuraOffice account's email, "role": "viewer"|"editor"} — the owner only; giving someone already listed another role changes it"#))
            .pure(),
        CommandSpec::new("file.shareRemove", "Stop Sharing", "File › Share", share_remove).params(status!(r#"{"userId": n (from people)} — the owner only"#)).pure(),
        CommandSpec::new("file.shareLink", "Link Settings", "File › Share", share_link)
            .params(status!(r#"{"scope": "people" (only people added by name) | "org" (everyone in the organisation with the link) | "anyone" (also without signing in, view only; when the organisation allows it), "role"?: "viewer"|"editor" (default "editor"), "expiresInDays"?: n (default: no end)} — the owner only"#))
            .pure(),
        CommandSpec::new("file.shareStop", "Stop Sharing with Everyone", "File › Share", |s, _| server_docs::stop_sharing(s))
            .params(status!("{} — the owner only: everyone else loses access and the link gives nothing"))
            .pure(),
        CommandSpec::new("file.openLink", "Open a Link", "File › Open", |s, v| server_docs::open_link(s, p::req_str(v, "link")?))
            .params(status!(r#"{"link": a TuraOffice document link (https://…/d/…) or id} — opens it here when the link or a share lets this account open it"#))
            .pure(),
        CommandSpec::new("file.serverVersions", "Version History", "File › Info", |s, _| server_docs::versions(s)).params(status!("{}")).pure(),
        CommandSpec::new("file.openServerVersion", "Open Version", "File › Info › Version History", |s, v| {
            server_docs::open_version(s, p::u64(v, "version").ok_or_else(|| CmdError::Params("`version` (a version number) is required".into()))?)
        })
        .params(status!(r#"{"version": n} — opens that version read-only beside the document"#))
        .pure(),
        CommandSpec::new("file.restoreServerVersion", "Restore Version", "File › Info › Version History", |s, v| {
            server_docs::restore(s, p::u64(v, "version").ok_or_else(|| CmdError::Params("`version` (a version number) is required".into()))?)
        })
        .params(status!(r#"{"version": n} — owners and editors: a new version with that version's content, shown here"#))
        .pure(),
    ]
}

fn open(s: &mut Session, v: &Value) -> CmdResult {
    let id = p::req_str(v, "id")?.trim();
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(CmdError::Params("`id` must be a server document's id".into()));
    }
    server_docs::open(s, id, p::u64(v, "version"))
}

fn share_add(s: &mut Session, v: &Value) -> CmdResult {
    let email = p::req_str(v, "email")?;
    let role = match p::str(v, "role").unwrap_or("viewer") {
        "viewer" => Role::Viewer,
        "editor" => Role::Editor,
        _ => return Err(CmdError::Params("`role` is \"viewer\" or \"editor\"".into())),
    };
    server_docs::share_with(s, email, role)
}

fn share_remove(s: &mut Session, v: &Value) -> CmdResult {
    let id = v.get("userId").and_then(Value::as_i64).ok_or_else(|| CmdError::Params("`userId` (from file.sharePeople) is required".into()))?;
    server_docs::unshare(s, id)
}

fn share_link(s: &mut Session, v: &Value) -> CmdResult {
    let scope = LinkScope::parse(p::req_str(v, "scope")?).ok_or_else(|| CmdError::Params("`scope` is \"people\", \"org\" or \"anyone\"".into()))?;
    let role = match p::str(v, "role").unwrap_or("editor") {
        "viewer" => Role::Viewer,
        "editor" => Role::Editor,
        _ => return Err(CmdError::Params("`role` is \"viewer\" or \"editor\"".into())),
    };
    let days = match v.get("expiresInDays") {
        None | Some(Value::Null) => None,
        Some(d) => Some(d.as_u64().filter(|d| (1..=366).contains(d)).ok_or_else(|| CmdError::Params("`expiresInDays` is 1 to 366".into()))?),
    };
    server_docs::set_link(s, scope, role, days)
}
