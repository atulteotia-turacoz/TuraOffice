//! Groups of drawn objects are kept as the file has them: the group's XML in the sheet's drawing,
//! the charts in it as kept charts of their own, and the pictures and other parts it needs.
//!
//! TuraExcel doesn't show a group. What it writes back is the original with the rows and columns
//! the group is on, the cells its texts are linked to and the cells its charts read as they are
//! now (`follow.rs`, `chart::kept`). A slicer in a group is taken out, since slicers are written
//! from the model; that and a group that can't be kept are told, on opening and on saving.

use super::blocks::shape_numbers;
use super::follow::{anchor_lines, group_refs, group_size, sized, vml_lines};
use super::read::{KeptReader, map_rel_ids, raw_rels, with_decls};
use super::rebase::SheetKept;
use super::write::{rel_target, write_chart_parts};
use super::{
    Anchor, CHART_GRAPH, Chart, Ctx, Out, Preserved, PreservedChart, PreservedPart, PreservedRel, Rels, Sheet, Workbook, is_kind, normalize,
    same_part, unplaced, xml,
};

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use craft_xml::{El, Local, Node};
use turaexcel_model::{ChartKind, LegendPos, LostLink, PreservedChartSource, PreservedGroup, PreservedLine, PreservedRef};

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::chart::kept::{follow, unchanged, written};
use crate::chartex::{CT_CHARTEX, NAME_PREFIX, REL_CHARTEX};
use crate::controls::shape_number;

/// Relationship kinds a chart of the newer kinds (waterfall, treemap…) reaches.
const CHARTEX_GRAPH: &[&str] = &["chartex", "chartstyle", "chartcolorstyle", "chartusershapes"];

// ---------------------------------------------------------------- reading

/// The groups of the sheet being read.
#[derive(Default)]
pub struct GroupsIn {
    /// The drawing part they are in.
    part: String,
    items: Vec<(u32, String)>,
    /// The shape numbers of the form controls in them.
    pub controls: HashSet<u64>,
    /// Slicers taken out of them.
    slicers: Vec<String>,
    /// How many groups could not be taken at all.
    pub lost: usize,
    /// The twins of form controls and embedded objects, by the number of their VML shape.
    twins: HashMap<u64, Twin>,
}

/// The shape in the drawing that stands for a control or embedded object: it has its place there.
struct Twin {
    /// Until the model has the control, which then is the object with this id.
    id: Option<u32>,
    xml: Option<String>,
}

impl GroupsIn {
    /// Takes the anchor `xml` of a group in the drawing `part`.
    pub fn add(&mut self, id: u32, part: &str, xml: String) {
        self.part = part.to_string();
        let (xml, slicers) = without_slicers(xml);
        self.slicers.extend(slicers);
        let members = |x: &str| count(x, "cNvPr") > count(x, "nvGrpSpPr");
        if members(&xml) {
            self.controls.extend(control_numbers(&xml));
            self.items.push((id, xml));
        }
    }

    /// Takes the twin of the control with the VML shape `number` in the drawing `part`: the
    /// anchor `xml`, if there is nothing else in it.
    pub fn add_twin(&mut self, number: u64, id: u32, part: &str, xml: Option<&str>) {
        self.part = part.to_string();
        self.twins.entry(number).or_insert_with(|| Twin { id: Some(id), xml: xml.map(str::to_string) });
    }

    /// The id for the control with the VML shape `number` and the anchor, if it has a twin: the
    /// model has it.
    pub fn take_twin(&mut self, number: u64) -> Option<(u32, Option<String>)> {
        let twin = self.twins.get_mut(&number)?;
        Some((twin.id.take()?, twin.xml.take()))
    }

