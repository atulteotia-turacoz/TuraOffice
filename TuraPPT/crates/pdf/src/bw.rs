//! Print › Pure Black and White: the presentation as PowerPoint prints it in that mode.
//!
//! PowerPoint's rules for the mode: text, lines and object shadows black; fills, pattern fills and
//! slide backgrounds white; text shadows and embossing hidden; pictures in grayscale. A copy of the
//! presentation is rewritten that way (slides, layouts, masters and their theme's style fills,
//! lines and effects) and then printed with the grayscale pass, which turns the pictures and
//! anything this leaves coloured (charts, ink, colour emoji) grey.

use std::sync::Arc;

use turappt_model::style::{Line, Shadow};
use turappt_model::text::{ListStyle, RunProps, TextBody};
use turappt_model::{Background, ColorRef, Effects, Fill, Presentation, Rgba, Shape, ShapeKind};

fn black() -> ColorRef {
    ColorRef::rgb(Rgba::BLACK)
}

fn white() -> Fill {
    Fill::solid(ColorRef::rgb(Rgba::WHITE))
}

/// White in place of any fill that paints something; no fill, the slide background, a group's fill
/// and picture fills (printed grey) stay.
fn fill(f: &mut Option<Fill>) {
    if let Some(x) = f
        && matches!(x, Fill::Solid { .. } | Fill::Gradient(_) | Fill::Pattern(_))
    {
        *x = white();
    }
}

/// A line that draws is black; no line stays no line.
fn line(l: &mut Line) {
    if !matches!(l.fill, Some(Fill::None)) {
        l.fill = Some(Fill::solid(black()));
    }
}

/// A shadow keeps its shape and softness, in black.
fn shadow(s: &mut Shadow) {
    let a = s.color.alpha();
    s.color = black();
    if a < 1.0 {
        s.color.mods.push(turappt_model::ColorTransform::Alpha((a * 100_000.0).round() as i32));
    }
}

/// Object shadows black; glows and reflections (colour effects) hidden.
fn effects(e: &mut Effects) {
    if let Some(s) = e.outer_shadow.as_mut() {
        shadow(s);
    }
    if let Some(s) = e.inner_shadow.as_mut() {
        shadow(s);
    }
    e.glow = None;
    e.reflection = None;
    e.fill_overlay = None;
}

/// Black text without its shadows, glow or reflection; invisible text stays invisible.
fn run(r: &mut RunProps) {
    if !matches!(r.fill, Some(Fill::None)) {
        r.fill = Some(Fill::solid(black()));
    }
    if let Some(l) = r.outline.as_mut() {
        line(l);
    }
    if r.underline_color.is_some() {
        r.underline_color = Some(black());
    }
    r.highlight = None;
    r.shadow = None;
    r.inner_shadow = None;
    r.glow = None;
    r.reflection = None;
}

fn list_style(ls: &mut ListStyle) {
    for level in ls.levels.iter_mut().flatten() {
        run(&mut level.run);
        if level.para.bullet_color.is_some() {
            level.para.bullet_color = Some(black());
        }
    }
}

fn text(t: &mut TextBody) {
    list_style(&mut t.list_style);
    for p in &mut t.paragraphs {
        if p.props.bullet_color.is_some() {
            p.props.bullet_color = Some(black());
        }
        run(&mut p.def_props);
        run(&mut p.end_props);
        for r in &mut p.runs {
            run(&mut r.props);
        }
    }
}

fn shape(sh: &mut Shape) {
    fill(&mut sh.fill);
    if let Some(l) = sh.line.as_mut() {
        line(l);
    }
    if let Some(e) = sh.effects.as_mut() {
        effects(e);
    }
    if let Some(st) = sh.style.as_mut() {
        st.font_ref.1 = Some(black());
    }
    if let Some(t) = sh.text.as_mut() {
        text(t);
    }
    match &mut sh.kind {
        ShapeKind::Picture { fill } => fill.adjust.grayscale = true,
        ShapeKind::Group { children, .. } => children.iter_mut().for_each(shape),
        ShapeKind::Table(table) => {
            fill(&mut table.background);
            for cell in table.rows.iter_mut().flat_map(|row| row.cells.iter_mut()) {
                cell.fill = Some(white());
                text(&mut cell.text);
                for b in cell.borders.iter_mut().flatten() {
                    line(b);
                }
                for b in [&mut cell.diag_down, &mut cell.diag_up].into_iter().flatten() {
                    line(b);
                }
            }
        }
        ShapeKind::Ink { strokes } => strokes.iter_mut().filter(|s| !s.highlighter).for_each(|s| s.color = Rgba::BLACK),
        _ => {}
    }
}

