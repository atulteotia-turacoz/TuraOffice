//! The drawing surface the renderer paints on: a `vello_cpu` raster, or a recording of the same
//! drawing as vector operations ([`Recording`]) that a vector writer such as the PDF exporter
//! replays. Effects that only exist as pixels (blur filters, compositing against what a layer
//! holds) are drawn by vello into an island raster and recorded as a picture.

use std::sync::Arc;

use kurbo::{Affine, BezPath, Point, Rect, Shape as _, Stroke};
use vello_common::filter_effects::Filter;
use vello_common::mask::Mask;
use vello_cpu::peniko::{self, BlendMode, Compose, Extend, Fill, GradientKind, Mix};
use vello_cpu::{ImageSource, PaintType, Pixmap, PixmapMut, RenderSettings, Resources};

/// A colour, straight (not premultiplied) RGBA in 0..1.
pub type Color = [f32; 4];

/// How a gradient continues past its ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spread {
    Pad,
    Repeat,
    Reflect,
}

/// A recorded paint.
#[derive(Clone, Debug)]
pub enum Paint {
    Solid(Color),
    Linear {
        start: Point,
        end: Point,
        stops: Vec<(f32, Color)>,
        spread: Spread,
    },
    Radial {
        start_center: Point,
        start_radius: f32,
        end_center: Point,
        end_radius: f32,
        stops: Vec<(f32, Color)>,
        spread: Spread,
    },
    /// Angles in degrees, clockwise from the positive x axis (y down).
    Sweep {
        center: Point,
        start_angle: f32,
        end_angle: f32,
        stops: Vec<(f32, Color)>,
        spread: Spread,
    },
    /// A picture, placed by the operation's paint transform (pixel `(x, y)` covers `[x, x+1] x [y, y+1]`).
    Image {
        picture: Picture,
        repeat: bool,
        alpha: f32,
    },
}

/// The pixels of a recorded picture, premultiplied RGBA8, shared with the renderer.
#[derive(Clone, Debug)]
pub struct Picture(Arc<Pixmap>);

impl Picture {
    pub fn width(&self) -> u32 {
        u32::from(self.0.width())
    }
    pub fn height(&self) -> u32 {
        u32::from(self.0.height())
    }
    /// The pixels as straight (not premultiplied) RGBA8, row by row.
    pub fn rgba8(&self) -> Vec<u8> {
        self.0.data().iter().flat_map(|p| unpremultiply([p.r, p.g, p.b, p.a])).collect()
    }
    /// An id that is the same for clones of one picture, so a writer stores it once.
    pub fn id(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }
}

fn unpremultiply(p: [u8; 4]) -> [u8; 4] {
    match p[3] {
        0 => [0, 0, 0, 0],
        255 => p,
        a => {
            let un = |c: u8| ((u16::from(c) * 255 + u16::from(a) / 2) / u16::from(a)).min(255) as u8;
            [un(p[0]), un(p[1]), un(p[2]), a]
        }
    }
}

/// A blend mode a writer can apply between a layer and what is under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

fn blend_of(mix: Mix) -> Blend {
    match mix {
        Mix::Multiply => Blend::Multiply,
        Mix::Screen => Blend::Screen,
        Mix::Overlay => Blend::Overlay,
        Mix::Darken => Blend::Darken,
        Mix::Lighten => Blend::Lighten,
        Mix::ColorDodge => Blend::ColorDodge,
        Mix::ColorBurn => Blend::ColorBurn,
        Mix::HardLight => Blend::HardLight,
        Mix::SoftLight => Blend::SoftLight,
        Mix::Difference => Blend::Difference,
        Mix::Exclusion => Blend::Exclusion,
        Mix::Hue => Blend::Hue,
        Mix::Saturation => Blend::Saturation,
        Mix::Color => Blend::Color,
        Mix::Luminosity => Blend::Luminosity,
        _ => Blend::Normal,
    }
}

