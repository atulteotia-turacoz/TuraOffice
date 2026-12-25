//! Writes a shape or picture as the file had it, with what was edited since written into its XML.

use std::collections::HashMap;

use craft_xml::{El, Local, Node};
use turaexcel_model::{Anchor, Color, EMU_PER_PX, Look, LookRead, ObjectLink, Shape, ShapeKind, ShapeTextAlign, ShapeTextAnchor, Sheet, Theme};

use super::{cell_from_file, cell_to_file, each, each_form, is_object, parse};
use crate::chart::kept::{kid, named, place, put, take};
use crate::drawing::{LATEX_DESCR, links, srgb, text_body};
use crate::write::{NS_REL, Rels};
use crate::xml::esc_attr;

const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const SHEET_DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";

const FILLS: [&str; 6] = ["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];
const SHAPE: &[&str] = &["nvSpPr", "nvCxnSpPr", "nvPicPr", "blipFill", "spPr", "style", "txBody", "extLst"];
const PROPERTIES: &[&str] = &[
    "xfrm",
    "custGeom",
    "prstGeom",
    "noFill",
    "solidFill",
    "gradFill",
    "blipFill",
    "pattFill",
    "grpFill",
    "ln",
    "effectLst",
    "effectDag",
    "scene3d",
    "sp3d",
    "extLst",
];
const LINE: &[&str] =
    &["noFill", "solidFill", "gradFill", "pattFill", "prstDash", "custDash", "round", "bevel", "miter", "headEnd", "tailEnd", "extLst"];
const RUN: &[&str] = &[
    "ln",
    "noFill",
    "solidFill",
    "gradFill",
    "blipFill",
    "pattFill",
    "grpFill",
    "effectLst",
    "effectDag",
    "highlight",
    "uLnTx",
    "uLn",
    "uFillTx",
    "uFill",
    "latin",
    "ea",
    "cs",
    "sym",
    "hlinkClick",
    "hlinkMouseOver",
    "rtl",
    "extLst",
];

/// An object as it is now.
pub(in crate::drawing) struct Now<'a> {
    pub look: &'a Look,
    pub anchor: &'a Anchor,
    pub sheet: &'a Sheet,
    pub theme: &'a Theme,
    /// The object, when it is a shape.
    pub shape: Option<&'a Shape>,
    pub read: LookRead,
}

/// Makes elements that mean the same wherever they are put in the kept XML.
struct Maker {
    names: Vec<(&'static str, &'static str)>,
}

impl Maker {
    fn of(root: &El) -> Maker {
        let all = [("xmlns:a", DRAWING), ("xmlns:r", NS_REL), ("xmlns:xdr", SHEET_DRAWING)];
        Maker { names: all.into_iter().filter(|(k, ns)| root.attr(k) != Some(ns)).collect() }
    }

    fn el(&self, xml: &str) -> Option<El> {
        let mut e = parse(&format!("<x>{xml}</x>"))?.elements().next()?.clone();
        self.declare(&mut e);
        Some(e)
    }

    fn declare(&self, e: &mut El) {
        self.names.iter().for_each(|(k, ns)| e.set_attr(k, ns));
    }

    /// A fill with `color`, as transparent as the `old` one, or else as `alpha` says.
    fn solid(&self, color: &Color, theme: &Theme, old: Option<&El>, alpha: Option<u8>) -> Option<El> {
        let mut fill = self.el(&format!("<a:solidFill>{}</a:solidFill>", srgb(color, theme)?))?;
        let new = fill.elements_mut().next()?;
        let kept = old.filter(|f| f.local() == "solidFill").and_then(|f| f.elements().next()).into_iter().flat_map(El::elements);
        new.children.extend(kept.filter(|m| matches!(m.local(), "alpha" | "alphaMod" | "alphaOff")).cloned().map(Node::El));
        if let Some(a) = alpha.filter(|a| (1..255).contains(a) && old.is_none()) {
            new.push(El::new("a:alpha").with_attr("val", (f64::from(a) / 255.0 * 100_000.0).round() as i64));
        }
        Some(fill)
    }
}

