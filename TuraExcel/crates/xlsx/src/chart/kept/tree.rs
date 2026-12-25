//! The XML tree of a kept chart part: finding its pieces, and putting elements where the schema
//! has them.

use craft_xml::{El, Local, Node};

const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

pub(super) const CHART_SPACE: &[&str] = &[
    "date1904",
    "lang",
    "roundedCorners",
    "AlternateContent",
    "style",
    "clrMapOvr",
    "pivotSource",
    "protection",
    "chart",
    "spPr",
    "txPr",
    "externalData",
    "printSettings",
    "userShapes",
    "extLst",
];
pub(super) const CHART: &[&str] = &[
    "title",
    "autoTitleDeleted",
    "pivotFmts",
    "view3D",
    "floor",
    "sideWall",
    "backWall",
    "plotArea",
    "legend",
    "plotVisOnly",
    "dispBlanksAs",
    "showDLblsOverMax",
    "extLst",
];
pub(super) const GROUP: &[&str] = &[
    "barDir",
    "ofPieType",
    "scatterStyle",
    "radarStyle",
    "grouping",
    "varyColors",
    "ser",
    "dLbls",
    "gapWidth",
    "gapDepth",
    "splitType",
    "splitPos",
    "custSplit",
    "secondPieSize",
    "overlap",
    "shape",
    "serLines",
    "dropLines",
    "hiLowLines",
    "upDownBars",
    "marker",
    "smooth",
    "firstSliceAng",
    "holeSize",
    "bubble3D",
    "bubbleScale",
    "showNegBubbles",
    "sizeRepresents",
    "axId",
    "extLst",
];
pub(super) const SERIES: &[&str] = &[
    "idx",
    "order",
    "tx",
    "spPr",
    "invertIfNegative",
    "pictureOptions",
    "explosion",
    "marker",
    "dPt",
    "dLbls",
    "trendline",
    "errBars",
    "cat",
    "xVal",
    "val",
    "yVal",
    "smooth",
    "shape",
    "bubbleSize",
    "bubble3D",
    "extLst",
];
pub(super) const AXIS: &[&str] = &[
    "axId",
    "scaling",
    "delete",
    "axPos",
    "majorGridlines",
    "minorGridlines",
    "title",
    "numFmt",
    "majorTickMark",
    "minorTickMark",
    "tickLblPos",
    "spPr",
    "txPr",
    "crossAx",
    "crosses",
    "crossesAt",
    "crossBetween",
    "majorUnit",
    "minorUnit",
    "dispUnits",
    "extLst",
];
/// The children of an axis' `c:scaling`, in schema order.
pub(super) const SCALING: &[&str] = &["logBase", "orientation", "max", "min", "extLst"];
pub(super) const LABELS: &[&str] = &[
    "dLbl",
    "numFmt",
    "spPr",
    "txPr",
    "dLblPos",
    "showLegendKey",
    "showVal",
    "showCatName",
    "showSerName",
    "showPercent",
    "showBubbleSize",
    "separator",
    "showLeaderLines",
    "leaderLines",
    "extLst",
];
pub(super) const LEGEND: &[&str] = &["legendPos", "legendEntry", "layout", "overlay", "spPr", "txPr", "extLst"];
pub(super) const TITLE: &[&str] = &["tx", "layout", "overlay", "spPr", "txPr", "extLst"];
pub(super) const DATA_TABLE: &[&str] = &["showHorzBorder", "showVertBorder", "showOutline", "showKeys", "spPr", "txPr", "extLst"];
pub(super) const TRENDLINE: &[&str] =
    &["name", "spPr", "trendlineType", "order", "period", "forward", "backward", "intercept", "dispRSqr", "dispEq", "trendlineLbl", "extLst"];
pub(super) const CACHE: &[&str] = &["formatCode", "ptCount", "pt", "lvl", "extLst"];

pub(crate) fn kid<'a>(e: &'a El, name: &str) -> Option<&'a El> {
    e.child(Local(name))
}

pub(super) fn has(e: &El, name: &str) -> bool {
    kid(e, name).is_some()
}