/// One recorded operation, in output pixels: `transform` maps the path into them.
#[derive(Clone, Debug)]
pub enum Op {
    Fill {
        path: BezPath,
        transform: Affine,
        even_odd: bool,
        paint: Paint,
        paint_transform: Affine,
    },
    Stroke {
        path: BezPath,
        transform: Affine,
        stroke: Stroke,
        paint: Paint,
        paint_transform: Affine,
    },
    /// A layer: what is drawn until the matching [`Op::Pop`] is clipped to `clip` (in output
    /// pixels, with its fill rule), then blended with `blend` at `opacity`.
    Push {
        clip: Option<(BezPath, bool)>,
        blend: Blend,
        opacity: f32,
    },
    Pop,
    /// A picture of what vello drew for an effect, at `at` (output pixels, one pixel per unit).
    Picture {
        picture: Picture,
        at: Point,
    },
}

/// A slide drawn as vector operations, in an output of `width` x `height` pixels.
#[derive(Clone, Debug, Default)]
pub struct Recording {
    pub width: u32,
    pub height: u32,
    pub ops: Vec<Op>,
}

#[derive(Clone)]
struct State {
    transform: Affine,
    paint: PaintType,
    paint_transform: Affine,
    fill_rule: Fill,
    stroke: Stroke,
}

/// An effect drawn by vello into its own raster, until the layer that started it closes.
struct Island {
    ctx: vello_cpu::RenderContext,
    depth: usize,
}

struct Recorder {
    width: u16,
    height: u16,
    state: State,
    ops: Vec<Op>,
    island: Option<Island>,
    /// Open recorded layers; an island never closes one it did not open.
    depth: usize,
    /// Something was drawn that a recording can't hold; the caller draws pixels instead.
    failed: bool,
}

impl Recorder {
    fn paint(&mut self) -> Option<Paint> {
        let p = paint_of(&self.state.paint);
        if p.is_none() {
            self.failed = true;
        }
        p
    }

    fn start_island(&mut self) -> &mut vello_cpu::RenderContext {
        let mut ctx = vello_cpu::RenderContext::new_with(self.width, self.height, RenderSettings { num_threads: 0, ..Default::default() });
        ctx.set_transform(self.state.transform);
        ctx.set_paint(self.state.paint.clone());
        ctx.set_paint_transform(self.state.paint_transform);
        ctx.set_fill_rule(self.state.fill_rule);
        ctx.set_stroke(self.state.stroke.clone());
        &mut self.island.insert(Island { ctx, depth: 0 }).ctx
    }

    fn end_island(&mut self, mut ctx: vello_cpu::RenderContext) {
        ctx.flush();
        let (w, h) = (self.width, self.height);
        let mut pixels = vec![0u8; usize::from(w) * usize::from(h) * 4];
        if let Some(pm) = PixmapMut::new(w, h, &mut pixels) {
            ctx.render(pm, &mut Resources::new());
        }
        if let Some((picture, at)) = cropped(&pixels, w, h) {
            self.ops.push(Op::Picture { picture, at });
        }
    }
}

/// The smallest picture holding every drawn pixel of a `w` x `h` premultiplied raster, with its corner.
fn cropped(pixels: &[u8], w: u16, h: u16) -> Option<(Picture, Point)> {
    let (w, h) = (usize::from(w), usize::from(h));
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        let row = pixels.get(y * w * 4..(y + 1) * w * 4)?;
        let Some(first) = row.as_chunks::<4>().0.iter().position(|p| p[3] != 0) else { continue };
        let last = row.as_chunks::<4>().0.iter().rposition(|p| p[3] != 0).unwrap_or(first);
        (x0, x1, y0, y1) = (x0.min(first), x1.max(last + 1), y0.min(y), y + 1);
    }
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let (cw, ch) = (x1 - x0, y1 - y0);
    let mut data = Vec::with_capacity(cw * ch);
    for y in y0..y1 {
        for px in pixels.get((y * w + x0) * 4..(y * w + x1) * 4)?.as_chunks::<4>().0 {
            data.push(peniko::color::PremulRgba8 { r: px[0], g: px[1], b: px[2], a: px[3] });
        }
    }
    let pixmap = Pixmap::from_parts(data, u16::try_from(cw).ok()?, u16::try_from(ch).ok()?);
    Some((Picture(Arc::new(pixmap)), Point::new(x0 as f64, y0 as f64)))
}

