//! DrawingML spreadsheet drawings (`xl/drawings/drawingN.xml`): anchors, pictures, shapes,
//! equations and chart frames.
//!
//! An equation is written as `mc:AlternateContent`: the `a14` choice is a text box holding the
//! equation as Office Math (`a14:m`), the fallback the same text box holding the LaTeX as plain
//! text. Both carry the source in `descr="gridcraft:latex:…"`, which wins on reading; without it,
//! Office Math in the subset `omml` reads is converted back to LaTeX.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use craft_xlsx::{Anchor as CraftAnchor, Drawing as CraftDrawing, Item as CraftItem, Marker as CraftMarker, Placement as CraftPlacement};
use turaexcel_core::{CellRef, MAX_COLS, MAX_ROWS};
use turaexcel_model::{
    Anchor, AnchorMode, Color, FileCorner, FileFrame, FileSpot, FormControl, Image, Look, LookRead, LostLink, ObjectLink, PresetShape, Shape,
    ShapeFormat, ShapeKind, ShapeTextAlign, ShapeTextAnchor, Sheet, Slicer, Theme,
};

use crate::IoError;
use crate::package::Rel;
use crate::read::Ctx;
use crate::tables::EMU_PER_PX;
use crate::write::{Out, Rels};
use crate::xml::{El, esc, esc_attr};

mod frame;
mod ink;
mod links;
mod look;
mod outline;

pub use frame::FramesIn;
pub(crate) use links::note as note_lost_links;
pub use look::{refresh_look_colors, shapes_losing_look};

pub(crate) use look::{
    LookIn, LooksIn, cell_from_file, cut_links, declared, each as each_element, each_relation, format_scheme, is_format_scheme, parse as parse_kept,
    retype,
};
pub(crate) use outline::OutlineTheme;

// ---------------------------------------------------------------- reading

fn emu_px(v: Option<i64>) -> f32 {
    v.map(|e| (e as f64 / EMU_PER_PX).clamp(-1e7, 1e7) as f32).unwrap_or(0.0)
}

pub(crate) fn marker(e: &El) -> (CellRef, f32, f32) {
    let num = |n: &str| e.child(n).and_then(|c| c.text.trim().parse::<i64>().ok());
    let col = num("col").unwrap_or(0).clamp(0, MAX_COLS as i64 - 1) as u32;
    let row = num("row").unwrap_or(0).clamp(0, MAX_ROWS as i64 - 1) as u32;
    (CellRef::new(row, col), emu_px(num("colOff")).max(0.0), emu_px(num("rowOff")).max(0.0))
}

fn placement_to_anchor(p: &CraftPlacement, id: u32, sheet: &Sheet) -> Anchor {
    let corner = |m: &CraftMarker| FileCorner { col: m.col.min(MAX_COLS - 1), col_off: m.col_off, row: m.row.min(MAX_ROWS - 1), row_off: m.row_off };
    let (spot, mode) = match p {
        CraftPlacement::TwoCell { from, to, edit_as } => {
            let mode = match edit_as.as_deref() {
                Some("absolute") => AnchorMode::Absolute,
                Some("oneCell") => AnchorMode::MoveOnly,
                _ => AnchorMode::MoveAndSize,
            };
            (FileSpot::TwoCell { from: corner(from), to: corner(to), stated: edit_as.as_deref() == Some("twoCell") }, mode)
        }
        CraftPlacement::OneCell { from, cx, cy } => (FileSpot::OneCell { from: corner(from), size: [*cx, *cy] }, AnchorMode::MoveOnly),
        CraftPlacement::Absolute { x, y, cx, cy } => (FileSpot::Absolute { at: [*x, *y], size: [*cx, *cy] }, AnchorMode::Absolute),
    };
    Anchor::from_file(sheet, id, spot, mode)
}

pub(crate) fn from_craft_el(e: &craft_xml::El) -> El {
    let name = e.name.split_once(':').map_or(e.name.as_str(), |(_, local)| local).to_string();
    let attrs = e.attrs.iter().map(|(k, v)| (k.split_once(':').map_or(k.as_str(), |(_, local)| local).to_string(), v.clone())).collect();
    let mut children = Vec::new();
    let mut text = String::new();
    for node in &e.children {
        match node {
            craft_xml::Node::El(c) => children.push(from_craft_el(c)),
            craft_xml::Node::Text(t) | craft_xml::Node::CData(t) => text.push_str(t),
            craft_xml::Node::Pi { .. } | craft_xml::Node::Comment(_) => {}
        }
    }
    El { name, attrs, children, text, ..El::default() }
}

/// Colour of a DrawingML colour choice inside `e` (e.g. a `solidFill`).
pub fn dml_color(e: &El) -> Option<Color> {
    if let Some(c) = e.child("srgbClr").and_then(|c| c.attr("val")) {
        return Color::from_hex(c);
    }
    if let Some(c) = e.child("sysClr").and_then(|c| c.attr("lastClr")) {
        return Color::from_hex(c);
    }
    if let Some(c) = e.child("schemeClr").and_then(|c| c.attr("val")) {
        let i = match c {
            "bg1" | "lt1" => 0,
            "tx1" | "dk1" => 1,
            "bg2" | "lt2" => 2,
            "tx2" | "dk2" => 3,
            "accent1" => 4,
            "accent2" => 5,
            "accent3" => 6,
            "accent4" => 7,
            "accent5" => 8,
            "accent6" => 9,
            "hlink" => 10,
            "folHlink" => 11,
            _ => return None,
        };
        return Some(Color::Theme(i, 0));
    }
    None
}

fn mime_for(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" | "jpe" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "svg" => "image/svg+xml",
        "emf" => "image/x-emf",
        "wmf" => "image/x-wmf",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    }
}