    /// The ids and anchors of the twins of controls that the model doesn't have and the VML
    /// drawing `vml` does.
    fn kept_twins(&mut self, vml: Option<&PreservedPart>) -> Vec<(u32, String)> {
        let Some(vml) = vml else { return vec![] };
        let numbers: HashSet<u64> = shape_numbers(&String::from_utf8_lossy(&vml.data)).into_iter().collect();
        let twins = std::mem::take(&mut self.twins).into_iter().filter(|(number, _)| numbers.contains(number));
        let mut kept: Vec<(u32, String)> = twins.filter_map(|(_, twin)| Some((twin.id?, twin.xml?))).collect();
        kept.sort_by_key(|(id, _)| *id);
        kept
    }
}

/// Calls `f` with every start tag of XML, up to where it is damaged.
fn each_start(x: &str, mut f: impl FnMut(&BytesStart<'_>)) {
    let mut reader = Reader::from_str(x);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => f(&e),
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => {}
        }
    }
}

fn count(x: &str, local: &str) -> usize {
    let mut n = 0;
    each_start(x, |e| n += usize::from(e.local_name().as_ref() == local));
    n
}

/// An attribute by its name without the prefix.
fn attr_of(e: &BytesStart<'_>, local: &str) -> Option<String> {
    let a = e.attributes().with_checks(false).flatten().find(|a| a.key.local_name().as_ref() == local)?;
    Some(quick_xml::escape::unescape(&a.value).map_or_else(|_| a.value.to_string(), Cow::into_owned))
}

/// The shape numbers of the form controls a group holds.
pub(super) fn control_numbers(x: &str) -> Vec<u64> {
    let mut out = vec![];
    each_start(x, |e| {
        if e.local_name().as_ref() == "compatExt" {
            out.extend(attr_of(e, "spid").as_deref().and_then(shape_number));
        }
    });
    out
}

/// The ids kept groups give their objects, and those their connectors are attached to.
pub fn object_ids(groups: &[KeptGroup]) -> [HashSet<usize>; 2] {
    let [mut own, mut attached] = [HashSet::new(), HashSet::new()];
    for g in groups {
        each_start(&g.xml, |e| {
            let ids = match e.local_name().as_ref() {
                "cNvPr" => &mut own,
                "stCxn" | "endCxn" => &mut attached,
                _ => return,
            };
            ids.extend(attr_of(e, "id").and_then(|id| id.trim().parse::<usize>().ok()));
        });
    }
    [own, attached]
}

/// The children of a drawing's root that hold a group TuraExcel would otherwise lose, and those
/// that are the twin of a control and nothing else, by their place among the root's `children`,
/// with the namespaces they need.
pub fn groups_in(bytes: &[u8], children: usize) -> [HashMap<usize, String>; 2] {
    let data = xml::to_utf8(bytes);
    let found = std::str::from_utf8(&data).ok().and_then(group_spans).filter(|(n, _)| *n == children);
    found.map(|(_, found)| found.map(|spans| spans.into_iter().collect())).unwrap_or_default()
}

type Spans = Vec<(usize, String)>;