fn color_of(c: peniko::color::AlphaColor<peniko::color::Srgb>) -> Color {
    c.components
}

fn spread_of(e: Extend) -> Spread {
    match e {
        Extend::Pad => Spread::Pad,
        Extend::Repeat => Spread::Repeat,
        Extend::Reflect => Spread::Reflect,
    }
}

/// The recorded form of a vello paint; `None` for one a recording can't hold.
fn paint_of(p: &PaintType) -> Option<Paint> {
    Some(match p {
        peniko::Brush::Solid(c) => Paint::Solid(color_of(*c)),
        peniko::Brush::Gradient(g) => {
            let stops = g.stops.iter().map(|s| (s.offset, color_of(s.color.to_alpha_color::<peniko::color::Srgb>()))).collect();
            let spread = spread_of(g.extend);
            match g.kind {
                GradientKind::Linear(l) => Paint::Linear { start: l.start, end: l.end, stops, spread },
                GradientKind::Radial(r) => Paint::Radial {
                    start_center: r.start_center,
                    start_radius: r.start_radius,
                    end_center: r.end_center,
                    end_radius: r.end_radius,
                    stops,
                    spread,
                },
                GradientKind::Sweep(s) => {
                    Paint::Sweep { center: s.center, start_angle: s.start_angle.to_degrees(), end_angle: s.end_angle.to_degrees(), stops, spread }
                }
            }
        }
        peniko::Brush::Image(i) => {
            let ImageSource::Pixmap(pixmap) = &i.image else { return None };
            let repeat = match (i.sampler.x_extend, i.sampler.y_extend) {
                (Extend::Pad, Extend::Pad) => false,
                (Extend::Repeat, Extend::Repeat) => true,
                _ => return None,
            };
            Paint::Image { picture: Picture(pixmap.clone()), repeat, alpha: i.sampler.alpha }
        }
    })
}

enum Inner {
    Raster(Box<vello_cpu::RenderContext>),
    Record(Box<Recorder>),
}

/// What the renderer draws on: the `vello_cpu` context's drawing calls, recorded when asked.
pub(crate) struct RenderContext(Inner);

/// Forwards a call to the raster, or to the open island of a recording.
macro_rules! forward {
    ($self:ident, $rec:ident => $record:block, $ctx:ident => $call:expr) => {
        match &mut $self.0 {
            Inner::Raster($ctx) => {
                $call;
            }
            Inner::Record($rec) => {
                if let Some(Island { ctx: $ctx, .. }) = &mut $rec.island {
                    $call;
                } else $record
            }
        }
    };
}

impl RenderContext {
    #[cfg(test)]
    pub(crate) fn new(width: u16, height: u16) -> Self {
        RenderContext(Inner::Raster(Box::new(vello_cpu::RenderContext::new(width, height))))
    }

    pub(crate) fn new_with(width: u16, height: u16, settings: RenderSettings) -> Self {
        RenderContext(Inner::Raster(Box::new(vello_cpu::RenderContext::new_with(width, height, settings))))
    }

    /// A context that records what is drawn on a `width` x `height` output.
    pub(crate) fn recording(width: u16, height: u16) -> Self {
        RenderContext(Inner::Record(Box::new(Recorder {
            width,
            height,
            state: State {
                transform: Affine::IDENTITY,
                paint: peniko::Brush::Solid(peniko::color::palette::css::BLACK),
                paint_transform: Affine::IDENTITY,
                fill_rule: Fill::NonZero,
                stroke: Stroke::default(),
            },
            ops: Vec::new(),
            island: None,
            depth: 0,
            failed: false,
        })))
    }

    /// The recording, if this context records and everything drawn could be recorded.
    pub(crate) fn into_recording(self) -> Option<Recording> {
        match self.0 {
            Inner::Record(r) if !r.failed && r.island.is_none() && r.depth == 0 => {
                Some(Recording { width: u32::from(r.width), height: u32::from(r.height), ops: r.ops })
            }
            _ => None,
        }
    }

    pub(crate) fn width(&self) -> u16 {
        match &self.0 {
            Inner::Raster(c) => c.width(),
            Inner::Record(r) => r.width,
        }
    }