pub fn read_drawing(cx: &mut Ctx<'_>, part: &str, sheet: &mut Sheet) -> Result<(), IoError> {
    let Some(bytes) = cx.pkg.read(part)? else {
        cx.warn(format!("missing part {part}"));
        return Ok(());
    };
    let opts = craft_xml::Options::canonical(&craft_xlsx::ns::CANONICAL).with_limits(craft_xml::Limits {
        max_input: crate::package::MAX_PART as usize,
        max_depth: crate::xml::MAX_DEPTH,
        max_nodes: crate::xml::MAX_XML_NODES,
        ..craft_xml::Limits::DEFAULT
    });
    let root = match opts.parse(&bytes) {
        Ok(r) => r,
        Err(e) if e.is_limit() => return Err(IoError::TooLarge(format!("{part}: {e}"))),
        Err(e) => {
            cx.warn(format!("skipped {part}: {e}"));
            return Ok(());
        }
    };
    let dr = CraftDrawing::read(&root);
    let rels = cx.pkg.rels(part)?;
    // Groups are kept whole, as the file has them, and so are the twins of controls that are kept.
    let [mut groups, twins] = if cx.keep_groups { crate::passthrough::groups_in(&bytes, dr.items.len()) } else { Default::default() };
    let mut anchors: Vec<(usize, &CraftAnchor)> = Vec::new();
    let mut alt_anchors: Vec<(usize, CraftAnchor)> = Vec::new();
    for (i, item) in dr.items.iter().enumerate() {
        match item {
            CraftItem::Anchor(a) => anchors.push((i, a)),
            CraftItem::Other(e) if e.name == "mc:AlternateContent" => {
                alt_anchors.extend(CraftDrawing::alternate_anchors(e).into_iter().map(|a| (i, a)));
                if !groups.contains_key(&i) && !alt_anchors.iter().any(|(at, _)| *at == i) {
                    links::unread(cx, &from_craft_el(e));
                }
            }
            CraftItem::Other(e) => links::unread(cx, &from_craft_el(e)),
        }
    }
    let grouped: HashSet<usize> = groups.keys().copied().collect();
    let originals = look::Originals::read(&bytes);
    cx.looks.part = part.to_string();
    let mut links = links::LinksIn::new(part);
    let mut nth = 0;
    let mut last = None;
    // The objects by their place in the drawing.
    let mut stack: Vec<((usize, usize), u32)> = vec![];
    for (n, (item, craft_a)) in anchors.into_iter().chain(alt_anchors.iter().map(|(i, a)| (*i, a))).enumerate() {
        nth = if last.replace(item) == Some(item) { nth + 1 } else { 0 };
        if grouped.contains(&item) {
            if let Some(xml) = groups.remove(&item) {
                let id = cx.next_object_id();
                stack.push(((item, nth), id));
                cx.groups.add(id, part, xml);
            }
            continue;
        }
        let obj_el = from_craft_el(&craft_a.object);
        let anchor = placement_to_anchor(&craft_a.placement, file_id(&obj_el).unwrap_or(0), sheet);
        let n = n + 1;
        let objs: Vec<&El> = match obj_el.name.as_str() {
            "AlternateContent" => {
                let choice = obj_el.child("Choice").filter(|c| !c.children.is_empty());
                choice
                    .filter(|c| {
                        c.child("graphicFrame").is_some()
                            || c.child("sp").and_then(|sp| sp.child("txBody")).and_then(crate::omml::equation_source).is_some()
                    })
                    .or_else(|| obj_el.child("Fallback").filter(|c| !c.children.is_empty()))
                    .or(choice)
                    .map(|c| c.children.iter().collect())
                    .unwrap_or_default()
            }
            _ => vec![&obj_el],
        };
        if objs.is_empty() {
            links::unread(cx, &obj_el);
        }
        let one = objs.len() == 1;
        for obj in objs {
            let found = links.of(cx, obj, &obj_el);
            let first = cx.peek_object_id();
            let whole = twins.get(&item).map(String::as_str);
            let (original, more) = originals.object(item, nth);
            let frame = original.as_ref().filter(|_| obj.name == "graphicFrame").map(|o| cx.frames.read(&o.object, &o.client));
            let (frame, all) = frame.map_or((FileFrame::default(), true), |(frame, whole)| (frame, whole && !more));
            let id = read_object(cx, sheet, &Drawn { obj, anchor, link: found.link.clone(), part, n, whole, frame }, &rels)?;
            if !all && cx.peek_object_id() > first {
                cx.looks.lost.push(LostLink { object: Some(first), at: found.name.clone() });
            }
            stack.extend((first..cx.peek_object_id()).map(|id| ((item, nth), id)));
            let at = found.name.clone();
            let has_look = id.is_some() && matches!(obj.name.as_str(), "sp" | "cxnSp" | "pic");
            let original = original.filter(|o| has_look && one && look::is_object(&o.object));
            found.settle(cx, id, original.is_some());
            if let Some(id) = id.filter(|_| has_look) {
                let mut seen = LookIn { id, original, at, more, ..look_of(obj, cx.drawing_theme.as_ref()) };
                if seen.name.is_empty() {
                    // A picture for programs that don't know ink has no name of its own.
                    seen.name = file_name(&obj_el).unwrap_or_default();
                }
                cx.looks.items.push(seen);
            }
        }
    }
    stack.sort_by_key(|(place, _)| *place);
    if !stack.is_sorted_by_key(|(_, id)| *id) {
        sheet.restack(stack.into_iter().map(|(_, id)| id).collect());
    }
    Ok(())
}

/// The id the file gives an object.
fn file_id(e: &El) -> Option<u32> {
    if e.name == "cNvPr" { e.attr_u32("id").filter(|id| *id != 0) } else { e.children.iter().find_map(file_id) }
}

/// The first name in an object, in whichever of its forms.
fn file_name(e: &El) -> Option<String> {
    let own = e.attr("name").filter(|n| e.name == "cNvPr" && !n.is_empty());
    own.map(str::to_string).or_else(|| e.children.iter().find_map(file_name))
}

/// What the file says of a shape or picture beside what the model holds.
fn look_of(obj: &El, theme: Option<&OutlineTheme>) -> LookIn {
    let own = links::properties(obj);
    let text = |name: &str| own.and_then(|p| p.attr(name)).unwrap_or("").to_string();
    LookIn {
        id: 0,
        original: None,
        name: text("name"),
        title: text("title"),
        descr: text("descr"),
        hidden: own.is_some_and(|p| p.flag("hidden", false)),
        picture: obj.path(&["blipFill", "blip"]).and_then(|b| b.attr("embed")).map(str::to_string),
        cell: obj.attr("textlink").map(str::to_string),
        colors: theme.map(|t| look::colors(&crate::chart::to_craft_el(obj), t)).unwrap_or_default(),
        at: String::new(),
        more: false,
    }
}

/// An object of a drawing: its XML, where it is, its link, and which of the objects in which part.
struct Drawn<'a> {
    obj: &'a El,
    anchor: Anchor,
    link: Option<ObjectLink>,
    part: &'a str,
    n: usize,
    /// The whole anchor as the file has it, of the twin of a control.
    whole: Option<&'a str>,
    /// What the file says of the frame of a chart or slicer.
    frame: FileFrame,
}

/// Adds an object of the drawing to `sheet`; its id there, if the model has such objects.
fn read_object(cx: &mut Ctx<'_>, sheet: &mut Sheet, drawn: &Drawn<'_>, rels: &[Rel]) -> Result<Option<u32>, IoError> {
    let Drawn { obj, anchor, part, n, whole, .. } = *drawn;
    let link = drawn.link.clone();
    match obj.name.as_str() {
        "pic" => {
            let embedded = obj.path(&["blipFill", "blip"]).and_then(|b| b.attr("embed"));
            let Some(rel) = embedded.and_then(|id| rels.iter().find(|r| r.id == id && !r.external)) else {
                let name = links::name_of(links::properties(obj));
                cx.warn(format!("a linked (not embedded) picture was skipped: {name}"));
                cx.looks.dropped.push(format!("the linked picture {name}"));
                return Ok(None);
            };
            let target = rel.target.clone();
            let Some(data) = cx.pkg.read(&target)? else {
                cx.warn(format!("missing picture {target}"));
                cx.looks.dropped.push(format!("the picture {}", links::name_of(links::properties(obj))));
                return Ok(None);
            };
            let alt = obj.path(&["nvPicPr", "cNvPr"]).and_then(|c| c.attr("descr")).unwrap_or("").to_string();
            let id = cx.next_object_id();
            sheet.images.push(Image { id, anchor, data: data.into(), mime: mime_for(&target).to_string(), alt, link, file: Default::default() });
            return Ok(Some(id));
        }
        "graphicFrame" => {
            let Some(gd) = obj.path(&["graphic", "graphicData"]) else { return Ok(None) };
            let uri = gd.attr("uri").unwrap_or("");
            if let Some(rid) = gd.child("chart").and_then(|c| c.attr("id")) {
                let Some(rel) = rels.iter().find(|r| r.id == rid) else {
                    cx.warn(format!("a chart without its chart part was skipped ({part}, object {n})"));
                    return Ok(None);
                };
                let target = rel.target.clone();
                if let Some(cx_xml) = cx.optional_xml(&target)? {
                    let chartex = uri.contains("chartex");
                    let was_exceeded = cx.chart_budget.exceeded;
                    let read = if chartex {
                        crate::chartex::read_chartex(&cx_xml).map(|c| (c, Vec::new()))
                    } else {
                        crate::chart::read_chart_with_budget(&cx_xml, &mut cx.chart_budget)
                    };
                    match read {
                        Some((mut ch, caches)) => {
                            ch.id = cx.next_object_id();
                            ch.anchor = anchor;
                            ch.link = link;
                            ch.file = drawn.frame.clone();
                            if !was_exceeded && cx.chart_budget.exceeded {
                                cx.warn("cached chart points were dropped after the workbook's chart import budget was exceeded");
                            }
                            if !caches.is_empty() {
                                cx.pivot_charts.push((ch.id, caches));
                            }
                            if !chartex {
                                cx.chart_parts.push((ch.id, target.clone()));
                            }
                            let id = ch.id;
                            sheet.charts.push(ch);
                            return Ok(Some(id));
                        }
                        None => cx.warn(format!("chart {target} has no supported plot and was skipped")),
                    }
                } else {
                    cx.warn(format!("chart {target} is missing from the package and was skipped ({part}, object {n})"));
                }
            } else if let Some(name) = gd.child("slicer").and_then(|s| s.attr("name")) {
                // Its part says what it filters (see `slicer`).
                let id = cx.next_object_id();
                cx.slicers.frame(name, id, anchor, drawn.frame.clone());
            } else if uri.contains("chartex") || uri.contains("chartEx") {
                cx.warn(format!("a histogram, waterfall, treemap… chart without its chart part was skipped ({part}, object {n})"));
            } else {
                cx.warn(format!("an embedded object (SmartArt, OLE…) was skipped ({part}, object {n})"));
                cx.looks.dropped.push(format!("the embedded object {}", links::name_of(links::properties(obj))));
            }
        }
        "sp" | "cxnSp" => {
            // The control itself is in the sheet and its VML drawing.
            if let Some(number) = twin_of(obj) {
                let id = cx.next_object_id();
                cx.groups.add_twin(number, id, part, whole);
            } else if let Some(s) = read_shape(obj, anchor, cx.drawing_theme.as_ref()) {
                let id = cx.next_object_id();
                sheet.shapes.push(Shape { id, link, ..s });
                return Ok(Some(id));
            }
        }
        "grpSp" => cx.groups.lost += 1,
        _ => {}
    }
    Ok(None)
}

