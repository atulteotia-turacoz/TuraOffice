//! Minutes of meeting: the sections a reply to the assistant's `mom` action has, read robustly
//! ([`parse`]), and the instruction that asks for them ([`INSTRUCTION`]). `mom.slides`
//! (`cmd::assist`) turns them into slides.
//!
//! Providers answer in many shapes: markdown headings or bold labels or `Label:` lines, bullets or
//! numbers or plain lines, action items as a markdown table or as bullets with `Owner:` and `Due:`
//! or `—`-separated parts. Anything before the first section that isn't a title or a date is kept
//! as a discussion point rather than lost.

/// What `mom` is asked to give back.
pub const INSTRUCTION: &str = "Write minutes of meeting from this transcript or text. Use exactly these sections, each as a markdown heading: \
## Meeting (one line: the meeting's title), ## Date, ## Attendees, ## Agenda, ## Discussion points, ## Decisions, ## Action items \
(a markdown table with the columns Action | Owner | Due), ## Next steps. Use short bullet points. Write \"None\" under a section with nothing in it. \
Do not invent names, dates or decisions that are not in the text.";

/// One action item.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionItem {
    pub action: String,
    pub owner: String,
    pub due: String,
}

/// The minutes, section by section.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Minutes {
    pub title: String,
    pub date: String,
    pub attendees: Vec<String>,
    pub agenda: Vec<String>,
    pub discussion: Vec<String>,
    pub decisions: Vec<String>,
    pub actions: Vec<ActionItem>,
    pub next_steps: Vec<String>,
}