/// Gives `e` the fill `paint` makes of its old one, `None` for none of its own.
fn repaint(e: &mut El, order: &[&str], paint: impl FnOnce(Option<&El>) -> Option<El>) {
    let old = e.elements().find(|c| FILLS.contains(&c.local())).cloned();
    let new = paint(old.as_ref());
    for name in FILLS {
        take(e, name);
    }
    if let Some(new) = new {
        place(e, new, order);
    }
}

fn set_or_remove(e: &mut El, name: &str, value: Option<String>) {
    match value {
        Some(v) => e.set_attr(name, v),
        None => {
            e.remove_attr(name);
        }
    }
}

/// The child `name` of `e`, made if there is none.
fn child<'a>(e: &'a mut El, name: &str, order: &[&str], make: impl FnOnce() -> Option<El>) -> Option<&'a mut El> {
    if kid(e, name).is_none() {
        place(e, make()?, order);
    }
    e.child_mut(Local(name))
}

/// What a kept link needs to be written again.
pub(in crate::drawing) fn relink(object: &mut El, link: Option<&ObjectLink>, rels: &mut Rels) {
    let maker = Maker::of(object);
    each(object, &mut |e| {
        if e.local() == "cNvPr" {
            take(e, "hlinkClick");
        }
    });
    if let Some(link) = link {
        links::write_as(object, link, rels, &|click| maker.declare(click));
    }
}

