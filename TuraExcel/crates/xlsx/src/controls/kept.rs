//! Buttons, scroll bars and spin buttons as the file has them. Each is there four times: a shape in
//! the sheet's VML drawing, a properties part, an entry in the sheet's list and a hidden shape in
//! the drawing. Reading keeps the XML of each, and a save writes only what was edited since into
//! it. What a file doesn't have (old ones have the VML alone) is made from the VML shape.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use craft_xml::{El, Local, Node};
use turaexcel_core::color::INDEXED;
use turaexcel_model::{AnchorMode, ControlKind, ControlSource, FileCorner, FileSpot, FormControl, Sheet};

use super::{NS_X14, caption_lines, kind_of, macro_ref, shape_number};
use crate::chart::kept::{kid, named, place, take};
use crate::drawing::{declared, each_element, each_relation, parse_kept, retype};
use crate::passthrough::undeclared;
use crate::tables::EMU_PER_PX;
use crate::xml::{esc, esc_attr};

/// Most bytes kept of a control in one place, and of its properties part, which many controls can
/// share.
const MAX_PIECE: usize = 256 * 1024;
const MAX_PROPERTIES: usize = 64 * 1024;
/// Most bytes kept of all the controls of a workbook.
const MAX_KEPT: usize = 64 * 1024 * 1024;
/// The longest caption read, and how deep its formats can be nested.
const MAX_CAPTION: usize = 4_096;
const MAX_NESTING: usize = 32;

/// The names that every VML drawing TuraExcel writes declares.
const VML_NAMES: [(&str, &str); 3] =
    [("v", "urn:schemas-microsoft-com:vml"), ("o", "urn:schemas-microsoft-com:office:office"), ("x", "urn:schemas-microsoft-com:office:excel")];

/// Where things go in a shape's client data.
const DATA: &[&str] = &[
    "MoveWithCells",
    "SizeWithCells",
    "Anchor",
    "PrintObject",
    "Locked",
    "DefaultSize",
    "AutoFill",
    "AutoLine",
    "AutoPict",
    "FmlaMacro",
    "TextHAlign",
    "TextVAlign",
    "LockText",
    "FmlaLink",
    "NoThreeD",
    "NoThreeD2",
    "Val",
    "Min",
    "Max",
    "Inc",
    "Page",
    "Horiz",
    "Dx",
];
/// References that TuraExcel doesn't follow for these controls: kept, they would lead elsewhere
/// once cells move.
const OTHER_REFS: [&str; 4] = ["FmlaGroup", "FmlaPict", "FmlaRange", "FmlaTxbx"];

// ---------------------------------------------------------------- reading

/// What a file has of a control.
#[derive(Default)]
pub(super) struct Found<'a> {
    /// Its shape, and the names the VML drawing declares.
    pub vml: Option<(&'a El, &'a [(String, String)])>,
    pub properties: Option<&'a Properties>,
    pub entry: Option<&'a El>,
    pub twin: Option<String>,
}

/// What can be kept of a properties part, which many controls can share: worked out once.
pub(super) struct Properties {
    /// Empty for one that can't be kept.
    xml: String,
    /// Whether the part has nothing else.
    whole: bool,
}

impl Properties {
    pub fn of(bytes: &[u8]) -> Properties {
        let text = crate::xml::to_utf8(bytes);
        let mut whole = true;
        let xml = std::str::from_utf8(&text).ok().and_then(parse_kept).map(|mut e| {
            for name in OTHER_REFS {
                let name = name.replace('F', "f");
                whole &= e.attr(&name).is_none_or(|v| v.trim().is_empty());
                e.remove_attr(&name);
            }
            e.to_xml()
        });
        let xml = xml.filter(|x| properties_of(x).is_some()).unwrap_or_default();
        Properties { whole: whole && !xml.is_empty(), xml }
    }
}

/// The controls the list of the worksheet `root` has with their properties, by the number of their
/// shape.
pub(super) fn entries(root: &El) -> HashMap<u64, &El> {
    let mut out = HashMap::new();
    let lists = root.descendants().filter(|e| e.local() == "controls");
    for e in lists.flat_map(El::descendants).filter(|e| e.local() == "control" && kid(e, "controlPr").is_some()) {
        if let Some(n) = e.attr("shapeId").and_then(shape_number) {
            out.entry(n).or_insert(e);
        }
    }
    out
}

