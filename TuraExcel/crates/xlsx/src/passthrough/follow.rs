//! Kept form controls follow the workbook: the cells they are linked to are written as they are
//! called now, and the option button stored as chosen is the one its linked cell names.
//!
//! An application that opens the file puts the number of the chosen option button into the linked
//! cell (other controls take the cell's value instead), so a stale choice would overwrite what
//! the user entered. The choice is stored twice: in the control's properties part
//! (`objectType="Radio"`, `checked`) and in the VML shape (`<x:Checked>`). Content that no button
//! stands for is lost on opening whatever the file says, which a save has to tell.
//!
//! Which buttons belong together isn't stated: a set is the buttons inside one group box, or of
//! one sheet without a box, and its first button is marked (`firstButton`). Groups of the drawing
//! help to tell sets apart.
//!
//! The places stored for kept controls, embedded objects and groups (rows, columns and offsets
//! into them) follow the sheet's inserted and deleted lines, and the cells the texts of a group
//! are linked to are called what they are now.

use super::read::shape_spans;
use super::{Ctx, Preserved, PreservedPart, PreservedRel, Workbook, esc_attr, normalize, xml};

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use quick_xml::escape::unescape;
use quick_xml::events::attributes::Attribute;
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::QName;
use quick_xml::{Reader, Writer, XmlVersion};
use turaexcel_core::{CellRef, MAX_COLS, MAX_ROWS, Value};
use turaexcel_model::{Anchor, AnchorMode, FileCorner, FileSpot, OptionOrder, PreservedLine, PreservedOption, PreservedOptions, PreservedRef, Sheet};

use crate::controls::{CT_CTRL_PROP, controls_in, controls_of, is_control_data, number_of, shape_number};

/// Attributes holding references: of a properties part, of an ActiveX control's `<controlPr>`,
/// and of a drawn shape.
const REF_ATTRS: &[&str] = &["fmlaGroup", "fmlaLink", "fmlaRange", "fmlaTxbx", "linkedCell", "listFillRange", "textlink"];
/// Elements of a VML shape's client data holding references.
const VML_REFS: &[&str] = &["FmlaGroup", "FmlaLink", "FmlaPict", "FmlaRange", "FmlaTxbx"];

fn is_ctrl_prop(q: &PreservedPart) -> bool {
    q.content_type.eq_ignore_ascii_case(CT_CTRL_PROP)
}

// ---------------------------------------------------------------- VML text

/// An element of VML text: its span and its text's, up to the first child.
struct Tag {
    span: (usize, usize),
    text: (usize, usize),
}

/// The elements named in `names` (any prefix) in VML text, which need not be well-formed XML.
fn tags(vml: &str, names: &[&str]) -> Vec<Tag> {
    let mut out = vec![];
    for (i, _) in vml.match_indices('<') {
        let rest = vml.get(i + 1..).unwrap_or("");
        let Some(end) = rest.find(|c: char| c.is_whitespace() || c == '>' || c == '/') else { break };
        let name = rest.get(..end).map_or("", |n| n.rsplit(':').next().unwrap_or(n));
        if !names.contains(&name) {
            continue;
        }
        let Some(open) = rest.find('>').map(|j| i + 1 + j + 1) else { break };
        if vml.get(..open).is_some_and(|t| t.ends_with("/>")) {
            out.push(Tag { span: (i, open), text: (open, open) });
            continue;
        }
        let Some(stop) = vml.get(open..).and_then(|t| t.find('<')).map(|j| open + j) else { break };
        let Some(close) = vml.get(stop..).and_then(|t| t.find('>')).map(|j| stop + j + 1) else { break };
        out.push(Tag { span: (i, close), text: (open, stop) });
    }
    out
}

fn plain(text: &str) -> String {
    unescape(text).map_or_else(|_| text.to_string(), Cow::into_owned).trim().to_string()
}

/// The text of the first element `name` of a shape.
fn tag_text(shape: &str, name: &str) -> Option<String> {
    tags(shape, &[name]).first().and_then(|t| shape.get(t.text.0..t.text.1)).map(plain)
}

/// `<x:Checked/>` and `<x:Checked>1</x:Checked>` are a chosen button, `0` and no element aren't.
fn shape_checked(shape: &str) -> bool {
    tag_text(shape, "Checked").is_some_and(|t| t != "0")
}

/// A control's shape in VML text.
struct VmlShape<'a> {
    number: u64,
    start: usize,
    text: &'a str,
    /// The innermost and outermost `v:group` it is in, 0 for none.
    groups: (u32, u32),
}

fn vml_shapes(vml: &str) -> Vec<VmlShape<'_>> {
    let mut edges: Vec<(usize, bool)> = vml
        .match_indices("<v:group")
        .filter(|(i, m)| vml.get(i + m.len()..).is_some_and(|s| s.starts_with(|c: char| c.is_whitespace() || c == '>')))
        .map(|(i, _)| (i, true))
        .chain(vml.match_indices("</v:group>").map(|(i, _)| (i, false)))
        .collect();
    edges.sort_unstable();
    let mut edges = edges.into_iter().peekable();
    let (mut open, mut n) = (Vec::<u32>::new(), 0u32);
    let mut out = vec![];
    for (a, b) in shape_spans(vml) {
        while let Some((_, opens)) = edges.next_if(|(i, _)| *i < a) {
            if opens {
                n = n.saturating_add(1);
                open.push(n);
            } else {
                open.pop();
            }
        }
        let text = vml.get(a..b).unwrap_or("");
        let Some(number) = xml::first_start(text.as_bytes(), "shape").and_then(|s| number_of(&s)) else { continue };
        let groups = (open.last().copied().unwrap_or(0), open.first().copied().unwrap_or(0));
        out.push(VmlShape { number, start: a, text, groups });
    }
    out
}

