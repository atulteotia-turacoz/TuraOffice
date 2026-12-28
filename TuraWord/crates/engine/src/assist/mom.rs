//! Meeting minutes: a template (title, date, attendees, agenda, discussion, decisions, a table of action
//! items with owner and due date, next meeting) filled from a model's reply, or with the transcript under
//! Discussion when no model is used.
//!
//! The model is asked ([`INSTRUCTION`]) for a plain layout of labelled sections; [`parse`] reads it
//! forgivingly: labels in any case, with or without `#`, `**` or a colon, items with `-`, `*`, `•` or
//! numbers, action items as `action | owner | due` lines or a Markdown table. A reply in which no section
//! is found isn't forced into the template: it goes in as the minutes' text.

use std::sync::Arc;

use serde_json::{Value, json};
use turaword_doc::props::{CharProps, NumRef};
use turaword_doc::table::{Cell, Table};
use turaword_doc::{Block, Document, ListKind, Paragraph, para_block};

use crate::{CmdError, CmdResult, Session, p};

/// What the model is asked to reply with.
pub const INSTRUCTION: &str = "Write minutes of this meeting from the transcript. Reply in plain text, \
exactly in this layout, with each label on its own line and nothing before TITLE:\n\
TITLE: <short title>\nDATE: <date if mentioned, else leave empty>\nATTENDEES:\n- <name>\nAGENDA:\n- <item>\n\
DISCUSSION:\n- <point>\nDECISIONS:\n- <decision>\nACTION ITEMS:\n- <action> | <owner> | <due date>\n\
NEXT MEETING: <date and time if mentioned>\nUse only facts from the transcript; write \"Not stated\" for an \
unknown owner or due date. Do not use Markdown.";

/// The longest transcript taken, bytes.
const MAX_TRANSCRIPT: usize = 1 << 20;
/// The most items kept in one section.
const MAX_ITEMS: usize = 500;

/// One action item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Action {
    pub action: String,
    pub owner: String,
    pub due: String,
}

/// Minutes, as parsed or as the template.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Minutes {
    pub title: String,
    pub date: String,
    pub attendees: Vec<String>,
    pub agenda: Vec<String>,
    pub discussion: Vec<String>,
    pub decisions: Vec<String>,
    pub actions: Vec<Action>,
    pub next_meeting: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Section {
    Title,
    Date,
    Attendees,
    Agenda,
    Discussion,
    Decisions,
    Actions,
    Next,
}

/// The section a line's label names, and what follows the label on that line.
fn label(line: &str) -> Option<(Section, &str)> {
    let t = line.trim().trim_start_matches('#').trim().trim_start_matches("**").trim_start_matches("__");
    let (head, rest) = match t.find(':') {
        Some(i) => (&t[..i], &t[i + 1..]),
        None => (t, ""),
    };
    let head = head.trim().trim_end_matches("**").trim_end_matches("__").trim();
    let rest = rest.trim().trim_start_matches("**").trim_start_matches("__").trim();
    // A label without a colon must be the whole line.
    if !t.contains(':') && head.len() > 30 {
        return None;
    }
    let lower = head.to_lowercase();
    let section = match lower.as_str() {
        "title" | "meeting title" | "subject" => Section::Title,
        "date" | "meeting date" | "date and time" => Section::Date,
        "attendees" | "participants" | "present" | "attendance" => Section::Attendees,
        "agenda" | "agenda items" => Section::Agenda,
        "discussion" | "discussion points" | "summary" | "key points" | "notes" => Section::Discussion,
        "decisions" | "decisions made" | "key decisions" => Section::Decisions,
        "action items" | "actions" | "action points" | "next steps" | "tasks" => Section::Actions,
        "next meeting" | "next meeting date" => Section::Next,
        _ => return None,
    };
    Some((section, rest))
}