/// VML text as XML: HTML in it need not close a line break, and knows a name for a space.
pub(super) fn as_xml(vml: &str) -> String {
    let mut out = String::with_capacity(vml.len());
    let mut last = 0;
    for (i, _) in vml.match_indices('<') {
        let Some(tag) = vml.get(i..).filter(|_| i >= last) else { continue };
        let named = |name: &str| tag.get(..name.len()).is_some_and(|t| t.eq_ignore_ascii_case(name));
        let (end, closed) = if named("</br>") {
            ("</br>".len(), String::new())
        } else if named("<br") && tag.get(3..).is_some_and(|t| t.starts_with(|c: char| c.is_whitespace() || matches!(c, '>' | '/'))) {
            // Without an end, nothing after it is XML either.
            let Some(end) = tag.find('>') else { break };
            (end + 1, format!("{}/>", tag.get(..end).unwrap_or("").trim_end_matches('/')))
        } else {
            continue;
        };
        out.push_str(vml.get(last..i).unwrap_or(""));
        out.push_str(&closed);
        last = i + end;
    }
    out.push_str(vml.get(last..).unwrap_or(""));
    if out.contains("&nbsp;") { out.replace("&nbsp;", "&#160;") } else { out }
}

/// Whether anything in `e` refers to another part, which isn't kept with it.
fn refers(e: &El) -> bool {
    e.attrs.iter().any(|(k, _)| k.starts_with("r:") || k.rsplit(':').next() == Some("relid")) || e.elements().any(refers)
}

/// Whether `e`, put where the names `known` are declared, says all it needs and refers to nothing.
fn alone(e: &El, known: &[&str]) -> bool {
    let mut root = e.clone();
    let mut alone = true;
    each_relation(&mut root, &mut |_| alone = false);
    each_element(&mut root, &mut |e| alone &= !e.name.starts_with('?') && !e.attrs.iter().any(|(k, _)| k.starts_with('?')));
    alone && undeclared(&e.to_xml(), known).is_empty()
}

fn data_of(shape: &El) -> Option<&El> {
    shape.child("x:ClientData")
}

/// A kept VML shape: that of one control, with names that mean what they do in TuraExcel's VML.
fn shape_of(xml: &str) -> Option<El> {
    let e = piece(xml, MAX_PIECE).filter(|e| e.name == "v:shape" && data_of(e).is_some())?;
    let other = |(k, v): &(String, String)| VML_NAMES.iter().any(|(p, ns)| k.strip_prefix("xmlns:") == Some(p) && v != ns);
    let nested = e.descendants().any(|c| matches!(c.local(), "shape" | "shapetype" | "group" | "xml"));
    let plain = !nested && !std::iter::once(&e).chain(e.descendants()).any(|c| c.attrs.iter().any(other));
    (plain && !refers(&e) && alone(&e, &VML_NAMES.map(|(p, _)| p))).then_some(e)
}

/// A kept properties part.
fn properties_of(xml: &str) -> Option<El> {
    let e = piece(xml, MAX_PROPERTIES).filter(|e| e.local() == "formControlPr")?;
    let key = if e.prefix().is_empty() { "xmlns".to_string() } else { format!("xmlns:{}", e.prefix()) };
    (e.attr(&key) == Some(NS_X14) && !refers(&e) && alone(&e, &[])).then_some(e)
}

/// A kept `<control>`. It names its own properties part; that name is given when it is written.
fn entry_of(xml: &str) -> Option<El> {
    let e = piece(xml, MAX_PIECE).filter(|e| e.name == "control")?;
    (!e.elements().any(refers) && alone(&e, &["r"])).then_some(e)
}

/// A kept twin: the anchor of one shape, or the `mc:AlternateContent` it is in.
fn twin_of(xml: &str) -> Option<El> {
    let e = piece(xml, MAX_PIECE).filter(|e| matches!(e.local(), "twoCellAnchor" | "AlternateContent"))?;
    let count = |names: &[&str]| e.descendants().filter(|c| names.contains(&c.local())).count();
    let one = count(&["sp"]) == 1 && count(&["twoCellAnchor"]) == 1;
    let other = count(&["pic", "cxnSp", "grpSp", "graphicFrame", "oneCellAnchor", "absoluteAnchor"]) > 0;
    let mut root = e.clone();
    let mut plain = one && !other && !refers(&e);
    each_relation(&mut root, &mut |_| plain = false);
    plain.then_some(e)
}

fn piece(xml: &str, max: usize) -> Option<El> {
    if xml.is_empty() || xml.len() > max { None } else { parse_kept(xml) }
}