impl Now<'_> {
    /// The object's XML as it is now. `None` when the original doesn't fit what it has become:
    /// it is then written from the model. Its ids, relationships and link are left as they were.
    pub fn written(&self) -> Option<El> {
        let source = &self.look.source;
        let mut root = parse(&source.xml).filter(is_object)?;
        if let Some(shape) = self.shape
            && !self.fits(shape, &mut root)
        {
            return None;
        }
        let maker = Maker::of(&root);
        each_form(&mut root, &mut |form| self.patch(form, &maker));
        Some(root)
    }

    /// Whether the changes to a shape can be written into its XML.
    pub(super) fn fits(&self, now: &Shape, root: &mut El) -> bool {
        let was = &self.look.source.read;
        let resized = self.anchor.edited().iter().any(|e| *e);
        let same = || was.same_fill(now) && was.same_line_color(now) && was.text == now.text && was.format == now.format;
        match now.kind {
            kind if kind != was.kind => false,
            // Ink is read from geometry of the size of the object.
            ShapeKind::Ink => {
                let size = [now.anchor.width, now.anchor.height].map(|v| (f64::from(v) * EMU_PER_PX).round() as i64);
                let mut sized = true;
                each_form(root, &mut |form| {
                    let ext = frame(form).and_then(|x| kid(x, "ext"));
                    sized &= ext.is_some_and(|e| ["cx", "cy"].map(|k| e.attr_i64(k).unwrap_or(0)).iter().zip(size).all(|(a, b)| (a - b).abs() < 20));
                });
                sized && !resized && same() && was.rotation == now.rotation
            }
            // The size of TuraExcel's own equations is that of their frame.
            ShapeKind::Equation => {
                let source = self.look.source.descr.strip_prefix(LATEX_DESCR);
                same() && source.is_none_or(|s| !resized && s.split_once(':').is_some_and(|(_, latex)| latex == now.text))
            }
            _ => true,
        }
    }

    fn patch(&self, form: &mut El, maker: &Maker) {
        let was = &self.look.source.read;
        if self.read.alt != was.alt {
            let alt = Some(self.read.alt.clone()).filter(|a| !a.is_empty());
            each(form, &mut |e| {
                if e.local() == "cNvPr" {
                    set_or_remove(e, "descr", alt.clone());
                }
            });
        }
        if let Some(shape) = self.shape {
            self.patch_shape(form, shape, maker);
        }
        self.patch_place(form);
    }

    fn patch_place(&self, form: &mut El) {
        let Some(x) = frame(form) else { return };
        if self.read.rotation != self.look.source.read.rotation {
            let rot = (f64::from(self.read.rotation.rem_euclid(360.0)) * 60000.0).round() as i64;
            set_or_remove(x, "rot", (rot > 0).then(|| rot.to_string()));
        }
        let [left, top, width, height] = self.anchor.edited();
        let a = self.anchor;
        let [mut x1, mut y1] = [self.sheet.col_left(a.cell.col) + f64::from(a.dx), self.sheet.row_top(a.cell.row) + f64::from(a.dy)];
        let [mut w, mut h] = [f64::from(a.width), f64::from(a.height)];
        // The frame of an object on its side is the one it has when it stands.
        let side = x.attr_f64("rot").is_some_and(|r| (45.0..135.0).contains(&(r / 60000.0).rem_euclid(180.0)));
        if side {
            (x1, y1) = (x1 + (w - h) / 2.0, y1 + (h - w) / 2.0);
            (w, h) = (h, w);
        }
        let sized = width || height;
        let emu = |v: f64| (v.max(0.0) * EMU_PER_PX).round() as i64;
        let mut set = |name: &str, values: [(&str, f64, bool); 2]| {
            if let Some(e) = x.child_mut(Local(name)) {
                values.into_iter().filter(|(.., edited)| *edited).for_each(|(k, v, _)| e.set_attr(k, emu(v)));
            }
        };
        set("off", [("x", x1, left || (side && sized)), ("y", y1, top || (side && sized))]);
        set("ext", if side { [("cx", w, height), ("cy", h, width)] } else { [("cx", w, width), ("cy", h, height)] });
    }

    fn patch_shape(&self, form: &mut El, now: &Shape, maker: &Maker) {
        let was = &self.look.source.read;
        let colors = self.look.colors;
        let format = &now.format;
        if let Some(own) = form.child_mut(Local("spPr")) {
            if !was.same_fill(now) {
                repaint(own, PROPERTIES, |old| {
                    maker.solid(&now.fill, self.theme, old, colors.fill.map(|[.., a]| a)).or_else(|| maker.el("<a:noFill/>"))
                });
            }
            let width = was.format.line_width_pt != format.line_width_pt;
            if (width || !was.same_line_color(now))
                && let Some(line) = child(own, "ln", PROPERTIES, || maker.el("<a:ln/>"))
            {
                if width {
                    set_or_remove(line, "w", format.stroke_width_pt().map(|w| craft_drawingml::pt_to_emu(w).to_string()));
                }
                if !was.same_line_color(now) {
                    repaint(line, LINE, |old| {
                        let new = maker.solid(&now.line, self.theme, old, colors.line.map(|[.., a]| a)).filter(|_| !format.no_line);
                        new.or_else(|| maker.el("<a:noFill/>"))
                    });
                }
            }
        }
        self.patch_text(form, now, maker);
    }

    fn patch_text(&self, form: &mut El, now: &Shape, maker: &Maker) {
        let was = &self.look.source.read;
        let cell = self.look.cell.as_ref();
        let linked = cell.is_some_and(|c| !c.formula.is_empty() && c.text == now.text);
        let ended = cell.map_or(was.text != now.text, |_| !linked);
        if form.attr("textlink").is_some_and(|t| !t.is_empty()) {
            if ended {
                form.set_attr("textlink", "");
            } else if let Some(c) = cell.filter(|c| form.attr("textlink").is_none_or(|t| cell_from_file(t) != c.formula)) {
                form.set_attr("textlink", cell_to_file(&c.formula));
            }
        }
        let typed = was.text != now.text || (ended && cell.is_some());
        if typed {
            match form.child_mut(Local("txBody")) {
                Some(body) => {
                    if !(linked && set_field(body, &now.text)) {
                        retype(body, &now.text);
                    }
                }
                None if now.text.is_empty() => {}
                None => {
                    if let Some(body) = maker.el(&text_body(now, self.theme)) {
                        put(form, body, SHAPE);
                        return;
                    }
                }
            }
        }
        if was.format != now.format
            && let Some(body) = form.child_mut(Local("txBody"))
        {
            self.reformat(body, now, maker);
        }
    }

    /// Writes the changed text formats into every run and paragraph.
    fn reformat(&self, body: &mut El, now: &Shape, maker: &Maker) {
        let (was, now) = (&self.look.source.read.format, &now.format);
        if was.anchor != now.anchor
            && let Some(p) = body.child_mut(Local("bodyPr"))
        {
            let anchor = now.anchor.map(|a| match a {
                ShapeTextAnchor::Top => "t",
                ShapeTextAnchor::Middle => "ctr",
                ShapeTextAnchor::Bottom => "b",
            });
            set_or_remove(p, "anchor", anchor.map(str::to_string));
        }
        let run = |r: &mut El| {
            if was.font_size != now.font_size {
                let size = now.font_size.filter(|v| v.is_finite()).map(|v| (v.clamp(1.0, 4000.0) * 100.0).round() as u32);
                set_or_remove(r, "sz", size.map(|v| v.to_string()));
            }
            for (name, was, now) in [("b", was.bold, now.bold), ("i", was.italic, now.italic)] {
                if was != now {
                    r.set_attr(name, if now { "1" } else { "0" });
                }
            }
            if was.font != now.font {
                take(r, "latin");
                if let Some(e) = now.font.as_ref().and_then(|f| maker.el(&format!("<a:latin typeface=\"{}\"/>", esc_attr(f)))) {
                    place(r, e, RUN);
                }
            }
            if was.text_color != now.text_color {
                repaint(r, RUN, |old| maker.solid(&now.text_color?, self.theme, old, None));
            }
            let changed = [(was.text_outline != now.text_outline, "ln"), (was.text_shadow != now.text_shadow, "effectLst")];
            if changed.iter().any(|(c, _)| *c) {
                let (_, made) = crate::drawing::run_props(now, self.theme);
                let made = maker.el(&format!("<a:rPr>{made}</a:rPr>")).unwrap_or_default();
                for (_, name) in changed.into_iter().filter(|(c, _)| *c) {
                    take(r, name);
                    if let Some(mut e) = kid(&made, name).cloned() {
                        maker.declare(&mut e);
                        place(r, e, RUN);
                    }
                }
            }
        };
        for p in body.elements_mut().filter(|p| p.local() == "p") {
            if was.align != now.align || was.rtl != now.rtl {
                if kid(p, "pPr").is_none() {
                    let e = El::new(named(p, "pPr"));
                    p.children.insert(0, Node::El(e));
                }
                if let Some(e) = p.child_mut(Local("pPr")) {
                    let align = now.align.map(|a| match a {
                        ShapeTextAlign::Left => "l",
                        ShapeTextAlign::Center => "ctr",
                        ShapeTextAlign::Right => "r",
                    });
                    set_or_remove(e, "algn", align.map(str::to_string));
                    set_or_remove(e, "rtl", now.rtl.then(|| "1".to_string()));
                }
            }
            for r in p.elements_mut() {
                match r.local() {
                    "r" | "fld" | "br" => {
                        if kid(r, "rPr").is_none() {
                            let e = El::new(named(r, "rPr"));
                            r.children.insert(0, Node::El(e));
                        }
                        r.child_mut(Local("rPr")).into_iter().for_each(run);
                    }
                    "endParaRPr" => run(r),
                    _ => {}
                }
            }
        }
    }
}