/// A slide, layout or master background prints white.
fn background(b: &mut Option<Background>) {
    if b.is_some() {
        *b = Some(Background::Fill { fill: white() });
    }
}

/// `pres` as Print › Pure Black and White prints it (see the module documentation).
pub fn pure_black_and_white(pres: &Presentation) -> Presentation {
    let mut out = pres.clone();
    for slide in &mut out.slides {
        let s = Arc::make_mut(slide);
        background(&mut s.background);
        s.shapes.iter_mut().for_each(shape);
    }
    for master in &mut out.masters {
        let m = Arc::make_mut(master);
        background(&mut m.background);
        // A master without a background of its own still prints on white paper.
        if m.background.is_none() {
            m.background = Some(Background::Fill { fill: white() });
        }
        m.shapes.iter_mut().for_each(shape);
        for ls in [&mut m.title_style, &mut m.body_style, &mut m.other_style] {
            list_style(ls);
        }
        for layout in &mut m.layouts {
            background(&mut layout.background);
            layout.shapes.iter_mut().for_each(shape);
        }
        // Theme style references (a shape's fill, line and effect from its quick style).
        let format = &mut m.theme.format;
        format.fills.iter_mut().for_each(|f| *f = white());
        format.bg_fills.iter_mut().for_each(|f| *f = white());
        format.lines.iter_mut().for_each(line);
        format.effects.iter_mut().for_each(effects);
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn deck() -> Presentation {
        let mut p = turappt_model::defaults::new_presentation(None);
        let slide = Arc::make_mut(&mut p.slides[0]);
        slide.background = Some(Background::Fill { fill: Fill::solid(ColorRef::rgb(Rgba::rgb(0, 0, 160))) });
        let mut sh = Shape {
            id: turappt_model::ShapeId(90),
            name: "Red".into(),
            fill: Some(Fill::solid(ColorRef::rgb(Rgba::rgb(220, 0, 0)))),
            ..Default::default()
        };
        sh.line = Some(Line::solid(ColorRef::rgb(Rgba::rgb(0, 200, 0)), 3.0));
        sh.text = Some(TextBody::from_text("Hello"));
        if let Some(t) = sh.text.as_mut() {
            t.paragraphs[0].runs[0].props.fill = Some(Fill::solid(ColorRef::rgb(Rgba::rgb(0, 0, 255))));
            t.paragraphs[0].runs[0].props.glow = Some(turappt_model::style::Glow { color: ColorRef::rgb(Rgba::rgb(255, 255, 0)), radius: 4.0 });
        }
        slide.shapes.push(sh);
        let mut none = Shape { id: turappt_model::ShapeId(91), name: "Clear".into(), fill: Some(Fill::None), ..Default::default() };
        none.line = Some(Line::none());
        slide.shapes.push(none);
        p
    }

    #[test]
    fn fills_white_lines_and_text_black_effects_hidden_backgrounds_white() {
        let bw = pure_black_and_white(&deck());
        let s = &bw.slides[0];
        assert_eq!(s.background, Some(Background::Fill { fill: white() }));
        let red = s.shapes.iter().find(|x| x.name == "Red").unwrap();
        assert_eq!(red.fill, Some(white()));
        assert_eq!(red.line.as_ref().unwrap().fill, Some(Fill::solid(black())));
        assert_eq!(red.line.as_ref().unwrap().width, Some(3.0), "a line keeps its width");
        let r = &red.text.as_ref().unwrap().paragraphs[0].runs[0].props;
        assert_eq!(r.fill, Some(Fill::solid(black())));
        assert!(r.glow.is_none());
        let clear = s.shapes.iter().find(|x| x.name == "Clear").unwrap();
        assert_eq!(clear.fill, Some(Fill::None), "no fill stays no fill");
        assert_eq!(clear.line, Some(Line::none()), "no line stays no line");
        for m in &bw.masters {
            assert!(m.theme.format.fills.iter().all(|f| *f == white()));
            assert!(m.theme.format.lines.iter().all(|l| l.fill == Some(Fill::solid(black()))));
        }
    }
}