impl Found<'_> {
    /// What can be kept of the control, within `kept`, the bytes kept so far; and whether that is
    /// all there is.
    pub fn keep(self, kept: &mut usize) -> (ControlSource, bool) {
        let mut whole = true;
        let mut take = |xml: Option<Cow<'_, str>>, fits: &dyn Fn(&str) -> bool| {
            let Some(xml) = xml else { return String::new() };
            let total = kept.saturating_add(xml.len());
            if total > MAX_KEPT || !fits(&xml) {
                whole = false;
                return String::new();
            }
            *kept = total;
            xml.into_owned()
        };
        let mut cut = false;
        let vml = self.vml.map(|(shape, names)| {
            let mut shape = shape.clone();
            if let Some(data) = shape.child_mut(Local("ClientData")) {
                cut |= OTHER_REFS.iter().any(|name| !self::take(data, name).is_empty());
            }
            // Names of the drawing's own go with the shape.
            let usual = |k: &str, v: &str| VML_NAMES.iter().any(|(p, ns)| k.strip_prefix("xmlns:") == Some(*p) && v == *ns);
            for prefix in undeclared(&shape.to_xml(), &[]) {
                let key = format!("xmlns:{prefix}");
                if let Some((k, v)) = names.iter().find(|(k, v)| *k == key && !usual(k, v)) {
                    shape.set_attr(k, v);
                }
            }
            shape.to_xml().into()
        });
        let properties = self.properties.map(|p| p.xml.as_str().into());
        cut |= self.properties.is_some_and(|p| !p.whole);
        let entry = self.entry.map(|e| {
            let mut e = e.clone();
            if let Some(pr) = e.child_mut(Local("controlPr")) {
                cut |= pr.remove_attr("listFillRange").is_some_and(|r| !r.trim().is_empty());
            }
            for prefix in undeclared(&e.to_xml(), &["r"]) {
                if let Some((p, ns)) = craft_xlsx::ns::NAMESPACES.iter().find(|(p, _)| *p == prefix) {
                    e.set_attr(&format!("xmlns:{p}"), ns);
                }
            }
            e.to_xml().into()
        });
        let twin = self.twin.map(|xml| {
            let Some(mut e) = piece(&xml, MAX_PIECE) else { return xml.into() };
            each_element(&mut e, &mut |e| {
                if e.local() == "sp" && e.attr("textlink").is_some_and(|t| !t.trim().is_empty()) {
                    e.set_attr("textlink", "");
                    cut = true;
                }
            });
            e.to_xml().into()
        });
        let source = ControlSource {
            vml: take(vml, &|x| shape_of(x).is_some()),
            // This was seen to be right when it was read.
            properties: take(properties, &|_| true),
            entry: take(entry, &|x| entry_of(x).is_some()),
            twin: take(twin, &|x| twin_of(x).is_some()),
            read: FormControl::default(),
        };
        (source, whole && !cut)
    }
}

/// The names a VML drawing declares.
pub(super) fn names(root: &El) -> Vec<(String, String)> {
    declared(root, vec![])
}

/// The text of a control's twin: a line for each paragraph and line break.
fn twin_text(xml: &str) -> Option<String> {
    let twin = piece(xml, MAX_PIECE)?;
    let body = twin.find(Local("txBody"))?;
    let line = |p: &El| {
        p.elements().fold(String::new(), |mut line, e| {
            match e.local() {
                "br" => line.push('\n'),
                "r" | "fld" => line.push_str(&kid(e, "t").map(|t| t.text().into_owned()).unwrap_or_default()),
                _ => {}
            }
            line
        })
    };
    Some(body.children(Local("p")).map(line).collect::<Vec<_>>().join("\n"))
}

// ---------------------------------------------------------------- captions

/// The format of a piece of a caption, as the HTML of VML gives it.
#[derive(Clone, Default, PartialEq)]
struct Format {
    face: Option<String>,
    /// In twentieths of a point.
    size: Option<u32>,
    /// `RRGGBB`.
    color: Option<String>,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
}

struct Run {
    text: String,
    format: Format,
}

/// A caption's lines, with white space as HTML has it: how the file lays its text out says
/// nothing.
#[derive(Default)]
struct Lines {
    done: Vec<Vec<Run>>,
    line: Vec<Run>,
    blocks: usize,
    len: usize,
}

impl Lines {
    fn text(&mut self, text: &str, format: &Format) {
        for c in text.chars() {
            if self.len >= MAX_CAPTION {
                return;
            }
            let space = matches!(c, ' ' | '\t' | '\r' | '\n');
            if space && self.line.last().is_none_or(|r| r.text.ends_with(' ')) {
                continue;
            }
            let c = if space { ' ' } else { c };
            self.len += c.len_utf8();
            match self.line.last_mut().filter(|r| r.format == *format) {
                Some(run) => run.text.push(c),
                None => self.line.push(Run { text: c.to_string(), format: format.clone() }),
            }
        }
    }

    fn end(&mut self) {
        let mut line = std::mem::take(&mut self.line);
        if let Some(last) = line.last_mut() {
            last.text.truncate(last.text.trim_end_matches(' ').len());
        }
        line.retain(|r| !r.text.is_empty());
        self.len = self.len.saturating_add(1);
        self.done.push(line);
    }

    fn read(&mut self, e: &El, format: &Format, depth: usize) {
        if depth > MAX_NESTING || self.len >= MAX_CAPTION {
            return;
        }
        for node in &e.children {
            let e = match node {
                Node::Text(t) | Node::CData(t) => {
                    self.text(t, format);
                    continue;
                }
                Node::El(e) => e,
                _ => continue,
            };
            let mut format = format.clone();
            match e.local().to_ascii_lowercase().as_str() {
                "br" => self.end(),
                "div" | "p" => {
                    if self.blocks > 0 || !self.line.is_empty() {
                        self.end();
                    }
                    self.blocks += 1;
                }
                "b" | "strong" => format.bold = true,
                "i" | "em" => format.italic = true,
                "u" => format.underline = true,
                "s" | "strike" => format.strike = true,
                "font" => font(e, &mut format),
                // It got in here by an element that isn't closed.
                "clientdata" | "shape" => continue,
                _ => {}
            }
            self.read(e, &format, depth + 1);
        }
    }
}