/// Whether a VML drawing has a form control whose number isn't `known`.
pub(crate) fn has_other_controls(vml: &[u8], known: impl Fn(u64) -> bool) -> bool {
    let vml = String::from_utf8_lossy(vml);
    vml_shapes(&vml).iter().any(|s| !known(s.number) && xml::first_start(s.text.as_bytes(), "ClientData").is_some_and(|d| is_control_data(&d)))
}

// ---------------------------------------------------------------- places

/// A column, the offset into it, a row and the offset into it.
type Corner = [i64; 4];

/// A number in kept XML, and where its text is.
type Number = (i64, (usize, usize));

/// A place in kept XML: the top left and bottom right corner.
struct Marks {
    mode: AnchorMode,
    /// The number of the control's or embedded object's shape.
    shape: Option<u64>,
    corners: [[Option<Number>; 4]; 2],
}

/// The places in a drawing's anchors, or in a sheet's `<controls>` and `<oleObjects>`.
fn marks(x: &str) -> Vec<Marks> {
    let mut reader = Reader::from_str(x);
    let mut out: Vec<Marks> = vec![];
    let (mut shape, mut open, mut corner, mut field) = (None, false, None, None);
    while let Ok(start) = usize::try_from(reader.buffer_position()) {
        let event = match reader.read_event() {
            Ok(Event::Eof) | Err(_) => break,
            Ok(event) => event,
        };
        match event {
            Event::Start(e) => {
                let attr = |name: &str| e.try_get_attribute(name).ok().flatten().map(|a| a.value.trim().to_string());
                let on = |name: &str| attr(name).is_some_and(|v| matches!(v.as_str(), "1" | "true"));
                let mode = match e.local_name().as_ref() {
                    "control" | "oleObject" => {
                        shape = attr("shapeId").as_deref().and_then(shape_number);
                        None
                    }
                    "twoCellAnchor" => Some(match attr("editAs").as_deref() {
                        Some("oneCell") => AnchorMode::MoveOnly,
                        Some("absolute") => AnchorMode::Absolute,
                        _ => AnchorMode::MoveAndSize,
                    }),
                    "oneCellAnchor" => Some(AnchorMode::MoveOnly),
                    "anchor" => Some(mode_of(on("moveWithCells"), on("sizeWithCells"))),
                    "from" if open => {
                        corner = Some(0);
                        None
                    }
                    "to" if open => {
                        corner = Some(1);
                        None
                    }
                    name => {
                        field = ["col", "colOff", "row", "rowOff"].iter().position(|f| *f == name);
                        None
                    }
                };
                if let Some(mode) = mode {
                    out.push(Marks { mode, shape, corners: [[None; 4]; 2] });
                    open = true;
                }
            }
            Event::Text(_) => {
                if let (Some(c), Some(f), Ok(end)) = (corner, field, usize::try_from(reader.buffer_position()))
                    && let Some(value) = x.get(start..end).and_then(|t| t.trim().parse().ok())
                    && let Some(at) = out.last_mut().and_then(|m: &mut Marks| m.corners.get_mut(c)).and_then(|m| m.get_mut(f))
                {
                    *at = Some((value, (start, end)));
                }
            }
            Event::End(e) => match e.local_name().as_ref() {
                "from" | "to" => corner = None,
                "twoCellAnchor" | "oneCellAnchor" | "anchor" => open = false,
                _ => field = None,
            },
            _ => {}
        }
    }
    out
}

fn mode_of(moves: bool, sizes: bool) -> AnchorMode {
    match (moves, sizes) {
        (_, true) => AnchorMode::MoveAndSize,
        (true, false) => AnchorMode::MoveOnly,
        _ => AnchorMode::Absolute,
    }
}

/// Where the text of a shape's `x:Anchor` is, and its corners.
fn vml_corners(shape: &str) -> Option<((usize, usize), [Corner; 2])> {
    let at = tags(shape, &["Anchor"]).first()?.text;
    let nums: Vec<i64> = shape.get(at.0..at.1)?.split(',').filter_map(|t| t.trim().parse().ok()).collect();
    let [c1, dx1, r1, dy1, c2, dx2, r2, dy2] = nums.as_slice() else { return None };
    Some((at, [[*c1, *dx1, *r1, *dy1], [*c2, *dx2, *r2, *dy2]]))
}

/// How a VML shape moves: it says when it does *not* move or size with the cells.
fn vml_mode(shape: &str) -> AnchorMode {
    let with = |name: &str| tag_text(shape, name).is_none_or(|t| t.eq_ignore_ascii_case("false") || t == "0");
    mode_of(with("MoveWithCells"), with("SizeWithCells"))
}