/// The VML shape a shape stands for, if it is the hidden twin that Excel stores in the drawing for
/// a form control or an embedded object: 0 for a name without a number. It has the place of the
/// control among the other objects.
fn twin_of(obj: &El) -> Option<u64> {
    let pr = obj.path(&["nvSpPr", "cNvPr"]).filter(|pr| pr.flag("hidden", false))?;
    let spid = pr.child("extLst")?.kids("ext").find_map(|e| e.child("compatExt")?.attr("spid"))?;
    Some(crate::controls::shape_number(spid).unwrap_or(0))
}

/// A shape's turn, in degrees clockwise in `[0, 360)`.
fn rotation_of(sp: &El) -> f32 {
    sp.child("xfrm")
        .and_then(|x| x.attr("rot"))
        .and_then(|r| r.parse::<f64>().ok())
        .filter(|r| r.is_finite())
        .map_or(0.0, |r| ((r / 60000.0).rem_euclid(360.0)) as f32)
}

fn read_shape(obj: &El, anchor: Anchor, theme: Option<&OutlineTheme>) -> Option<Shape> {
    let sp = obj.child("spPr")?;
    if let Some(shape) = ink::read(obj, anchor) {
        return Some(shape);
    }
    if let Some(icon) = icon_of(obj) {
        return Some(Shape {
            id: 0,
            kind: ShapeKind::Icon,
            anchor,
            fill: sp.child("solidFill").and_then(dml_color).unwrap_or_default(),
            line: Color::Auto,
            text: icon.name.to_string(),
            format: Default::default(),
            rotation: rotation_of(sp),
            link: None,
            math: Default::default(),
            file: Default::default(),
        });
    }
    let prst = sp.child("prstGeom").and_then(|g| g.attr("prst")).unwrap_or("rect");
    let tx_box = obj.path(&["nvSpPr", "cNvSpPr"]).is_some_and(|c| c.flag("txBox", false));
    let ln = sp.child("ln");
    let end = |name: &str| ln.is_some_and(|l| l.child(name).is_some_and(|t| t.attr("type").is_some_and(|v| v != "none")));
    let (head, tail) = (end("headEnd"), end("tailEnd"));
    let arrow = head || tail;
    // WordArt: our marker, a text body with the non-warping text warp `textNoShape`, on a rectangle
    // that is a text box (as the writer saves it) or has no fill and no outline of its own (as
    // WordArt usually comes). `textNoShape` is the standard "no warp" value, so on an ordinary
    // shape (an ellipse, a filled rectangle) it, like any other warp, leaves the shape what its
    // geometry says.
    let word_art = prst == "rect"
        && (tx_box || (sp.child("noFill").is_some() && ln.is_none_or(|l| l.child("solidFill").is_none())))
        && obj.path(&["txBody", "bodyPr", "prstTxWarp"]).is_some_and(|w| w.attr("prst") == Some("textNoShape"));
    let preset = PresetShape::from_file(prst, head, tail).map(ShapeKind::Preset);
    let kind = match prst {
        _ if word_art => ShapeKind::WordArt,
        _ if tx_box => ShapeKind::TextBox,
        "roundRect" => ShapeKind::RoundedRectangle,
        "ellipse" => ShapeKind::Ellipse,
        "triangle" => ShapeKind::Triangle,
        "line" | "straightConnector1" if arrow && !(head && tail) => ShapeKind::Arrow,
        "line" | "straightConnector1" if !arrow => ShapeKind::Line,
        // The other preset shapes TuraExcel draws (block arrows, flowchart, stars, callouts, elbow
        // and curved connectors…). The file's geometry XML, adjustments included, is kept.
        _ if preset.is_some() => preset.unwrap_or_default(),
        // A connector of a kind TuraExcel doesn't draw is drawn as a straight one.
        _ if obj.name == "cxnSp" && arrow => ShapeKind::Arrow,
        _ if obj.name == "cxnSp" => ShapeKind::Line,
        _ => ShapeKind::Rectangle,
    };
    // An equation: TuraExcel's own source while the marker in the description still matches the
    // body (another application that edits the Office Math, or the text of a box without Office
    // Math, leaves the description alone, as Excel does), else the Office Math converted back to
    // LaTeX. A box without Office Math whose text was edited is a text box with the edited text,
    // not the stale source, which the next save would write over the edit; as the marker joins
    // run text across paragraphs, such a box must also hold the paragraphs the writer wrote.
    let descr = obj.path(&["nvSpPr", "cNvPr"]).and_then(|c| c.attr("descr")).unwrap_or("");
    let tb = obj.child("txBody");
    let has_math = tb.is_some_and(|tb| crate::omml::find_math(tb, 0).is_some());
    // The description's source is TuraExcel's own only while its marker matches; the saved frame
    // ink belongs to that body alone, not to Office Math another application rewrote.
    let mut own = false;
    let source = match (has_math, described_source(descr)) {
        (_, Some((marker, src))) if tb.is_some_and(|tb| crate::omml::body_marker(tb) == marker && (has_math || holds_written_text(tb, src))) => {
            own = true;
            Some(src.to_string())
        }
        (true, _) => tb.and_then(crate::omml::equation_source),
        (false, _) => None,
    };
    if let Some(text) = source {
        let ink = equation_ink(tb, &text, own, has_math);
        return Some(Shape {
            id: 0,
            kind: ShapeKind::Equation,
            anchor,
            fill: Color::Auto,
            line: ink,
            text,
            format: Default::default(),
            rotation: 0.0,
            link: None,
            math: Default::default(),
            file: Default::default(),
        });
    }
    let fill = sp.child("solidFill").and_then(dml_color).unwrap_or_default();
    let outline = outline::read(ln, obj.path(&["style", "lnRef"]), theme);
    let text = tb.map(|tb| if has_math { math_body_text(tb) } else { body_text(tb) }).unwrap_or_default();
    let mut format = read_text_format(obj.child("txBody"));
    format.no_fill = sp.child("noFill").is_some();
    format.no_line = outline.no_line;
    format.line_width_pt = outline.width_pt;
    let rotation = rotation_of(sp);
    Some(Shape {
        id: 0,
        kind,
        anchor,
        fill,
        line: outline.color,
        text,
        format,
        rotation,
        link: None,
        math: Default::default(),
        file: Default::default(),
    })
}