fn font(e: &El, format: &mut Format) {
    if let Some(face) = e.attr("face").filter(|f| !f.trim().is_empty()) {
        format.face = Some(face.trim().to_string());
    }
    if let Some(size) = e.attr_u32("size").filter(|s| (20..=8_180).contains(s)) {
        format.size = Some(size);
    }
    let Some(color) = e.attr("color").map(str::trim) else { return };
    let hex = |h: &str| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit());
    let given = match color.strip_prefix('#') {
        Some(h) => Some(h.to_ascii_uppercase()).filter(|h| hex(h)),
        None => color.parse::<usize>().ok().and_then(|i| INDEXED.get(i)).map(|rgb| format!("{rgb:06X}")),
    };
    format.color = given.or(format.color.take());
}

/// The lines of the caption in a VML shape, without empty ones around them.
fn lines(shape: &El) -> Vec<Vec<Run>> {
    let Some(text) = kid(shape, "textbox") else { return vec![] };
    let mut lines = Lines::default();
    lines.read(text, &Format::default(), 0);
    lines.end();
    let Some(last) = lines.done.iter().rposition(|l| !l.is_empty()) else { return vec![] };
    lines.done.truncate(last + 1);
    lines.done.into_iter().skip_while(Vec::is_empty).collect()
}

/// The caption of the button with the VML `shape` and the `twin` in the drawing. VML doesn't tell
/// the white space of a caption from that of its layout; where the twin has the same text, it
/// does, and it has the text where the VML is damaged.
pub(super) fn text_of(shape: Option<&El>, twin: Option<&str>) -> String {
    let text = shape.map(caption).unwrap_or_default();
    let damaged = shape.is_none_or(|s| kid(s, "ClientData").is_none());
    let words = |t: &str| t.split_whitespace().map(str::to_string).collect::<Vec<_>>();
    twin.and_then(twin_text).filter(|t| damaged || words(t) == words(&text)).unwrap_or(text)
}

fn caption(shape: &El) -> String {
    let line = |l: &Vec<Run>| l.iter().map(|r| r.text.as_str()).collect::<String>();
    lines(shape).iter().map(line).collect::<Vec<_>>().join("\n")
}

// ---------------------------------------------------------------- writing

/// A control that is written into the XML it was read from.
pub(crate) struct Now<'a> {
    c: &'a FormControl,
    source: &'a ControlSource,
    sheet: &'a Sheet,
    /// The number of its shape.
    number: u64,
    /// Where its corners are now, if that is another place than in the file: the column, the
    /// offset in it, the row and the offset in that, of both. Offsets are in English metric units.
    corners: [Option<i64>; 8],
}

fn corners_of(spot: FileSpot) -> Option<[i64; 8]> {
    let FileSpot::TwoCell { from, to, .. } = spot else { return None };
    let corner = |c: FileCorner| [i64::from(c.col), c.col_off, i64::from(c.row), c.row_off];
    let ([a, b, c, d], [e, f, g, h]) = (corner(from), corner(to));
    Some([a, b, c, d, e, f, g, h])
}

fn set_or_remove(e: &mut El, name: &str, value: Option<&str>) {
    match value {
        Some(v) => e.set_attr(name, v),
        None => {
            e.remove_attr(name);
        }
    }
}

/// Sets what the client data `data` has as `name`.
fn set_data(data: &mut El, name: &str, value: Option<&str>) {
    let Some(value) = value else {
        take(data, name);
        return;
    };
    let text: Vec<Node> = Some(value).filter(|v| !v.is_empty()).map(|v| Node::Text(v.to_string())).into_iter().collect();
    if let Some(e) = data.child_mut(Local(name)) {
        e.children = text;
    } else {
        let e = El { children: text, ..El::new(named(data, name)) };
        place(data, e, DATA);
    }
}

/// `style` with `value` for `name`.
fn styled(style: &str, name: &str, value: &str) -> String {
    let mut found = false;
    let mut parts: Vec<String> = style
        .split(';')
        .map(|part| match part.split_once(':') {
            Some((key, _)) if key.trim().eq_ignore_ascii_case(name) => {
                found = true;
                format!("{key}:{value}")
            }
            _ => part.to_string(),
        })
        .collect();
    if !found {
        parts.retain(|p| !p.trim().is_empty());
        parts.push(format!("{name}:{value}"));
    }
    parts.join(";")
}

fn style_value<'a>(shape: &'a El, name: &str) -> Option<&'a str> {
    let parts = shape.attr("style")?.split(';').filter_map(|p| p.split_once(':'));
    parts.into_iter().find(|(key, _)| key.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim())
}

