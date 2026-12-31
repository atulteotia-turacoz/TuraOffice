//! Selection decoration; engine pointer gestures own every document edit.

use craft::behavior::geometry::quad::{BoxAllow, BoxRules, BoxState};
use craft::behavior::kurbo::{Point, Rect};
use craft::draw::ui::transform::TransformReach;
use craft::draw::ui::{AdjustHandles, BoxLook, RotateZone, TransformBox};
use craft::ui::canvas::CanvasSpace;
use craft::ui::contract::{Bind, Props as _, Show as _};
use craft::ui::primitives::{Draw, HandleShape, PaintShape, StrokeWidth};
use craft::ui::style::{Flags, State, StateSet, StyleCx};

use crate::SlideApp;

/// Shows selection controls and table-cell highlights in the canvas's current view.
pub(crate) fn show(app: &mut SlideApp, ui: &mut egui::Ui, space: &CanvasSpace) {
    if app.anim_preview_active() {
        return;
    }
    let Some(st) = app.session.active() else { return };
    let editing = st.selection.text.as_ref();
    for id in &st.selection.shapes {
        let Some(sh) = st.shape(*id) else { continue };
        let x = turappt_engine::cmd::xfrm_of(&st.doc, &st.selection, sh);
        let a = x.affine();
        if sh.is_line() {
            let glued = match &sh.kind {
                turappt_model::ShapeKind::Connector { start, end, .. } => [start.is_some(), end.is_some()],
                _ => [false, false],
            };
            space.paint_overlay(ui, |draw, style| {
                for (point, glued) in [Point::ZERO, Point::new(x.w, x.h)].into_iter().zip(glued) {
                    paint_handle(draw, style, HandleShape::Circle, space.view.to_screen(a * point), glued, sh.locked);
                }
            });
            continue;
        }
        if app.session.tool.editing_points(st) == Some(sh.id) {
            space.paint_overlay(ui, |draw, style| {
                let line = draw.role(|c| c.overlay.line);
                if let Some((path, index)) = app.session.tool.edit_vertex
                    && let Some((hin, hout, vertex)) = turappt_engine::cmd::points::slide_handles(&st.doc, &st.selection, sh, path, index)
                {
                    for h in [hin, hout].into_iter().flatten() {
                        let at = space.view.to_screen(h);
                        draw.stroke(&PaintShape::Path(vec![space.view.to_screen(vertex), at]), StrokeWidth::Thin, line);
                        paint_handle(draw, style, HandleShape::Square, at, false, sh.locked);
                    }
                }
                for (path, vertices) in turappt_engine::cmd::points::slide_vertices(&st.doc, &st.selection, sh).into_iter().enumerate() {
                    for (index, point) in vertices.into_iter().enumerate() {
                        let selected = app.session.tool.edit_vertex == Some((path, index));
                        paint_handle(draw, style, HandleShape::Square, space.view.to_screen(point), selected, sh.locked);
                    }
                }
            });
            continue;
        }
        let Some((_, control)) = selection_box(st, sh) else { continue };
        control.id(ui.scope_id().with(("selection", *id))).show_at(ui, space.view.rect);
        if !sh.locked {
            let geometry = turappt_render::shape_geometry(sh, x.w, x.h);
            let mut points: Vec<Point> = geometry.handles.iter().map(|h| a * h.pos).collect();
            points.extend(turappt_engine::tools::wordart_handles(&st.doc, &st.selection, sh, x.w, x.h).into_iter().map(|h| a * h.pos));
            AdjustHandles::new("Adjustment points", &points).id(ui.scope_id().with(("adjustment_points", *id))).show_at(ui, space.view.rect);
        }
    }
    space.paint_overlay(ui, |draw, _| {
        if let Some(ts) = editing
            && let (Some((row, column)), Some(sh)) = (ts.cell, st.shape(ts.shape))
            && let Some(frame) = turappt_engine::cmd::table::table_frame(st, sh)
            && let Some(cell) = frame.cell_rect(row, column)
        {
            let points = BoxState::from_rect(cell).quad.map(|p| space.view.to_screen(frame.affine * p));
            draw.stroke(&PaintShape::Polygon(points.to_vec()), StrokeWidth::Medium, draw.role(|c| c.accent.solid));
        }
        if let Some((id, ..)) = st.selection.cells
            && editing.is_none()
            && let Some(sh) = st.shape(id)
            && let turappt_model::ShapeKind::Table(table) = &sh.kind
            && let Some(frame) = turappt_engine::cmd::table::table_frame(st, sh)
        {
            use turappt_engine::cmd::table::{in_range, selected_range};
            let range = selected_range(st.selection.cells, id, table);
            for (_, _, cell) in frame.cells.iter().filter(|(r, c, _)| range.is_some() && in_range(range, *r, *c)) {
                let points = BoxState::from_rect(*cell).quad.map(|p| space.view.to_screen(frame.affine * p));
                draw.fill(&PaintShape::Polygon(points.to_vec()), draw.role(|c| c.state.text_selection));
            }
        }
    });
}

