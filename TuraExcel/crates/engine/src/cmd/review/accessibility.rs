//! Review › Check Accessibility: what can make a workbook hard to use for people with
//! disabilities, sorted as Excel sorts it into errors, warnings and tips, each with where it is,
//! why it matters and how to fix it.

use serde_json::{Value as Json, json};
use turaexcel_core::CellRef;
use turaexcel_model::{Color, PatternType, Sheet, Theme, Workbook};

/// The contrast ratio below which text is hard to read (WCAG AA for normal text).
const MIN_CONTRAST: f64 = 4.5;
/// At most this many cells are listed for hard-to-read text, so a large sheet stays readable.
const MAX_CONTRAST_CELLS: usize = 100;

/// One finding.
struct Issue {
    severity: &'static str,
    issue: &'static str,
    sheet: String,
    /// A cell or range on `sheet`, when the issue is in cells.
    range: Option<String>,
    /// The object, when the issue is in a picture or control: its kind and id.
    object: Option<(&'static str, u32)>,
    why: &'static str,
    how: &'static str,
}

impl Issue {
    fn json(self) -> Json {
        let mut j = json!({"severity": self.severity, "issue": self.issue, "sheet": self.sheet, "why": self.why, "how": self.how});
        if let Some(r) = self.range {
            j["range"] = json!(r);
        }
        if let Some((kind, id)) = self.object {
            j["object"] = json!({"kind": kind, "id": id});
        }
        j
    }
}

const ALT_WHY: &str = "Screen readers read the alternative text aloud; without it, people who can't see the picture miss what it shows.";
const ALT_HOW: &str = "Right-click the picture, choose Edit Alt Text, and describe what it shows.";
const HEADER_WHY: &str = "A header row tells screen readers what each column holds as they move through the table.";
const HEADER_HOW: &str = "Select a cell in the table and turn on Header Row on the Table Design tab.";
const MERGE_WHY: &str = "Screen readers count merged cells as one, so they can read the wrong cell or lose their place in the grid.";
const MERGE_HOW: &str =
    "Select the merged cells and choose Home › Merge & Center › Unmerge Cells; to center a title, use Center Across Selection instead.";
const NAME_WHY: &str = "A name that says what a sheet holds helps everyone, including screen reader users, find their way around the workbook.";
const NAME_HOW: &str = "Double-click the sheet tab and type a name that describes its contents.";
const CONTRAST_WHY: &str = "Text whose color is too close to its background is hard to read for people with low vision or color blindness.";
const CONTRAST_HOW: &str = "Use a darker font color or a lighter fill (Home › Font Color, Fill Color) so the text stands out from its background.";
const LINK_WHY: &str = "A link that shows only its address doesn't tell screen reader users where it leads.";
const LINK_HOW: &str = "Right-click the cell, choose Edit Hyperlink, and give it text that says where it goes.";
const CONTROL_WHY: &str = "Screen readers read a control's description aloud; without it, people who can't see the control don't know what it does.";
const CONTROL_HOW: &str = "Right-click the control, choose Edit Alt Text, and say what it does.";

/// Every finding in the workbook, errors first, then warnings, then tips.
pub(super) fn check(wb: &Workbook) -> Json {
    let mut issues = Vec::new();
    for sh in &wb.sheets {
        check_sheet(wb, sh, &mut issues);
    }
    let rank = |s: &str| match s {
        "error" => 0,
        "warning" => 1,
        _ => 2,
    };
    issues.sort_by_key(|i| rank(i.severity));
    Json::Array(issues.into_iter().map(Issue::json).collect())
}

fn check_sheet(wb: &Workbook, sh: &Sheet, out: &mut Vec<Issue>) {
    let issue = |severity, issue, range: Option<String>, object, why, how| Issue { severity, issue, sheet: sh.name.clone(), range, object, why, how };
    for im in sh.images.iter().filter(|im| im.alt.trim().is_empty()) {
        out.push(issue("error", "Missing alternative text", Some(im.anchor.cell.a1()), Some(("picture", im.id)), ALT_WHY, ALT_HOW));
    }
    for at in sh.cell_pictures.iter().filter(|(_, p)| p.alt.trim().is_empty()).map(|(at, _)| at) {
        out.push(issue("error", "Missing alternative text", Some(at.a1()), None, ALT_WHY, ALT_HOW));
    }
    for c in sh.controls.iter().filter(|c| c.alt.trim().is_empty() && c.text.trim().is_empty()) {
        out.push(issue("error", "Missing alternative text", Some(c.anchor.cell.a1()), Some(("control", c.id)), CONTROL_WHY, CONTROL_HOW));
    }
    for t in sh.tables.iter().filter(|t| !t.header_row) {
        out.push(issue("error", "No header row", Some(t.range.a1()), None, HEADER_WHY, HEADER_HOW));
    }
    for m in &sh.merges {
        out.push(issue("warning", "Merged cells", Some(m.a1()), None, MERGE_WHY, MERGE_HOW));
    }
    if is_default_sheet_name(&sh.name) && !sheet_is_empty(sh) {
        out.push(issue("warning", "Default sheet name", None, None, NAME_WHY, NAME_HOW));
    }
    for at in hard_to_read_cells(wb, sh) {
        out.push(issue("warning", "Hard-to-read text contrast", Some(at.a1()), None, CONTRAST_WHY, CONTRAST_HOW));
    }
    for (at, link) in &sh.hyperlinks {
        let shown = crate::display::cell_text(wb, sh, *at);
        if is_bare_address(shown.trim(), &link.target) {
            out.push(issue("warning", "Unclear hyperlink text", Some(at.a1()), None, LINK_WHY, LINK_HOW));
        }
    }
}

/// `Sheet1`, `Sheet12`: the names new sheets get.
fn is_default_sheet_name(name: &str) -> bool {
    name.strip_prefix("Sheet").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn sheet_is_empty(sh: &Sheet) -> bool {
    sh.cells.is_empty() && sh.charts.is_empty() && sh.images.is_empty() && sh.shapes.is_empty()
}

/// Link text that is just the address (`https://…`, `www.…`, the target itself).
fn is_bare_address(shown: &str, target: &str) -> bool {
    let lower = shown.to_ascii_lowercase();
    !shown.is_empty() && (shown == target.trim() || lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("www."))
}

/// Cells holding a value whose font color is too close to the fill behind it.
fn hard_to_read_cells(wb: &Workbook, sh: &Sheet) -> Vec<CellRef> {
    let mut out = Vec::new();
    for (at, cell) in sh.cells.iter() {
        if cell.value.is_empty() {
            continue;
        }
        let style = wb.styles.get(sh.style_id(at));
        let text = resolve(&style.font.color, &wb.theme).unwrap_or([0, 0, 0]);
        let fill = if style.fill.pattern == PatternType::None { None } else { resolve(&style.fill.fg, &wb.theme) };
        let back = fill.unwrap_or([255, 255, 255]);
        if contrast(text, back) < MIN_CONTRAST {
            out.push(at);
            if out.len() >= MAX_CONTRAST_CELLS {
                break;
            }
        }
    }
    out
}

fn resolve(c: &Color, theme: &Theme) -> Option<[u8; 3]> {
    c.resolve(theme)
}

/// WCAG contrast ratio between two sRGB colors (1 to 21).
fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let lum = |c: [u8; 3]| {
        let ch = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.039_28 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2])
    };
    let (la, lb) = (lum(a), lum(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}