/// How the shapes of a sheet's controls are stacked, by their places in the list, if that isn't
/// as in the file: they share out the places they had.
pub(super) fn restacked(sheet: &Sheet) -> HashMap<usize, i64> {
    let kept: Vec<_> = sheet.controls.iter().enumerate().filter_map(|(i, c)| Some((i, c.file.get()?))).collect();
    if kept.iter().zip(kept.iter().skip(1)).all(|((_, a), (_, b))| a.read.id < b.read.id) {
        return HashMap::new();
    }
    let at = |s: &ControlSource| style_value(&shape_of(&s.vml)?, "z-index")?.parse::<i32>().ok().map(i64::from);
    let found: Vec<(usize, i64)> = kept.into_iter().filter_map(|(i, s)| Some((i, at(s)?))).collect();
    let mut places: Vec<i64> = found.iter().map(|(_, z)| *z).collect();
    places.sort_unstable();
    let mut last = i64::MIN;
    let place = |((i, _), z): (&(usize, i64), i64)| {
        last = z.max(last.saturating_add(1));
        (*i, last)
    };
    found.iter().zip(places).map(place).collect()
}

/// The path to the first text of a caption, as places among the children; where there is none, to
/// where one would go.
fn begins(e: &El) -> Option<Vec<usize>> {
    e.children.iter().enumerate().find_map(|(i, c)| match c {
        Node::Text(t) | Node::CData(t) if !t.trim_matches([' ', '\t', '\r', '\n']).is_empty() => Some(vec![i]),
        Node::El(c) => begins(c).map(|mut path| {
            path.insert(0, i);
            path
        }),
        _ => None,
    })
}

/// Leaves nothing in `e` but the elements on `path`, with `text` in the last.
fn only(e: &mut El, path: &[usize], text: Vec<Node>) {
    let next = path.split_first().and_then(|(i, rest)| e.children.get(*i).map(|c| (c.clone(), rest)));
    match next {
        Some((Node::El(mut child), rest)) => {
            only(&mut child, rest, text);
            e.children = vec![Node::El(child)];
        }
        _ => e.children = text,
    }
}

/// Gives a VML shape another caption, all of it in the format the old one began with.
fn recaption(shape: &mut El, text: &str) {
    if kid(shape, "textbox").is_none() {
        let at = shape.children.iter().position(|c| matches!(c, Node::El(e) if e.local() == "ClientData"));
        let made = El::new("v:textbox").with_child(El::new("div").with_attr("style", "text-align:center"));
        shape.children.insert(at.unwrap_or(0), Node::El(made));
    }
    let Some(textbox) = shape.child_mut(Local("textbox")) else { return };
    let path = begins(textbox).unwrap_or_else(|| {
        let mut path = vec![];
        let mut at = &*textbox;
        while let Some((i, e)) = at.children.iter().enumerate().find_map(|(i, c)| if let Node::El(e) = c { Some((i, e)) } else { None }) {
            if e.local().eq_ignore_ascii_case("br") {
                break;
            }
            path.push(i);
            at = e;
        }
        path
    });
    let mut nodes = vec![];
    for (i, line) in caption_lines(text).enumerate() {
        if i > 0 {
            nodes.push(Node::El(El::new("br")));
        }
        if !line.is_empty() {
            nodes.push(Node::Text(line.to_string()));
        }
    }
    only(textbox, &path, nodes);
}

/// Whether the object with this mode moves with its cells, and whether it sizes with them.
fn follows(mode: AnchorMode) -> [bool; 2] {
    match mode {
        AnchorMode::MoveAndSize => [true, true],
        AnchorMode::MoveOnly => [true, false],
        AnchorMode::Absolute => [false, false],
    }
}