/// The transform of an object.
fn frame(form: &mut El) -> Option<&mut El> {
    if kid(form, "xfrm").is_some() { form.child_mut(Local("xfrm")) } else { form.child_mut(Local("spPr"))?.child_mut(Local("xfrm")) }
}

fn is_run(e: &El) -> bool {
    matches!(e.local(), "r" | "fld")
}

/// Gives a text body another text, all of it as the old one began.
pub(crate) fn retype(body: &mut El, text: &str) {
    let old = take(body, "p");
    let begins = |p: &&El| p.elements().any(|r| is_run(r) && kid(r, "t").is_some_and(|t| !t.text().is_empty()));
    let first = old.iter().find(begins).or(old.first());
    let like = first.cloned().unwrap_or_else(|| El::new(kid(body, "bodyPr").map_or_else(|| "a:p".into(), |b| named(b, "p"))));
    let format = like.elements().find(|e| is_run(e)).and_then(|r| kid(r, "rPr")).or_else(|| kid(&like, "endParaRPr"));
    let end = format.map(|f| El { name: named(&like, "endParaRPr"), ..f.clone() });
    for line in text.split('\n') {
        let mut p = El::new(like.name.as_str());
        p.children.extend(kid(&like, "pPr").cloned().map(Node::El));
        if line.is_empty() {
            p.children.extend(end.clone().map(Node::El));
        } else {
            let mut run = El::new(named(&like, "r"));
            run.children.extend(format.map(|f| Node::El(El { name: named(&like, "rPr"), ..f.clone() })));
            run.push(El::new(named(&like, "t")).with_text(line));
            p.push(run);
        }
        body.push(p);
    }
}

