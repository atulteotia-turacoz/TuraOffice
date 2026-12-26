use super::{
    Cell, Comment, EngineError, Hyperlink, Json, ObjectLink, PROTECTED, RangeRef, Result, Session, Workbook, bad, bool_param, cell_param_on, edit,
    json, ok, split_sheet, str_param, target_ranges, target_sheet,
};

#[cfg(test)]
pub(super) fn compiled() -> bool {
    true
}

// ---------------------------------------------------------------- links & comments

pub(super) fn insert_link(s: &mut Session, p: &Json) -> Result<Json> {
    if p.get("kind").is_some() || p.get("id").is_some() {
        return object_link(s, p);
    }
    let sheet = target_sheet(s, p)?;
    let at = cell_param_on(s, p, "cell", sheet)?.unwrap_or(s.doc()?.selection.active);
    if bool_param(p, "remove").unwrap_or(false) {
        return edit(s, |cx| {
            cx.sheet_mut(sheet)?.hyperlinks.remove(&at);
            Ok(Json::Null)
        });
    }
    let Some(target) = str_param(p, "target").map(str::to_string) else {
        s.ui_requests.push(crate::UiRequest::Dialog("insertLink".into(), json!({})));
        return ok();
    };
    let text = str_param(p, "text").map(str::to_string);
    let tooltip = str_param(p, "tooltip").map(str::to_string);
    let external = links_outside(&s.doc()?.wb, sheet, &target);
    edit(s, |cx| {
        let base = cx.wb.sheet(sheet).map(|sh| sh.style_id(at)).unwrap_or_default();
        let link_style = crate::links::hyperlink_style(&mut cx.wb, base);
        let sh = cx.sheet_mut(sheet)?;
        if let Some(t) = text.clone().or_else(|| {
            (sh.spill_anchor(at).is_none() && sh.value(at).is_empty() && sh.cell(at).is_none_or(|cell| !cell.has_content())).then(|| target.clone())
        }) {
            sh.set_cell(at, Cell::styled(turaexcel_core::Value::text(t.as_str()), link_style));
        } else {
            sh.set_style(at, link_style);
        }
        sh.hyperlinks.insert(at, Hyperlink { target: target.clone(), tooltip: tooltip.clone(), external, auto_pasted: false });
        cx.touch(sheet, at);
        Ok(Json::Null)
    })
}

/// Puts a hyperlink on a picture or shape, or with `remove` takes it away. A click on the object
/// then follows it, as in Excel; the link is saved in the drawing.
fn object_link(s: &mut Session, p: &Json) -> Result<Json> {
    const CMD: &str = "insert.link";
    let (sheet, o) = super::objects::object_param(s, p, CMD)?;
    let link = if bool_param(p, "remove").unwrap_or(false) {
        None
    } else {
        let Some(target) = str_param(p, "target").map(str::trim).filter(|t| !t.is_empty()) else {
            return Err(bad(CMD, "missing `target`"));
        };
        let external = links_outside(&s.doc()?.wb, sheet, target);
        // A place in this workbook is saved as `#Sheet!A1`, as Excel writes it in a drawing.
        let target = if external || target.starts_with('#') { target.to_string() } else { format!("#{target}") };
        let tooltip = str_param(p, "tooltip").filter(|t| !t.is_empty()).map(str::to_string);
        Some(ObjectLink { target, external, tooltip })
    };
    edit(s, |cx| {
        let slot = cx.sheet_mut(sheet)?.object_link_mut(o).ok_or_else(|| bad(CMD, "only a picture or shape can carry a link"))?;
        *slot = link.clone();
        Ok(json!({"object": o, "link": link.as_ref().map(|l| l.target.clone())}))
    })
}