/// How many children the root has, those holding groups and those that are twins.
fn group_spans(text: &str) -> Option<(usize, [Spans; 2])> {
    let mut reader = Reader::from_str(text);
    let (mut n, mut depth, mut start, mut fallback) = (0usize, 0usize, 0usize, 0usize);
    // A group, one in the fallback for other programs, and an object TuraExcel reads instead.
    let (mut group, mut spare, mut read) = (false, false, false);
    // The twin of a control, and how many anchors there are.
    let (mut twin, mut anchors) = (false, 0usize);
    let mut decls: Vec<(String, String)> = vec![];
    let mut out = [vec![], vec![]];
    loop {
        let at = usize::try_from(reader.buffer_position()).ok()?;
        let (e, opens) = match reader.read_event().ok()? {
            Event::Eof => return Some((n, out)),
            Event::Start(e) => (Some(e), true),
            Event::Empty(e) => (Some(e), false),
            Event::End(e) => {
                depth = depth.checked_sub(1)?;
                if fallback > depth {
                    fallback = 0;
                }
                drop(e);
                (None, false)
            }
            _ => continue,
        };
        if let Some(e) = &e {
            if depth == 0 {
                decls = e
                    .attributes()
                    .with_checks(false)
                    .flatten()
                    .filter(|a| a.key.as_ref().starts_with("xmlns") || a.key.local_name().as_ref() == "Ignorable")
                    .filter(|a| !a.value.contains('"'))
                    .map(|a| (a.key.as_ref().to_string(), a.value.to_string()))
                    .collect();
            }
            if depth == 1 {
                (start, group, spare, read) = (at, false, false, false);
                (twin, anchors) = (false, 0);
            }
            match e.local_name().as_ref() {
                "grpSp" if fallback == 0 => group = true,
                "grpSp" => spare = true,
                "graphicFrame" | "m" if fallback == 0 => read = true,
                "Fallback" if fallback == 0 && opens => fallback = depth + 1,
                "compatExt" => twin = true,
                "twoCellAnchor" | "oneCellAnchor" | "absoluteAnchor" => anchors += 1,
                _ => {}
            }
            depth += usize::from(opens);
        }
        if depth == 1 && (e.is_none() || !opens) {
            let group = group || (spare && !read);
            if group || (twin && anchors == 1) {
                let end = usize::try_from(reader.buffer_position()).ok()?;
                let [groups, twins] = &mut out;
                let list = if group { groups } else { twins };
                list.push((n, with_decls(text.get(start..end)?, &decls)));
            }
            n += 1;
        }
    }
}