/// Shows `text` in the field that stands for a cell's; whether there is one.
fn set_field(body: &mut El, text: &str) -> bool {
    let Some(mut p) = body.elements().find(|p| p.local() == "p" && kid(p, "fld").is_some()).cloned() else { return false };
    let Some(mut field) = kid(&p, "fld").cloned() else { return false };
    let t = named(&field, "t");
    take(&mut field, "t");
    field.push(El::new(t).with_text(text));
    let mut field = Some(field);
    p.children = std::mem::take(&mut p.children)
        .into_iter()
        .filter_map(|c| match c {
            Node::El(e) if e.local() == "fld" => field.take().map(Node::El),
            Node::El(e) if matches!(e.local(), "r" | "br") => None,
            c => Some(c),
        })
        .collect();
    take(body, "p");
    body.push(p);
    true
}

/// Gives the object and its connections the ids `ids` has for those of the file. A connector
/// stays where it is when what it was attached to is gone.
pub(in crate::drawing) fn renumber(root: &mut El, id: usize, ids: &HashMap<u32, usize>) {
    each(root, &mut |e| {
        if e.local() == "cNvPr" && e.attr("id") != Some("0") {
            e.set_attr("id", id);
        }
        let end = |c: &El| matches!(c.local(), "stCxn" | "endCxn");
        let to = |c: &El| c.attr_u32("id").and_then(|id| ids.get(&id));
        e.children.retain(|c| !matches!(c, Node::El(c) if end(c) && to(c).is_none()));
        for c in e.elements_mut().filter(|c| end(c)) {
            if let Some(id) = to(c).copied() {
                c.set_attr("id", id);
            }
        }
    });
}

/// Gives an object written from the model what the file says of it beside its look.
pub(in crate::drawing) fn describe(object: &mut El, look: &Look, shape: bool) {
    let source = &look.source;
    each(object, &mut |e| {
        if e.local() != "cNvPr" || e.attr("id") == Some("0") {
            return;
        }
        if !source.name.is_empty() {
            e.set_attr("name", &source.name);
        }
        // The description of a picture is the model's, and that of an equation its source.
        if shape && !source.descr.is_empty() && !source.descr.starts_with(LATEX_DESCR) && !e.has_attr("descr") {
            e.set_attr("descr", &source.descr);
        }
        if !source.title.is_empty() {
            e.set_attr("title", &source.title);
        }
        if source.hidden {
            e.set_attr("hidden", "1");
        }
    });
}
