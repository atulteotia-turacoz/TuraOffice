//! The look of shapes and pictures, kept as the file has it: reading the original XML of an object
//! beside what TuraExcel models of it, and the colours it has there. `patch.rs` writes it back;
//! `passthrough/looks.rs` keeps what it refers to.

use craft_drawingml::color::Rgba as DmlRgba;
use craft_drawingml::part::NoSource;
use craft_drawingml::read as dml;
use craft_drawingml::style::{ColorRef, Fill};
use craft_xml::{El, Local, Node};
use turaexcel_model::{LookColors, Rgba, Workbook};

use super::outline::OutlineTheme;

mod patch;

pub(crate) use patch::retype;
pub(super) use patch::{Now, describe, relink, renumber};

use crate::chart::kept::{kid, named};
use crate::passthrough::is_relationships;

/// A deleted cell of a sheet that is there (`Data!#REF!`), which is no formula of TuraExcel's.
fn gone(cell: &str) -> bool {
    cell.ends_with("!#REF!")
}

/// The reference to the cell whose text a shape shows, as the model has it.
pub(crate) fn cell_from_file(text: &str) -> String {
    if gone(text) { text.to_string() } else { crate::fmla::from_file(text) }
}

fn cell_to_file(cell: &str) -> String {
    if gone(cell) { cell.to_string() } else { crate::fmla::text_to_file(cell) }
}

/// The kinds of objects whose look is kept.
const OBJECTS: [&str; 3] = ["sp", "cxnSp", "pic"];

/// A shape or picture read from a drawing, until what its XML refers to is kept as well.
pub struct LookIn {
    /// The object's id in the model.
    pub id: u32,
    /// Its XML and the attributes around it; `None` when the file has it in a form that can't be
    /// written back.
    pub original: Option<Original>,
    pub name: String,
    pub title: String,
    pub descr: String,
    pub hidden: bool,
    /// The relationship of a picture's own image.
    pub picture: Option<String>,
    /// The cell whose text it shows, as the file has the reference.
    pub cell: Option<String>,
    pub colors: LookColors,
    /// What messages call it.
    pub at: String,
    /// The file has more of it than that (another form for other programs), which is lost.
    pub more: bool,
}

/// The shapes and pictures of the sheet being read.
#[derive(Default)]
pub struct LooksIn {
    /// The drawing part they are in.
    pub part: String,
    pub items: Vec<LookIn>,
    /// Objects that TuraExcel can't read, as messages call them.
    pub dropped: Vec<String>,
    /// Charts and slicers whose frame has something that can't be kept.
    pub lost: Vec<turaexcel_model::LostLink>,
}

#[derive(Clone)]
pub struct Original {
    /// The object, with the namespace declarations it needs.
    pub object: El,
    pub client: Vec<(String, String)>,
    /// The attributes of the `mc:Choice` the whole anchor is in, if it is in one.
    pub choice: Option<Vec<(String, String)>>,
}

/// The drawing as the file has it: names, prefixes and all.
pub(super) struct Originals(Option<El>);

pub(crate) type Names = Vec<(String, String)>;

/// The namespace declarations of `e`, and the prefixes it lets other programs ignore, over those
/// `outer` has.
pub(crate) fn declared(e: &El, mut outer: Names) -> Names {
    for (k, v) in &e.attrs {
        if k == "xmlns" || k.starts_with("xmlns:") || k.ends_with(":Ignorable") {
            outer.retain(|(n, _)| n != k);
            outer.push((k.clone(), v.clone()));
        }
    }
    outer
}

pub(super) fn declare(e: &mut El, names: &Names) {
    let add: Vec<_> = names.iter().filter(|(k, _)| !e.has_attr(k)).cloned().collect();
    e.attrs.extend(add);
}

impl Originals {
    pub fn read(bytes: &[u8]) -> Originals {
        let opts = craft_xml::Options::default().with_limits(craft_xml::Limits {
            max_input: crate::package::MAX_PART as usize,
            max_depth: crate::xml::MAX_DEPTH,
            max_nodes: crate::xml::MAX_XML_NODES,
            ..craft_xml::Limits::DEFAULT
        });
        Originals(opts.parse(bytes).ok())
    }