/// Follows a link: a reference selects it; anything else is refused ([`crate::links::classify`]).
/// An `http`/`https`/`mailto` address is refused too unless the host set
/// [`crate::links::LinkPolicy::Allow`]: every caller of a command may be a script or an agent, so
/// the user opens such links by clicking and confirming, and the UI then calls
/// [`Session::open_confirmed_link`] (#2181). Opens no dialog.
pub(super) fn open_link(s: &mut Session, p: &Json) -> Result<Json> {
    let target = match str_param(p, "url").or_else(|| str_param(p, "target")) {
        Some(t) => t.to_string(),
        None => {
            let sheet = target_sheet(s, p)?;
            let at = cell_param_on(s, p, "cell", sheet)?.unwrap_or(s.doc()?.selection.active);
            let Some(h) = crate::links::cell_link(&s.doc()?.wb, sheet, at) else {
                return Err(EngineError::Other("There's no hyperlink in this cell.".into()));
            };
            h.target
        }
    };
    match crate::links::classify(&target) {
        crate::links::LinkKind::Internal(r) => crate::cmd::edit::go_to(s, &json!({"reference": r.trim_start_matches('#')})),
        crate::links::LinkKind::External(u) => {
            if s.link_policy != crate::links::LinkPolicy::Allow {
                return Err(EngineError::Other(crate::links::NEEDS_CONFIRMATION.into()));
            }
            s.ui_requests.push(crate::UiRequest::OpenUrl(u.clone()));
            Ok(json!({"opened": u}))
        }
        crate::links::LinkKind::Refused(why) => Err(EngineError::Other(why)),
    }
}

/// Sorts a link target as the two pages of Excel's Insert Hyperlink dialog do: "Place in This
/// Document" is a sheet reference, a defined name or `#…`; anything else ("Existing File or Web
/// Page") is outside the workbook and saved as a relationship.
fn links_outside(wb: &Workbook, sheet: usize, target: &str) -> bool {
    let t = target.trim();
    if t.starts_with('#') || wb.name(t, sheet).is_some() || wb.table(t).is_some() {
        return false;
    }
    let (on, body) = split_sheet(t);
    // Sheet names can't hold `: \ / ? * [ ]`, so `https://…!A1` or `C:\…!A1` is no sheet reference,
    // and `Book.xlsx#Sheet1!A1` is a place in another file unless a sheet has that name.
    let on_sheet = on.is_none_or(|name| {
        wb.sheets.iter().any(|s| s.name.eq_ignore_ascii_case(&name))
            || (!name.is_empty() && !name.contains([':', '\\', '/', '?', '*', '[', ']', '#']))
    });
    !(on_sheet && RangeRef::parse(body).is_some())
}

/// Sheet protection locks drawing objects, notes and comments included (there is no
/// `edit_objects` allowance on `SheetProtection` yet).
pub(in crate::cmd) fn check_notes_unlocked(s: &Session, sheet: usize) -> Result<()> {
    if s.doc()?.wb.sheet(sheet).is_some_and(|sh| sh.is_protected()) {
        return Err(EngineError::Other(PROTECTED.into()));
    }
    Ok(())
}

pub(super) fn comment(s: &mut Session, p: &Json, threaded: bool) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let at = cell_param_on(s, p, "cell", sheet)?.unwrap_or(s.doc()?.selection.active);
    let text = str_param(p, "text").unwrap_or("").to_string();
    let named = str_param(p, "author").map(str::to_string);
    let author = named.clone().unwrap_or_else(|| s.prefs.user_name.clone());
    check_notes_unlocked(s, sheet)?;
    edit(s, |cx| {
        let comments = &mut cx.sheet_mut(sheet)?.comments;
        // Writing a note on a cell that has one edits it, as Excel's Edit Note does: the box, the
        // replies, the dates and who wrote it stay. A note replaces a comment and vice versa.
        if let Some(c) = comments.get_mut(&at).filter(|c| c.threaded == threaded) {
            // Someone else's thread is answered, never rewritten under their name: New Comment on
            // a cell with a comment continues its conversation, as in Excel.
            if threaded && named.is_none() && c.author != author {
                c.replies.push((author.clone(), text.clone()));
                return Ok(json!({"cell": at.a1(), "reply": c.replies.len()}));
            }
            if c.text != text || named.as_ref().is_some_and(|author| author != &c.author) {
                c.preserved_note_text = None;
            }
            c.text = text.clone();
            if let Some(author) = named.clone() {
                c.author = author;
            }
            return Ok(json!({"cell": at.a1()}));
        }
        comments.insert(
            at,
            Comment {
                uid: Default::default(),
                author: author.clone(),
                text: text.clone(),
                replies: vec![],
                other_threads: vec![],
                threaded,
                resolved: false,
                visible: false,
                dates: vec![],
                note_box: None,
                preserved_note_text: None,
            },
        );
        Ok(json!({"cell": at.a1()}))
    })
}