/// Table Layout › View Gridlines: dashed lines on the cell edges of the slide's tables that draw no
/// border, so a table without lines can still be seen and edited. They are never printed or saved.
pub(crate) fn show_table_gridlines(app: &SlideApp, ui: &mut egui::Ui, space: &CanvasSpace) {
    if !app.ui.table_gridlines {
        return;
    }
    let Some(st) = app.session.active() else { return };
    let mut tables = Vec::new();
    turappt_model::walk(st.shapes(), &mut |sh, _| {
        if let turappt_model::ShapeKind::Table(t) = &sh.kind {
            let edges = turappt_engine::cmd::table::borderless_edges(t);
            if !edges.is_empty()
                && let Some(frame) = turappt_engine::cmd::table::table_frame(st, sh)
            {
                tables.push((frame, edges));
            }
        }
    });
    if tables.is_empty() {
        return;
    }
    space.paint_overlay(ui, |draw, _| {
        let line = draw.role(|c| c.overlay.line);
        for (frame, edges) in &tables {
            for &(r, c, side) in edges {
                let Some(cell) = frame.cell_rect(r, c) else { continue };
                let (a, b) = match side {
                    0 => (Point::new(cell.x0, cell.y0), Point::new(cell.x0, cell.y1)),
                    1 => (Point::new(cell.x1, cell.y0), Point::new(cell.x1, cell.y1)),
                    2 => (Point::new(cell.x0, cell.y0), Point::new(cell.x1, cell.y0)),
                    _ => (Point::new(cell.x0, cell.y1), Point::new(cell.x1, cell.y1)),
                };
                let ends = [space.view.to_screen(frame.affine * a), space.view.to_screen(frame.affine * b)];
                draw.dashed(&ends, draw.dashes(), StrokeWidth::Hairline, line);
            }
        }
    });
}

fn editing_shape(st: &turappt_engine::DocState, sh: &turappt_model::Shape) -> bool {
    st.selection.text.as_ref().is_some_and(|e| e.shape == sh.id && !e.notes)
}

/// Builds the displayed selection box and its state for canonical transform hit queries.
pub(super) fn selection_box(st: &turappt_engine::DocState, sh: &turappt_model::Shape) -> Option<(BoxState, TransformBox<'static>)> {
    let editing = editing_shape(st, sh);
    if sh.is_line() || (editing && st.selection.shapes.len() != 1) {
        return None;
    }
    let x = turappt_engine::cmd::xfrm_of(&st.doc, &st.selection, sh);
    let a = x.affine();
    let start = Rect::new(0.0, 0.0, x.w, x.h);
    let state = BoxState::new(BoxState::from_rect(start).quad.map(|q| a * q), a * start.center());
    let rules = BoxRules::default().with_allow(BoxAllow::new(!sh.locked && !editing, false, false));
    // Shown boxes declare no gesture parts: the engine is the sole owner of transforms.
    let control = TransformBox::new(tl!("Selection"), Bind::given(state), start, 0.0)
        .reach(TransformReach::Shown)
        .rotate_zone(if editing { RotateZone::Band } else { RotateZone::Handle })
        .look(if editing { BoxLook::DocumentEditing } else { BoxLook::Document })
        .reference_point(false)
        .rules(rules)
        .enabled(!sh.locked);
    Some((state, control))
}

/// Paints engine-owned points with the selection box's handle look and state.
pub(super) fn paint_handle(draw: &Draw<'_>, style: &StyleCx<'_>, shape: HandleShape, at: egui::Pos2, selected: bool, locked: bool) {
    let look = BoxLook::Document.handle_look(style);
    let mut state = StateSet::default();
    state.flags.set(Flags::SELECTED, selected);
    if locked {
        state.state = State::Disabled;
    }
    // PLAN: assumed Draw::handle(&self, look: &HandleLook, shape: HandleShape, center: egui::Pos2, state: &StateSet) (canvas-w4)
    draw.handle(&look, shape, at, &state);
}
