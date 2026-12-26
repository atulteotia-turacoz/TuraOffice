//! Chart sheets: a tab that holds one chart filling it. In the file a chart sheet is a
//! `<chartsheet>` part (`xl/chartsheets/sheetN.xml`) whose drawing has one `xdr:absoluteAnchor`
//! with the chart's frame.
//!
//! A chart sheet with one chart TuraExcel reads (and no other objects, comments or header and
//! footer pictures) is read into a [`Sheet`] with `chart_sheet` set; any other chart sheet is kept
//! as it is and written back in its place (see `passthrough`).

use std::fmt::Write as _;

use turaexcel_model::{Anchor, AnchorMode, Chart, Orientation, Sheet, Workbook};

use crate::IoError;
use crate::read::Ctx;
use crate::write::{CT_DRAWING, Out, Rels};
use crate::xml::{El, esc, esc_attr};

pub const CT_CHARTSHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml";
const NS_MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const EMU_PER_PX: f64 = 9525.0;
/// The size Excel gives a new chart sheet's chart (a landscape Letter page less its margins), in
/// pixels.
pub const PAGE_CHART: (f32, f32) = (912.0, 632.0);

// ---------------------------------------------------------------- reading

/// The chart sheet in `part` as a sheet named `name`, or `None` when it isn't one TuraExcel models
/// (it is then kept as it is). Reading it adds its chart part to `cx.chart_parts`, so the caller
/// keeps the chart's own XML as for a worksheet's chart.
pub(crate) fn read(cx: &mut Ctx<'_>, part: &str, name: &str) -> Result<Option<Sheet>, IoError> {
    let Some(root) = cx.optional_xml(part)? else { return Ok(None) };
    let rels = cx.pkg.rels(part)?;
    let Some(rid) = root.child("drawing").and_then(|d| d.attr("id")) else { return Ok(None) };
    let Some(drawing) = rels.iter().find(|r| r.id == rid && r.kind == "drawing" && !r.external) else { return Ok(None) };
    // What the model has no place for keeps the whole chart sheet as it is: other relationships
    // (comments, header and footer pictures, a picture behind the chart…) and elements.
    let modelled = ["sheetPr", "sheetViews", "pageMargins", "pageSetup", "headerFooter", "drawing"];
    if rels.iter().any(|r| r.id != rid && r.kind != "printerSettings") || root.children.iter().any(|e| !modelled.contains(&e.name.as_str())) {
        return Ok(None);
    }
    if !one_plain_chart(cx, &drawing.target)? {
        return Ok(None);
    }
    let mut sheet = Sheet::new(name);
    crate::drawing::read_drawing(cx, &drawing.target, &mut sheet)?;
    if sheet.charts.len() != 1 || !(sheet.images.is_empty() && sheet.shapes.is_empty()) {
        // Checked above; a chart TuraExcel can't read was told by the drawing reader.
        cx.chart_parts.clear();
        return Ok(None);
    }
    sheet.chart_sheet = true;
    if let Some(ch) = sheet.charts.first_mut() {
        ch.anchor = Anchor { width: ch.anchor.width, height: ch.anchor.height, mode: AnchorMode::Absolute, ..Anchor::default() };
    }
    read_view(&root, cx, &mut sheet);
    read_print(&root, &mut sheet);
    Ok(Some(sheet))
}

/// Whether the drawing `part` holds one frame of a chart TuraExcel reads, and nothing else.
fn one_plain_chart(cx: &mut Ctx<'_>, part: &str) -> Result<bool, IoError> {
    let Some(root) = cx.optional_xml(part)? else { return Ok(false) };
    let [anchor] = root.children.as_slice() else { return Ok(false) };
    if !matches!(anchor.name.as_str(), "absoluteAnchor" | "oneCellAnchor" | "twoCellAnchor") {
        return Ok(false);
    }
    let Some(frame) = anchor.child("graphicFrame") else { return Ok(false) };
    let Some(data) = frame.path(&["graphic", "graphicData"]).filter(|d| d.attr("uri") == Some(NS_C)) else { return Ok(false) };
    let Some(rid) = data.child("chart").and_then(|c| c.attr("id")) else { return Ok(false) };
    let rels = cx.pkg.rels(part)?;
    let Some(chart) = rels.iter().find(|r| r.id == rid && r.kind == "chart" && !r.external) else { return Ok(false) };
    let target = chart.target.clone();
    let Some(xml) = cx.optional_xml(&target)? else { return Ok(false) };
    Ok(crate::chart::read_chart_with_budget(&xml, &mut crate::chart::ChartReadBudget::new()).is_some())
}