    /// The object of child `item` of the drawing, and whether the file has more of it. For an
    /// `mc:AlternateContent` of whole anchors, the object of its `nth` anchor.
    pub fn object(&self, item: usize, nth: usize) -> (Option<Original>, bool) {
        let Some((root, e)) = self.0.as_ref().and_then(|root| Some((root, root.elements().nth(item)?))) else { return (None, false) };
        let names = declared(e, declared(root, vec![]));
        if e.local() != "AlternateContent" {
            return (original(e, &names, None), false);
        }
        let Some(branch) = kid(e, "Choice").or_else(|| kid(e, "Fallback")) else { return (None, false) };
        let names = declared(branch, names);
        let Some(anchor) = branch.elements().filter(|a| a.local().ends_with("Anchor")).nth(nth) else { return (None, false) };
        let choice = (branch.local() == "Choice").then(|| {
            let mut e = El { attrs: branch.attrs.clone(), ..El::default() };
            declare(&mut e, &names);
            e.attrs
        });
        let others = e.elements().filter(|b| !std::ptr::eq(*b, branch)).any(|b| b.elements().next().is_some());
        (original(anchor, &names, choice), others)
    }
}

fn original(anchor: &El, names: &Names, choice: Option<Names>) -> Option<Original> {
    let names = declared(anchor, names.clone());
    let mut object = anchor.elements().find(|c| !matches!(c.local(), "from" | "to" | "ext" | "pos" | "clientData"))?.clone();
    declare(&mut object, &names);
    let client = kid(anchor, "clientData").map(|c| c.attrs.clone()).unwrap_or_default();
    Some(Original { object, client, choice })
}

/// The anchor in the `mc:Choice` (with the attributes `choice`) that the file had it in.
pub(super) fn in_choice(anchor: &craft_xlsx::Anchor, choice: &[(String, String)]) -> String {
    const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
    let mut anchor = anchor.to_el();
    anchor.set_attr("xmlns:xdr", "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing");
    let choice = El { attrs: choice.to_vec(), ..El::new("mc:Choice") }.with_child(anchor);
    let mut choice = choice;
    choice.set_attr("xmlns:mc", MC);
    El::new("mc:AlternateContent").with_attr("xmlns:mc", MC).with_child(choice).with_child(El::new("mc:Fallback")).to_xml()
}

/// Whether `e` is an object of which TuraExcel keeps the look, in any of its forms.
pub(crate) fn is_object(e: &El) -> bool {
    OBJECTS.contains(&e.local()) || (e.local() == "AlternateContent" && e.elements().flat_map(El::elements).any(is_object))
}

/// Calls `f` with each form of the object `root` is: itself, or those in its `mc:AlternateContent`.
pub(super) fn each_form(root: &mut El, f: &mut dyn FnMut(&mut El)) {
    if root.local() == "AlternateContent" {
        root.elements_mut().for_each(|branch| branch.elements_mut().for_each(|e| each_form(e, f)));
    } else {
        f(root);
    }
}

/// Calls `f` with `e` and everything in it.
pub(crate) fn each(e: &mut El, f: &mut dyn FnMut(&mut El)) {
    f(e);
    e.elements_mut().for_each(|c| each(c, f));
}

/// Calls `f` with the value of every attribute of `root` that is a relationship's id.
pub(crate) fn each_relation(root: &mut El, f: &mut dyn FnMut(&mut String)) {
    fn visit(e: &mut El, outer: &[String], f: &mut dyn FnMut(&mut String)) {
        let own = e.ns_decls().any(|_| true).then(|| {
            let mut bound = outer.to_vec();
            for (prefix, ns) in e.ns_decls() {
                bound.retain(|b| b != prefix);
                if is_relationships(ns) && !prefix.is_empty() {
                    bound.push(prefix.to_string());
                }
            }
            bound
        });
        let bound = own.as_deref().unwrap_or(outer);
        for (k, v) in &mut e.attrs {
            if k.split_once(':').is_some_and(|(p, _)| bound.iter().any(|b| b == p)) && !v.is_empty() {
                f(v);
            }
        }
        e.elements_mut().for_each(|c| visit(c, bound, f));
    }
    visit(root, &[], f);
}