/// A group without its slicers, and their names.
fn without_slicers(x: String) -> (String, Vec<String>) {
    struct Open {
        start: usize,
        group: bool,
        slicer: Option<String>,
    }
    let mut reader = Reader::from_str(&x);
    let mut open: Vec<Open> = vec![];
    let (mut cuts, mut names) = (vec![], vec![]);
    while let Ok(start) = usize::try_from(reader.buffer_position()) {
        match reader.read_event() {
            Ok(Event::Start(e)) => open.push(Open { start, group: e.local_name().as_ref() == "grpSp", slicer: None }),
            Ok(Event::Empty(e)) => {
                let kind = match e.local_name().as_ref() {
                    "slicer" => "slicer",
                    "timeslicer" => "timeline",
                    _ => continue,
                };
                // The member of the innermost group that shows it.
                if let Some(i) = open.iter().rposition(|o| o.group)
                    && let Some(member) = open.get_mut(i + 1)
                {
                    member.slicer = Some(format!("{kind} \"{}\"", attr_of(&e, "name").unwrap_or_default()));
                }
            }
            Ok(Event::End(_)) => {
                if let Some(Open { start, slicer: Some(name), .. }) = open.pop()
                    && let Ok(end) = usize::try_from(reader.buffer_position())
                {
                    cuts.push((start, end));
                    names.push(name);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => {}
        }
    }
    if cuts.is_empty() {
        return (x, names);
    }
    let mut out = String::with_capacity(x.len());
    let mut last = 0;
    for (a, b) in cuts {
        out.push_str(x.get(last..a).unwrap_or(""));
        last = b;
    }
    out.push_str(x.get(last..).unwrap_or(""));
    (out, names)
}

/// The charts of a group: their relationship ids, and the names the drawing gives them.
fn frames(e: &xml::El, out: &mut Vec<(String, String)>) {
    if e.name == "graphicFrame" {
        let chart = e.path(&["graphic", "graphicData"]).and_then(|d| d.child("chart"));
        if let Some(id) = chart.and_then(|c| c.attr("id")) {
            let name = e.path(&["nvGraphicFramePr", "cNvPr"]).and_then(|c| c.attr("name")).unwrap_or("");
            out.push((id.to_string(), name.to_string()));
        }
    }
    e.children.iter().for_each(|c| frames(c, out));
}

fn blank_chart() -> Chart {
    Chart {
        id: 0,
        kind: ChartKind::ColumnClustered,
        anchor: Anchor::default(),
        title: None,
        series: vec![],
        legend: LegendPos::None,
        data_labels: false,
        data_table: None,
        gridlines: false,
        style: 2,
        hole_size: 75,
        first_slice_angle: 0,
        x_title: None,
        y_title: None,
        source: None,
        by_rows: false,
        pivot: None,
        x_number_format: None,
        axes: Default::default(),
        link: None,
        file: Default::default(),
    }
}

fn is_chart(r: &PreservedRel) -> bool {
    !r.external && is_kind(r, &["chart", "chartex"])
}

/// What a group brings with it.
#[derive(Default)]
struct Found {
    rels: Vec<PreservedRel>,
    parts: Vec<PreservedPart>,
    charts: Vec<PreservedChart>,
}

impl Found {
    /// Puts `group` into `p` with what it needs.
    fn join(self, p: &mut Preserved, group: PreservedGroup) {
        p.group_rels.extend(self.rels);
        p.parts.extend(self.parts);
        p.charts.extend(self.charts);
        for was in group_refs(&group.xml) {
            if !p.refs.iter().any(|r| r.was == was) {
                p.refs.push(PreservedRef { now: was.clone(), was });
            }
        }
        p.groups.push(group);
    }
}

impl KeptReader {
    /// Keeps the groups of objects read from the drawing of `sheet` (`Ctx::groups`), and notes
    /// the rows and columns the sheet's kept objects are on.
    pub fn groups(&mut self, cx: &mut Ctx<'_>, sheet: &mut Sheet) {
        let mut read = std::mem::take(&mut cx.groups);
        let anchored = |p: &Preserved| p.vml.is_some() || p.elements.iter().any(|e| e.slot == "controls" || e.slot == "oleObjects");
        let nothing = read.items.is_empty() && read.slicers.is_empty() && read.lost == 0 && read.twins.is_empty();
        if nothing && !sheet.preserved.as_deref().is_some_and(anchored) {
            return;
        }
        let mut p = sheet.preserved.as_deref().cloned().unwrap_or_default();
        let name = sheet.name.clone();
        let twins = read.kept_twins(p.vml.as_ref());
        if read.lost > 0 {
            let what = if read.lost == 1 { "a group of objects".to_string() } else { format!("{} groups of objects", read.lost) };
            cx.warn(format!("sheet \"{name}\": {what} can't be kept in this file and was dropped"));
            p.lost.push(what);
        }
        for s in read.slicers {
            cx.warn(format!("sheet \"{name}\": the {s} is in a group, where it is not supported; it was dropped"));
            p.lost.push(s);
        }
        let (rels, damaged) = match raw_rels(cx, &read.part) {
            Ok(rels) => (rels, None),
            Err(why) => (vec![], Some(why)),
        };
        for (id, xml) in twins {
            match damaged.clone().map_or_else(|| self.group(cx, &p, &rels, &xml), Err) {
                Ok(found) => found.join(&mut p, PreservedGroup { id, control: true, xml, size: None }),
                Err(why) => {
                    cx.warn(format!("sheet \"{name}\": the place of a form control or embedded object among the other objects can't be kept: {why}"))
                }
            }
        }
        let (mut kept, mut charts) = (0usize, vec![]);
        for (id, xml) in read.items {
            let titles = titles(cx, &rels, &xml);
            match damaged.clone().map_or_else(|| self.group(cx, &p, &rels, &xml), Err) {
                Ok(found) => {
                    kept += 1;
                    charts.extend(titles);
                    found.join(&mut p, PreservedGroup { id, control: false, size: group_size(&xml, sheet), xml });
                }
                Err(why) => {
                    let what = match titles.as_slice() {
                        [] => "a group of objects".to_string(),
                        [one] => format!("a group of objects with the chart {one}"),
                        many => format!("a group of objects with the charts {}", many.join(", ")),
                    };
                    cx.warn(format!("sheet \"{name}\": {what} was dropped: {why}"));
                    if count(&xml, "hlinkClick") + count(&xml, "hlinkHover") > 0 {
                        cx.lost_links.push(LostLink { object: None, at: what.clone() });
                    }
                    p.lost.push(what);
                }
            }
        }
        if kept > 0 {
            let what = if kept == 1 {
                "a group of objects is not shown; it is kept for saving".to_string()
            } else {
                format!("{kept} groups of objects are not shown; they are kept for saving")
            };
            let charts = match charts.as_slice() {
                [] => String::new(),
                [one] => format!(", with the chart {one}"),
                many => format!(", with the charts {}", many.join(", ")),
            };
            cx.warn(format!("sheet \"{name}\": {what}{charts}"));
        }
        let [mut cols, mut rows] = [BTreeSet::new(), BTreeSet::new()];
        {
            let mut add = |[col, row]: [u32; 2]| {
                cols.insert(col);
                rows.insert(row);
            };
            let elements = p.elements.iter().filter(|e| e.slot == "controls" || e.slot == "oleObjects").map(|e| &e.xml);
            elements.chain(p.groups.iter().map(|g| &g.xml)).for_each(|x| anchor_lines(x, &mut add));
            if let Some(v) = &p.vml {
                vml_lines(&String::from_utf8_lossy(&v.data), &mut add);
            }
        }
        let lines = |set: BTreeSet<u32>| set.into_iter().map(|n| PreservedLine { was: n, now: n, cut: false }).collect();
        (p.cols, p.rows) = (lines(cols), lines(rows));
        sheet.preserved = (!p.is_empty()).then(|| Arc::new(p));
    }

    /// What the group `xml` needs that `p` hasn't yet, all or nothing.
    fn group(&mut self, cx: &mut Ctx<'_>, p: &Preserved, rels: &[PreservedRel], xml: &str) -> Result<Found, String> {
        self.budget = self.budget.checked_sub(xml.len()).ok_or("it is too large")?;
        let mut ids: Vec<String> = vec![];
        map_rel_ids(xml, &mut |id| {
            ids.push(id.to_string());
            Some(id.to_string())
        })
        .ok_or("its XML is damaged")?;
        let mut found = Found::default();
        let mut seen: HashSet<String> = p.parts.iter().map(|q| normalize(&q.name)).collect();
        let mut queue = VecDeque::from(ids);
        while let Some(id) = queue.pop_front() {
            if p.group_rels.iter().chain(&found.rels).any(|r| r.id == id) {
                continue;
            }
            let rel = rels.iter().find(|r| r.id == id).ok_or("it refers to a missing relationship")?;
            if is_chart(rel) {
                if !p.charts.iter().chain(&found.charts).any(|k| k.id == 0 && same_part(&k.part, &rel.target)) {
                    found.charts.push(self.grouped_chart(cx, rel)?);
                }
            } else {
                let parts = self.closure(cx, rel, &seen, &[])?;
                // The drawing of a diagram hangs off this drawing too, and the diagram's data names it.
                for q in parts.iter().filter(|_| is_kind(rel, &["diagramData"])) {
                    let drawing = xml::first_start(&q.data, "dataModelExt").and_then(|e| e.attr("relId").map(str::to_string));
                    queue.extend(drawing.filter(|id| rels.iter().any(|r| r.id == *id)));
                }
                seen.extend(parts.iter().map(|q| normalize(&q.name)));
                found.parts.extend(parts);
            }
            found.rels.push(rel.clone());
        }
        Ok(found)
    }

    fn grouped_chart(&mut self, cx: &mut Ctx<'_>, rel: &PreservedRel) -> Result<PreservedChart, String> {
        let graph = if is_kind(rel, &["chartex"]) { CHARTEX_GRAPH } else { CHART_GRAPH };
        let parts = self.closure(cx, rel, &HashSet::new(), graph)?;
        chart_part(&rel.target, parts, is_kind(rel, &["chartex"]), &mut crate::chart::ChartReadBudget::new())
            .ok_or_else(|| format!("{} is damaged", rel.target))
    }
}

/// The chart part `name` among `parts`, for a chart the model doesn't have (`newer`: of the newer
/// kinds). `None` when it is damaged.
pub(super) fn chart_part(name: &str, parts: Vec<PreservedPart>, newer: bool, budget: &mut crate::chart::ChartReadBudget) -> Option<PreservedChart> {
    let root = xml::parse(&parts.iter().find(|q| same_part(&q.name, name))?.data).ok()?;
    let chart = if newer { None } else { crate::chart::read_chart_with_budget(&root, budget).map(|(ch, _)| unplaced(&ch)) };
    Some(PreservedChart { id: 0, chart: chart.unwrap_or_else(blank_chart), sources: vec![], part: name.to_string(), parts })
}

/// The charts in a group, named by their titles where they have one.
fn titles(cx: &mut Ctx<'_>, rels: &[PreservedRel], x: &str) -> Vec<String> {
    let mut found = vec![];
    if let Ok(root) = xml::parse(x.as_bytes()) {
        frames(&root, &mut found);
    }
    let title = |cx: &mut Ctx<'_>, id: &str| {
        let root = cx.pkg.read_xml(&rels.iter().find(|r| r.id == id)?.target).ok().flatten()?;
        let mut text = String::new();
        plain_text(root.path(&["chart", "title", "tx"])?, &mut text);
        Some(text.trim().to_string()).filter(|t| !t.is_empty())
    };
    found.into_iter().map(|(id, name)| format!("\"{}\"", title(cx, &id).unwrap_or(name))).collect()
}

/// The text of a title, of rich text or of the cell it is linked to.
fn plain_text(e: &xml::El, out: &mut String) {
    if matches!(e.name.as_str(), "t" | "v") {
        out.push_str(&e.text);
    }
    e.children.iter().for_each(|c| plain_text(c, out));
}

/// Calls `visit` with the elements of a chart of the newer kinds that hold a formula.
fn each_formula(e: &mut El, visit: &mut dyn FnMut(&mut El)) {
    if e.child(Local("f")).is_some() {
        visit(e);
    }
    e.elements_mut().for_each(|c| each_formula(c, visit));
}

fn chartex_tree(k: &PreservedChart) -> Option<El> {
    let q = k.parts.iter().find(|q| same_part(&q.name, &k.part))?;
    if k.id != 0 || !q.content_type.eq_ignore_ascii_case(CT_CHARTEX) {
        return None;
    }
    craft_xml::parse(&q.data).ok()
}

/// The newer kinds of chart refer to their cells by hidden names (`names`: the name in lower
/// case, its sheet, what it stands for): notes what they are, since the names are written anew.
pub fn resolve_kept_charts(wb: &mut Workbook, names: &[(String, Option<usize>, String)]) {
    for si in 0..wb.sheets.len() {
        let resolved = wb.sheet(si).and_then(|s| resolved(s.preserved.as_deref()?, Some(si), names));
        if let Some(sheet) = wb.sheet_mut(si).filter(|_| resolved.is_some()) {
            sheet.preserved = resolved;
        }
    }
    if let Some(p) = wb.preserved.as_deref().and_then(|p| resolved(p, None, names)) {
        wb.preserved = Some(p);
    }
}

/// `p`, kept for a sheet or the workbook, with what its charts of the newer kinds read.
fn resolved(p: &Preserved, sheet: Option<usize>, names: &[(String, Option<usize>, String)]) -> Option<Arc<Preserved>> {
    let mut charts = p.charts.clone();
    let mut any = false;
    for k in &mut charts {
        let Some(mut root) = chartex_tree(k) else { continue };
        any = true;
        each_formula(&mut root, &mut |e| {
            let text = e.child(Local("f")).map(|f| f.text().trim().to_string()).unwrap_or_default();
            let name = text.strip_prefix(turaexcel_formula::WORKBOOK_NAME_PREFIX).unwrap_or(&text);
            let find = |scope| names.iter().find(|(n, s, _)| n.eq_ignore_ascii_case(name) && *s == scope);
            let formula =
                find(sheet).or_else(|| find(None)).map_or_else(|| crate::chart::chart_ref_from_file(&text), |(_, _, formula)| formula.clone());
            k.sources.push(PreservedChartSource { formula, seen: None });
        });
    }
    any.then(|| Arc::new(Preserved { charts, ..p.clone() }))
}

// ---------------------------------------------------------------- writing

/// A kept group as it is written.
pub struct KeptGroup {
    /// Its id among those of the sheet's objects.
    pub id: u32,
    pub xml: String,
}

impl SheetKept<'_> {
    pub fn has_groups(&self) -> bool {
        self.p.is_some_and(|p| !p.groups.is_empty())
    }

    /// The sheet's groups, after writing their charts and adding what they refer to to the
    /// relationships of the drawing, which has no others yet.
    pub fn groups(&self, wb: &Workbook, si: usize, rels: &mut Rels, out: &mut Out) -> Vec<KeptGroup> {
        let Some(p) = self.p else { return vec![] };
        let mut written: HashMap<String, String> = HashMap::new();
        for r in &p.group_rels {
            let target = if is_chart(r) {
                let part = normalize(&r.target);
                if let Some(name) = written.get(&part) {
                    Some(name.clone())
                } else if let Some(k) = p.charts.iter().find(|k| k.id == 0 && same_part(&k.part, &r.target)) {
                    out.charts += 1;
                    let newer = r.rel_type.eq_ignore_ascii_case(REL_CHARTEX);
                    let name = format!("xl/charts/{}{}.xml", if newer { "chartEx" } else { "chart" }, out.charts);
                    let changed = chart_now(wb, si, k, out);
                    write_chart_parts(k, changed, &name, out);
                    written.insert(part, format!("/{name}"));
                    Some(format!("/{name}"))
                } else {
                    None
                }
            } else {
                rel_target(r, &self.names)
            };
            if let Some(target) = target {
                rels.add_kept(&r.id, &r.rel_type, &target, r.external);
            }
        }
        let Some(sheet) = wb.sheet(si) else { return vec![] };
        let now = |g: &PreservedGroup| {
            let xml = self.follow.element(&g.xml);
            let xml = g.size.map_or(xml.clone(), |size| sized(xml, sheet, size)).into_owned();
            self.renumbered(xml, g.control)
        };
        p.groups.iter().map(|g| KeptGroup { id: g.id, xml: now(g) }).collect()
    }
}

