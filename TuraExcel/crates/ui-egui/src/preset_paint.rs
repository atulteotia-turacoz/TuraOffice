//! Paints a preset shape's drawing ([`PresetShape::geometry`]) with egui: on the sheet and in the
//! Insert › Shapes gallery. Fills follow the even-odd rule, so a ring's hole stays open.

use egui::epaint::{Mesh, PathShape, PathStroke};
use egui::{Color32, Painter, Pos2, Rect, Stroke, pos2};
use turaexcel_engine::model::PresetShape;
use turaexcel_engine::model::preset::{Geometry, arrowhead, fill_triangles, shade_rgb};

/// `c` darker (`shade` above 0) or lighter, its opacity kept.
fn shaded(c: Color32, shade: f32) -> Color32 {
    if shade == 0.0 || c == Color32::TRANSPARENT {
        return c;
    }
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    let [r, g, b] = shade_rgb([r, g, b], shade);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Paints `geo`, drawn for a box the size of `r`, into `r`: fills in `fill`, outlines in
/// `outline`, arrowheads `head` long in the outline's colour.
pub(crate) fn paint(p: &Painter, r: Rect, geo: &Geometry, fill: Color32, outline: Stroke, head: f32) {
    let at = |[x, y]: [f32; 2]| pos2(r.left() + x, r.top() + y);
    for part in &geo.parts {
        if part.fill && part.closed && fill != Color32::TRANSPARENT {
            let color = shaded(fill, part.shade);
            let mut mesh = Mesh::default();
            for tri in fill_triangles(&part.rings) {
                let base = mesh.vertices.len() as u32;
                for pt in tri {
                    mesh.colored_vertex(at(pt), color);
                }
                mesh.add_triangle(base, base + 1, base + 2);
            }
            if !mesh.is_empty() {
                p.add(mesh);
            }
        }
        if part.stroke && outline.color != Color32::TRANSPARENT && outline.width > 0.0 {
            for ring in part.rings.iter().filter(|r| r.len() >= 2) {
                let pts: Vec<Pos2> = ring.iter().map(|q| at(*q)).collect();
                let stroke = PathStroke::new(outline.width, outline.color);
                p.add(if part.closed { PathShape::closed_line(pts, stroke) } else { PathShape::line(pts, stroke) });
            }
        }
    }
    if outline.color != Color32::TRANSPARENT {
        for (tip, from) in &geo.heads {
            let tri = arrowhead(*tip, *from, head.max(outline.width * 3.0));
            p.add(PathShape::convex_polygon(tri.iter().map(|q| at(*q)).collect(), outline.color, Stroke::NONE));
        }
    }
}

/// Paints pieces (each filled by the even-odd rule, painted one over another) in `color`: an
/// icon of the icon set, already placed in screen points.
pub(crate) fn paint_pieces(p: &Painter, pieces: &[turaexcel_engine::model::icon_set::Piece], color: Color32) {
    if color == Color32::TRANSPARENT {
        return;
    }
    let mut mesh = Mesh::default();
    for piece in pieces {
        for tri in fill_triangles(piece) {
            let base = mesh.vertices.len() as u32;
            for pt in tri {
                mesh.colored_vertex(pos2(pt[0], pt[1]), color);
            }
            mesh.add_triangle(base, base + 1, base + 2);
        }
    }
    if !mesh.is_empty() {
        p.add(mesh);
    }
}

/// A gallery thumbnail of `preset` in `r`: drawn in a box of the shape's usual proportions,
/// centred.
pub(crate) fn thumbnail(p: &Painter, r: Rect, preset: PresetShape, fill: Color32, line: Color32) {
    let (w, h) = preset.default_size();
    let k = (r.width() / w).min(r.height() / h);
    let size = egui::vec2(w * k, h * k);
    let inner = Rect::from_center_size(r.center(), size);
    // Callouts reach past their box: leave them room.
    let inner = if preset.group() == turaexcel_engine::model::ShapeGroup::Callouts { inner.shrink2(size * 0.2) } else { inner };
    let geo = preset.geometry(inner.width(), inner.height());
    paint(p, inner, &geo, fill, Stroke::new(1.0, line), 5.0);
}