/// Takes out the links of `root` whose relationship `lost` says is of no use; whether there was one.
pub(crate) fn cut_links(root: &mut El, lost: &dyn Fn(&str) -> bool) -> bool {
    let mut any = false;
    each(root, &mut |e| {
        let before = e.children.len();
        e.children.retain(|c| {
            !matches!(c, Node::El(x) if matches!(x.local(), "hlinkClick" | "hlinkHover" | "hlinkMouseOver")
                && x.attr_local("id").is_some_and(|id| !id.is_empty() && lost(id)))
        });
        any |= e.children.len() != before;
    });
    any
}

// ---------------------------------------------------------------- colours

fn rgba(c: DmlRgba) -> Rgba {
    [c.r, c.g, c.b, c.a]
}

/// One colour for a fill of any kind; `None` for no fill, and for a picture.
fn one_color(fill: &Fill, theme: &OutlineTheme, placeholder: Option<DmlRgba>) -> Option<Rgba> {
    let color = |c: &ColorRef| rgba(c.resolve(&theme.colors, placeholder));
    match fill {
        Fill::Solid { color: c } => Some(color(c)),
        Fill::Pattern(p) => Some(color(&p.bg)),
        Fill::Gradient(g) if !g.stops.is_empty() => {
            let n = u32::try_from(g.stops.len()).ok()?;
            let sum = g.stops.iter().map(|s| color(&s.color)).fold([0u32; 4], |sum, c| {
                std::array::from_fn(|i| sum.get(i).copied().unwrap_or(0).saturating_add(c.get(i).copied().unwrap_or(0).into()))
            });
            Some(sum.map(|v| u8::try_from(v / n).unwrap_or(u8::MAX)))
        }
        _ => None,
    }
}

/// The colours of a shape (with canonical names): its own, else those its style takes from the theme.
pub(super) fn colors(obj: &El, theme: &OutlineTheme) -> LookColors {
    let Some(own) = kid(obj, "spPr") else { return LookColors::default() };
    let style = |name: &str| {
        let e = kid(kid(obj, "style")?, name)?;
        Some((e.attr_u32("idx").unwrap_or(0), dml::color(e).map(|c| c.resolve(&theme.colors, None))))
    };
    let fill = match dml::fill_of(&mut NoSource, own) {
        Some(fill) => one_color(&fill, theme, None),
        None => style("fillRef").and_then(|(idx, color)| one_color(theme.fill(idx)?, theme, color)),
    };
    let (idx, color) = style("lnRef").unwrap_or_default();
    let mut line = kid(own, "ln").map(|l| dml::line(&mut NoSource, l)).unwrap_or_default();
    if let Some(inherited) = theme.line(idx) {
        line.inherit(inherited);
    }
    let line = line.fill.as_ref().and_then(|fill| one_color(fill, theme, color));
    let text = kid(obj, "txBody").and_then(|body| {
        let runs = || body.children(Local("p")).flat_map(El::elements).filter(|r| matches!(r.local(), "r" | "fld"));
        let first = runs().next().and_then(|r| kid(r, "rPr")).and_then(|p| kid(p, "solidFill"));
        let usual = || kid(kid(kid(kid(body, "lstStyle")?, "lvl1pPr")?, "defRPr")?, "solidFill");
        first.or_else(usual).and_then(dml::color).map(|c| c.resolve(&theme.colors, None))
    });
    let text = text.or_else(|| style("fontRef").and_then(|(_, color)| color));
    LookColors { fill, line, text: text.map(rgba) }
}

/// Works out the colours of the workbook's shapes again, after its theme was changed.
pub fn refresh_look_colors(wb: &mut Workbook) {
    let themed = |look: &turaexcel_model::Look| !look.source.xml.is_empty();
    let theme = std::cell::OnceCell::new();
    for si in 0..wb.sheets.len() {
        if !wb.sheet(si).is_some_and(|s| s.shapes.iter().any(|s| s.file.get().is_some_and(themed))) {
            continue;
        }
        let theme = theme.get_or_init(|| OutlineTheme::new(&wb.theme.clone()));
        let Some(sheet) = wb.sheet_mut(si) else { continue };
        for look in sheet.shapes.iter_mut().filter_map(|s| s.file.get_mut()).filter(|l| themed(l)) {
            if let Some(mut object) = parse(&look.source.xml) {
                let mut first = None;
                each_form(&mut object, &mut |form| {
                    first.get_or_insert_with(|| colors(form, theme));
                });
                look.colors = first.unwrap_or_default();
            }
        }
    }
}