/// Calls `add` with the column and row of every corner in kept XML.
pub(super) fn anchor_lines(x: &str, add: &mut dyn FnMut([u32; 2])) {
    for [col, _, row, _] in marks(x).iter().flat_map(|m| &m.corners) {
        if let (Some((col, _)), Some((row, _))) = (col, row) {
            add([u32::try_from(*col).unwrap_or(0), u32::try_from(*row).unwrap_or(0)]);
        }
    }
}

/// The anchor of a group that keeps its size when the cells under it change, with its corners.
fn own_size(x: &str, sheet: &Sheet) -> Option<(Anchor, Marks)> {
    let m = marks(x).into_iter().next().filter(|m| m.mode != AnchorMode::MoveAndSize && m.corners.iter().flatten().all(Option::is_some))?;
    let [from, to] = m.corners.map(|c| {
        let [col, col_off, row, row_off] = c.map(|n| n.map_or(0, |(n, _)| n));
        FileCorner { col: u32::try_from(col).unwrap_or(0), col_off, row: u32::try_from(row).unwrap_or(0), row_off }
    });
    Some((Anchor::from_file(sheet, 0, FileSpot::TwoCell { from, to, stated: false }, m.mode), m))
}

/// The size of a group (its anchor `x`) that keeps it when the cells under it change.
pub(super) fn group_size(x: &str, sheet: &Sheet) -> Option<[f32; 2]> {
    own_size(x, sheet).map(|(a, _)| [a.width, a.height])
}

/// The group `x` with its far corner where `size` puts it.
pub(super) fn sized<'x>(x: Cow<'x, str>, sheet: &Sheet, [width, height]: [f32; 2]) -> Cow<'x, str> {
    let Some((mut anchor, m)) = own_size(&x, sheet) else { return x };
    let same = |a: f32, b: f32| (a - b).abs() < 0.01;
    if same(anchor.width, width) && same(anchor.height, height) {
        return x;
    }
    if !same(anchor.width, width) {
        anchor.width = width;
    }
    if !same(anchor.height, height) {
        anchor.height = height;
    }
    let FileSpot::TwoCell { to, .. } = anchor.spot(sheet) else { return x };
    let now = [i64::from(to.col), to.col_off, i64::from(to.row), to.row_off];
    let [_, far] = m.corners;
    let edits = far.iter().flatten().zip(now).map(|((_, (a, b)), now)| (*a, *b, now.to_string())).collect();
    Cow::Owned(replaced(&x, edits))
}

/// [`anchor_lines`] for a VML drawing.
pub(super) fn vml_lines(vml: &str, add: &mut dyn FnMut([u32; 2])) {
    for [col, _, row, _] in vml_shapes(vml).iter().filter_map(|s| vml_corners(s.text)).flat_map(|(_, corners)| corners) {
        add([u32::try_from(col).unwrap_or(0), u32::try_from(row).unwrap_or(0)]);
    }
}

/// The cells the texts of a group are linked to.
pub(super) fn group_refs(x: &str) -> Vec<String> {
    let mut out = vec![];
    ref_attrs(x.as_bytes(), &mut |t| {
        if !t.is_empty() {
            out.push(t);
        }
    });
    out
}

/// The lines (rows or columns) that are somewhere else now: where, and whether the line there
/// only took the place of a deleted one.
type Moved = HashMap<i64, (i64, bool)>;

fn moved(lines: &[PreservedLine], count: u32) -> Moved {
    let last = count.saturating_sub(1);
    lines.iter().filter(|l| l.now != l.was || l.cut).map(|l| (i64::from(l.was), (i64::from(l.now.min(last)), l.cut))).collect()
}

/// Text with the replacements `edits` made: from, to, what goes there.
fn replaced(text: &str, mut edits: Vec<(usize, usize, String)>) -> String {
    edits.sort_by_key(|e| (e.0, e.1));
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (a, b, new) in edits {
        out.push_str(text.get(last..a).unwrap_or(""));
        out.push_str(&new);
        last = b;
    }
    out.push_str(text.get(last..).unwrap_or(""));
    out
}

fn vml_text(p: &Preserved) -> Cow<'_, str> {
    p.vml.as_ref().map_or(Cow::Borrowed(""), |v| String::from_utf8_lossy(&v.data))
}

// ---------------------------------------------------------------- reading

/// Notes what the kept form controls of a sheet refer to, and their sets of option buttons.
/// `drawing` is the sheet's drawing part.
pub(super) fn note(cx: &mut Ctx<'_>, p: &mut Preserved, drawing: Option<&str>) {
    let mut seen = HashSet::new();
    let mut refs = vec![];
    let mut add = |t: String| {
        if !t.is_empty() && seen.insert(t.clone()) {
            refs.push(PreservedRef { was: t.clone(), now: t });
        }
    };
    let parts = p.parts.iter().filter(|q| is_ctrl_prop(q)).map(|q| &q.data[..]);
    for data in parts.chain(p.elements.iter().filter(|e| e.slot == "controls").map(|e| e.xml.as_bytes())) {
        ref_attrs(data, &mut add);
    }
    let vml = vml_text(p);
    for (a, b) in shape_spans(&vml) {
        let shape = vml.get(a..b).unwrap_or("");
        tags(shape, VML_REFS).iter().filter_map(|t| shape.get(t.text.0..t.text.1)).for_each(|t| add(plain(t)));
    }
    let options = option_sets(cx, p, &vml, drawing);
    drop(vml);
    p.refs = refs;
    p.options = options;
}