/// A note has no replies in Excel (one written into a note is folded into its text when the
/// workbook is saved), so the Comments pane never offers one; `review.replyComment` still takes it.
const NOTE_HAS_NO_REPLIES: &str = "A note has no replies. Convert it to a comment first (Review › Notes › Convert to Comments).";

/// The threaded comment at `at`, or why there is none.
fn thread_at(sheet: &mut turaexcel_model::Sheet, at: turaexcel_core::CellRef) -> Result<&mut Comment> {
    match sheet.comments.get_mut(&at) {
        Some(c) if c.threaded => Ok(c),
        Some(_) => Err(EngineError::Other(NOTE_HAS_NO_REPLIES.into())),
        None => Err(EngineError::Other("There's no comment in this cell.".into())),
    }
}

/// Adds a reply to the cell's thread, signed with the comment author (`account.author`).
pub(super) fn reply_comment(s: &mut Session, p: &Json) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let at = cell_param_on(s, p, "cell", sheet)?.unwrap_or(s.doc()?.selection.active);
    let text = str_param(p, "text").unwrap_or("").to_string();
    let author = str_param(p, "author").map(str::to_string).unwrap_or_else(|| s.prefs.user_name.clone());
    check_notes_unlocked(s, sheet)?;
    edit(s, |cx| {
        let c = cx.sheet_mut(sheet)?.comments.get_mut(&at).ok_or_else(|| EngineError::Other("There's no comment in this cell.".into()))?;
        c.replies.push((author.clone(), text.clone()));
        c.preserved_note_text = None;
        Ok(json!({"cell": at.a1(), "reply": c.replies.len()}))
    })
}

/// The 1-based `reply` parameter, checked against the thread's replies; `None` for the comment
/// itself.
fn reply_index(cmd: &str, p: &Json, replies: usize) -> Result<Option<usize>> {
    match p.get("reply") {
        None | Some(Json::Null) => Ok(None),
        Some(v) => match v.as_u64().and_then(|n| usize::try_from(n).ok()) {
            Some(n @ 1..) if n <= replies => Ok(Some(n - 1)),
            _ => Err(bad(cmd, format!("`reply` must be a reply's number, 1 to {replies}"))),
        },
    }
}

/// Changes the text of the cell's comment or note, or of one reply (`reply`, 1-based). Who wrote
/// it and when stay.
pub(in crate::cmd) fn edit_comment(s: &mut Session, p: &Json) -> Result<Json> {
    const CMD: &str = "review.editComment";
    let sheet = target_sheet(s, p)?;
    let at = cell_param_on(s, p, "cell", sheet)?.unwrap_or(s.doc()?.selection.active);
    let Some(text) = str_param(p, "text").map(str::to_string) else {
        return Err(bad(CMD, "`text` is required"));
    };
    check_notes_unlocked(s, sheet)?;
    edit(s, |cx| {
        let c = cx.sheet_mut(sheet)?.comments.get_mut(&at).ok_or_else(|| EngineError::Other("There's no comment in this cell.".into()))?;
        let reply = reply_index(CMD, p, c.replies.len())?;
        if reply.is_some() && text.trim().is_empty() {
            return Err(bad(CMD, "a reply can't be empty; delete it instead"));
        }
        match reply.and_then(|i| c.replies.get_mut(i)) {
            Some((_, t)) => *t = text.clone(),
            None => c.text = text.clone(),
        }
        c.preserved_note_text = None;
        Ok(json!({"cell": at.a1()}))
    })
}