fn read_view(root: &El, cx: &Ctx<'_>, sheet: &mut Sheet) {
    if let Some(c) = root.path(&["sheetPr", "tabColor"]) {
        sheet.tab_color = Some(crate::styles::read_color(c, &cx.palette));
    }
    if let Some(z) = root.path(&["sheetViews", "sheetView"]).and_then(|v| v.attr_u32("zoomScale")) {
        sheet.zoom = z.clamp(10, 400) as u16;
    }
}

fn read_print(root: &El, sheet: &mut Sheet) {
    let p = &mut sheet.print;
    // Excel prints a chart sheet across a landscape page unless it says otherwise.
    p.orientation = Orientation::Landscape;
    if let Some(m) = root.child("pageMargins") {
        for (i, k) in ["left", "right", "top", "bottom", "header", "footer"].into_iter().enumerate() {
            if let (Some(v), Some(slot)) = (m.attr_f64(k), p.margins.get_mut(i)) {
                *slot = v.clamp(0.0, 50.0) as f32;
            }
        }
    }
    if let Some(s) = root.child("pageSetup") {
        if s.attr("orientation") == Some("portrait") {
            p.orientation = Orientation::Portrait;
        }
        if let Some(name) = s.attr_u32("paperSize").and_then(crate::tables::paper_name) {
            p.paper = name.to_string();
        }
        p.draft = s.flag("draft", false);
        p.black_and_white = s.attr_bool("blackAndWhite");
        p.first_page_number = s.attr_bool("useFirstPageNumber").filter(|u| *u).and(s.attr_u32("firstPageNumber"));
    }
    if let Some(hf) = root.child("headerFooter") {
        let text = |k: &str| hf.child(k).map(|e| e.text.chars().take(255).collect()).unwrap_or_default();
        (p.header, p.footer) = (text("oddHeader"), text("oddFooter"));
        (p.even_header, p.even_footer) = (text("evenHeader"), text("evenFooter"));
        (p.first_header, p.first_footer) = (text("firstHeader"), text("firstFooter"));
        p.different_first = hf.flag("differentFirst", false);
        p.different_odd_even = hf.flag("differentOddEven", false);
        p.hf_scale_with_doc = hf.flag("scaleWithDoc", true);
        p.hf_align_with_margins = hf.flag("alignWithMargins", true);
    }
}

// ---------------------------------------------------------------- writing

/// Writes chart sheet `si` of `wb` as the `n`th chart sheet part, with its drawing and chart, and
/// adds the workbook's relationship to it. Returns the relationship's id.
pub(crate) fn write(wb: &Workbook, si: usize, selected: bool, n: usize, wb_rels: &mut Rels, out: &mut Out) -> String {
    let Some(sheet) = wb.sheets.get(si) else { return String::new() };
    let mut rels = Rels::default();
    let drawing = sheet.charts.first().map(|ch| write_drawing(wb, si, sheet, ch, &mut rels, out));
    let xml = chartsheet_xml(sheet, selected, drawing.as_deref());
    out.part(&format!("xl/chartsheets/sheet{n}.xml"), Some(CT_CHARTSHEET), xml.into_bytes());
    if !rels.is_empty() {
        out.part(&format!("xl/chartsheets/_rels/sheet{n}.xml.rels"), None, rels.xml().into_bytes());
    }
    wb_rels.add("chartsheet", &format!("chartsheets/sheet{n}.xml"))
}

/// The `<chartsheet>` part: elements in the order of `CT_Chartsheet`.
fn chartsheet_xml(sheet: &Sheet, selected: bool, drawing: Option<&str>) -> String {
    let mut x = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<chartsheet xmlns=\"{NS_MAIN}\" xmlns:r=\"{NS_R}\">");
    if let Some(c) = &sheet.tab_color {
        let _ = write!(x, "<sheetPr><tabColor {}/></sheetPr>", crate::styles::color_attrs(c));
    }
    x.push_str("<sheetViews><sheetView");
    if selected {
        x.push_str(" tabSelected=\"1\"");
    }
    if sheet.zoom != 100 && (10..=400).contains(&sheet.zoom) {
        let _ = write!(x, " zoomScale=\"{}\"", sheet.zoom);
    }
    x.push_str(" workbookViewId=\"0\" zoomToFit=\"1\"/></sheetViews>");
    x.push_str(&print_xml(&sheet.print));
    if let Some(rid) = drawing {
        let _ = write!(x, "<drawing r:id=\"{}\"/>", esc_attr(rid));
    }
    x.push_str("</chartsheet>");
    x
}