/// The references in the attributes of XML, up to where it is damaged.
fn ref_attrs(data: &[u8], add: &mut dyn FnMut(String)) {
    let text = xml::to_utf8(data);
    let mut reader = Reader::from_reader(text.as_ref());
    let mut buf = vec![];
    while let Ok(ev) = reader.read_event_into(&mut buf) {
        match ev {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => {
                for a in e.attributes().with_checks(false).flatten() {
                    if REF_ATTRS.contains(&a.key.local_name().as_ref())
                        && let Ok(v) = a.normalized_value(XmlVersion::Explicit1_0)
                    {
                        add(v.trim().to_string());
                    }
                }
            }
            _ => {}
        }
        buf.clear();
    }
}

/// An edge of a control: a column or row and the offset into it.
type Edge = (i64, i64);

/// Where a control is.
#[derive(Clone, Copy)]
struct Place {
    left: Edge,
    top: Edge,
    right: Edge,
    bottom: Edge,
}

impl Place {
    /// Whether the top left corner of `o` is inside.
    fn has_corner(&self, o: &Place) -> bool {
        self.left <= o.left && self.top <= o.top && o.left < self.right && o.top < self.bottom
    }
    fn has(&self, o: &Place) -> bool {
        self.has_corner(o) && o.right <= self.right && o.bottom <= self.bottom
    }
}

struct Radio {
    button: PreservedOption,
    link: Option<String>,
    first: bool,
    /// The innermost and the outermost group it is in, 0 for none.
    groups: (u32, u32),
    /// The innermost group box it is in, whole and by its top left corner.
    boxes: (Option<usize>, Option<usize>),
}

/// The sets of option buttons among a sheet's kept controls that are linked to a cell.
fn option_sets(cx: &mut Ctx<'_>, p: &Preserved, vml: &str, drawing: Option<&str>) -> Vec<PreservedOptions> {
    let shapes = vml_shapes(vml);
    let by_number: HashMap<u64, &VmlShape<'_>> = shapes.iter().map(|s| (s.number, s)).collect();
    let parts: HashMap<String, &PreservedPart> = p.parts.iter().filter(|q| is_ctrl_prop(q)).map(|q| (normalize(&q.name), q)).collect();
    let rels: HashMap<&str, &PreservedRel> = p.rels.iter().filter(|r| !r.external).map(|r| (r.id.as_str(), r)).collect();
    let trees: Vec<xml::El> = p.elements.iter().filter(|e| e.slot == "controls").filter_map(|e| xml::parse(e.xml.as_bytes()).ok()).collect();
    let mut radios = vec![];
    // Both the VML shape and the sheet have the position, in different units.
    let (mut places, mut boxes) = (Vec::<[Option<Place>; 2]>::new(), Vec::<[Option<Place>; 2]>::new());
    let mut add = |shape: u64, part: Option<String>, props: Option<&xml::El>, marks: Option<Place>| {
        let v = by_number.get(&shape);
        let data = v.and_then(|v| xml::first_start(v.text.as_bytes(), "ClientData"));
        let kind = props.and_then(|e| e.attr("objectType")).or_else(|| data.as_ref()?.attr("ObjectType")).unwrap_or("").trim();
        let place = [v.and_then(|v| vml_place(v.text)), marks];
        if kind.eq_ignore_ascii_case("gbox") {
            boxes.push(place);
        } else if kind.eq_ignore_ascii_case("radio") {
            let text = |name: &str| v.and_then(|v| tag_text(v.text, name));
            let (first, link) = match props {
                Some(e) => (e.flag("firstButton", false), e.attr("fmlaLink").map(|l| l.trim().to_string())),
                None => (text("FirstButton").is_some_and(|t| t != "0"), text("FmlaLink")),
            };
            let link = link.filter(|l| !l.is_empty());
            let groups = v.map_or((0, 0), |v| v.groups);
            radios.push(Radio { button: PreservedOption { shape, part }, link, first, groups, boxes: (None, None) });
            places.push(place);
        }
    };
    let mut listed = HashSet::new();
    for control in trees.iter().filter_map(controls_of).flat_map(controls_in) {
        let Some(shape) = control.attr("shapeId").and_then(shape_number).filter(|n| listed.insert(*n)) else { continue };
        let part = control.attr("id").and_then(|id| rels.get(id)).and_then(|r| parts.get(&normalize(&r.target)));
        let props = part.and_then(|q| xml::parse(&q.data).ok()).filter(|e| e.name == "formControlPr");
        let marks = control.child("controlPr").and_then(|pr| pr.child("anchor")).and_then(marker_place);
        add(shape, props.as_ref().and(part).map(|q| q.name.clone()), props.as_ref(), marks);
    }
    for s in shapes.iter().filter(|s| !listed.contains(&s.number)) {
        add(s.number, None, None, None);
    }
    if radios.is_empty() {
        return vec![];
    }
    let source = usize::from(places.iter().chain(&boxes).any(|[vml, _]| vml.is_none()));
    let of = |p: &[Option<Place>; 2]| p.get(source).copied().flatten();
    let boxes: Vec<Place> = boxes.iter().filter_map(of).collect();
    for (r, at) in radios.iter_mut().zip(&places) {
        let Some(at) = of(at) else { continue };
        r.boxes = (innermost(&boxes, |b| b.has(&at)), innermost(&boxes, |b| b.has_corner(&at)));
    }
    // The drawing has the groups; older files have them only in the VML drawing.
    if let Some(root) = drawing.and_then(|d| cx.pkg.read_xml(d).ok().flatten()) {
        let mut groups = HashMap::new();
        drawing_groups(&root, (0, 0), &mut 0, &mut groups);
        if radios.iter().any(|r| groups.contains_key(&r.button.shape)) {
            radios.iter_mut().for_each(|r| r.groups = groups.get(&r.button.shape).copied().unwrap_or((0, 0)));
        }
    }
    sets_of(&radios)
}

