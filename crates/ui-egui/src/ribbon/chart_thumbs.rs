//! Chart Styles gallery pictures: the selected chart drawn in each look.

use craft::ui::primitives::{Revision, ThumbRender, ThumbRequest, ThumbSource, ThumbnailOptions, Thumbnails};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use turappt_model::chart::Chart;
use turappt_model::chart_style::{STYLES, apply_style};
use turappt_model::style::Fill;
use turappt_model::{ColorRef, Presentation, Shape, ShapeKind};

/// The selected chart in each look of [`STYLES`].
pub(crate) struct ChartThumbs<'a> {
    doc: &'a Arc<Presentation>,
    slide: usize,
    shape: &'a Shape,
    chart: &'a Chart,
}

impl<'a> ChartThumbs<'a> {
    /// The source for chart `shape` (holding `chart`) on `slide` of `doc`.
    pub(crate) fn new(doc: &'a Arc<Presentation>, slide: usize, shape: &'a Shape, chart: &'a Chart) -> Self {
        Self { doc, slide, shape, chart }
    }

    /// The key of look `n`'s picture of this chart.
    pub(crate) fn key(&self, n: u32) -> u64 {
        let mut hash = DefaultHasher::new();
        ("chart.style", n, self.shape.id.0).hash(&mut hash);
        hash.finish()
    }

    /// The chart in look `n`, as its preview draws it: on the slide's light background, without
    /// its title and legend (too small to read on a tile).
    pub(crate) fn preview(&self, n: u32) -> Chart {
        let mut c = self.chart.clone();
        apply_style(&mut c, n);
        c.title = None;
        c.legend = None;
        c.axis_titles = (None, None);
        if c.chart_fill.is_none() {
            c.chart_fill = Some(Fill::solid(ColorRef::scheme(turappt_color::SchemeSlot::Bg1)));
        }
        c
    }
}

impl ThumbSource<u64> for ChartThumbs<'_> {
    fn revision_guard(&self, _: &u64, _: &ThumbRequest) -> Option<Arc<dyn std::any::Any + Send + Sync>> {
        // A weak lease keeps the document's address from being reused while its pictures are cached.
        Some(Arc::new(Arc::downgrade(self.doc)))
    }

    fn revision(&self, key: &u64, _: &ThumbRequest) -> Revision {
        // Each edit makes a new document snapshot, so the pictures follow the chart's data and colours.
        Revision::of(&(key, Arc::as_ptr(self.doc).addr(), self.slide))
    }

    fn render(&self, key: &u64, request: &ThumbRequest) -> ThumbRender {
        let Some(n) = STYLES.iter().map(|(n, _)| *n).find(|n| self.key(*n) == *key) else { return ThumbRender::Blank };
        let Some(slide) = self.doc.slides.get(self.slide) else { return ThumbRender::Blank };
        let mut slide = slide.as_ref().clone();
        let mut shape = self.shape.clone();
        shape.kind = ShapeKind::Chart(Box::new(self.preview(n)));
        let id = shape.id;
        let (w, h) = shape.xfrm.map_or((480.0, 300.0), |x| (x.w, x.h));
        slide.shapes = vec![shape];
        let scale = f64::from(request.side) / w.max(h).max(1.0);
        match turappt_render::render_shape(self.doc, &slide, id, scale) {
            Some(image) => ThumbRender::Ready(crate::textures::to_color_image(&image, false)),
            None => ThumbRender::Blank,
        }
    }
}

/// The shared Chart Styles picture store.
pub(crate) fn thumbnails(ctx: &egui::Context) -> Thumbnails<u64> {
    Thumbnails::in_context(ctx, "turappt.chartStyles", ThumbnailOptions::new())
}
