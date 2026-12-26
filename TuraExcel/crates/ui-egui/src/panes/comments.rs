//! The Comments pane: the active sheet's threaded comments with their replies. Each card links to
//! its cell and runs Reply, Resolve/Reopen and Delete; the signed-in person's own comment and
//! replies can be edited, and their replies deleted, as in Excel. Notes are not listed: they have
//! no conversation (Review › Notes shows them on the sheet).

use egui::{Color32, Ui, vec2};
use serde_json::json;

use crate::SheetApp;

/// What is being edited in a card: the thread (its uid), the reply (`None`: the comment) and the text.
type EditDraft = (u64, Option<usize>, String);

/// Initials for the round badge beside a name: the first letter of the first and the last word,
/// as the account server makes them.
pub(crate) fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let first = |w: Option<&&str>| w.and_then(|w| w.chars().find(|c| c.is_alphanumeric()));
    let mut out: String = first(words.first()).into_iter().flat_map(char::to_uppercase).collect();
    if words.len() > 1 {
        out.extend(first(words.last()).into_iter().flat_map(char::to_uppercase));
    }
    out
}

/// A round badge with `name`'s initials, painted (it is not a label of its own).
fn badge(ui: &mut Ui, name: &str, fill: Color32, text: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::hover());
    let p = ui.painter();
    p.circle_filled(rect.center(), 10.0, fill);
    p.text(rect.center(), egui::Align2::CENTER_CENTER, initials(name), egui::FontId::proportional(9.5), text);
}

/// Lists comments and replies, links each to its cell, and runs the reply, resolve, edit and
/// delete commands.
pub(super) fn comments(app: &mut SheetApp, ui: &mut Ui) {
    let Some(d) = app.session.active() else { return };
    let Some(sh) = d.wb.active() else { return };
    let sheet_key = (d.uid, sh.uid.get());
    let me = app.session.prefs.user_name.clone();
    let list: Vec<(String, turaexcel_engine::model::Comment)> =
        sh.comments.iter().filter(|(_, m)| m.threaded).map(|(c, m)| (c.a1(), m.clone())).collect();
    let lang = crate::i18n::current(ui.ctx());
    if list.is_empty() {
        ui.label(egui::RichText::new(lang.tr("No comments on this sheet yet. Select a cell and choose New Comment.")).italics());
    }
    let t = crate::theme::Tokens::get(ui.ctx());
    for (cell, c) in list {
        let uid = c.uid.get();
        let edit_key = egui::Id::unique(("comment_edit", sheet_key, &cell));
        let mut editing = ui.ctx().data(|m| m.get_temp::<EditDraft>(edit_key)).filter(|(thread, ..)| *thread == uid);
        let mut finish_edit = false;
        egui::Frame::NONE
            .fill(if c.resolved { t.window } else { t.menu_bg })
            .corner_radius(6.0)
            .inner_margin(8.0)
            .stroke(egui::Stroke::new(1.0, t.separator))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                // Earlier threads on the same cell (from a file), read-only above the current one.
                for thread in &c.other_threads {
                    header(app, ui, &cell, &thread.author, thread.resolved, None);
                    ui.label(&thread.text);
                    for (a, txt) in &thread.replies {
                        ui.label(egui::RichText::new(format!("↳ {a}: {txt}")).color(t.text));
                    }
                    ui.separator();
                }
                let own = c.author == me;
                let edit_root = header(app, ui, &cell, &c.author, c.resolved, own.then_some(lang.tr("Edit")));
                if edit_root {
                    editing = Some((uid, None, c.text.clone()));
                }
                match editing.as_mut().filter(|(_, reply, _)| reply.is_none()) {
                    Some((_, _, text)) => finish_edit |= edit_box(app, ui, &cell, None, text),
                    None => {
                        ui.label(&c.text);
                    }
                }
                for (i, (a, txt)) in c.replies.iter().enumerate() {
                    if let Some((_, _, text)) = editing.as_mut().filter(|(_, reply, _)| *reply == Some(i)) {
                        ui.label(egui::RichText::new(format!("↳ {a}:")).color(t.text));
                        finish_edit |= edit_box(app, ui, &cell, Some(i), text);
                        continue;
                    }
                    if a != &me {
                        ui.label(egui::RichText::new(format!("↳ {a}: {txt}")).color(t.text));
                        continue;
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(format!("↳ {a}: {txt}")).color(t.text));
                        if ui.small_button(lang.tr("Edit reply")).clicked() {
                            editing = Some((uid, Some(i), txt.clone()));
                        }
                        if ui.small_button(lang.tr("Delete reply")).clicked() {
                            app.run_or_alert("review.deleteReply", json!({"cell": cell, "reply": i + 1}));
                            finish_edit = true;
                        }
                    });
                }
                reply_row(app, ui, sheet_key, &cell, &c);
            });
        ui.ctx().data_mut(|m| match editing.filter(|_| !finish_edit) {
            Some(draft) => {
                m.insert_temp(edit_key, draft);
            }
            None => {
                m.remove::<EditDraft>(edit_key);
            }
        });
        ui.add_space(6.0);
    }
}