/// A shape's text formatting: vertical anchor (`a:bodyPr anchor`), the first paragraph's
/// alignment and direction (`a:pPr algn`, `rtl`) and the first run's properties (`a:rPr`: size,
/// bold, italic, fill, outline, `a:latin` typeface).
fn read_text_format(body: Option<&El>) -> ShapeFormat {
    let mut f = ShapeFormat::default();
    let Some(body) = body else { return f };
    f.anchor = body.child("bodyPr").and_then(|b| b.attr("anchor")).map(|a| match a {
        "ctr" => ShapeTextAnchor::Middle,
        "b" => ShapeTextAnchor::Bottom,
        _ => ShapeTextAnchor::Top,
    });
    let ppr = body.kids("p").next().and_then(|p| p.child("pPr"));
    f.align = ppr.and_then(|p| p.attr("algn")).map(|a| match a {
        "ctr" => ShapeTextAlign::Center,
        "r" => ShapeTextAlign::Right,
        _ => ShapeTextAlign::Left,
    });
    f.rtl = ppr.is_some_and(|p| p.flag("rtl", false));
    let rpr = body.kids("p").flat_map(|p| &p.children).filter(|r| matches!(r.name.as_str(), "r" | "fld")).find_map(|r| r.child("rPr"));
    if let Some(r) = rpr {
        // `sz` is in hundredths of a point (100..=400000 in the schema).
        f.font_size = r.attr_f64("sz").filter(|v| v.is_finite()).map(|v| (v / 100.0).clamp(1.0, 4000.0) as f32);
        f.bold = r.flag("b", false);
        f.italic = r.flag("i", false);
        f.font = r.child("latin").and_then(|l| l.attr("typeface")).filter(|t| !t.is_empty() && !t.starts_with('+')).map(str::to_string);
        f.text_color = r.child("solidFill").and_then(dml_color);
        f.text_shadow = r.child("effectLst").and_then(|e| e.child("outerShdw")).and_then(dml_color);
        f.text_outline = r.child("ln").and_then(|l| {
            let c = l.child("solidFill").and_then(dml_color)?;
            // Width in EMU (12700 per point); Excel's default hairline is 0.75 pt.
            let w = l.attr_f64("w").filter(|w| w.is_finite()).map_or(0.75, |w| (w / 12700.0).clamp(0.0, 100.0)) as f32;
            Some((c, w))
        });
    }
    f
}

/// The `descr` prefix that carries an equation's LaTeX source, as
/// `gridcraft:latex:<marker>:<source>`: the marker is [`crate::omml::body_marker`] of the text
/// body written beside it, 16 hex digits.
const LATEX_DESCR: &str = "gridcraft:latex:";

/// The marker and source of a `gridcraft:latex:<marker>:<source>` description; `None` for any
/// other description, a malformed marker or a blank source.
fn described_source(descr: &str) -> Option<(&str, &str)> {
    let rest = descr.strip_prefix(LATEX_DESCR)?;
    let (marker, src) = (rest.get(..16)?, rest.get(17..)?);
    (rest.as_bytes().get(16) == Some(&b':') && marker.bytes().all(|b| b.is_ascii_hexdigit()) && !src.trim().is_empty()).then_some((marker, src))
}

/// The colour an equation's frame carries (its "ink": the colour of everything the source does
/// not colour itself). TuraExcel saves it on its own Office Math paragraph's `a:endParaRPr`;
/// another writer's paragraph-end formatting is not that convention, so its first run's colour
/// stands in, as do the runs of a body without Office Math (one colour throughout: the plain-text
/// box of an equation outside the subset). The runs of TuraExcel's own Office Math cannot stand
/// in when the source colours some of them (`{\color{green}a}+d` would read back green), so such
/// a source with no saved ink reads as Automatic, unless every run carries the same colour: that
/// is how earlier versions saved an explicit ink (on each run, with no paragraph-end fill).
fn equation_ink(tb: Option<&El>, source: &str, own: bool, has_math: bool) -> Color {
    let Some(tb) = tb else { return Color::default() };
    if own && has_math {
        if let Some(c) = tb.kids("p").find_map(|p| p.child("endParaRPr")).and_then(|e| e.child("solidFill")).and_then(dml_color) {
            return c;
        }
        if source.contains("\\color") || source.contains("\\textcolor") {
            return uniform_run_color(tb).unwrap_or_default();
        }
    }
    first_run_color(tb, 0).unwrap_or_default()
}

/// The colour every run under `e` carries, or `None` when there is no run, a run has no fill or
/// the runs differ.
fn uniform_run_color(e: &El) -> Option<Color> {
    let mut found: Option<Color> = None;
    let mut mixed = false;
    collect_run_colors(e, 0, &mut found, &mut mixed);
    if mixed { None } else { found }
}

fn collect_run_colors(e: &El, depth: usize, found: &mut Option<Color>, mixed: &mut bool) {
    if depth > 12 || *mixed {
        return;
    }
    if e.name == "rPr" {
        // Office Math's own run style (`m:rPr`: bold, plain, script) sits beside the DrawingML one
        // that carries the fill, and the parser drops the prefix that tells them apart
        if is_math_run_style(e) {
            return;
        }
        match (e.child("solidFill").and_then(dml_color), *found) {
            (None, _) => *mixed = true,
            (Some(c), None) => *found = Some(c),
            (Some(c), Some(f)) if c != f => *mixed = true,
            _ => {}
        }
        return;
    }
    for c in &e.children {
        collect_run_colors(c, depth + 1, found, mixed);
    }
}

/// Whether `e` is an Office Math `m:rPr` (only style children such as `m:sty`), not the DrawingML
/// `a:rPr` of the run, which holds the fill and the font.
fn is_math_run_style(e: &El) -> bool {
    const MATH_STYLE: [&str; 6] = ["nor", "sty", "scr", "lit", "aln", "brk"];
    !e.children.is_empty() && e.children.iter().all(|c| MATH_STYLE.contains(&c.name.as_str()))
}

/// The colour of the first run (DrawingML `rPr` with a fill) under `e`.
fn first_run_color(e: &El, depth: usize) -> Option<Color> {
    if depth > 12 {
        return None;
    }
    if e.name == "rPr"
        && let Some(c) = e.child("solidFill").and_then(dml_color)
    {
        return Some(c);
    }
    e.children.iter().find_map(|c| first_run_color(c, depth + 1))
}

// ---------------------------------------------------------------- writing

/// The size, in points, of the plain-text box that stands in for an equation.
const PLAIN_TEXT_PT: f32 = 11.0;

/// An equation shape (inside the anchor): Office Math with a plain-text fallback when the source
/// is in the subset OMML covers, else the plain-text box alone. Both carry the source.
fn write_equation(s: &mut String, sh: &Shape, id: usize, theme: &Theme) {
    // The font size the equation is drawn at (it scales with its frame), in points.
    let size_pt = sh
        .math
        .get(&sh.text)
        .and_then(Result::ok)
        .map(|l| {
            let (w, h) = (l.width.max(0.01), l.total_height().max(0.01));
            ((sh.anchor.width - 8.0) / w).min((sh.anchor.height - 8.0) / h) * 72.0 / 96.0
        })
        .filter(|v| v.is_finite() && *v >= 1.0)
        .unwrap_or(11.0)
        .min(409.0);
    let fill = srgb(&sh.line, theme).map(|c| format!("<a:solidFill>{c}</a:solidFill>")).unwrap_or_default();
    let sz = (size_pt * 100.0).round() as u32;
    // Each box carries the marker of its own body beside the source in its description, the
    // Office Math box and the plain-text fallback alike; the reader takes the source only while
    // the body it reads still matches its marker.
    let tx = |body: &str| {
        format!(
            "<xdr:txBody><a:bodyPr wrap=\"none\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\" rtlCol=\"0\" anchor=\"ctr\" anchorCtr=\"1\"/><a:lstStyle/>{body}</xdr:txBody>"
        )
    };
    let marker = |tx: &str| crate::xml::parse(tx.as_bytes()).map(|e| crate::omml::body_marker(&e)).unwrap_or_else(|_| "0".repeat(16));
    let sp = |tx: &str, marker: &str| {
        format!(
            "<xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"{id}\" name=\"Equation {}\" descr=\"{}\"/><xdr:cNvSpPr txBox=\"1\"/></xdr:nvSpPr><xdr:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></xdr:spPr>{tx}</xdr:sp>",
            id - 1,
            esc_attr(&format!("{LATEX_DESCR}{marker}:{}", sh.text)),
            xfrm(&sh.anchor, "a:xfrm")
        )
    };
    // The plain text is the LaTeX source, much wider than the typeset equation: at the equation's
    // size it would overflow the frame in Excel, so it uses a normal text size (11 pt, Excel's
    // default for a text box), smaller only when the frame itself is.
    let plain_sz = (size_pt.min(PLAIN_TEXT_PT) * 100.0).round() as u32;
    let plain = plain_paragraphs(&sh.text, &format!("<a:rPr lang=\"en-US\" sz=\"{plain_sz}\">{fill}</a:rPr>"));
    match turaexcel_math::to_omml(&sh.text, size_pt, sh.line.resolve(theme)) {
        Ok(omml) => {
            let math = format!(
                "<a:p><a:pPr algn=\"ctr\"/><a14:m><m:oMathPara xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\"><m:oMathParaPr><m:jc m:val=\"centerGroup\"/></m:oMathParaPr>{omml}</m:oMathPara></a14:m><a:endParaRPr lang=\"en-US\" sz=\"{sz}\">{fill}</a:endParaRPr></a:p>"
            );
            let _ = write!(
                s,
                "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><mc:Choice xmlns:a14=\"http://schemas.microsoft.com/office/drawing/2010/main\" Requires=\"a14\">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>",
                sp(&tx(&math), &marker(&tx(&math))),
                sp(&tx(&plain), &marker(&tx(&plain)))
            );
        }
        Err(_) => s.push_str(&sp(&tx(&plain), &marker(&tx(&plain)))),
    }
}