/// The box that `has` a control and lies inside the others that do.
fn innermost(boxes: &[Place], has: impl Fn(&Place) -> bool) -> Option<usize> {
    let around = boxes.iter().enumerate().filter(|(_, b)| has(b));
    around.max_by_key(|(_, b)| (b.left, b.top, std::cmp::Reverse((b.right, b.bottom)))).map(|(i, _)| i)
}

/// `x:Anchor`: the left column and offset, the top row and offset, the right column, the bottom row.
fn vml_place(shape: &str) -> Option<Place> {
    let (_, [[c1, dx1, r1, dy1], [c2, dx2, r2, dy2]]) = vml_corners(shape)?;
    Some(Place { left: (c1, dx1), top: (r1, dy1), right: (c2, dx2), bottom: (r2, dy2) })
}

fn marker_place(anchor: &xml::El) -> Option<Place> {
    let edge = |corner: &str, line: &str, off: &str| {
        let m = anchor.child(corner)?;
        let int = |n: &str| m.child(n)?.text.trim().parse::<i64>().ok();
        Some((int(line)?, int(off).unwrap_or(0)))
    };
    Some(Place {
        left: edge("from", "col", "colOff")?,
        top: edge("from", "row", "rowOff")?,
        right: edge("to", "col", "colOff")?,
        bottom: edge("to", "row", "rowOff")?,
    })
}

/// The innermost and outermost group of each control's shape in a drawing, by shape number.
fn drawing_groups(e: &xml::El, at: (u32, u32), n: &mut u32, out: &mut HashMap<u64, (u32, u32)>) {
    let at = if e.name == "grpSp" {
        *n = n.saturating_add(1);
        (*n, if at.1 == 0 { *n } else { at.1 })
    } else {
        at
    };
    if e.name == "compatExt"
        && let Some(shape) = e.attr("spid").and_then(shape_number)
    {
        out.entry(shape).or_insert(at);
    }
    for c in &e.children {
        drawing_groups(c, at, n, out);
    }
}

type Set<'a> = Vec<&'a Radio>;

/// The buttons by group and group box; with `at_first` a first button also starts a new set.
fn split<'a>(radios: &'a [Radio], key: impl Fn(&Radio) -> (u32, Option<usize>), at_first: bool) -> Vec<Set<'a>> {
    let mut sets: Vec<Set<'a>> = vec![];
    let mut open = HashMap::new();
    for r in radios {
        let at = open.entry(key(r)).or_insert(usize::MAX);
        match sets.get_mut(*at) {
            Some(set) if !(at_first && r.first && set.iter().any(|x| x.first)) => set.push(r),
            _ => {
                *at = sets.len();
                sets.push(vec![r]);
            }
        }
    }
    sets
}

fn one_link(set: &Set<'_>) -> bool {
    set.iter().filter_map(|r| r.link.as_deref()).collect::<HashSet<_>>().len() <= 1
}