fn print_xml(p: &turaexcel_model::PrintSettings) -> String {
    let mut x = String::new();
    let m = |i: usize| p.margins.get(i).copied().unwrap_or(0.75);
    let _ =
        write!(x, "<pageMargins left=\"{}\" right=\"{}\" top=\"{}\" bottom=\"{}\" header=\"{}\" footer=\"{}\"/>", m(0), m(1), m(2), m(3), m(4), m(5));
    x.push_str("<pageSetup");
    if let Some(id) = crate::tables::paper_id(&p.paper).filter(|&id| id != 1) {
        let _ = write!(x, " paperSize=\"{id}\"");
    }
    if let Some(first) = p.first_page_number {
        let _ = write!(x, " firstPageNumber=\"{first}\"");
    }
    let _ = write!(x, " orientation=\"{}\"", if p.orientation == Orientation::Landscape { "landscape" } else { "portrait" });
    if let Some(bw) = p.black_and_white {
        let _ = write!(x, " blackAndWhite=\"{}\"", u8::from(bw));
    }
    if p.draft {
        x.push_str(" draft=\"1\"");
    }
    if p.first_page_number.is_some() {
        x.push_str(" useFirstPageNumber=\"1\"");
    }
    x.push_str("/>");
    if p.has_header_footer() || p.different_first || p.different_odd_even || !p.hf_scale_with_doc || !p.hf_align_with_margins {
        x.push_str("<headerFooter");
        for (on, k) in [(p.different_odd_even, "differentOddEven"), (p.different_first, "differentFirst")] {
            if on {
                let _ = write!(x, " {k}=\"1\"");
            }
        }
        for (on, k) in [(p.hf_scale_with_doc, "scaleWithDoc"), (p.hf_align_with_margins, "alignWithMargins")] {
            if !on {
                let _ = write!(x, " {k}=\"0\"");
            }
        }
        x.push('>');
        for (t, k) in [
            (&p.header, "oddHeader"),
            (&p.footer, "oddFooter"),
            (&p.even_header, "evenHeader"),
            (&p.even_footer, "evenFooter"),
            (&p.first_header, "firstHeader"),
            (&p.first_footer, "firstFooter"),
        ] {
            if !t.is_empty() {
                let _ = write!(x, "<{k}>{}</{k}>", esc(t));
            }
        }
        x.push_str("</headerFooter>");
    }
    x
}

/// The chart sheet's drawing: one absolute anchor the size of the chart, holding its frame.
/// Returns the chart sheet's relationship id to it.
fn write_drawing(wb: &Workbook, si: usize, sheet: &Sheet, ch: &Chart, rels: &mut Rels, out: &mut Out) -> String {
    out.drawings += 1;
    let dn = out.drawings;
    let mut drels = Rels::default();
    let rid = crate::sheet_write::write_chart_part(wb, si, sheet, ch, &mut drels, out);
    let e = |px: f32| (f64::from(px.max(1.0)) * EMU_PER_PX).round() as i64;
    let (cx, cy) = (e(ch.anchor.width), e(ch.anchor.height));
    let name = "Chart 1";
    let frame = if crate::chartex::is_chartex(ch.kind) {
        let (prefix, ns) = crate::chartex::requires(ch.kind);
        format!(
            "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><mc:Choice xmlns:{prefix}=\"{ns}\" Requires=\"{prefix}\">{}</mc:Choice><mc:Fallback><xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"0\" name=\"\"/><xdr:cNvSpPr><a:spLocks noTextEdit=\"1\"/></xdr:cNvSpPr></xdr:nvSpPr><xdr:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr><xdr:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang=\"en-US\"/><a:t>This chart type can't be shown by this application.</a:t></a:r></a:p></xdr:txBody></xdr:sp></mc:Fallback></mc:AlternateContent>",
            graphic_frame(name, "http://schemas.microsoft.com/office/drawing/2014/chartex", "cx", &rid)
        )
    } else {
        graphic_frame(name, NS_C, "c", &rid)
    };
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"{NS_R}\"><xdr:absoluteAnchor><xdr:pos x=\"0\" y=\"0\"/><xdr:ext cx=\"{cx}\" cy=\"{cy}\"/>{frame}<xdr:clientData/></xdr:absoluteAnchor></xdr:wsDr>"
    );
    out.part(&format!("xl/drawings/drawing{dn}.xml"), Some(CT_DRAWING), xml.into_bytes());
    out.part(&format!("xl/drawings/_rels/drawing{dn}.xml.rels"), None, drels.xml().into_bytes());
    rels.add("drawing", &format!("../drawings/drawing{dn}.xml"))
}

fn graphic_frame(name: &str, uri: &str, prefix: &str, rid: &str) -> String {
    format!(
        "<xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"2\" name=\"{name}\"/><xdr:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></xdr:cNvGraphicFramePr></xdr:nvGraphicFramePr><xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm><a:graphic><a:graphicData uri=\"{uri}\"><{prefix}:chart xmlns:{prefix}=\"{uri}\" r:id=\"{}\"/></a:graphicData></a:graphic></xdr:graphicFrame>",
        esc_attr(rid)
    )
}