/// A list item without its bullet or number.
fn item(line: &str) -> String {
    let t = line.trim();
    let t = t.trim_start_matches(['-', '*', '•', '–', '·']).trim_start();
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    let t = if digits > 0 && t[digits..].starts_with(['.', ')']) { t[digits + 1..].trim_start() } else { t };
    t.replace("**", "").trim().to_string()
}

fn empty_mark(s: &str) -> bool {
    let l = s.trim().to_lowercase();
    l.is_empty() || matches!(l.as_str(), "none" | "n/a" | "-" | "none stated" | "not stated" | "<date if mentioned, else leave empty>")
}

/// An action item line: `action | owner | due`, a Markdown table row, or `action (owner, due)`.
fn action(line: &str) -> Option<Action> {
    let t = item(line);
    let t = t.trim().trim_matches('|').trim();
    if t.is_empty() || t.chars().all(|c| matches!(c, '-' | ':' | '|' | ' ')) {
        return None;
    }
    let parts: Vec<String> = t.split('|').map(|x| x.trim().to_string()).collect();
    let lower = t.to_lowercase();
    if lower.starts_with("action") && (lower.contains("owner") || lower.contains("responsible")) {
        // A table's header row.
        return None;
    }
    let mut a = Action {
        action: parts.first().cloned().unwrap_or_default(),
        owner: parts.get(1).cloned().unwrap_or_default(),
        due: parts.get(2).cloned().unwrap_or_default(),
    };
    if parts.len() == 1 {
        for (key, slot) in [("owner:", 1), ("due:", 2)] {
            if let Some(i) = lower.find(key) {
                let value = t[i + key.len()..].split([',', ';', ')']).next().unwrap_or("").trim().to_string();
                if slot == 1 {
                    a.owner = value
                } else {
                    a.due = value
                }
                a.action = t[..lower.find(['(', ';']).unwrap_or(lower.find(key).unwrap_or(t.len()))]
                    .trim()
                    .trim_end_matches([',', '—', '-'])
                    .trim()
                    .to_string();
            }
        }
    }
    (!a.action.is_empty()).then_some(a)
}

/// Reads a model's reply; `None` when it has none of the sections.
pub fn parse(reply: &str) -> Option<Minutes> {
    let mut m = Minutes::default();
    let mut section: Option<Section> = None;
    let mut found = 0;
    for line in reply.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if let Some((sec, rest)) = label(line) {
            section = Some(sec);
            found += 1;
            if !rest.is_empty() {
                take(&mut m, sec, rest, true);
            }
            continue;
        }
        if let Some(sec) = section {
            take(&mut m, sec, line, false);
        }
    }
    (found >= 2).then_some(m)
}

fn take(m: &mut Minutes, sec: Section, line: &str, same_line: bool) {
    let push = |list: &mut Vec<String>, line: &str| {
        let it = item(line);
        if !empty_mark(&it) && list.len() < MAX_ITEMS {
            list.push(it);
        }
    };
    let set = |slot: &mut String, line: &str| {
        let it = item(line);
        if !empty_mark(&it) {
            if !slot.is_empty() {
                slot.push(' ');
            }
            slot.push_str(&it);
        }
    };
    match sec {
        Section::Title => set(&mut m.title, line),
        Section::Date => set(&mut m.date, line),
        Section::Next => set(&mut m.next_meeting, line),
        Section::Attendees if same_line && line.contains(',') => {
            for name in line.split(',') {
                push(&mut m.attendees, name);
            }
        }
        Section::Attendees => push(&mut m.attendees, line),
        Section::Agenda => push(&mut m.agenda, line),
        Section::Discussion => push(&mut m.discussion, line),
        Section::Decisions => push(&mut m.decisions, line),
        Section::Actions => {
            if let Some(a) = action(line).filter(|a| !empty_mark(&a.action))
                && m.actions.len() < MAX_ITEMS
            {
                m.actions.push(a);
            }
        }
    }
}

/// What `assist.mom` was asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub transcript: String,
    pub new_document: bool,
    pub title: Option<String>,
    pub date: Option<String>,
}