    pub(crate) fn height(&self) -> u16 {
        match &self.0 {
            Inner::Raster(c) => c.height(),
            Inner::Record(r) => r.height,
        }
    }

    pub(crate) fn set_paint(&mut self, paint: impl Into<PaintType>) {
        let paint = paint.into();
        if let Inner::Record(r) = &mut self.0 {
            r.state.paint = paint.clone();
        }
        forward!(self, _r => {}, c => c.set_paint(paint));
    }

    pub(crate) fn set_transform(&mut self, transform: Affine) {
        if let Inner::Record(r) = &mut self.0 {
            r.state.transform = transform;
        }
        forward!(self, _r => {}, c => c.set_transform(transform));
    }

    pub(crate) fn set_paint_transform(&mut self, transform: Affine) {
        if let Inner::Record(r) = &mut self.0 {
            r.state.paint_transform = transform;
        }
        forward!(self, _r => {}, c => c.set_paint_transform(transform));
    }

    pub(crate) fn reset_paint_transform(&mut self) {
        self.set_paint_transform(Affine::IDENTITY);
    }

    pub(crate) fn set_fill_rule(&mut self, rule: Fill) {
        if let Inner::Record(r) = &mut self.0 {
            r.state.fill_rule = rule;
        }
        forward!(self, _r => {}, c => c.set_fill_rule(rule));
    }

    pub(crate) fn set_stroke(&mut self, stroke: Stroke) {
        if let Inner::Record(r) = &mut self.0 {
            r.state.stroke = stroke.clone();
        }
        forward!(self, _r => {}, c => c.set_stroke(stroke));
    }

    pub(crate) fn fill_path(&mut self, path: &BezPath) {
        forward!(self, r => {
            if let Some(paint) = r.paint() {
                let s = &r.state;
                r.ops.push(Op::Fill {
                    path: path.clone(),
                    transform: s.transform,
                    even_odd: s.fill_rule == Fill::EvenOdd,
                    paint,
                    paint_transform: s.paint_transform,
                });
            }
        }, c => c.fill_path(path));
    }

    pub(crate) fn fill_rect(&mut self, rect: &Rect) {
        match &mut self.0 {
            Inner::Raster(c) => c.fill_rect(rect),
            Inner::Record(_) => self.fill_path(&rect.to_path(0.1)),
        }
    }

    pub(crate) fn stroke_path(&mut self, path: &BezPath) {
        forward!(self, r => {
            if let Some(paint) = r.paint() {
                let s = &r.state;
                r.ops.push(Op::Stroke {
                    path: path.clone(),
                    transform: s.transform,
                    stroke: s.stroke.clone(),
                    paint,
                    paint_transform: s.paint_transform,
                });
            }
        }, c => c.stroke_path(path));
    }

    pub(crate) fn push_layer(
        &mut self,
        clip: Option<&BezPath>,
        blend: Option<BlendMode>,
        opacity: Option<f32>,
        mask: Option<Mask>,
        filter: Option<Filter>,
    ) {
        let r = match &mut self.0 {
            Inner::Raster(c) => return c.push_layer(clip, blend, opacity, mask, filter),
            Inner::Record(r) => r,
        };
        if let Some(island) = &mut r.island {
            island.depth += 1;
            island.ctx.push_layer(clip, blend, opacity, mask, filter);
            return;
        }
        let blend = blend.unwrap_or_default();
        if mask.is_some() || blend.compose != Compose::SrcOver {
            // Compositing against what is already drawn needs its pixels.
            r.failed = true;
        }
        if filter.is_some() || r.failed {
            let ctx = r.start_island();
            ctx.push_layer(clip, Some(blend), opacity, mask, filter);
            if let Some(island) = &mut r.island {
                island.depth = 1;
            }
            return;
        }
        let clip = clip.map(|p| {
            let mut p = p.clone();
            p.apply_affine(r.state.transform);
            (p, r.state.fill_rule == Fill::EvenOdd)
        });
        r.depth += 1;
        r.ops.push(Op::Push { clip, blend: blend_of(blend.mix), opacity: opacity.unwrap_or(1.0).clamp(0.0, 1.0) });
    }

