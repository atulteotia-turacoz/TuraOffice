//! Insert › Shapes: the gallery of shapes, in groups (Lines, Rectangles, Basic Shapes, Block
//! Arrows, Equation Shapes, Flowchart, Stars and Banners, Callouts), each a thumbnail drawn from
//! the shape's own geometry. A click inserts the shape through `insert.shape`.

use egui::{Color32, Rect, Sense, Stroke, Ui, vec2};
use turaexcel_engine::model::{PresetShape, ShapeGroup};

use crate::theme::Tokens;

/// One of the shapes TuraExcel had before the preset shapes, under its `insert.shape` name.
#[derive(Clone, Copy)]
enum Basic {
    Line,
    Arrow,
    Rectangle,
    RoundedRectangle,
    TextBox,
    Oval,
    Triangle,
}

impl Basic {
    fn label(self) -> &'static str {
        match self {
            Basic::Line => "Line",
            Basic::Arrow => "Line Arrow",
            Basic::Rectangle => "Rectangle",
            Basic::RoundedRectangle => "Rounded Rectangle",
            Basic::TextBox => "Text Box",
            Basic::Oval => "Oval",
            Basic::Triangle => "Isosceles Triangle",
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Basic::Line => "line",
            Basic::Arrow => "arrow",
            Basic::Rectangle => "rectangle",
            Basic::RoundedRectangle => "roundedRectangle",
            Basic::TextBox => "textBox",
            Basic::Oval => "ellipse",
            Basic::Triangle => "triangle",
        }
    }

    /// The preset whose drawing is this shape's thumbnail, for the shapes that have one.
    fn look(self) -> Option<PresetShape> {
        match self {
            Basic::Rectangle | Basic::TextBox => Some(PresetShape::FlowChartProcess),
            Basic::RoundedRectangle => Some(PresetShape::FlowChartAlternateProcess),
            Basic::Oval => Some(PresetShape::FlowChartConnector),
            Basic::Triangle => Some(PresetShape::FlowChartExtract),
            Basic::Line | Basic::Arrow => None,
        }
    }
}

/// The shapes of a group before its preset shapes.
fn basics(group: ShapeGroup) -> &'static [Basic] {
    match group {
        ShapeGroup::Lines => &[Basic::Line, Basic::Arrow],
        ShapeGroup::Rectangles => &[Basic::Rectangle, Basic::RoundedRectangle],
        ShapeGroup::Basic => &[Basic::TextBox, Basic::Oval, Basic::Triangle],
        _ => &[],
    }
}

const CELL: f32 = 28.0;

/// A thumbnail button; its accessible name is `label`.
fn cell(ui: &mut Ui, label: &str, paint: impl FnOnce(&egui::Painter, Rect, Color32, Color32)) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
    let t = Tokens::get(ui.ctx());
    if resp.hovered() {
        ui.painter().rect_filled(r, 3.0, t.hover);
    }
    let fill = t.accent.gamma_multiply(0.35);
    paint(ui.painter(), r.shrink(5.0), fill, t.text);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    resp.on_hover_text(label)
}

/// Draws the gallery; returns the `insert.shape` kind of the shape clicked.
pub(super) fn show(ui: &mut Ui) -> Option<String> {
    let lang = crate::i18n::current(ui.ctx());
    let mut picked = None;
    ui.set_width(CELL * 11.0 + 24.0);
    egui::ScrollArea::vertical().max_height(440.0).auto_shrink([false, true]).show(ui, |ui| {
        for group in ShapeGroup::ALL {
            ui.label(egui::RichText::new(lang.tr(group.label())).strong());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                for basic in basics(group) {
                    let resp = cell(ui, lang.tr(basic.label()), |p, r, fill, line| match basic.look() {
                        Some(preset) => {
                            let fill = if matches!(basic, Basic::TextBox) { Color32::TRANSPARENT } else { fill };
                            crate::preset_paint::thumbnail(p, r, preset, fill, line);
                            if matches!(basic, Basic::TextBox) {
                                p.text(r.center(), egui::Align2::CENTER_CENTER, "A", egui::FontId::proportional(11.0), line);
                            }
                        }
                        None => {
                            let (a, b) = (r.left_top(), r.right_bottom());
                            p.line_segment([a, b], Stroke::new(1.2, line));
                            if matches!(basic, Basic::Arrow) {
                                let d = (b - a).normalized();
                                let n = vec2(-d.y, d.x);
                                p.add(egui::Shape::convex_polygon(vec![b, b - d * 6.0 + n * 3.0, b - d * 6.0 - n * 3.0], line, Stroke::NONE));
                            }
                        }
                    });
                    if resp.clicked() {
                        picked = Some(basic.kind().to_string());
                    }
                }
                for preset in PresetShape::ALL.iter().copied().filter(|p| p.group() == group) {
                    let resp = cell(ui, lang.tr(preset.label()), |p, r, fill, line| crate::preset_paint::thumbnail(p, r, preset, fill, line));
                    if resp.clicked() {
                        picked = Some(preset.name().to_string());
                    }
                }
            });
            ui.add_space(4.0);
        }
    });
    picked
}