impl Options {
    pub fn from_params(s: &Session, v: &Value) -> Result<Options, CmdError> {
        let transcript = match p::str(v, "transcript") {
            Some(t) => t.to_string(),
            None => s.selected_text(),
        };
        if transcript.len() > MAX_TRANSCRIPT {
            return Err(CmdError::Params("the transcript is longer than 1 MB".into()));
        }
        Ok(Options {
            transcript,
            new_document: p::bool(v, "newDocument").unwrap_or(true),
            title: p::str(v, "title").map(str::to_string),
            date: p::str(v, "date").map(str::to_string),
        })
    }
}

/// Today's date, as minutes write it.
fn today() -> String {
    let (y, m, d, _, _) = crate::cmd::local_now();
    chrono::NaiveDate::from_ymd_opt(i32::try_from(y).unwrap_or(1970), m, d).map(|d| d.format("%-d %B %Y").to_string()).unwrap_or_default()
}

fn para(text: &str, style: Option<&str>) -> Arc<Block> {
    let mut p = Paragraph::with_text(text, CharProps::default());
    p.props.style = style.map(str::to_string);
    para_block(p)
}

fn bold(text: &str) -> Cell {
    let mut c = Cell::with_text("");
    c.blocks = vec![para_block(Paragraph::with_text(text, CharProps { bold: Some(true), ..CharProps::default() }))];
    c
}

/// The minutes as a document's body: real headings, bulleted lists and the action items' table.
pub fn document(base: Document, m: &Minutes) -> Document {
    let mut d = base;
    let bullets = Arc::make_mut(&mut d.numbering).add_list(ListKind::Bullet);
    let width = d.last_section.text_width().max(144.0);
    let mut body: Vec<Arc<Block>> = Vec::new();
    let title = if m.title.trim().is_empty() { "Minutes of meeting".to_string() } else { m.title.clone() };
    body.push(para(&title, Some("Title")));
    body.push(para(&format!("Date: {}", m.date), None));
    let list = |body: &mut Vec<Arc<Block>>, heading: &str, items: &[String]| {
        body.push(para(heading, Some("Heading1")));
        if items.is_empty() {
            body.push(para("", None));
        }
        for it in items {
            let mut p = Paragraph::with_text(it, CharProps::default());
            p.props.style = Some("ListParagraph".into());
            if bullets != 0 {
                p.props.numbering = Some(NumRef { num: bullets, level: 0 });
            }
            body.push(para_block(p));
        }
    };
    list(&mut body, "Attendees", &m.attendees);
    list(&mut body, "Agenda", &m.agenda);
    body.push(para("Discussion", Some("Heading1")));
    if m.discussion.is_empty() {
        body.push(para("", None));
    }
    for line in &m.discussion {
        body.push(para(line, None));
    }
    list(&mut body, "Decisions", &m.decisions);
    body.push(para("Action items", Some("Heading1")));
    let rows = m.actions.len().max(3) + 1;
    let mut t = Table::new(rows, 3, width);
    t.rows[0].props.header = true;
    for (c, h) in ["Action", "Owner", "Due date"].iter().enumerate() {
        let w = t.rows[0].cells[c].props.width;
        t.rows[0].cells[c] = bold(h);
        t.rows[0].cells[c].props.width = w;
    }
    for (r, a) in m.actions.iter().enumerate() {
        for (c, text) in [&a.action, &a.owner, &a.due].into_iter().enumerate() {
            let w = t.rows[r + 1].cells[c].props.width;
            t.rows[r + 1].cells[c] = Cell::with_text(text);
            t.rows[r + 1].cells[c].props.width = w;
        }
    }
    body.push(Arc::new(Block::Table(t)));
    body.push(para("Next meeting", Some("Heading1")));
    body.push(para(&m.next_meeting, None));
    d.body = body;
    d
}