impl<'a> Now<'a> {
    /// `None` for a control of TuraExcel's own.
    pub fn new(sheet: &'a Sheet, c: &'a FormControl, number: u64) -> Option<Now<'a>> {
        let source = c.file.get().filter(|s| s.read.kind == c.kind)?;
        let was = source.read.anchor.file_spot().and_then(corners_of);
        let now = corners_of(c.anchor.spot(sheet))?;
        let moved = |i: usize| now.get(i).copied().filter(|v| was.as_ref().and_then(|w| w.get(i)) != Some(v));
        Some(Now { c, source, sheet, number, corners: std::array::from_fn(moved) })
    }

    fn was(&self) -> &FormControl {
        &self.source.read
    }

    /// The new value of something that was edited, `None` for nothing there.
    fn edit<T: PartialEq>(&self, of: impl Fn(&FormControl) -> T) -> Option<T> {
        Some(of(self.c)).filter(|now| *now != of(self.was()))
    }

    fn alt(&self) -> Option<Option<String>> {
        self.edit(|c| Some(c.alt.clone()).filter(|a| !a.is_empty()))
    }

    /// The numbers and the link that were edited, as (name in the VML, name in the properties, value).
    fn numbers(&self) -> Vec<(&'static str, &'static str, Option<String>)> {
        let mut out = vec![];
        if self.c.kind == ControlKind::Button {
            return out;
        }
        if let Some(link) = self.edit(|c| c.link.clone()) {
            out.push(("FmlaLink", "fmlaLink", link));
        }
        let mut number = |vml, name, now: Option<u32>| out.extend(now.map(|now| (vml, name, Some(now.to_string()))));
        number("Val", "val", self.edit(|c| c.value));
        number("Min", "min", self.edit(|c| c.min));
        number("Max", "max", self.edit(|c| c.max));
        number("Inc", "inc", self.edit(|c| c.step));
        number("Page", "page", self.edit(|c| c.page).filter(|_| self.c.kind == ControlKind::Slider));
        out
    }

    /// Whether the slider was turned, and lies now.
    fn turned(&self) -> Option<bool> {
        self.edit(|c| c.horizontal).filter(|_| self.c.kind == ControlKind::Slider)
    }

    /// Its VML shape. `named`: no other shape of the drawing has the name this one goes by.
    pub fn shape(&self, stacked: Option<i64>, named: &mut HashSet<String>) -> Option<El> {
        let mut shape = shape_of(&self.source.vml)?;
        if data_of(&shape)?.attr("ObjectType").and_then(kind_of) != Some(self.c.kind) {
            return None;
        }
        let number = format!("_x0000_s{}", self.number);
        let spid = shape.attrs.iter().find(|(k, _)| k.ends_with(":spid")).map(|(k, _)| k.clone());
        let name = shape.attr("id").filter(|id| shape_number(id).is_none() && self.edit(|c| c.name.clone()).is_none()).map(str::to_string);
        match (spid, name.filter(|name| named.insert(name.clone()))) {
            (Some(spid), Some(_)) => shape.set_attr(&spid, &number),
            (spid, _) => {
                shape.set_attr("id", &number);
                if let Some(spid) = spid {
                    shape.set_attr(&spid, &number);
                }
            }
        }
        if shape.has_attr("type") {
            shape.set_attr("type", "#_x0000_t201");
        }
        if let Some(alt) = self.alt() {
            set_or_remove(&mut shape, "alt", alt.as_deref());
        }
        self.style(&mut shape, stacked);
        if self.c.kind == ControlKind::Button && self.c.text != self.was().text {
            recaption(&mut shape, &self.c.text);
        }
        if let Some(data) = shape.child_mut(Local("ClientData")) {
            self.data(data);
        }
        Some(shape)
    }

    fn style(&self, shape: &mut El, stacked: Option<i64>) {
        let a = &self.c.anchor;
        let left = self.sheet.col_left(a.cell.col) + f64::from(a.dx);
        let top = self.sheet.row_top(a.cell.row) + f64::from(a.dy);
        let sizes = [("margin-left", left), ("margin-top", top), ("width", a.width.into()), ("height", a.height.into())];
        let mut style = shape.attr("style").unwrap_or("").to_string();
        for ((name, px), edited) in sizes.into_iter().zip(a.edited()) {
            if edited {
                style = styled(&style, name, &format!("{:.2}pt", px.max(0.0) * 0.75));
            }
        }
        if let Some(z) = stacked {
            style = styled(&style, "z-index", &z.to_string());
        }
        if shape.attr("style").unwrap_or("") != style {
            shape.set_attr("style", style);
        }
    }

    fn data(&self, data: &mut El) {
        let flag = |on: bool| on.then_some("");
        if let Some([moves, sizes]) = self.edit(|c| follows(c.anchor.mode)) {
            // These mean that the object does not move (size) with its cells.
            set_data(data, "MoveWithCells", flag(!moves));
            set_data(data, "SizeWithCells", flag(!sizes));
        }
        if self.corners.iter().any(Option::is_some) {
            let text = kid(data, "Anchor").map(|a| a.text().into_owned()).unwrap_or_default();
            let was: Vec<i64> = text.split(',').filter_map(|n| n.trim().parse().ok()).collect();
            let all = corners_of(self.c.anchor.spot(self.sheet)).unwrap_or_default();
            let px = |i: usize, v: i64| if i % 2 == 1 { (v as f64 / EMU_PER_PX).round() as i64 } else { v };
            let now = all.iter().zip(&self.corners).enumerate().map(|(i, (all, moved))| {
                let stays = was.get(i).copied().filter(|_| was.len() == all_len(&self.corners) && moved.is_none());
                stays.unwrap_or_else(|| px(i, *all)).to_string()
            });
            set_data(data, "Anchor", Some(&now.collect::<Vec<_>>().join(", ")));
        }
        for (name, on) in [("PrintObject", self.edit(|c| c.print)), ("Locked", self.edit(|c| c.locked))] {
            if let Some(on) = on {
                set_data(data, name, (!on).then_some("False"));
            }
        }
        if let Some(action) = self.edit(macro_ref) {
            set_data(data, "FmlaMacro", action.as_deref());
        }
        for (name, _, value) in self.numbers() {
            set_data(data, name, value.as_deref());
        }
        if let Some(lies) = self.turned() {
            set_data(data, "Horiz", flag(lies));
        }
    }

    /// Its properties part.
    pub fn properties(&self) -> Option<String> {
        let mut e = properties_of(&self.source.properties)?;
        if e.attr("objectType").and_then(kind_of) != Some(self.c.kind) {
            return None;
        }
        for (_, name, value) in self.numbers() {
            set_or_remove(&mut e, name, value.as_deref());
        }
        if let Some(lies) = self.turned() {
            set_or_remove(&mut e, "horiz", lies.then_some("1"));
        }
        Some(format!("{}{}", crate::write::XML_DECL, e.to_xml()))
    }

    /// Its entry in the sheet's list, with the relationship `rid` to its properties part.
    pub fn entry(&self, rid: &str) -> Option<String> {
        let mut e = entry_of(&self.source.entry)?;
        e.set_attr("shapeId", self.number);
        e.set_attr("r:id", rid);
        if self.edit(|c| c.name.clone()).is_some() || !e.has_attr("name") {
            e.set_attr("name", self.c.display_name());
        }
        let pr = e.child_mut(Local("controlPr"))?;
        for (name, on) in [("print", self.edit(|c| c.print)), ("locked", self.edit(|c| c.locked))] {
            if let Some(on) = on {
                set_or_remove(pr, name, (!on).then_some("0"));
            }
        }
        if let Some(alt) = self.alt() {
            set_or_remove(pr, "altText", alt.as_deref());
        }
        if let Some(action) = self.edit(macro_ref) {
            set_or_remove(pr, "macro", action.as_deref());
        }
        if let Some(link) = self.edit(|c| c.link.clone()).filter(|_| pr.has_attr("linkedCell")) {
            set_or_remove(pr, "linkedCell", link.as_deref());
        }
        let anchor = pr.child_mut(Local("anchor"))?;
        if let Some(now) = self.edit(|c| follows(c.anchor.mode)) {
            for (name, on) in ["moveWithCells", "sizeWithCells"].into_iter().zip(now) {
                set_or_remove(anchor, name, on.then_some("1"));
            }
        }
        self.mark(anchor)?;
        Some(e.to_xml())
    }

    /// Writes where the corners are now into the markers of `anchor`.
    fn mark(&self, anchor: &mut El) -> Option<()> {
        let names = ["from", "to"].into_iter().flat_map(|corner| ["col", "colOff", "row", "rowOff"].map(|name| (corner, name)));
        for ((corner, name), now) in names.zip(&self.corners) {
            if let Some(now) = now {
                let e = anchor.child_mut(Local(corner))?.child_mut(Local(name))?;
                e.children = vec![Node::Text(now.to_string())];
            }
        }
        Some(())
    }

    /// The anchor of the shape that stands for it in the drawing.
    pub fn twin(&self) -> Option<String> {
        let mut root = twin_of(&self.source.twin)?;
        let named = self.edit(|c| c.name.clone()).map(|_| self.c.display_name());
        let (alt, action) = (self.alt(), self.edit(macro_ref));
        let text = self.edit(|c| c.text.clone()).filter(|_| self.c.kind == ControlKind::Button);
        let [.., width, height] = self.c.anchor.edited();
        let mut whole = true;
        each_element(&mut root, &mut |e| match e.local() {
            "cNvPr" => {
                e.set_attr("id", self.number);
                if let Some(name) = &named {
                    e.set_attr("name", name);
                }
                if let Some(alt) = &alt {
                    set_or_remove(e, "descr", alt.as_deref());
                }
            }
            "compatExt" => e.set_attr("spid", format!("_x0000_s{}", self.number)),
            "sp" => {
                if let Some(action) = &action {
                    e.set_attr("macro", action.as_deref().unwrap_or(""));
                }
                if let Some(text) = &text {
                    match e.child_mut(Local("txBody")) {
                        Some(body) => retype(body, text),
                        None => whole = false,
                    }
                }
            }
            // Excel leaves the size of these shapes at nothing.
            "ext" if e.attr_i64("cx").is_some_and(|cx| cx > 0) => {
                for (name, edited, px) in [("cx", width, self.c.anchor.width), ("cy", height, self.c.anchor.height)] {
                    if edited {
                        e.set_attr(name, (f64::from(px.max(0.0)) * EMU_PER_PX).round() as i64);
                    }
                }
            }
            "clientData" => {
                for (name, on) in [("fLocksWithSheet", self.edit(|c| c.locked)), ("fPrintsWithSheet", self.edit(|c| c.print))] {
                    if let Some(on) = on {
                        set_or_remove(e, name, (!on).then_some("0"));
                    }
                }
            }
            "twoCellAnchor" => {
                if let Some(mode) = self.edit(|c| c.anchor.mode) {
                    let mode = match mode {
                        AnchorMode::MoveAndSize => None,
                        AnchorMode::MoveOnly => Some("oneCell"),
                        AnchorMode::Absolute => Some("absolute"),
                    };
                    set_or_remove(e, "editAs", mode);
                }
                whole &= self.mark(e).is_some();
            }
            _ => {}
        });
        whole.then(|| root.to_xml())
    }
}

