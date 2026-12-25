//! Data labels that take their text from cells: an extension (of 2012) of a series, which names the
//! cells, and of its labels, which say that they show them ([MS-ODRAWXML], `datalabelsRange`).

use std::collections::HashSet;
use std::fmt::Write as _;

use turaexcel_model::{CellLabels, LabelPosition, Workbook};

use super::{G, chart_ref_from_file, chart_ref_to_file, ref_values};
use crate::xml::{El, esc};

/// The extension of a series that names the cells.
pub(super) const RANGE_URI: &str = "{02D57815-91ED-43cb-92C2-25804820EDAC}";
/// The extension of labels that says they show the cells.
const SHOW_URI: &str = "{CE6537A1-D6FC-4f65-9D91-7224C49458BB}";
const NS: &str = "http://schemas.microsoft.com/office/drawing/2012/chart";

/// The most points whose labels are written one by one; more are never drawn with labels.
const MAX_POINTS: u32 = 1_000;

/// What the file calls the places around a point of a line, scatter or bubble chart.
const PLACES: &[(&str, LabelPosition)] = &[
    ("t", LabelPosition::Above),
    ("b", LabelPosition::Below),
    ("l", LabelPosition::Left),
    ("r", LabelPosition::Right),
    ("ctr", LabelPosition::Center),
];

fn extension<'a>(e: &'a El, name: &str) -> Option<&'a El> {
    e.child("extLst")?.kids("ext").find_map(|x| x.child(name))
}

fn is_on(e: &El, name: &str) -> bool {
    e.child(name).is_some_and(|c| c.flag("val", true))
}

fn shows_cells(labels: &El) -> bool {
    extension(labels, "showDataLabelsRange").is_some_and(|c| c.flag("val", true))
}

/// The text typed into a label, with its fields.
fn typed(label: &El) -> Option<&El> {
    label.path(&["tx", "rich"])
}

fn has_field(text: &El, kinds: &[&str]) -> bool {
    text.kids("p").flat_map(|p| p.kids("fld")).filter_map(|f| f.attr("type")).any(|f| kinds.contains(&f))
}

/// What stands between the first two fields of a label.
fn between(text: &El) -> Option<String> {
    let mut seen = false;
    for p in text.kids("p") {
        if seen {
            return Some("\n".into());
        }
        for c in &p.children {
            match c.name.as_str() {
                "fld" => seen = true,
                "r" if seen => return c.child("t").map(|t| t.text.clone()),
                "br" if seen => return Some("\n".into()),
                _ => {}
            }
        }
    }
    None
}

/// The labels a series takes from cells. `None` when it has none that do.
pub(super) fn read(ser: &El) -> Option<CellLabels> {
    let range = extension(ser, "datalabelsRange")?;
    let cells = range.child("f").map(|f| f.text.trim()).filter(|f| !f.is_empty())?;
    let labels = ser.child("dLbls").filter(|l| !is_on(l, "delete"))?;
    let own: Vec<(u32, &El)> = labels.kids("dLbl").filter_map(|l| Some((l.child_val("idx")?.trim().parse().ok()?, l))).collect();
    let takes = |l: &El| !is_on(l, "delete") && typed(l).map_or_else(|| shows_cells(l), |t| has_field(t, &["CELLRANGE"]));
    let every = shows_cells(labels);
    let without: Vec<u32> = if every {
        own.iter().filter(|(_, l)| !takes(l)).map(|(i, _)| *i).collect()
    } else {
        // Only the points that say so themselves show their cells.
        let shown: HashSet<u32> = own.iter().filter(|(_, l)| takes(l)).map(|(i, _)| *i).collect();
        let last = shown.iter().max()?.saturating_add(1);
        let count = range.path(&["dlblRangeCache", "ptCount"]).and_then(|c| c.attr_u32("val")).unwrap_or(0);
        (0..count.max(last).min(MAX_POINTS)).filter(|i| !shown.contains(i)).collect()
    };
    // The fields in a label win over what its settings say it shows.
    let first = own.iter().map(|(_, l)| *l).find(|l| takes(l));
    let text = first.and_then(typed);
    let says = first.filter(|_| !every).unwrap_or(labels);
    let shows = |kinds: &[&str], setting: &str| text.map_or_else(|| is_on(says, setting), |t| has_field(t, kinds));
    let place = |l: &El| l.child_val("dLblPos").and_then(|v| PLACES.iter().find(|(n, _)| *n == v)).map(|(_, p)| *p);
    Some(CellLabels {
        cells: chart_ref_from_file(cells),
        series_name: shows(&["SERIESNAME"], "showSerName"),
        category: shows(&["XVALUE", "CATEGORYNAME"], "showCatName"),
        value: shows(&["YVALUE", "VALUE"], "showVal"),
        separator: text.and_then(between).or_else(|| says.child("separator").map(|s| s.text.clone())).unwrap_or_else(|| ", ".into()),
        position: place(labels).or_else(|| first.and_then(place)).unwrap_or_default(),
        without,
    })
}