/// Writes the minutes for `opts`, from `reply` when a model gave one.
pub fn write(s: &mut Session, opts: &Options, reply: Option<&str>) -> CmdResult {
    let parsed = reply.and_then(parse);
    let structured = parsed.is_some();
    let mut m = match (parsed, reply) {
        (Some(m), _) => m,
        // A reply without the layout: its text is the minutes.
        (None, Some(r)) => {
            Minutes { discussion: r.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).map(str::to_string).collect(), ..Minutes::default() }
        }
        (None, None) => Minutes {
            discussion: opts.transcript.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).map(str::to_string).collect(),
            ..Minutes::default()
        },
    };
    if let Some(t) = &opts.title {
        m.title = t.clone();
    }
    if let Some(d) = &opts.date {
        m.date = d.clone();
    } else if m.date.is_empty() {
        m.date = today();
    }
    let base = crate::cmd::file::normal_document(s);
    let doc = document(base, &m);
    if opts.new_document {
        s.add_document(doc);
    } else {
        let frag = s.doc.adopt(doc);
        crate::cmd::paste::insert_as_is(s, frag)?;
    }
    s.status = "Meeting minutes written".into();
    Ok(json!({
        "ai": reply.is_some(), "structured": structured, "newDocument": opts.new_document,
        "title": m.title, "attendees": m.attendees.len(), "actions": m.actions.len(), "decisions": m.decisions.len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_asked_for_layout_is_read_section_by_section() {
        let reply = "TITLE: Protocol review\nDATE: 3 March 2027\nATTENDEES:\n- Dr Rao\n- A. Smith\nAGENDA:\n1. Endpoints\n2) Timeline\n\
DISCUSSION:\n- Primary endpoint kept.\nDECISIONS:\n- Submit in April.\nACTION ITEMS:\n- Draft synopsis | Dr Rao | 10 March\n\
- Check sample size | A. Smith | Not stated\nNEXT MEETING: 17 March, 10:00";
        let m = parse(reply).unwrap();
        assert_eq!(m.title, "Protocol review");
        assert_eq!(m.attendees, vec!["Dr Rao", "A. Smith"]);
        assert_eq!(m.agenda, vec!["Endpoints", "Timeline"]);
        assert_eq!(m.decisions, vec!["Submit in April."]);
        assert_eq!(m.actions.len(), 2);
        assert_eq!(m.actions[0], Action { action: "Draft synopsis".into(), owner: "Dr Rao".into(), due: "10 March".into() });
        assert_eq!(m.next_meeting, "17 March, 10:00");
    }

    #[test]
    fn markdown_headings_bold_labels_and_tables_are_read_too() {
        let reply = "Here are the minutes.\n\n## **Attendees**\n* Priya, statistician\n\n**Decisions:** None\n\n### Action items\n\
| Action | Owner | Due date |\n|---|---|---|\n| Update SAP | Priya | Friday |\n\n**Next meeting:** TBD";
        let m = parse(reply).unwrap();
        assert_eq!(m.attendees, vec!["Priya, statistician"]);
        assert!(m.decisions.is_empty(), "“None” is no decision");
        assert_eq!(m.actions, vec![Action { action: "Update SAP".into(), owner: "Priya".into(), due: "Friday".into() }]);
        assert_eq!(m.next_meeting, "TBD");
        assert!(m.title.is_empty(), "text before the first label isn't taken as anything");
    }

    #[test]
    fn a_reply_without_the_layout_is_not_forced_into_it() {
        assert!(parse("The team met and agreed to proceed. Raj will send the draft.").is_none());
        assert!(parse("").is_none());
        let one = parse("Attendees: Ann, Bob, Carla\nThey talked.").is_none();
        assert!(one, "a single label isn't enough to call it structured");
    }

    #[test]
    fn attendees_on_one_line_and_owner_in_brackets() {
        let m = parse("ATTENDEES: Ann, Bob\nACTION ITEMS:\n- Send slides (owner: Bob, due: Monday)").unwrap();
        assert_eq!(m.attendees, vec!["Ann", "Bob"]);
        assert_eq!(m.actions, vec![Action { action: "Send slides".into(), owner: "Bob".into(), due: "Monday".into() }]);
    }
}