/// A thread's first line: its cell (a link), the author's badge and name, Resolved, and `edit`
/// when given. Whether `edit` was clicked.
fn header(app: &mut SheetApp, ui: &mut Ui, cell: &str, author: &str, resolved: bool, edit: Option<&str>) -> bool {
    let t = crate::theme::Tokens::get(ui.ctx());
    let mut clicked = false;
    ui.horizontal_wrapped(|ui| {
        if ui.link(egui::RichText::new(cell).strong()).clicked() {
            let _ = app.run("selection.set", json!({"cell": cell}));
            app.grid.ensure_visible = true;
        }
        badge(ui, author, t.accent, t.window);
        ui.label(egui::RichText::new(author).color(t.text_dim));
        if resolved {
            ui.label(egui::RichText::new(crate::i18n::current(ui.ctx()).tr("Resolved")).small().color(t.accent));
        }
        if let Some(label) = edit {
            clicked = ui.small_button(label).clicked();
        }
    });
    clicked
}

/// The text being edited with Save and Cancel; whether the edit is over.
fn edit_box(app: &mut SheetApp, ui: &mut Ui, cell: &str, reply: Option<usize>, text: &mut String) -> bool {
    let lang = crate::i18n::current(ui.ctx());
    ui.add(egui::TextEdit::multiline(text).desired_rows(2).desired_width(ui.available_width()));
    let mut done = false;
    ui.horizontal(|ui| {
        if ui.small_button(lang.tr("Save")).clicked() {
            let mut params = json!({"cell": cell, "text": text.as_str()});
            if let Some(i) = reply {
                params["reply"] = json!(i + 1);
            }
            done = app.run("review.editComment", params).map_err(|e| app.alert(e)).is_ok();
        }
        if ui.small_button(lang.tr("Cancel")).clicked() {
            done = true;
        }
    });
    done
}

/// Delete, Resolve/Reopen, Send and the reply field. Enter in the field and Send each send the
/// draft once, and the draft is cleared as it goes, so one reply never arrives twice.
fn reply_row(app: &mut SheetApp, ui: &mut Ui, sheet_key: (u64, u64), cell: &str, c: &turaexcel_engine::model::Comment) {
    let lang = crate::i18n::current(ui.ctx());
    let key = egui::Id::unique(("comment_reply", sheet_key, cell));
    let uid = c.uid.get();
    let mut draft =
        ui.ctx().data(|m| m.get_temp::<(u64, String)>(key)).filter(|(thread, _)| *thread == uid).map(|(_, text)| text).unwrap_or_default();
    // Buttons first, right to left, so the reply field gets exactly the width they leave:
    // a field sized by a guess wider than the row pushes the resizable pane wider every frame.
    ui.horizontal(|ui| {
        // Promoting a thread changes the number of widgets above this row. Keep
        // focus on the same controls when the card stays at the same cell.
        let id = ui.make_persistent_id(("thread-controls", sheet_key, cell));
        let row = egui::UiBuilder::new().scope_id(id).layout(egui::Layout::right_to_left(egui::Align::Center));
        ui.scope_builder(row, |ui| {
            let delete = ui.small_button(lang.tr("Delete")).clicked();
            if ui.small_button(lang.tr(if c.resolved { "Reopen" } else { "Resolve" })).clicked() {
                app.run_or_alert("review.resolveComment", json!({"cell": cell, "resolved": !c.resolved}));
            }
            let send = ui.small_button(lang.tr("Send")).clicked();
            let r = ui.add(egui::TextEdit::singleline(&mut draft).hint_text(lang.tr("Reply…")).desired_width(ui.available_width()));
            let entered = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if delete {
                match app.run("review.deleteComment", json!({"cell": cell, "primaryOnly": true})) {
                    // An earlier thread may now be primary at the same cell.
                    Ok(_) => draft.clear(),
                    Err(error) => app.alert(error),
                }
            } else if (entered || send) && !draft.trim().is_empty() {
                app.run_or_alert("review.replyComment", json!({"cell": cell, "text": draft}));
                draft.clear();
            }
        });
    });
    ui.ctx().data_mut(|m| {
        if draft.is_empty() {
            m.remove::<(u64, String)>(key);
        } else {
            m.insert_temp(key, (uid, draft));
        }
    });
}