/// The paragraphs of an equation's plain text, one per line of `text`, each a run with `rpr` as
/// its properties: the fallback body, and the body of an equation outside the Office Math subset.
fn plain_paragraphs(text: &str, rpr: &str) -> String {
    text.split('\n').map(|line| format!("<a:p><a:pPr algn=\"ctr\"/><a:r>{rpr}<a:t>{}</a:t></a:r></a:p>", esc(line))).collect()
}

/// The text of a text body: the runs, fields and line breaks of each paragraph, paragraphs
/// joined with newlines.
fn body_text(tb: &El) -> String {
    let text = |r: &El| match r.name.as_str() {
        "r" | "fld" => r.child("t").map(|t| t.text.clone()),
        "br" => Some("\n".to_string()),
        _ => None,
    };
    tb.kids("p").map(|p| p.children.iter().filter_map(text).collect::<String>()).collect::<Vec<_>>().join("\n")
}

/// A rejected Office Math box still needs its visible run text. Do not reinterpret
/// that text as LaTeX. Keep traversal and output bounded independently of conversion.
fn math_body_text(tb: &El) -> String {
    const MAX_BYTES: usize = 1 << 20;
    fn append(text: &str, out: &mut String) {
        let mut end = text.len().min(MAX_BYTES.saturating_sub(out.len()));
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        out.push_str(&text[..end]);
    }
    fn visit(e: &El, depth: usize, left: &mut usize, out: &mut String) {
        if depth > 64 || *left == 0 || out.len() >= MAX_BYTES {
            return;
        }
        *left -= 1;
        if e.name.ends_with("Pr") {
            return;
        }
        if e.name == "t" {
            append(&e.text, out);
        } else if e.name == "AlternateContent" {
            // Choice and fallback describe the same content, not two text runs.
            if let Some(c) = e.child("Fallback").or_else(|| e.child("Choice")) {
                visit(c, depth + 1, left, out);
            }
        } else {
            for child in &e.children {
                visit(child, depth + 1, left, out);
                if *left == 0 || out.len() >= MAX_BYTES {
                    break;
                }
            }
        }
    }
    let mut out = String::new();
    let mut left = 100_000;
    for (i, p) in tb.kids("p").enumerate() {
        if left == 0 || out.len() >= MAX_BYTES {
            break;
        }
        if i > 0 {
            append("\n", &mut out);
        }
        visit(p, 0, &mut left, &mut out);
    }
    out
}

/// Whether a body without Office Math still holds the text the writer wrote for `src`: the same
/// paragraphs, read back through the same parser. The marker joins run text across paragraphs,
/// so a paragraph split that changes no character passes it; the text does not.
fn holds_written_text(tb: &El, src: &str) -> bool {
    let written = format!("<xdr:txBody xmlns:xdr=\"x\" xmlns:a=\"a\">{}</xdr:txBody>", plain_paragraphs(src, ""));
    crate::xml::parse(written.as_bytes()).is_ok_and(|w| body_text(&w) == body_text(tb))
}

fn to_placement(sheet: &Sheet, a: &Anchor) -> CraftPlacement {
    let marker = |c: FileCorner| CraftMarker { col: c.col, col_off: c.col_off, row: c.row, row_off: c.row_off };
    match a.spot(sheet) {
        FileSpot::TwoCell { from, to, stated } => {
            let edit_as = match a.mode {
                AnchorMode::MoveAndSize => stated.then_some("twoCell"),
                AnchorMode::MoveOnly => Some("oneCell"),
                AnchorMode::Absolute => Some("absolute"),
            };
            CraftPlacement::TwoCell { from: marker(from), to: marker(to), edit_as: edit_as.map(str::to_string) }
        }
        FileSpot::OneCell { from, size: [cx, cy] } => CraftPlacement::OneCell { from: marker(from), cx, cy },
        FileSpot::Absolute { at: [x, y], size: [cx, cy] } => CraftPlacement::Absolute { x, y, cx, cy },
    }
}

fn parse_craft_fragment(xml: &str) -> Option<craft_xml::El> {
    let opts = craft_xml::Options::default().with_limits(craft_xml::Limits {
        max_input: crate::package::MAX_PART as usize,
        max_depth: crate::xml::MAX_DEPTH,
        max_nodes: crate::xml::MAX_XML_NODES,
        ..craft_xml::Limits::DEFAULT
    });
    opts.parse(xml.as_bytes()).ok()
}

fn xfrm(a: &Anchor, tag: &str) -> String {
    xfrm_rot(a, tag, 0.0)
}

/// `deg` is written as `rot`, in 60000ths of a degree.
fn xfrm_rot(a: &Anchor, tag: &str, deg: f32) -> String {
    let e = |v: f32| ((v.max(0.0) as f64) * EMU_PER_PX).round() as i64;
    let rot = (f64::from(deg.rem_euclid(360.0)) * 60000.0).round() as i64;
    let rot = if rot > 0 { format!(" rot=\"{rot}\"") } else { String::new() };
    format!("<{tag}{rot}><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{}\" cy=\"{}\"/></{tag}>", e(a.width), e(a.height))
}

pub fn srgb(c: &Color, theme: &Theme) -> Option<String> {
    let [r, g, b] = c.resolve(theme)?;
    Some(format!("<a:srgbClr val=\"{r:02X}{g:02X}{b:02X}\"/>"))
}