/// Splits the buttons into sets, in the way that gives every set one first button: by group and
/// group box, then by the first buttons alone, as they follow each other.
fn sets_of(radios: &[Radio]) -> Vec<PreservedOptions> {
    let clear = |sets: &[Set<'_>]| sets.iter().all(|s| s.iter().filter(|r| r.first).count() == 1 && one_link(s));
    let shapes = |sets: &[Set<'_>]| sets.iter().map(|s| s.iter().map(|r| r.button.shape).collect()).collect::<Vec<Vec<u64>>>();
    let groupings: [fn(&Radio) -> u32; 3] = [|r| r.groups.0, |r| r.groups.1, |_| 0];
    let found = [false, true].into_iter().flat_map(|at_first| groupings.map(|group| (at_first, group))).find_map(|(at_first, group)| {
        let sets = split(radios, |r| (group(r), r.boxes.0), at_first);
        if !clear(&sets) {
            return None;
        }
        // A button that sticks out of its box: it may belong to the box or not.
        let other = split(radios, |r| (group(r), r.boxes.1), at_first);
        let order = if clear(&other) && shapes(&sets) != shapes(&other) {
            OptionOrder::Unclear
        } else if at_first {
            OptionOrder::Likely
        } else {
            OptionOrder::Known
        };
        Some((sets, order))
    });
    let (sets, order) = found.unwrap_or_else(|| {
        let sets = split(radios, |r| (r.groups.0, r.boxes.0), true);
        if sets.iter().all(one_link) {
            return (sets, OptionOrder::Likely);
        }
        // Nothing tells them apart but their links.
        let mut by_link: Vec<Set<'_>> = vec![];
        for r in radios.iter().filter(|r| r.link.is_some()) {
            match by_link.iter_mut().find(|s| s.first().is_some_and(|x| x.link == r.link)) {
                Some(s) => s.push(r),
                None => by_link.push(vec![r]),
            }
        }
        (by_link, OptionOrder::Unknown)
    });
    let mut uses: HashMap<&str, usize> = HashMap::new();
    for part in radios.iter().filter_map(|r| r.button.part.as_deref()) {
        *uses.entry(part).or_default() += 1;
    }
    let mut out = vec![];
    for mut set in sets {
        let Some(link) = set.iter().find_map(|r| r.link.clone()) else { continue };
        let mut order = order;
        // The marked button is the first; the others of a set it doesn't head may be in any order.
        if let Some(i) = set.iter().position(|r| r.first).filter(|i| *i > 0) {
            let first = set.remove(i);
            set.insert(0, first);
            if set.len() > 2 && order != OptionOrder::Unknown {
                order = OptionOrder::Unclear;
            }
        }
        if set.iter().any(|r| r.button.part.as_deref().and_then(|q| uses.get(q)).is_some_and(|n| *n > 1)) {
            order = OptionOrder::Unknown;
        }
        out.push(PreservedOptions { link, buttons: set.into_iter().map(|r| r.button.clone()).collect(), order, seen: None });
    }
    out
}

/// Compares the sets with the cells they are linked to, once the whole workbook has been read.
pub fn settle_options(wb: &mut Workbook) {
    for si in 0..wb.sheets.len() {
        let Some(p) = wb.sheet(si).and_then(|s| s.preserved.clone()).filter(|p| !p.options.is_empty()) else { continue };
        let chosen = stored(&p);
        let mut options = p.options.clone();
        for set in &mut options {
            set.seen = linked_cell(wb, si, &p, set).and_then(|at| named(wb, at, set));
            let stored = set.buttons.iter().position(|b| chosen.contains(&b.shape)).map_or(0, |i| i + 1);
            set.order = match set.order {
                OptionOrder::Known => OptionOrder::Known,
                OptionOrder::Likely if set.seen.is_none_or(|n| n == stored) => OptionOrder::Known,
                // The first button's number says nothing about the order of the others.
                OptionOrder::Unclear if set.seen == Some(stored) && stored > 1 => OptionOrder::Known,
                _ => OptionOrder::Unknown,
            };
        }
        if let Some(sheet) = wb.sheet_mut(si) {
            sheet.preserved = Some(Arc::new(Preserved { options, ..(*p).clone() }));
        }
    }
}

/// The shape numbers of the option buttons stored as chosen.
fn stored(p: &Preserved) -> HashSet<u64> {
    let vml = vml_text(p);
    let mut chosen: HashSet<u64> = vml_shapes(&vml).into_iter().filter(|s| shape_checked(s.text)).map(|s| s.number).collect();
    let parts: HashMap<String, &PreservedPart> = p.parts.iter().map(|q| (normalize(&q.name), q)).collect();
    for b in p.options.iter().flat_map(|s| &s.buttons) {
        if let Some(q) = b.part.as_deref().and_then(|n| parts.get(&normalize(n))) {
            if part_checked(&q.data) {
                chosen.insert(b.shape);
            } else {
                chosen.remove(&b.shape);
            }
        }
    }
    chosen
}

fn part_checked(data: &[u8]) -> bool {
    xml::first_start(data, "formControlPr").is_some_and(|e| e.attr("checked").is_some_and(|c| c.trim().eq_ignore_ascii_case("checked")))
}

// ---------------------------------------------------------------- writing

/// The linked cell of `set`, where one can be told.
fn linked_cell(wb: &Workbook, si: usize, p: &Preserved, set: &PreservedOptions) -> Option<(usize, CellRef)> {
    let link = p.refs.iter().find(|r| r.was == set.link).map_or(set.link.as_str(), |r| r.now.as_str());
    match wb.reference_areas(si, link.trim_start_matches('='))?.as_slice() {
        [(sheet, area)] => Some((*sheet, area.start)),
        _ => None,
    }
}

/// The number of the button that the linked cell of `set` chooses, as Excel reads it: 2.6 is the
/// second one and TRUE the first. 0 for none, `None` for text, which says nothing about the choice.
fn named(wb: &Workbook, (sheet, cell): (usize, CellRef), set: &PreservedOptions) -> Option<usize> {
    let number = match wb.sheet(sheet)?.value(cell) {
        Value::Text(_) => return None,
        Value::Number(n) if n >= 1.0 => n as usize,
        Value::Bool(true) => 1,
        _ => 0,
    };
    Some(if number <= set.buttons.len() { number } else { 0 })
}

/// Whether a linked cell that chooses no button is left alone when the file is opened: Excel puts
/// 0 in place of anything but nothing, FALSE and a number from 0 up to 1, typed or the result of a
/// formula.
fn stays_unchosen(wb: &Workbook, (sheet, cell): (usize, CellRef)) -> bool {
    wb.sheet(sheet).is_none_or(|s| match s.value(cell) {
        Value::Empty | Value::Bool(false) => true,
        Value::Number(n) => (0.0..1.0).contains(&n),
        _ => false,
    })
}

/// The cells linked to kept option buttons that Excel changes when it opens the saved file, as
/// (sheet, cell).
#[derive(Debug, Default)]
pub struct OptionCells {
    /// Those that get the old choice back: a save can't update it, not knowing the buttons' order.
    pub back: Vec<(usize, CellRef)>,
    /// Those that hold what no button stands for.
    pub replaced: Vec<(usize, CellRef)>,
}

pub fn cells_changing(wb: &Workbook) -> OptionCells {
    let mut out = OptionCells::default();
    for (si, p) in wb.sheets.iter().enumerate().filter_map(|(si, s)| Some((si, s.preserved.as_deref()?))) {
        for set in &p.options {
            let Some(at) = linked_cell(wb, si, p, set) else { continue };
            let now = named(wb, at, set);
            let list = if now.unwrap_or(0) == 0 && !stays_unchosen(wb, at) {
                &mut out.replaced
            } else if set.order != OptionOrder::Known && now != set.seen {
                &mut out.back
            } else {
                continue;
            };
            if !list.contains(&at) {
                list.push(at);
            }
        }
    }
    out
}

/// What changes in a sheet's kept form controls, embedded objects and groups when they are written.
#[derive(Default)]
pub(super) struct Follow<'a> {
    /// References that are something else now.
    refs: HashMap<&'a str, &'a str>,
    /// Whether an option button is chosen, by shape number and by properties part.
    shapes: HashMap<u64, bool>,
    parts: HashMap<String, bool>,
    cols: Moved,
    rows: Moved,
    /// How controls and embedded objects move, where the sheet or their group says it.
    modes: HashMap<u64, AnchorMode>,
}

impl<'a> Follow<'a> {
    pub(super) fn new(wb: &Workbook, si: usize, p: &'a Preserved) -> Follow<'a> {
        let refs = p.refs.iter().filter(|r| r.was != r.now).map(|r| (r.was.as_str(), r.now.as_str())).collect();
        let mut f = Follow { refs, cols: moved(&p.cols, MAX_COLS), rows: moved(&p.rows, MAX_ROWS), ..Default::default() };
        if f.has_moved() {
            let listed = p.elements.iter().flat_map(|e| marks(&e.xml)).filter_map(|m| Some((m.shape?, m.mode)));
            f.modes.extend(listed);
            // What is in a group moves as the group does.
            for g in p.groups.iter().filter(|g| !g.control) {
                let Some(mode) = marks(&g.xml).first().map(|m| m.mode) else { continue };
                f.modes.extend(super::groups::control_numbers(&g.xml).into_iter().map(|n| (n, mode)));
            }
        }
        for set in p.options.iter().filter(|s| s.order == OptionOrder::Known) {
            let Some(at) = linked_cell(wb, si, p, set) else { continue };
            let n = match named(wb, at, set) {
                Some(n) => n,
                // The choice that stood beside a text stays; the one a text took the place of is
                // an old answer.
                None if set.seen.is_none() => continue,
                None => 0,
            };
            for (i, b) in set.buttons.iter().enumerate() {
                f.shapes.insert(b.shape, i + 1 == n);
                if let Some(part) = &b.part {
                    f.parts.insert(normalize(part), i + 1 == n);
                }
            }
        }
        f
    }

    /// A kept part as it is written; `None` when it stays as it is.
    pub(super) fn part(&self, q: &PreservedPart) -> Option<PreservedPart> {
        if !is_ctrl_prop(q) {
            return None;
        }
        let checked = self.parts.get(&normalize(&q.name)).copied().filter(|c| *c != part_checked(&q.data));
        let data = self.attrs(&q.data, checked)?;
        Some(PreservedPart { data: Arc::from(data), ..q.clone() })
    }

    /// A kept element of the sheet, or a group of its drawing, as it is written.
    pub(super) fn element<'x>(&self, x: &'x str) -> Cow<'x, str> {
        let x = match self.attrs(x.as_bytes(), None).and_then(|v| String::from_utf8(v).ok()) {
            Some(x) => Cow::Owned(x),
            None => Cow::Borrowed(x),
        };
        if !self.has_moved() {
            return x;
        }
        let mut edits = vec![];
        for m in marks(&x) {
            let mode = m.shape.and_then(|n| self.modes.get(&n)).copied().unwrap_or(m.mode);
            let was = m.corners.map(|c| c.map(|n| n.map_or(0, |(n, _)| n)));
            let now = self.corners(was, mode);
            for ((at, was), now) in m.corners.iter().flatten().zip(was.iter().flatten()).zip(now.iter().flatten()) {
                if let Some((_, (a, b))) = at.filter(|_| was != now) {
                    edits.push((a, b, now.to_string()));
                }
            }
        }
        if edits.is_empty() { x } else { Cow::Owned(replaced(&x, edits)) }
    }

    fn has_moved(&self) -> bool {
        !self.cols.is_empty() || !self.rows.is_empty()
    }

    /// Where the corners of an object are now. An edge whose line was deleted is at the start of
    /// the one that took its place.
    fn corners(&self, [from, to]: [Corner; 2], mode: AnchorMode) -> [Corner; 2] {
        let edge = |lines: &Moved, line: i64, off: i64| lines.get(&line).map_or((line, off), |(now, cut)| (*now, if *cut { 0 } else { off }));
        let place = |[col, dx, row, dy]: Corner| {
            let ((col, dx), (row, dy)) = (edge(&self.cols, col, dx), edge(&self.rows, row, dy));
            [col, dx, row, dy]
        };
        match mode {
            AnchorMode::Absolute => [from, to],
            AnchorMode::MoveAndSize => [place(from), place(to)],
            AnchorMode::MoveOnly => {
                let now = place(from);
                let [col, _, row, _] = from;
                let [to_col, dx, to_row, dy] = to;
                let [now_col, _, now_row, _] = now;
                let keep = |to: i64, by: i64, count: u32| if by == 0 { to } else { (to + by).clamp(0, i64::from(count) - 1) };
                [now, [keep(to_col, now_col - col, MAX_COLS), dx, keep(to_row, now_row - row, MAX_ROWS), dy]]
            }
        }
    }

    /// XML with its references, and the root's `checked`, as they are now; `None` when nothing
    /// changes, or the XML is damaged.
    fn attrs(&self, data: &[u8], checked: Option<bool>) -> Option<Vec<u8>> {
        if self.refs.is_empty() && checked.is_none() {
            return None;
        }
        let text = xml::to_utf8(data);
        let mut reader = Reader::from_reader(text.as_ref());
        let mut writer = Writer::new(Vec::with_capacity(data.len()));
        let mut buf = vec![];
        let (mut root, mut changed) = (true, checked.is_some());
        let mut map = |e: &BytesStart<'_>| -> Option<BytesStart<'static>> {
            let checked = checked.filter(|_| root);
            root = false;
            let mut out = BytesStart::new(e.name().as_ref().to_string());
            for a in e.attributes().with_checks(false) {
                let a = a.ok()?;
                let local = a.key.local_name();
                if checked.is_some() && local.as_ref() == "checked" {
                    continue;
                }
                let now = if REF_ATTRS.contains(&local.as_ref()) {
                    a.normalized_value(XmlVersion::Explicit1_0).ok().and_then(|v| self.refs.get(v.trim()).copied())
                } else {
                    None
                };
                changed |= now.is_some();
                let value = now.map_or_else(|| a.value.replace('"', "&quot;"), esc_attr);
                out.push_attribute(Attribute { key: a.key, value: Cow::Owned(value) });
            }
            if checked == Some(true) {
                out.push_attribute(Attribute { key: QName("checked"), value: Cow::Borrowed("Checked") });
            }
            Some(out)
        };
        loop {
            match reader.read_event_into(&mut buf).ok()? {
                Event::Eof => break,
                Event::Start(e) => writer.write_event(Event::Start(map(&e)?)).ok()?,
                Event::Empty(e) => writer.write_event(Event::Empty(map(&e)?)).ok()?,
                ev => writer.write_event(ev).ok()?,
            }
            buf.clear();
        }
        changed.then(|| writer.into_inner())
    }

    /// The kept VML drawing as it is written; `None` when it stays as it is.
    pub(super) fn vml(&self, q: &PreservedPart) -> Option<PreservedPart> {
        if self.refs.is_empty() && self.shapes.is_empty() && !self.has_moved() {
            return None;
        }
        let vml = String::from_utf8_lossy(&q.data);
        // Replacements of text, in order.
        let mut edits: Vec<(usize, usize, String)> = vec![];
        for s in vml_shapes(&vml) {
            for t in tags(s.text, VML_REFS) {
                let text = s.text.get(t.text.0..t.text.1).unwrap_or("");
                if let Some(now) = self.refs.get(plain(text).as_str()) {
                    edits.push((s.start + t.text.0, s.start + t.text.1, xml::esc(now)));
                }
            }
            if let Some(((a, b), was)) = vml_corners(s.text).filter(|_| self.has_moved()) {
                let now = self.corners(was, self.modes.get(&s.number).copied().unwrap_or_else(|| vml_mode(s.text)));
                if now != was {
                    let text = now.iter().flatten().map(i64::to_string).collect::<Vec<_>>().join(", ");
                    edits.push((s.start + a, s.start + b, text));
                }
            }
            if let Some(on) = self.shapes.get(&s.number).copied().filter(|on| *on != shape_checked(s.text)) {
                edits.extend(tags(s.text, &["Checked"]).iter().map(|t| (s.start + t.span.0, s.start + t.span.1, String::new())));
                if on && let Some((i, prefix)) = client_data_end(s.text) {
                    edits.push((s.start + i, s.start + i, format!("<{prefix}Checked>1</{prefix}Checked>")));
                }
            }
        }
        if edits.is_empty() {
            return None;
        }
        Some(PreservedPart { data: Arc::from(replaced(&vml, edits).into_bytes()), ..q.clone() })
    }
}

/// Where the client data of a shape ends, and its namespace prefix (`x:`).
fn client_data_end(shape: &str) -> Option<(usize, &str)> {
    let name = shape.rfind("ClientData>")?;
    let start = shape.get(..name)?.rfind("</")?;
    Some((start, shape.get(start + 2..name)?))
}