pub(super) fn val<'a>(e: &'a El, name: &str) -> Option<&'a str> {
    kid(e, name)?.attr("val")
}

/// Name `local` with the prefix `like` has.
pub(crate) fn named(like: &El, local: &str) -> String {
    let prefix = like.prefix();
    if prefix.is_empty() { local.to_string() } else { format!("{prefix}:{local}") }
}

/// Takes every child called `name` out.
pub(crate) fn take(e: &mut El, name: &str) -> Vec<El> {
    let mut out = vec![];
    e.children = std::mem::take(&mut e.children)
        .into_iter()
        .filter_map(|c| match c {
            Node::El(x) if x.local() == name => {
                out.push(x);
                None
            }
            c => Some(c),
        })
        .collect();
    out
}

/// Adds `child` where the schema's sequence `order` has it: after the children of its name and
/// of those that come before it.
pub(crate) fn place(parent: &mut El, child: El, order: &[&str]) {
    let rank = |e: &El| order.iter().position(|n| *n == e.local());
    let mine = rank(&child);
    let after = parent.children.iter().rposition(|c| matches!(c, Node::El(x) if rank(x).is_some_and(|r| mine.is_none_or(|m| r <= m))));
    parent.children.insert(after.map_or(0, |i| i + 1), Node::El(child));
}

/// Puts `child` in place of the children of its name.
pub(crate) fn put(parent: &mut El, child: El, order: &[&str]) {
    take(parent, child.local());
    place(parent, child, order);
}

/// Sets `<name val="…"/>` in `parent`.
pub(super) fn set_val(parent: &mut El, name: &str, value: &str, order: &[&str]) {
    match parent.child_mut(Local(name)) {
        Some(e) => e.set_attr("val", value),
        None => {
            let e = El::new(named(parent, name)).with_attr("val", value);
            place(parent, e, order);
        }
    }
}

pub(super) fn set_flag(parent: &mut El, name: &str, on: bool, order: &[&str]) {
    set_val(parent, name, if on { "1" } else { "0" }, order);
}

pub(super) fn set_text(e: &mut El, text: &str) {
    e.children = vec![Node::Text(text.to_string())];
}

/// The namespaces of a chart part: what new elements need to declare themselves.
pub(super) struct Names {
    chart: String,
    declared: bool,
}

impl Names {
    pub(super) fn of(root: &El) -> Names {
        let key = if root.prefix().is_empty() { "xmlns".to_string() } else { format!("xmlns:{}", root.prefix()) };
        let chart = root.attr(&key).unwrap_or("http://schemas.openxmlformats.org/drawingml/2006/chart").to_string();
        let declared = root.attr("xmlns:c") == Some(chart.as_str()) && root.attr("xmlns:a") == Some(DRAWING);
        Names { chart, declared }
    }