/// The part of a chart the model doesn't have, as edits of the workbook left it; `None` when it
/// stays as it is.
pub(super) fn chart_now(wb: &Workbook, si: usize, k: &PreservedChart, out: &mut Out) -> Option<Vec<u8>> {
    let newer = k.parts.iter().any(|q| same_part(&q.name, &k.part) && q.content_type.eq_ignore_ascii_case(CT_CHARTEX));
    if newer { follow_chartex(wb, si, k, &mut out.chart_names) } else { follow(wb, si, k, &out.book_name) }
}

/// A chart of the newer kinds with a fresh hidden name for each of its formulas (added to
/// `names`), and without the stored values of cells that hold others now.
fn follow_chartex(wb: &Workbook, si: usize, k: &PreservedChart, names: &mut Vec<String>) -> Option<Vec<u8>> {
    let mut root = chartex_tree(k)?;
    let mut sources = k.sources.iter();
    each_formula(&mut root, &mut |e| {
        let Some(source) = sources.next() else { return };
        if let Some(f) = e.child_mut(Local("f")) {
            f.children = vec![Node::Text(format!("{NAME_PREFIX}{}", names.len()))];
            names.push(source.formula.clone());
        }
        if !unchanged(wb, si, source) {
            e.children.retain(|c| !matches!(c, Node::El(x) if x.local() == "lvl"));
            let first = || crate::chart::ref_values(wb, si, &source.formula)?.into_iter().next();
            if let Some(v) = e.child_mut(Local("v")) {
                v.children = vec![Node::Text(first().map(|v| v.display()).unwrap_or_default())];
            }
        }
    });
    Some(written(&root))
}