/// `<c:dLbls>` of a series of `points` points in group `g`.
pub(super) fn labels_xml(l: &CellLabels, points: usize, g: G) -> String {
    // Other groups have other places, and Excel refuses these there.
    let place = PLACES
        .iter()
        .find(|(_, p)| *p == l.position && matches!(g, G::Line { .. } | G::Scatter { .. } | G::Bubble))
        .map(|(n, _)| format!("<c:dLblPos val=\"{n}\"/>"))
        .unwrap_or_default();
    let shows = format!(
        "{place}<c:showLegendKey val=\"0\"/><c:showVal val=\"{}\"/><c:showCatName val=\"{}\"/><c:showSerName val=\"{}\"/><c:showPercent val=\"0\"/><c:showBubbleSize val=\"0\"/><c:separator>{}</c:separator>",
        u8::from(l.value),
        u8::from(l.category),
        u8::from(l.series_name),
        esc(&l.separator)
    );
    let show = |fields: &str| {
        format!("<c:extLst><c:ext uri=\"{SHOW_URI}\" xmlns:c15=\"{NS}\">{fields}<c15:showDataLabelsRange val=\"1\"/></c:ext></c:extLst>")
    };
    let (across, up) = match g {
        G::Scatter { .. } | G::Bubble => (("XVALUE", "X VALUE"), ("YVALUE", "Y VALUE")),
        _ => (("CATEGORYNAME", "CATEGORY NAME"), ("VALUE", "VALUE")),
    };
    let parts = [(true, ("CELLRANGE", "CELLRANGE")), (l.series_name, ("SERIESNAME", "SERIES NAME")), (l.category, across), (l.value, up)];
    let without: HashSet<u32> = l.without.iter().copied().collect();
    let mut x = String::from("<c:dLbls>");
    for i in 0..u32::try_from(points).unwrap_or(MAX_POINTS).min(MAX_POINTS) {
        if without.contains(&i) {
            let _ = write!(x, "<c:dLbl><c:idx val=\"{i}\"/><c:delete val=\"1\"/></c:dLbl>");
            continue;
        }
        let _ = write!(x, "<c:dLbl><c:idx val=\"{i}\"/><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p>");
        for (k, (_, (kind, name))) in parts.iter().filter(|(on, _)| *on).enumerate() {
            // A line break between the parts is an element of its own.
            for (n, line) in l.separator.split('\n').enumerate().filter(|_| k > 0) {
                if n > 0 {
                    x.push_str("<a:br/>");
                }
                if !line.is_empty() {
                    let _ = write!(x, "<a:r><a:t>{}</a:t></a:r>", esc(line));
                }
            }
            let _ = write!(x, "<a:fld id=\"{{{i:08X}-{k:04X}-4000-8000-000000000000}}\" type=\"{kind}\"><a:t>[{name}]</a:t></a:fld>");
        }
        let _ = write!(x, "</a:p></c:rich></c:tx>{shows}{}</c:dLbl>", show("<c15:dlblFieldTable/>"));
    }
    x.push_str(&shows);
    x.push_str(&show(""));
    x.push_str("</c:dLbls>");
    x
}

/// The `<c:ext>` of a series that names the cells, with the texts they hold.
pub(super) fn range_xml(l: &CellLabels, wb: &Workbook, si: usize) -> String {
    let mut cache = String::new();
    if let Some(values) = ref_values(wb, si, &l.cells) {
        let _ = write!(cache, "<c15:dlblRangeCache><c:ptCount val=\"{}\"/>", values.len());
        for (i, v) in values.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
            let _ = write!(cache, "<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", esc(&v.display()));
        }
        cache.push_str("</c15:dlblRangeCache>");
    }
    format!(
        "<c:ext uri=\"{RANGE_URI}\" xmlns:c15=\"{NS}\"><c15:datalabelsRange><c15:f>{}</c15:f>{cache}</c15:datalabelsRange></c:ext>",
        esc(&chart_ref_to_file(wb, si, &l.cells))
    )
}