impl Minutes {
    /// Whether nothing was read.
    pub fn is_empty(&self) -> bool {
        self.title.is_empty()
            && self.date.is_empty()
            && self.attendees.is_empty()
            && self.agenda.is_empty()
            && self.discussion.is_empty()
            && self.decisions.is_empty()
            && self.actions.is_empty()
            && self.next_steps.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// The section a heading names (`Action items`, `Attendees:`, `**Decisions**`, `### Next steps`).
fn section_of(label: &str) -> Option<Section> {
    let l = label.trim().trim_end_matches(':').trim().to_lowercase();
    if l.is_empty() || l.chars().count() > 40 || l.split_whitespace().count() > 4 {
        return None;
    }
    let has = |words: &[&str]| words.iter().any(|w| l.contains(w));
    Some(if has(&["action"]) {
        Section::Actions
    } else if has(&["next step", "follow-up", "follow up", "way forward"]) {
        Section::Next
    } else if has(&["decision", "resolution", "agreed"]) {
        Section::Decisions
    } else if has(&["attendee", "participant", "present", "attendance"]) {
        Section::Attendees
    } else if has(&["agenda", "topics"]) {
        Section::Agenda
    } else if has(&["discussion", "key point", "summary", "highlights", "notes"]) {
        Section::Discussion
    } else if l == "date" || l == "date and time" || l == "when" {
        Section::Date
    } else if l == "meeting" || l == "title" || l == "meeting title" || l == "subject" || l == "minutes of meeting" {
        Section::Title
    } else {
        return None;
    })
}

/// A line split into a heading and what follows it on the same line (`Attendees: A, B`), when it
/// is one. Markdown headings, bold labels and `Label:` lines count.
fn heading(line: &str) -> Option<(Section, String)> {
    let mut t = line.trim();
    // A list item is a heading only when it starts with a bold label (`- **Attendees:** A, B`).
    if let Some(item) = crate::assist::strip_bullet(t) {
        if !(item.starts_with("**") || item.starts_with("__")) {
            return None;
        }
        t = item;
    }
    let hashes = t.starts_with('#');
    let t = t.trim_start_matches('#').trim();
    let unbold = t.replace("**", "").replace("__", "");
    let unbold = unbold.trim();
    if let Some((label, rest)) = unbold.split_once(':')
        && let Some(s) = section_of(label)
    {
        return Some((s, rest.trim().to_string()));
    }
    let bolded = t.starts_with("**") || t.starts_with("__");
    if hashes || bolded || unbold.ends_with(':') {
        return section_of(unbold).map(|s| (s, String::new()));
    }
    // A bare line that is exactly a section name ("Decisions").
    let bare = unbold.to_lowercase();
    if ["attendees", "agenda", "decisions", "action items", "next steps", "discussion points", "participants"].contains(&bare.as_str()) {
        return section_of(unbold).map(|s| (s, String::new()));
    }
    None
}

/// Whether an item says there is nothing (`None`, `N/A`, `-`).
fn is_none(item: &str) -> bool {
    let l = item.trim().trim_end_matches('.').to_lowercase();
    l.is_empty() || ["none", "n/a", "na", "-", "—", "nil", "none recorded", "not mentioned", "not specified"].contains(&l.as_str())
}

/// The cells of a markdown table row; `None` for a line that isn't one or for the `|---|` rule.
fn table_row(line: &str) -> Option<Vec<String>> {
    let t = line.trim();
    if !t.starts_with('|') {
        return None;
    }
    let cells: Vec<String> = t.trim_matches('|').split('|').map(crate::assist::plain).collect();
    if cells.iter().all(|c| c.chars().all(|ch| ch == '-' || ch == ':' || ch == ' ')) {
        return None;
    }
    Some(cells)
}

/// Splits `Prepare the report (Owner: Ana, Due: 3 May)` or `Prepare — Ana — 3 May` into an item.
fn action_of(text: &str) -> ActionItem {
    let mut item = ActionItem::default();
    let mut rest = text.trim().to_string();
    // Labelled parts, anywhere, in brackets or after separators.
    for (label, field) in [
        ("owner", 0),
        ("responsible", 0),
        ("assignee", 0),
        ("assigned to", 0),
        ("who", 0),
        ("due date", 1),
        ("due", 1),
        ("deadline", 1),
        ("by when", 1),
        ("when", 1),
    ] {
        let lower = rest.to_lowercase();
        let Some(at) = find_label(&lower, label) else { continue };
        let after = at + label.len();
        let value_start = rest[after..].find(|c: char| c != ':' && c != ' ' && c != '-').map_or(rest.len(), |i| after + i);
        let value_end = rest[value_start..].find([',', ';', ')', '|', '\u{2014}', '\u{2013}']).map_or(rest.len(), |i| value_start + i);
        let value = rest[value_start..value_end].trim().to_string();
        let slot = if field == 0 { &mut item.owner } else { &mut item.due };
        if slot.is_empty() && !value.is_empty() {
            *slot = value;
        }
        let mut cut_start = at;
        // Take the separator before the label too.
        while cut_start > 0 && matches!(rest.as_bytes().get(cut_start - 1), Some(b' ' | b',' | b';' | b'(' | b'-')) {
            cut_start -= 1;
        }
        let mut cut_end = value_end;
        if rest[cut_end..].starts_with([',', ';', ')']) {
            cut_end += 1;
        }
        rest.replace_range(cut_start..cut_end, "");
    }
    let rest = rest.trim().trim_end_matches(['(', ',', ';', '-']).trim().to_string();
    // Unlabelled parts: `action — owner — due` or `action | owner | due`.
    let parts: Vec<String> = rest.split(['\u{2014}', '\u{2013}', '|']).map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    let mut parts = parts.into_iter();
    item.action = parts.next().unwrap_or_default();
    if item.owner.is_empty() {
        item.owner = parts.next().unwrap_or_default();
    }
    if item.due.is_empty() {
        item.due = parts.next().unwrap_or_default();
    }
    item
}

/// Where `label` starts in `lower` as a word followed by `:` or a space.
fn find_label(lower: &str, label: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = lower[from..].find(label) {
        let at = from + i;
        let before_ok = at == 0 || !lower[..at].chars().next_back().is_some_and(char::is_alphanumeric);
        let after = &lower[at + label.len()..];
        let after_ok = after.starts_with(':') || after.starts_with(": ") || (after.starts_with(' ') && lower[..at].ends_with('('));
        if before_ok && after_ok {
            return Some(at);
        }
        from = at + label.len();
    }
    None
}

/// Items from one line of a list section: a list item, or a comma-separated line of names.
fn items_of(section: Section, line: &str) -> Vec<String> {
    let item = crate::assist::strip_bullet(line).map_or_else(|| crate::assist::plain(line), crate::assist::plain);
    if is_none(&item) {
        return Vec::new();
    }
    if section == Section::Attendees && crate::assist::strip_bullet(line).is_none() && (item.contains(',') || item.contains(';')) {
        return item.split([',', ';']).map(|s| s.trim().trim_end_matches('.').to_string()).filter(|s| !is_none(s)).collect();
    }
    vec![item]
}

struct Reader {
    m: Minutes,
    section: Option<Section>,
    columns: Option<(usize, usize, usize)>,
}

impl Reader {
    fn push(&mut self, section: Section, line: &str) {
        match section {
            Section::Title => {
                let t = crate::assist::plain(line.trim_start_matches('#'));
                if self.m.title.is_empty() && !is_none(&t) {
                    self.m.title = t;
                }
            }
            Section::Date => {
                let t = crate::assist::strip_bullet(line).map_or_else(|| crate::assist::plain(line), crate::assist::plain);
                if self.m.date.is_empty() && !is_none(&t) {
                    self.m.date = t;
                }
            }
            Section::Actions => self.push_action(line),
            Section::Attendees => self.m.attendees.extend(items_of(section, line)),
            Section::Agenda => self.m.agenda.extend(items_of(section, line)),
            Section::Discussion => self.m.discussion.extend(items_of(section, line)),
            Section::Decisions => self.m.decisions.extend(items_of(section, line)),
            Section::Next => self.m.next_steps.extend(items_of(section, line)),
        }
    }

    fn push_action(&mut self, line: &str) {
        if line.trim().starts_with('|') {
            let Some(cells) = table_row(line) else { return };
            let lower: Vec<String> = cells.iter().map(|c| c.to_lowercase()).collect();
            if self.columns.is_none() && lower.iter().any(|c| c.contains("action") || c.contains("task") || c.contains("owner")) {
                let find = |words: &[&str]| lower.iter().position(|c| words.iter().any(|w| c.contains(w)));
                let a = find(&["action", "task", "item"]).unwrap_or(0);
                let o = find(&["owner", "responsible", "who", "assignee"]).unwrap_or(1);
                let d = find(&["due", "deadline", "date", "when"]).unwrap_or(2);
                self.columns = Some((a, o, d));
                return;
            }
            let (a, o, d) = self.columns.unwrap_or((0, 1, 2));
            let cell = |i: usize| cells.get(i).cloned().filter(|c| !is_none(c)).unwrap_or_default();
            let item = ActionItem { action: cell(a), owner: cell(o), due: cell(d) };
            if !item.action.is_empty() {
                self.m.actions.push(item);
            }
            return;
        }
        let text = crate::assist::strip_bullet(line).map_or_else(|| crate::assist::plain(line), crate::assist::plain);
        if is_none(&text) {
            return;
        }
        let item = action_of(&text);
        if !item.action.is_empty() {
            self.m.actions.push(item);
        }
    }
}

/// Reads minutes from a reply.
pub fn parse(reply: &str) -> Minutes {
    let mut r = Reader { m: Minutes::default(), section: None, columns: None };
    for line in reply.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("```") || t.chars().all(|c| c == '-' || c == '=' || c == '*' || c == '_') {
            continue;
        }
        if !t.starts_with('|')
            && let Some((section, rest)) = heading(line)
        {
            r.section = Some(section);
            if section == Section::Actions {
                r.columns = None;
            }
            if !rest.is_empty() {
                r.push(section, &rest);
            }
            continue;
        }
        match r.section {
            Some(section) => r.push(section, line),
            None => {
                // Before any section: a `# Title` heading is the title; other lines are points.
                if t.starts_with('#') && r.m.title.is_empty() {
                    r.m.title = crate::assist::plain(t.trim_start_matches('#'));
                } else {
                    r.m.discussion.extend(items_of(Section::Discussion, line));
                }
            }
        }
    }
    r.m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_markdown_reply_with_a_table_is_read_section_by_section() {
        let reply = "## Meeting\nProtocol review\n\n## Date\n12 March 2026\n\n## Attendees\n- Dr Rao\n- Ana Silva\n\n## Agenda\n1. Endpoints\n2. Timeline\n\n\
                     ## Discussion points\n- Primary endpoint wording\n\n## Decisions\n- Keep 12-week endpoint\n\n## Action items\n\
                     | Action | Owner | Due |\n|---|---|---|\n| Revise synopsis | Ana Silva | 20 March |\n| Send to sponsor | Dr Rao | None |\n\n## Next steps\nNone\n";
        let m = parse(reply);
        assert_eq!(m.title, "Protocol review");
        assert_eq!(m.date, "12 March 2026");
        assert_eq!(m.attendees, vec!["Dr Rao", "Ana Silva"]);
        assert_eq!(m.agenda, vec!["Endpoints", "Timeline"]);
        assert_eq!(m.discussion, vec!["Primary endpoint wording"]);
        assert_eq!(m.decisions, vec!["Keep 12-week endpoint"]);
        assert_eq!(
            m.actions,
            vec![
                ActionItem { action: "Revise synopsis".into(), owner: "Ana Silva".into(), due: "20 March".into() },
                ActionItem { action: "Send to sponsor".into(), owner: "Dr Rao".into(), due: String::new() },
            ]
        );
        assert!(m.next_steps.is_empty(), "“None” means nothing");
    }

    #[test]
    fn bold_labels_inline_values_and_labelled_actions_are_read() {
        let reply = "**Meeting:** Weekly sync\n**Date:** 2 May\n**Attendees:** Ana, Ben; Chris\n\n**Decisions**\n* Ship v2\n\n\
                     **Action Items:**\n- Draft the press note (Owner: Ben, Due: Friday)\n- Book room — Chris — 5 May\n- Review budget; owner: Ana\n\
                     **Next steps:**\n- Reconvene next week";
        let m = parse(reply);
        assert_eq!(m.title, "Weekly sync");
        assert_eq!(m.date, "2 May");
        assert_eq!(m.attendees, vec!["Ana", "Ben", "Chris"]);
        assert_eq!(m.decisions, vec!["Ship v2"]);
        assert_eq!(m.actions[0], ActionItem { action: "Draft the press note".into(), owner: "Ben".into(), due: "Friday".into() });
        assert_eq!(m.actions[1], ActionItem { action: "Book room".into(), owner: "Chris".into(), due: "5 May".into() });
        assert_eq!(m.actions[2], ActionItem { action: "Review budget".into(), owner: "Ana".into(), due: String::new() });
        assert_eq!(m.next_steps, vec!["Reconvene next week"]);
    }

    #[test]
    fn a_table_with_other_column_order_and_text_before_sections() {
        let reply =
            "# Minutes\nSome preamble line.\n### Action Items\n| Owner | Task | Deadline |\n| :-- | :-- | :-- |\n| Ana | Fix figure 2 | Monday |";
        let m = parse(reply);
        assert_eq!(m.title, "Minutes");
        assert_eq!(m.discussion, vec!["Some preamble line."]);
        assert_eq!(m.actions, vec![ActionItem { action: "Fix figure 2".into(), owner: "Ana".into(), due: "Monday".into() }]);
    }

    #[test]
    fn nonsense_and_empty_replies_give_little_or_nothing() {
        assert!(parse("").is_empty());
        assert!(parse("```\n```").is_empty());
        let m = parse("Just one line of text");
        assert_eq!(m.discussion, vec!["Just one line of text"]);
        // A word that only looks like a label inside text isn't a section.
        let m = parse("## Decisions\n- The action was agreed: proceed");
        assert_eq!(m.decisions, vec!["The action was agreed: proceed"]);
        assert!(m.actions.is_empty());
    }
}
