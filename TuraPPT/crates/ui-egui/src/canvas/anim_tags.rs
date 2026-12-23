//! Animation tags: with the Animations tab or the Animation Pane open, each animated object
//! shows its effects' click numbers beside its top-left corner, as in PowerPoint, so which
//! object plays when can be read off the slide. The effect the Animations tab works on is
//! marked in the accent colour.

use craft::behavior::kurbo::Point;
use craft::ui::canvas::CanvasSpace;
use craft::ui::fonts::FontRef;
use craft::ui::primitives::{DocRun, DocText, PaintShape, StrokeWidth};
use craft::ui::style::DataColor;
use egui::{CornerRadius, Rect, vec2};
use turappt_model::AnimStart;

use crate::SlideApp;

/// Side of a tag, in screen points.
const TAG: f32 = 16.0;

/// The tags of the current slide's effects: `(effect index, shape, label)`. Effects of one click
/// share its number; effects before the first click show 0, triggered ones a lightning mark.
pub(crate) fn tag_labels(slide: &turappt_model::Slide) -> Vec<(usize, turappt_model::ShapeId, String)> {
    let mut click = 0;
    slide
        .animations
        .iter()
        .enumerate()
        .map(|(i, a)| {
            if a.trigger.is_some() {
                return (i, a.shape, "\u{26A1}".to_string());
            }
            if a.start == AnimStart::OnClick {
                click += 1;
            }
            (i, a.shape, click.to_string())
        })
        .collect()
}

/// Paints the tags when the Animations tab or the Animation Pane is open.
pub(crate) fn show(app: &SlideApp, ui: &egui::Ui, space: &CanvasSpace) {
    let open = app.ui.tab == "Animations" || app.ui.pane.as_deref() == Some("animation");
    if !open || app.anim_preview_active() {
        return;
    }
    let Some(st) = app.session.active() else { return };
    if st.selection.target != turappt_engine::Target::Slides {
        return;
    }
    let Some(slide) = st.current_slide() else { return };
    let tags = tag_labels(slide);
    if tags.is_empty() {
        return;
    }
    let (current, _) = crate::ribbon::current_effect(app);
    let selected_shape = |id| st.selection.shapes.contains(&id);
    space.paint_overlay(ui, |draw, _| {
        // One column of tags per object, in sequence order.
        let mut shown: Vec<(turappt_model::ShapeId, usize)> = Vec::new();
        for (i, id, label) in &tags {
            let Some(sh) = slide.shapes.iter().find(|s| s.id == *id) else { continue };
            let x = turappt_engine::cmd::xfrm_of(&st.doc, &st.selection, sh);
            let corner = space.view.to_screen(Point::new(x.x, x.y));
            let row = match shown.iter_mut().find(|(s, _)| s == id) {
                Some((_, n)) => {
                    *n += 1;
                    *n - 1
                }
                None => {
                    shown.push((*id, 1));
                    0
                }
            };
            let at = egui::pos2(corner.x as f32 - TAG - 3.0, corner.y as f32 + row as f32 * (TAG + 2.0));
            let rect = Rect::from_min_size(at, vec2(TAG, TAG));
            let marked = current == Some(*i) || (current.is_none() && selected_shape(*id));
            let (fill, ink) = if marked {
                (draw.role(|c| c.accent.solid), draw.role(|c| c.text.on_accent))
            } else {
                (draw.role(|c| c.surface.raised), draw.role(|c| c.text.normal))
            };
            let shape = PaintShape::Rect(rect, CornerRadius::same(2));
            draw.fill(&shape, fill);
            draw.stroke(&shape, StrokeWidth::Thin, draw.role(|c| c.line.border));
            let runs = [DocRun::new(label.as_str(), FontRef::proportional(), 11.0, DataColor::new(ink.egui()))];
            let text = DocText::new(&runs);
            draw.doc(rect.shrink2(vec2(4.0, 1.0)), &text);
        }
    });
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::tag_labels;

    /// Effects of one click share its number; a With Previous first effect shows 0.
    #[test]
    fn tags_number_the_clicks() {
        let mut s = turappt_engine::Session::with_new();
        let mut ids = vec![];
        for x in [0, 200, 400] {
            ids.push(s.execute("shape.insert", &json!({"preset": "rect", "rect": [x, 100, 80, 60]})).unwrap()["id"].as_u64().unwrap());
        }
        s.execute("animation.add", &json!({"effect": "fade", "ids": [ids[0]], "start": "withPrevious"})).unwrap();
        s.execute("animation.add", &json!({"effect": "fade", "ids": [ids[1]]})).unwrap();
        s.execute("animation.add", &json!({"effect": "zoom", "ids": [ids[2]], "start": "afterPrevious"})).unwrap();
        s.execute("animation.add", &json!({"effect": "spin", "class": "emphasis", "ids": [ids[0]]})).unwrap();
        let slide = s.active().unwrap().current_slide().unwrap().clone();
        let labels: Vec<String> = tag_labels(&slide).into_iter().map(|(_, _, l)| l).collect();
        assert_eq!(labels, ["0", "1", "1", "2"]);
    }
}