/// The shapes (sheet and id) that were edited into something their original XML doesn't fit, and
/// had more to their look in the file than TuraExcel writes.
pub fn shapes_losing_look(wb: &Workbook) -> Vec<(usize, u32)> {
    use turaexcel_model::{
        LookRead,
        ShapeKind::{Equation, Ink},
    };
    const MORE: [&str; 6] = ["effectLst", "effectDag", "scene3d", "sp3d", "style", "txBody"];
    let special = |s: &&turaexcel_model::Shape| {
        s.file.get().is_some_and(|l| !l.source.xml.is_empty() && [s.kind, l.source.read.kind].iter().any(|k| matches!(k, Equation | Ink)))
    };
    let loses = |sheet: &turaexcel_model::Sheet, s: &turaexcel_model::Shape| {
        let Some(look) = s.file.get().filter(|l| !l.source.descr.starts_with(super::LATEX_DESCR)) else { return false };
        let Some(mut object) = parse(&look.source.xml) else { return false };
        let now = Now { look, anchor: &s.anchor, sheet, theme: &wb.theme, shape: Some(s), read: LookRead::of_shape(s) };
        if now.fits(s, &mut object) {
            return false;
        }
        let mut more = look.source.read.kind == Equation;
        each(&mut object, &mut |e| more |= MORE.contains(&e.local()) && e.elements().next().is_some());
        more
    };
    let on = |(si, sheet): (usize, &turaexcel_model::Sheet)| {
        sheet.shapes.iter().filter(special).filter(|s| loses(sheet, s)).map(|s| (si, s.id)).collect::<Vec<_>>()
    };
    wb.sheets.iter().map(|s| &**s).enumerate().flat_map(on).collect()
}

/// Parses kept XML, whose names stay as written.
pub(crate) fn parse(xml: &str) -> Option<El> {
    super::parse_craft_fragment(xml)
}

// ---------------------------------------------------------------- the theme's format scheme

/// The format scheme of a theme part, with the names it needs, and whether pictures were taken
/// out of it: those are in parts that aren't kept. `None` when it has none, or TuraExcel's own.
pub(crate) fn format_scheme(bytes: &[u8]) -> Option<(String, bool)> {
    const MAX: usize = 1024 * 1024;
    let root = craft_xml::parse(bytes).ok()?;
    let elements = kid(&root, "themeElements")?;
    let mut formats = kid(elements, "fmtScheme")?.clone();
    if parse(&crate::theme::own_formats()).is_some_and(|own| same(&own, &formats)) {
        return None;
    }
    declare(&mut formats, &declared(elements, declared(&root, vec![])));
    let mut pictures = false;
    each(&mut formats, &mut |e| {
        let fill = named(e, "solidFill");
        let color = named(e, "schemeClr");
        for c in &mut e.children {
            if let Node::El(x) = c
                && x.local() == "blipFill"
            {
                pictures = true;
                *x = El::new(fill.as_str()).with_child(El::new(color.as_str()).with_attr("val", "phClr"));
            }
        }
    });
    let mut other = formats.name != "a:fmtScheme";
    each_relation(&mut formats, &mut |_| other = true);
    let xml = formats.to_xml();
    (!other && xml.len() <= MAX).then_some((xml, pictures))
}

/// Whether `xml` is a format scheme and nothing else.
pub(crate) fn is_format_scheme(xml: &str) -> bool {
    parse(xml).is_some_and(|e| e.name == "a:fmtScheme")
}

/// Whether two elements say the same, declarations aside.
fn same(a: &El, b: &El) -> bool {
    let attrs = |e: &El| e.attrs.iter().filter(|(k, _)| !k.starts_with("xmlns")).cloned().collect::<Vec<_>>();
    a.local() == b.local()
        && attrs(a) == attrs(b)
        && a.elements().count() == b.elements().count()
        && a.elements().zip(b.elements()).all(|(a, b)| same(a, b))
}