/// The drawing `text` with the kept XML of `items` in place of their marks ([`mark`]). An item
/// doesn't repeat the namespaces the drawing declares, and declares those it uses beside them.
pub(crate) fn place_kept(text: &str, items: &[&str]) -> String {
    let head = text.find("wsDr").and_then(|i| Some((i, i + text.get(i..)?.find('>')?))).and_then(|(a, b)| text.get(a..b)).unwrap_or("");
    let decls: Vec<String> =
        head.split_ascii_whitespace().filter(|a| a.starts_with("xmlns")).map(|a| format!(" {}", a.trim_end_matches('/'))).collect();
    let known: Vec<&str> = decls.iter().filter_map(|d| d.trim_start().strip_prefix("xmlns:")?.split('=').next()).collect();
    let tag = format!("<{MARK}");
    let mut pieces = text.split(&tag);
    let mut out = pieces.next().unwrap_or("").to_string();
    for piece in pieces {
        let (i, rest) = piece.split_once("/>").unwrap_or((piece, ""));
        let xml = i.parse::<usize>().ok().and_then(|i| items.get(i)).copied().unwrap_or("");
        let end = xml.find('>').unwrap_or(xml.len());
        let (tag, inner) = xml.split_at_checked(end).unwrap_or((xml, ""));
        let tag = decls.iter().fold(tag.to_string(), |tag, d| tag.replace(d.as_str(), ""));
        let missing: Vec<_> = undeclared(xml, &known).into_iter().map(|p| (format!("xmlns:{p}"), namespace(&p))).collect();
        out.push_str(&with_decls(&format!("{tag}{inner}"), &missing));
        out.push_str(rest);
    }
    out
}