    /// The element `xml` describes, its names written with the prefixes `c` and `a`.
    pub(super) fn element(&self, xml: &str) -> Option<El> {
        let wrapped = format!(r#"<x xmlns:c="{}" xmlns:a="{}">{xml}</x>"#, craft_xml::esc_attr(&self.chart), DRAWING);
        let mut e = craft_xml::parse(wrapped.as_bytes()).ok()?.elements().next()?.clone();
        self.declare(&mut e);
        Some(e)
    }

    /// Makes `e`, with names written as above, fit to go anywhere in the part.
    pub(super) fn declare(&self, e: &mut El) {
        if !self.declared {
            e.set_attr("xmlns:c", &self.chart);
            e.set_attr("xmlns:a", DRAWING);
        }
    }
}

pub(super) fn plot_of(root: &El) -> Option<&El> {
    root.path(&[Local("chart"), Local("plotArea")])
}

pub(super) fn plot_mut(root: &mut El) -> Option<&mut El> {
    root.child_mut(Local("chart"))?.child_mut(Local("plotArea"))
}

pub(super) fn is_group(e: &El) -> bool {
    e.local().ends_with("Chart")
}

pub(super) fn is_axis(e: &El) -> bool {
    matches!(e.local(), "catAx" | "dateAx" | "valAx" | "serAx")
}

/// The flat group a group element stands for (`bar3DChart` → `barChart`).
pub(super) fn base(group: &str) -> String {
    group.replace("3D", "")
}

pub(super) fn axis_ids(group: &El) -> Vec<String> {
    group.children(Local("axId")).filter_map(|a| a.attr("val")).map(str::to_string).collect()
}

/// Where a series is: its group among the plot area's children, and its place in the group.
pub(super) type Place = (usize, usize);

/// The series in the order the reader lists them.
pub(super) fn series_places(root: &El) -> Vec<Place> {
    let mut found = vec![];
    for (g, group) in plot_of(root).into_iter().flat_map(|p| p.children.iter().enumerate()) {
        let Node::El(group) = group else { continue };
        if !is_group(group) {
            continue;
        }
        for (s, ser) in group.children.iter().enumerate() {
            if let Node::El(ser) = ser
                && ser.local() == "ser"
            {
                found.push((val(ser, "order").and_then(|v| v.parse::<u32>().ok()), (g, s)));
            }
        }
    }
    if found.iter().all(|(order, _)| order.is_some()) {
        found.sort_by_key(|(order, _)| *order);
    }
    found.into_iter().map(|(_, at)| at).collect()
}

/// The group and the series at `place`.
pub(super) fn series_at(root: &El, (g, s): Place) -> Option<(&El, &El)> {
    let Node::El(group) = plot_of(root)?.children.get(g)? else { return None };
    let Node::El(ser) = group.children.get(s)? else { return None };
    Some((group, ser))
}

pub(super) fn series_at_mut(root: &mut El, (g, s): Place) -> Option<&mut El> {
    let Node::El(group) = plot_mut(root)?.children.get_mut(g)? else { return None };
    let Node::El(ser) = group.children.get_mut(s)? else { return None };
    Some(ser)
}

/// Writes `text` as the text of a title element (or a label's), in the formatting it has.
pub(super) fn set_title_text(title: &mut El, text: &str) {
    let at = title.children.iter().position(|c| matches!(c, Node::El(x) if x.local() == "tx"));
    // A title that shows a cell or an automatic text has its formatting in `txPr`.
    let rich = take(title, "tx").into_iter().find_map(|tx| kid(&tx, "rich").cloned());
    let typed = rich.is_some();
    let old = rich.or_else(|| take(title, "txPr").into_iter().next());
    let like = old.as_ref().and_then(|r| r.elements().next()).cloned().unwrap_or_else(|| El::new("a:p"));
    let new = |n: &str| {
        let mut e = El::new(named(&like, n));
        if old.is_none() {
            e.set_attr("xmlns:a", DRAWING);
        }
        e
    };
    let mut rich = El::new(named(title, "rich"));
    for n in ["bodyPr", "lstStyle"] {
        rich.push(old.as_ref().and_then(|r| kid(r, n)).cloned().unwrap_or_else(|| new(n)));
    }
    let paragraphs: Vec<&El> = old.iter().flat_map(|r| r.children(Local("p"))).collect();
    for (i, line) in text.split('\n').enumerate() {
        let was = paragraphs.get(i).or(paragraphs.last()).copied();
        let props = was.and_then(|p| kid(p, "pPr"));
        let mut p = new("p");
        p.children.extend(props.cloned().map(Node::El));
        let mut run = new("r");
        let own = was.and_then(|p| kid(p, "r")).and_then(|r| kid(r, "rPr"));
        if let Some(format) = own.or_else(|| props.and_then(|p| kid(p, "defRPr")).filter(|_| !typed)) {
            run.push(El { name: named(&like, "rPr"), ..format.clone() });
        }
        run.push(new("t").with_text(line));
        p.push(run);
        rich.push(p);
    }
    let tx = El::new(named(title, "tx")).with_child(rich);
    match at {
        Some(i) => title.children.insert(i.min(title.children.len()), Node::El(tx)),
        None => place(title, tx, TITLE),
    }
}