    pub(crate) fn push_clip_layer(&mut self, path: &BezPath) {
        self.push_layer(Some(path), None, None, None, None);
    }

    pub(crate) fn push_blend_layer(&mut self, blend: BlendMode) {
        self.push_layer(None, Some(blend), None, None, None);
    }

    pub(crate) fn pop_layer(&mut self) {
        let r = match &mut self.0 {
            Inner::Raster(c) => return c.pop_layer(),
            Inner::Record(r) => r,
        };
        if let Some(island) = &mut r.island {
            island.ctx.pop_layer();
            island.depth = island.depth.saturating_sub(1);
            if island.depth == 0
                && let Some(island) = r.island.take()
            {
                r.end_island(island.ctx);
            }
            return;
        }
        if r.depth == 0 {
            r.failed = true;
            return;
        }
        r.depth -= 1;
        r.ops.push(Op::Pop);
    }

    pub(crate) fn flush(&mut self) {
        if let Inner::Raster(c) = &mut self.0 {
            c.flush();
        }
    }

    /// Draws the raster into `target`; a recording draws nothing.
    pub(crate) fn render(&self, target: PixmapMut<'_>, resources: &mut Resources) {
        if let Inner::Raster(c) = &self.0 {
            c.render(target, resources);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_keeps_shapes_as_paths_and_effects_as_pictures() {
        let mut ctx = RenderContext::recording(100, 50);
        ctx.set_transform(Affine::scale(2.0));
        ctx.set_paint(peniko::color::palette::css::RED);
        ctx.fill_rect(&Rect::new(1.0, 1.0, 10.0, 10.0));
        ctx.push_layer(None, None, Some(0.5), None, None);
        ctx.stroke_path(&Rect::new(0.0, 0.0, 5.0, 5.0).to_path(0.1));
        ctx.pop_layer();
        ctx.push_layer(
            None,
            None,
            None,
            None,
            Some(Filter::from_primitive(vello_common::filter_effects::FilterPrimitive::GaussianBlur {
                std_deviation: 2.0,
                edge_mode: vello_common::filter_effects::EdgeMode::None,
            })),
        );
        ctx.fill_rect(&Rect::new(20.0, 5.0, 30.0, 15.0));
        ctx.pop_layer();
        let rec = ctx.into_recording().expect("everything recorded");
        assert_eq!((rec.width, rec.height), (100, 50));
        let kinds: Vec<&str> = rec
            .ops
            .iter()
            .map(|op| match op {
                Op::Fill { .. } => "fill",
                Op::Stroke { .. } => "stroke",
                Op::Push { .. } => "push",
                Op::Pop => "pop",
                Op::Picture { .. } => "picture",
            })
            .collect();
        assert_eq!(kinds, ["fill", "push", "stroke", "pop", "picture"]);
        let Op::Fill { transform, paint: Paint::Solid(c), .. } = &rec.ops[0] else { panic!("a solid fill") };
        assert_eq!(*transform, Affine::scale(2.0));
        assert_eq!(*c, [1.0, 0.0, 0.0, 1.0]);
        let Op::Picture { picture, at } = &rec.ops[4] else { panic!("the blur is a picture") };
        // The blurred square spreads past its 40..60 x 10..30 pixels, and only around them.
        assert!(at.x < 40.0 && at.x > 25.0 && at.y < 10.0, "{at:?}");
        // 20 pixels of square plus about three blur radii (2 x 2 pixels) on each side.
        assert!(picture.width() > 20 && picture.width() < 60, "{}", picture.width());
    }

    #[test]
    fn compositing_against_the_drawing_is_not_recorded() {
        let mut ctx = RenderContext::recording(10, 10);
        ctx.fill_rect(&Rect::new(0.0, 0.0, 5.0, 5.0));
        ctx.push_layer(None, Some(BlendMode::new(Mix::Normal, Compose::DestIn)), None, None, None);
        ctx.fill_rect(&Rect::new(0.0, 0.0, 5.0, 5.0));
        ctx.pop_layer();
        assert!(ctx.into_recording().is_none());
    }

    #[test]
    fn a_raster_context_records_nothing() {
        assert!(RenderContext::new(4, 4).into_recording().is_none());
    }
}