/// The prefixes of names in `xml` that neither it nor what it is put in, which has `known`, declares.
pub(crate) fn undeclared(xml: &str, known: &[&str]) -> BTreeSet<String> {
    let mut reader = Reader::from_str(xml);
    let mut missing = BTreeSet::new();
    // The prefixes each open element declares, and how many of those declare each.
    let mut open: Vec<Vec<String>> = vec![];
    let mut declared: HashMap<String, usize> = known.iter().map(|p| (p.to_string(), 1)).collect();
    let close = |own: Option<Vec<String>>, declared: &mut HashMap<String, usize>| {
        for prefix in own.unwrap_or_default() {
            declared.entry(prefix).and_modify(|n| *n = n.saturating_sub(1));
        }
    };
    loop {
        let (e, opens) = match reader.read_event() {
            Ok(Event::Start(e)) => (e, true),
            Ok(Event::Empty(e)) => (e, false),
            Ok(Event::End(_)) => {
                close(open.pop(), &mut declared);
                continue;
            }
            Ok(Event::Eof) | Err(_) => return missing,
            Ok(_) => continue,
        };
        let name = e.name();
        let names: Vec<String> = e.attributes().with_checks(false).flatten().map(|a| a.key.as_ref().to_string()).collect();
        let own: Vec<String> = names.iter().filter_map(|n| n.strip_prefix("xmlns:")).map(str::to_string).collect();
        own.iter().for_each(|p| *declared.entry(p.clone()).or_default() += 1);
        open.push(own);
        for prefix in names.iter().map(String::as_str).chain([name.as_ref()]).filter_map(|n| Some(n.split_once(':')?.0)) {
            let there = matches!(prefix, "xmlns" | "xml") || declared.get(prefix).is_some_and(|n| *n > 0);
            if !there && !prefix.is_empty() && prefix.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.')) {
                missing.insert(prefix.to_string());
            }
        }
        if !opens {
            close(open.pop(), &mut declared);
        }
    }
}

/// The namespace `prefix` usually stands for. For any other, which the source used without saying
/// what it means, a name that means nothing: without one the whole drawing can't be read.
fn namespace(prefix: &str) -> String {
    let usual = craft_xlsx::ns::NAMESPACES.iter().find(|(p, _)| *p == prefix);
    usual.map_or_else(|| format!("urn:undeclared:{prefix}"), |(_, ns)| ns.to_string())
}

const MARK: &str = "xdr:kept";

/// The element that stands for kept XML while the drawing is written.
pub(crate) fn mark(i: usize) -> El {
    El::new(format!("{MARK}{i}"))
}