/// One drawing object to write.
pub enum Obj<'a> {
    Image(&'a Image, String),
    Chart(&'a turaexcel_model::Chart, String),
    Shape(&'a Shape),
    /// A slicer by the name its part gives it.
    Slicer(String, &'a Slicer),
    /// The twin of a form control, with the number of the control's VML shape.
    Control(&'a FormControl, u64),
}

impl Obj<'_> {
    fn id(&self) -> u32 {
        match self {
            Obj::Image(o, _) => o.id,
            Obj::Chart(o, _) => o.id,
            Obj::Shape(o) => o.id,
            Obj::Slicer(_, o) => o.id,
            Obj::Control(o, _) => o.id,
        }
    }

    fn link(&self) -> Option<&ObjectLink> {
        match self {
            Obj::Image(o, _) => o.link.as_ref(),
            Obj::Chart(o, _) => o.link.as_ref(),
            Obj::Shape(o) => o.link.as_ref(),
            Obj::Slicer(..) | Obj::Control(..) => None,
        }
    }

    fn anchor(&self) -> &Anchor {
        match self {
            Obj::Image(o, _) => &o.anchor,
            Obj::Chart(o, _) => &o.anchor,
            Obj::Shape(o) => &o.anchor,
            Obj::Slicer(_, o) => &o.anchor,
            Obj::Control(o, _) => &o.anchor,
        }
    }

    fn look(&self) -> Option<&Look> {
        match self {
            Obj::Image(o, _) => o.file.get(),
            Obj::Shape(o) => o.file.get(),
            Obj::Chart(..) | Obj::Slicer(..) | Obj::Control(..) => None,
        }
    }

    fn frame(&self) -> Option<&FileFrame> {
        match self {
            Obj::Chart(o, _) => Some(&o.file),
            Obj::Slicer(_, o) => o.file.as_ref().map(|f| &f.frame),
            Obj::Image(..) | Obj::Shape(_) | Obj::Control(..) => None,
        }
    }

    /// The object's original XML with what was edited since, and the relationships it needs;
    /// `None` for one to write from the model.
    fn kept(&self, sheet: &Sheet, theme: &Theme, rels: &mut Rels, out: &mut Out) -> Option<craft_xml::El> {
        let look = self.look()?;
        let (shape, read, picture) = match self {
            Obj::Image(o, rid) => (None, LookRead::of_image(o), Some(rid)),
            Obj::Shape(o) => (Some(*o), LookRead::of_shape(o), None),
            Obj::Chart(..) | Obj::Slicer(..) | Obj::Control(..) => return None,
        };
        let source = &look.source;
        let relinked = read.link != source.read.link;
        let mut object = look::Now { look, anchor: self.anchor(), sheet, theme, shape, read }.written()?;
        if relinked {
            look::relink(&mut object, None, rels);
        }
        // A file TuraExcel wrote as JSON could say anything: what isn't there can't be referred to.
        let find = |id: &str| source.rels.iter().find(|r| r.id == id);
        let part = |r: &turaexcel_model::PreservedRel| source.parts.iter().find(|p| crate::passthrough::same_part(&p.name, &r.target));
        let mut whole = true;
        look::each_relation(&mut object, &mut |id| {
            let own = picture.is_some() && source.picture.as_ref() == Some(&*id);
            whole &= own || find(id).is_some_and(|r| r.external || r.target.starts_with('#') || part(r).is_some());
        });
        if !whole {
            return None;
        }
        let mut given: HashMap<String, String> = HashMap::new();
        look::each_relation(&mut object, &mut |id| {
            let new = given.entry(id.clone()).or_insert_with(|| match (picture, find(id)) {
                (Some(rid), _) if source.picture.as_ref() == Some(&*id) => rid.clone(),
                (_, Some(r)) => match part(r).filter(|_| !r.external) {
                    Some(p) => {
                        let target = format!("/{}", out.leaf_part(p));
                        rels.add_raw(&r.rel_type, &target, false)
                    }
                    None => rels.add_raw(&r.rel_type, &r.target, r.external),
                },
                _ => String::new(),
            });
            id.clone_from(new);
        });
        if relinked {
            look::relink(&mut object, self.link(), rels);
        }
        Some(object)
    }
}

/// The ids of the objects in the drawing: those the file had, as far as no other object has them,
/// so that what refers to them stays right; and a place to look up what became of the file's. The
/// twin of a control has the number of its VML shape.
fn ids_of(objs: &[Obj<'_>], groups: &[crate::passthrough::KeptGroup]) -> (Vec<usize>, HashMap<u32, usize>) {
    let [mut used, attached] = crate::passthrough::object_ids(groups);
    let mut now: HashMap<u32, usize> = used.iter().filter_map(|id| Some((u32::try_from(*id).ok()?, *id))).collect();
    let number = |o: &Obj<'_>| if let Obj::Control(_, number) = o { usize::try_from(*number).ok() } else { None };
    used.extend(objs.iter().filter_map(number));
    let had: Vec<Option<u32>> = objs.iter().map(|o| o.anchor().file_id()).collect();
    let keeps: Vec<bool> = had.iter().map(|id| id.is_some_and(|id| used.insert(id as usize))).collect();
    used.extend(attached);
    used.extend(had.iter().flatten().map(|id| *id as usize));
    let mut free = (2usize..).filter(|id| !used.contains(id));
    let own = objs.iter().map(number).zip(had.iter().zip(keeps));
    let own = own.map(|(number, (had, keeps))| number.or_else(|| had.filter(|_| keeps).map(|id| id as usize)));
    let ids: Vec<usize> = own.map(|id| id.or_else(|| free.next()).unwrap_or(usize::MAX)).collect();
    for (had, id) in had.iter().zip(&ids) {
        if let Some(had) = had {
            now.entry(*had).or_insert(*id);
        }
    }
    (ids, now)
}

/// The drawing part for a sheet's objects (relationship ids already assigned, but for those of
/// their links, which are added to `rels`), in the order they are stacked in: later ones cover
/// earlier ones.
pub fn write_drawing(
    sheet: &Sheet,
    theme: &Theme,
    mut objs: Vec<Obj<'_>>,
    mut groups: Vec<crate::passthrough::KeptGroup>,
    rels: &mut Rels,
    out: &mut Out,
) -> String {
    use crate::passthrough::mark;

    let places: HashMap<u32, usize> = sheet.stacked().into_iter().enumerate().map(|(place, (id, _))| (id, place)).collect();
    let place = |id: u32| places.get(&id).copied().unwrap_or(usize::MAX);
    objs.sort_by_key(|o| place(o.id()));
    groups.sort_by_key(|g| place(g.id));
    let mut items = Vec::with_capacity(objs.len() + groups.len());
    let (ids, now) = ids_of(&objs, &groups);
    let mut kept: Vec<String> = groups.iter().map(|g| g.xml.clone()).collect();
    let mut marks = groups.iter().enumerate().map(|(i, g)| (place(g.id), CraftItem::Other(mark(i)))).peekable();
    for (id, o) in ids.into_iter().zip(&objs) {
        while let Some((_, mark)) = marks.next_if(|(at, _)| *at < place(o.id())) {
            items.push(mark);
        }
        if let Some(mut object) = o.kept(sheet, theme, rels, out) {
            look::renumber(&mut object, id, &now);
            let source = o.look().map(|l| &l.source);
            let client_data = source.and_then(|s| frame::client_data(&s.client));
            let anchor = CraftAnchor { placement: to_placement(sheet, o.anchor()), object, client_data };
            let at = mark(kept.len());
            match source.and_then(|s| s.choice.as_ref()) {
                Some(choice) => {
                    kept.push(look::in_choice(&anchor, choice));
                    items.push(CraftItem::Other(at));
                }
                None => {
                    kept.push(anchor.object.to_xml());
                    items.push(CraftItem::Anchor(CraftAnchor { object: at, ..anchor }));
                }
            }
            continue;
        }
        let before = items.len();
        match o {
            Obj::Image(img, rid) => {
                let placement = to_placement(sheet, &img.anchor);
                let mut anchor = CraftAnchor::picture(placement, id as u32, &format!("Picture {}", id - 1), &img.alt, rid);
                if let Some(ext) = anchor.object.child_mut("xdr:spPr").and_then(|sp| sp.child_mut("a:xfrm")).and_then(|x| x.child_mut("a:ext")) {
                    let e = |v: f32| ((v.max(0.0) as f64) * EMU_PER_PX).round() as i64;
                    ext.set_attr("cx", e(img.anchor.width));
                    ext.set_attr("cy", e(img.anchor.height));
                }
                items.push(CraftItem::Anchor(anchor));
            }
            Obj::Chart(ch, rid) if crate::chartex::is_chartex(ch.kind) => {
                let placement = to_placement(sheet, &ch.anchor);
                let (prefix, ns) = crate::chartex::requires(ch.kind);
                let xml = format!(
                    "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><mc:Choice xmlns:{prefix}=\"{ns}\" Requires=\"{prefix}\"><xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"{id}\" name=\"{}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>{}<a:graphic><a:graphicData uri=\"http://schemas.microsoft.com/office/drawing/2014/chartex\"><cx:chart xmlns:cx=\"http://schemas.microsoft.com/office/drawing/2014/chartex\" r:id=\"{rid}\"/></a:graphicData></a:graphic></xdr:graphicFrame></mc:Choice><mc:Fallback><xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"0\" name=\"\"/><xdr:cNvSpPr><a:spLocks noTextEdit=\"1\"/></xdr:cNvSpPr></xdr:nvSpPr><xdr:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr><xdr:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang=\"en-US\"/><a:t>This chart type can't be shown by this application.</a:t></a:r></a:p></xdr:txBody></xdr:sp></mc:Fallback></mc:AlternateContent>",
                    esc_attr(&chart_name(ch, id)),
                    xfrm(&ch.anchor, "xdr:xfrm"),
                    xfrm(&ch.anchor, "a:xfrm")
                );
                if let Some(object) = parse_craft_fragment(&xml) {
                    items.push(CraftItem::Anchor(CraftAnchor { placement, object, client_data: None }));
                }
            }
            Obj::Chart(ch, rid) => {
                let placement = to_placement(sheet, &ch.anchor);
                let mut anchor = CraftAnchor::chart(placement, id as u32, &chart_name(ch, id), rid);
                if let Some(ext) = anchor.object.child_mut("xdr:xfrm").and_then(|x| x.child_mut("a:ext")) {
                    let e = |v: f32| ((v.max(0.0) as f64) * EMU_PER_PX).round() as i64;
                    ext.set_attr("cx", e(ch.anchor.width));
                    ext.set_attr("cy", e(ch.anchor.height));
                }
                items.push(CraftItem::Anchor(anchor));
            }
            Obj::Slicer(name, sl) => {
                let xml = crate::slicer::frame(name, id, &xfrm(&sl.anchor, "a:xfrm"));
                if let Some(object) = parse_craft_fragment(&xml) {
                    items.push(CraftItem::Anchor(CraftAnchor { placement: to_placement(sheet, &sl.anchor), object, client_data: None }));
                }
            }
            Obj::Control(c, number) => {
                if let Some(twin) = control_twin(sheet, c, *number) {
                    items.push(CraftItem::Other(mark(kept.len())));
                    kept.push(twin);
                }
            }
            Obj::Shape(sh) if sh.kind == ShapeKind::Equation => {
                let placement = to_placement(sheet, &sh.anchor);
                let mut xml = String::new();
                write_equation(&mut xml, sh, id, theme);
                if let Some(object) = parse_craft_fragment(&xml) {
                    items.push(CraftItem::Anchor(CraftAnchor { placement, object, client_data: None }));
                }
            }
            Obj::Shape(sh) => {
                let placement = to_placement(sheet, &sh.anchor);
                let xml = if let Some(xml) = ink::write(sh, theme, id) {
                    xml
                } else {
                    let mut s = String::new();
                    write_plain_shape(&mut s, sh, id, theme);
                    s
                };
                if let Some(object) = parse_craft_fragment(&xml) {
                    items.push(CraftItem::Anchor(CraftAnchor { placement, object, client_data: None }));
                }
            }
        }
        if let Some(CraftItem::Anchor(anchor)) = items.get_mut(before) {
            if let Some(look) = o.look() {
                look::describe(&mut anchor.object, look, matches!(o, Obj::Shape(_)));
                anchor.client_data = frame::client_data(&look.source.client);
            }
            if let Some(file) = o.frame() {
                // A slicer's frame goes by the name of the slicer, unless the file has another.
                let named = matches!(o, Obj::Slicer(name, sl) if sl.file.as_ref().is_some_and(|f| f.name == *name));
                frame::write(anchor, file, file.name().filter(|_| named));
            }
            if let Some(link) = o.link() {
                links::write(&mut anchor.object, link, rels);
            }
        }
    }
    items.extend(marks.map(|(_, mark)| mark));
    let text = String::from_utf8_lossy(&CraftDrawing { items, attrs: Vec::new() }.to_xml()).into_owned();
    crate::passthrough::place_kept(&text, &kept.iter().map(String::as_str).collect::<Vec<_>>())
}

/// The name of a chart: the file's, or one by its `id` in the drawing.
fn chart_name(ch: &turaexcel_model::Chart, id: usize) -> String {
    ch.file.name().map_or_else(|| format!("Chart {}", id.saturating_sub(1)), str::to_string)
}

/// The anchor of the hidden shape that stands for the form control `c` in the drawing, the way
/// Excel writes it (see [`twin_of`]).
fn control_twin(sheet: &Sheet, c: &FormControl, number: u64) -> Option<String> {
    if let Some(kept) = crate::controls::kept_twin(sheet, c, number) {
        return Some(kept);
    }
    let object = parse_craft_fragment(&crate::controls::twin(sheet, c, number, &xfrm(&c.anchor, "a:xfrm")))?;
    let off = |on: bool, name: &str| (!on).then(|| (name.to_string(), "0".to_string()));
    let client_data = frame::client_data(&off(c.locked, "fLocksWithSheet").into_iter().chain(off(c.print, "fPrintsWithSheet")).collect());
    let a14 = ("xmlns:a14".to_string(), "http://schemas.microsoft.com/office/drawing/2010/main".to_string());
    let anchor = CraftAnchor { placement: to_placement(sheet, &c.anchor), object, client_data };
    Some(look::in_choice(&anchor, &[a14, ("Requires".to_string(), "a14".to_string())]))
}

/// The name a saved icon goes by (`cNvPr name`): the reader knows an icon of the set by it.
const ICON_NAME_PREFIX: &str = "Icon: ";

/// The icon of TuraExcel's icon set a shape read from a file is: custom geometry under the name
/// [`write_icon`] gives it.
fn icon_of(obj: &El) -> Option<&'static turaexcel_model::icon_set::IconDef> {
    obj.path(&["spPr", "custGeom"])?;
    let name = obj.path(&["nvSpPr", "cNvPr"])?.attr("name")?.strip_prefix(ICON_NAME_PREFIX)?;
    turaexcel_model::icon_set::icon(name)
}

/// An icon as a shape with custom geometry (`a:custGeom`), one path per filled piece, holes wound
/// against their outlines, so any reader draws the picture; filled in the icon's colour, with no
/// outline and no text.
fn write_icon(s: &mut String, sh: &Shape, icon: &turaexcel_model::icon_set::IconDef, id: usize, theme: &Theme) {
    use turaexcel_model::icon_set::{GRID, wound};
    const UNITS: f32 = 100.0;
    let side = (GRID * UNITS) as i64;
    let _ = write!(
        s,
        "<xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"{id}\" name=\"{ICON_NAME_PREFIX}{}\" descr=\"{}\"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr>{}",
        esc_attr(icon.name),
        esc_attr(icon.name),
        xfrm_rot(&sh.anchor, "a:xfrm", sh.rotation)
    );
    s.push_str("<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l=\"l\" t=\"t\" r=\"r\" b=\"b\"/><a:pathLst>");
    for piece in icon.pieces() {
        let _ = write!(s, "<a:path w=\"{side}\" h=\"{side}\">");
        for ring in wound(&piece).iter().filter(|r| r.len() >= 3) {
            for (i, [x, y]) in ring.iter().enumerate() {
                let (x, y) = (((x * UNITS).round() as i64).clamp(0, side), ((y * UNITS).round() as i64).clamp(0, side));
                let tag = if i == 0 { "moveTo" } else { "lnTo" };
                let _ = write!(s, "<a:{tag}><a:pt x=\"{x}\" y=\"{y}\"/></a:{tag}>");
            }
            s.push_str("<a:close/>");
        }
        s.push_str("</a:path>");
    }
    s.push_str("</a:pathLst></a:custGeom>");
    let color = srgb(&sh.fill, theme).unwrap_or_else(|| "<a:srgbClr val=\"000000\"/>".to_string());
    let _ = write!(s, "<a:solidFill>{color}</a:solidFill><a:ln><a:noFill/></a:ln></xdr:spPr></xdr:sp>");
}

fn write_plain_shape(s: &mut String, sh: &Shape, id: usize, theme: &Theme) {
    if sh.kind == ShapeKind::Icon
        && let Some(icon) = turaexcel_model::icon_set::icon(&sh.text)
    {
        return write_icon(s, sh, icon, id, theme);
    }
    let (prst, tx) = match sh.kind {
        ShapeKind::Rectangle => ("rect", false),
        ShapeKind::RoundedRectangle => ("roundRect", false),
        ShapeKind::Ellipse => ("ellipse", false),
        ShapeKind::Triangle => ("triangle", false),
        ShapeKind::Line | ShapeKind::Arrow => ("line", false),
        // Equations are written by `write_equation`; this arm keeps the match whole.
        ShapeKind::TextBox | ShapeKind::WordArt | ShapeKind::Equation => ("rect", true),
        ShapeKind::Icon | ShapeKind::Ink => ("rect", false),
        ShapeKind::Preset(preset) => (preset.prst(), false),
    };
    let _ = write!(
        s,
        "<xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"{id}\" name=\"Shape {}\"/><xdr:cNvSpPr{}/></xdr:nvSpPr><xdr:spPr>{}<a:prstGeom prst=\"{prst}\"><a:avLst/></a:prstGeom>",
        id - 1,
        if tx { " txBox=\"1\"" } else { "" },
        xfrm_rot(&sh.anchor, "a:xfrm", sh.rotation)
    );
    if let Some(c) = srgb(&sh.fill, theme) {
        let _ = write!(s, "<a:solidFill>{c}</a:solidFill>");
    } else if sh.format.no_fill {
        s.push_str("<a:noFill/>");
    }
    let line_c = srgb(&sh.line, theme);
    let line_width = sh.format.stroke_width_pt();
    // Arrowheads at the start and the end of a line.
    let heads = match sh.kind {
        ShapeKind::Arrow => (false, true),
        ShapeKind::Preset(preset) => preset.arrowheads(),
        _ => (false, false),
    };
    if sh.format.no_line {
        s.push_str("<a:ln><a:noFill/></a:ln>");
    } else if line_c.is_some() || line_width.is_some() || sh.kind == ShapeKind::Arrow || heads != (false, false) {
        // The grid paints a line or arrow with no stored width 2 px thick (1.5 pt), so that is the
        // width saved for it; it then looks the same after reopening.
        let default_width = if sh.kind.is_line() { 1.5 } else { 0.75 };
        let width = craft_drawingml::pt_to_emu(line_width.unwrap_or(default_width));
        let _ = write!(s, "<a:ln w=\"{width}\">");
        match line_c {
            Some(c) => {
                let _ = write!(s, "<a:solidFill>{c}</a:solidFill>");
            }
            None if sh.kind == ShapeKind::Arrow || heads != (false, false) => s.push_str("<a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill>"),
            None => {}
        }
        if heads.0 {
            s.push_str("<a:headEnd type=\"triangle\"/>");
        }
        if heads.1 {
            s.push_str("<a:tailEnd type=\"triangle\"/>");
        }
        s.push_str("</a:ln>");
    }
    s.push_str("</xdr:spPr>");
    // A WordArt with no text still writes its body, which carries the WordArt marker.
    // An icon's text is its name, not words to show.
    if (!sh.text.is_empty() && sh.kind != ShapeKind::Icon) || sh.kind == ShapeKind::WordArt {
        s.push_str(&text_body(sh, theme));
    }
    s.push_str("</xdr:sp>");
}

/// The text body of a shape written from the model.
fn text_body(sh: &Shape, theme: &Theme) -> String {
    let mut s = String::new();
    let f = &sh.format;
    let anchor = match f.anchor {
        Some(ShapeTextAnchor::Top) => " anchor=\"t\"",
        Some(ShapeTextAnchor::Middle) => " anchor=\"ctr\"",
        Some(ShapeTextAnchor::Bottom) => " anchor=\"b\"",
        None if sh.kind == ShapeKind::TextBox => " anchor=\"t\"",
        None => "",
    };
    if sh.kind == ShapeKind::WordArt {
        // Our WordArt marker: a (non-warping) text warp, which the reader maps back to WordArt.
        let _ = write!(
            s,
            "<xdr:txBody><a:bodyPr wrap=\"square\" rtlCol=\"0\"{anchor}><a:prstTxWarp prst=\"textNoShape\"><a:avLst/></a:prstTxWarp></a:bodyPr><a:lstStyle/>"
        );
    } else {
        let _ = write!(s, "<xdr:txBody><a:bodyPr wrap=\"square\" rtlCol=\"0\"{anchor}/><a:lstStyle/>");
    }
    let algn = match f.align {
        None => "",
        Some(ShapeTextAlign::Left) => " algn=\"l\"",
        Some(ShapeTextAlign::Center) => " algn=\"ctr\"",
        Some(ShapeTextAlign::Right) => " algn=\"r\"",
    };
    let rtl = if f.rtl { " rtl=\"1\"" } else { "" };
    let ppr = if algn.is_empty() && rtl.is_empty() { String::new() } else { format!("<a:pPr{algn}{rtl}/>") };
    let (rpr_attrs, rpr_body) = run_props(f, theme);
    for line in sh.text.split('\n') {
        if line.is_empty() {
            let _ = write!(s, "<a:p>{ppr}<a:endParaRPr lang=\"en-US\"{rpr_attrs}/></a:p>");
        } else if rpr_body.is_empty() {
            let _ = write!(s, "<a:p>{ppr}<a:r><a:rPr lang=\"en-US\"{rpr_attrs}/><a:t>{}</a:t></a:r></a:p>", esc(line));
        } else {
            let _ = write!(s, "<a:p>{ppr}<a:r><a:rPr lang=\"en-US\"{rpr_attrs}>{rpr_body}</a:rPr><a:t>{}</a:t></a:r></a:p>", esc(line));
        }
    }
    s.push_str("</xdr:txBody>");
    s
}

/// A text run's `a:rPr` attributes (size, bold, italic) and children in schema order (outline,
/// fill, typeface).
fn run_props(f: &ShapeFormat, theme: &Theme) -> (String, String) {
    let mut attrs = String::new();
    if let Some(sz) = f.font_size.filter(|v| v.is_finite()) {
        let _ = write!(attrs, " sz=\"{}\"", (sz.clamp(1.0, 4000.0) * 100.0).round() as u32);
    }
    if f.bold {
        attrs.push_str(" b=\"1\"");
    }
    if f.italic {
        attrs.push_str(" i=\"1\"");
    }
    let mut body = String::new();
    if let Some((c, w)) = &f.text_outline
        && let Some(c) = srgb(c, theme)
    {
        let emu = (w.clamp(0.0, 100.0) * 12700.0).round() as u32;
        let _ = write!(body, "<a:ln w=\"{emu}\"><a:solidFill>{c}</a:solidFill></a:ln>");
    }
    if let Some(c) = f.text_color.as_ref().and_then(|c| srgb(c, theme)) {
        let _ = write!(body, "<a:solidFill>{c}</a:solidFill>");
    }
    if let Some(c) = f.text_shadow.as_ref().and_then(|c| srgb(c, theme)) {
        let _ = write!(
            body,
            "<a:effectLst><a:outerShdw blurRad=\"38100\" dist=\"38100\" dir=\"2700000\" algn=\"tl\" rotWithShape=\"0\">{c}</a:outerShdw></a:effectLst>"
        );
    }
    if let Some(font) = &f.font {
        let _ = write!(body, "<a:latin typeface=\"{}\"/>", esc_attr(font));
    }
    (attrs, body)
}

/// File extension for an image MIME type.
pub fn image_ext(mime: &str, data: &[u8]) -> &'static str {
    match mime.to_ascii_lowercase().as_str() {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpeg",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        "image/tiff" => "tiff",
        "image/svg+xml" => "svg",
        "image/x-emf" => "emf",
        "image/x-wmf" => "wmf",
        "image/webp" => "webp",
        _ => {
            if data.starts_with(b"\x89PNG") {
                "png"
            } else if data.starts_with(&[0xFF, 0xD8]) {
                "jpeg"
            } else if data.starts_with(b"GIF8") {
                "gif"
            } else {
                "png"
            }
        }
    }
}

pub fn image_content_type(ext: &str) -> &'static str {
    match ext {
        "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tiff" => "image/tiff",
        "svg" => "image/svg+xml",
        "emf" => "image/x-emf",
        "wmf" => "image/x-wmf",
        "webp" => "image/webp",
        _ => "image/png",
    }
}

#[cfg(test)]
mod math_fallback_tests {
    use super::*;

    #[test]
    fn fallback_uses_one_alternative_and_ignores_properties() {
        let tb = crate::xml::parse(br#"<txBody><p><rPr><t>hidden</t></rPr><r><t>before </t></r><AlternateContent><Choice><r><t>choice</t></r></Choice><Fallback><r><t>fallback</t></r></Fallback></AlternateContent><r><t> after</t></r></p><p><r><t>next</t></r></p></txBody>"#).unwrap();
        assert_eq!(math_body_text(&tb), "before fallback after\nnext");
    }

    #[test]
    fn fallback_output_cap_keeps_utf8_intact() {
        let xml = format!("<txBody><p><r><t>a{}</t></r></p></txBody>", "λ".repeat(1 << 19));
        let tb = crate::xml::parse(xml.as_bytes()).unwrap();
        let text = math_body_text(&tb);
        assert_eq!(text.len(), (1 << 20) - 1);
        assert!(text.starts_with('a') && text.ends_with('λ'));
    }
}