fn all_len<T, const N: usize>(_: &[T; N]) -> usize {
    N
}

// ---------------------------------------------------------------- made from the VML

/// Whether the client data has the switch `name` on.
fn on(data: &El, name: &str) -> bool {
    kid(data, name).is_some_and(|e| !matches!(e.text().trim().to_ascii_lowercase().as_str(), "false" | "f" | "0"))
}

/// The properties part `made` for a control, with what its VML shape says beside.
pub(super) fn properties_from(shape: &El, made: String) -> String {
    let (Some(data), Some(mut e)) = (data_of(shape), parse_kept(&made)) else { return made };
    if data.attr("ObjectType").and_then(kind_of) != Some(ControlKind::Button) {
        let number = |name: &str| kid(data, name).and_then(|e| e.text().trim().parse::<u32>().ok()).map(|n| n.to_string());
        set_or_remove(&mut e, "dx", number("Dx").as_deref());
        if !e.has_attr("page")
            && let Some(page) = number("Page")
        {
            e.set_attr("page", page);
        }
    } else {
        // The VML says nothing of a caption at the left or the top, the properties nothing of one
        // in the middle.
        for (vml, name, usual) in [("TextHAlign", "textHAlign", "left"), ("TextVAlign", "textVAlign", "top")] {
            let side = kid(data, vml).map_or_else(|| usual.to_string(), |e| e.text().trim().to_ascii_lowercase());
            if ["left", "right", "top", "bottom", "justify", "distributed"].contains(&side.as_str()) {
                e.set_attr(name, side);
            }
        }
    }
    for (vml, name) in [("NoThreeD", "noThreeD"), ("NoThreeD2", "noThreeD2"), ("Colored", "colored"), ("JustLastX", "justLastX")] {
        if on(data, vml) {
            e.set_attr(name, "1");
        }
    }
    format!("{}{}", crate::write::XML_DECL, e.to_xml())
}