/// Deletes one reply (`reply`, 1-based) of the cell's thread; the comment and the other replies stay.
pub(in crate::cmd) fn delete_reply(s: &mut Session, p: &Json) -> Result<Json> {
    const CMD: &str = "review.deleteReply";
    let sheet = target_sheet(s, p)?;
    let at = cell_param_on(s, p, "cell", sheet)?.unwrap_or(s.doc()?.selection.active);
    check_notes_unlocked(s, sheet)?;
    edit(s, |cx| {
        let c = thread_at(cx.sheet_mut(sheet)?, at)?;
        let Some(i) = reply_index(CMD, p, c.replies.len())? else {
            return Err(bad(CMD, "`reply` (the reply's number, from 1) is required"));
        };
        c.replies.remove(i);
        // `dates[0]` is the comment's, `dates[i + 1]` reply i's.
        if c.dates.len() > i + 1 {
            c.dates.remove(i + 1);
        }
        Ok(json!({"cell": at.a1(), "replies": c.replies.len()}))
    })
}

pub(super) fn resolve_comment(s: &mut Session, p: &Json) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let at = cell_param_on(s, p, "cell", sheet)?.unwrap_or(s.doc()?.selection.active);
    let v = bool_param(p, "resolved").unwrap_or(true);
    check_notes_unlocked(s, sheet)?;
    edit(s, |cx| {
        if let Some(c) = cx.sheet_mut(sheet)?.comments.get_mut(&at) {
            c.resolved = v;
        }
        Ok(Json::Null)
    })
}

pub(super) fn delete_comment(s: &mut Session, p: &Json) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let primary_only = match p.get("primaryOnly") {
        None | Some(Json::Null) => false,
        Some(Json::Bool(value)) => *value,
        _ => return Err(crate::cmd::bad("primaryOnly", "expected a boolean")),
    };
    if primary_only {
        let at = cell_param_on(s, p, "cell", sheet)?.ok_or_else(|| crate::cmd::bad("cell", "a comment cell is required"))?;
        check_notes_unlocked(s, sheet)?;
        return edit(s, |cx| {
            let comments = &mut cx.sheet_mut(sheet)?.comments;
            if let Some(comment) = comments.get_mut(&at)
                && let Some(previous) = comment.other_threads.pop()
            {
                // The last imported root is primary. Promote its predecessor in the same order.
                comment.uid = previous.uid;
                comment.author = previous.author;
                comment.text = previous.text;
                comment.replies = previous.replies;
                comment.resolved = previous.resolved;
                comment.dates = previous.dates;
            } else {
                comments.remove(&at);
            }
            Ok(Json::Null)
        });
    }
    let ranges = target_ranges(s, p)?;
    check_notes_unlocked(s, sheet)?;
    edit(s, |cx| {
        cx.sheet_mut(sheet)?.comments.retain(|cell, _| !ranges.iter().any(|range| range.contains(*cell)));
        Ok(Json::Null)
    })
}

pub(super) fn show_note(s: &mut Session, p: &Json) -> Result<Json> {
    let sheet = target_sheet(s, p)?;
    let at = cell_param_on(s, p, "cell", sheet)?.unwrap_or(s.doc()?.selection.active);
    check_notes_unlocked(s, sheet)?;
    edit(s, |cx| {
        if let Some(c) = cx.sheet_mut(sheet)?.comments.get_mut(&at) {
            c.visible = !c.visible;
        }
        Ok(Json::Null)
    })
}