/// The attributes of a `<controlPr>` that only the VML shape says.
pub(super) fn entry_from(shape: &El) -> String {
    let Some(data) = data_of(shape) else { return String::new() };
    let off = |name: &str| kid(data, name).is_some() && !on(data, name);
    let names = [("AutoFill", " autoFill=\"0\""), ("AutoLine", " autoLine=\"0\"")];
    names.into_iter().filter(|(name, _)| off(name)).map(|(_, attr)| attr).collect()
}

/// The text body of a button's twin, with the caption and the formats of the VML shape.
pub(super) fn body_from(shape: &El) -> Option<String> {
    let data = data_of(shape)?;
    let side = |name: &str, usual: &'static str, sides: &[(&str, &'static str)]| {
        let said = kid(data, name).map(|e| e.text().trim().to_ascii_lowercase()).unwrap_or_default();
        sides.iter().find(|(s, _)| *s == said).map_or(usual, |(_, to)| to)
    };
    let many = [("center", "ctr"), ("justify", "just"), ("distributed", "dist")];
    let across = side("TextHAlign", "l", &[&many[..], &[("right", "r")]].concat());
    let down = side("TextVAlign", "t", &[&many[..], &[("bottom", "b")]].concat());
    let mut out = format!("<xdr:txBody><a:bodyPr anchor=\"{down}\"/><a:lstStyle/>");
    let mut lines = lines(shape);
    if lines.is_empty() {
        lines.push(vec![]);
    }
    for line in &lines {
        let _ = write!(out, "<a:p><a:pPr algn=\"{across}\"/>");
        for Run { text, format } in line {
            out.push_str("<a:r><a:rPr lang=\"en-US\"");
            if let Some(size) = format.size {
                let _ = write!(out, " sz=\"{}\"", size * 5);
            }
            for (set, attr) in
                [(format.bold, " b=\"1\""), (format.italic, " i=\"1\""), (format.underline, " u=\"sng\""), (format.strike, " strike=\"sngStrike\"")]
            {
                if set {
                    out.push_str(attr);
                }
            }
            out.push('>');
            if let Some(color) = &format.color {
                let _ = write!(out, "<a:solidFill><a:srgbClr val=\"{color}\"/></a:solidFill>");
            }
            if let Some(face) = &format.face {
                let _ = write!(out, "<a:latin typeface=\"{}\"/>", esc_attr(face));
            }
            let _ = write!(out, "</a:rPr><a:t>{}</a:t></a:r>", esc(text));
        }
        out.push_str("</a:p>");
    }
    out.push_str("</xdr:txBody>");
    Some(out)
}
