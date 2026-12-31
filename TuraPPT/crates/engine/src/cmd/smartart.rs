//! SmartArt: a diagram's outline (the Text Pane) and the shapes generated from it.
//!
//! A SmartArt graphic is a group whose `diagram` holds its layout and its nodes (text + outline
//! level). Every edit changes the nodes and regenerates the group's children inside the group's
//! child rectangle, so the diagram keeps its size and place. Text typed straight into a diagram
//! shape is read back into the nodes before each regeneration.

use serde_json::{Value, json};
use turappt_color::SchemeSlot;
use turappt_geom::Xfrm;
use turappt_model::style::{Gradient, GradientShape, GradientStop, Shadow};
use turappt_model::text::{Align, AutoFit, Paragraph, TextBody};
use turappt_model::{ColorRef, ColorTransform, Diagram, DiagramNode, Effects, Fill, Geom, Line, Presentation, Shape, ShapeId, ShapeKind, ShapeStyle};

use super::{
    CommandSpec, NO_ID_SPACE, NOTHING_SELECTED, always, bad, bool_or, cmd, current_shapes, has_doc, has_selection, shape_of, str_param, targets,
    xfrm_of,
};
use crate::{EngineError, Result, Session};

mod diagrams;
mod edit;
mod flows;
mod infolists;
mod kit;
mod layout;
mod nodes;
mod paint;
mod relations;

use edit::{
    add_node, change_colors, change_layout, change_style, demote, from_text, nodes, promote, remove_node, set_nodes, set_picture, to_shapes, to_text,
};
pub use edit::{insert, selected};
pub use nodes::{add, demote_node, nodes_from_lines, normalize, promote_node, remove};
pub use paint::{BRICK_CAMERA, is_3d, layout};
#[cfg(test)]
use paint::{MIN_SCALE, accent, layout_items, shade};

/// Deepest outline level the Text Pane allows.
pub const MAX_LEVEL: u8 = 8;
/// Most top-level shapes a layout draws.
const MAX_SHAPES: usize = 40;

mod catalog;
pub use catalog::{CATEGORIES, LAYOUTS, capacity, category, is_classic, keywords, matches, sample};

/// SmartArt Styles.
pub const STYLES: [(&str, &str); 9] = [
    ("flat", "Simple Fill"),
    ("subtle", "Subtle Effect"),
    ("intense", "Intense Effect"),
    ("outline", "White Outline"),
    ("polished", "Polished"),
    ("inset", "Inset"),
    ("cartoon", "Cartoon"),
    ("powder", "Powder"),
    ("brick", "Brick Scene"),
];
/// Change Colors.
pub const COLORS: [(&str, &str); 17] = [
    ("colorful", "Colorful"),
    ("range23", "Colorful Range - Accent Colors 2 to 3"),
    ("range34", "Colorful Range - Accent Colors 3 to 4"),
    ("range45", "Colorful Range - Accent Colors 4 to 5"),
    ("range56", "Colorful Range - Accent Colors 5 to 6"),
    ("accent1", "Accent 1"),
    ("accent2", "Accent 2"),
    ("accent3", "Accent 3"),
    ("accent4", "Accent 4"),
    ("accent5", "Accent 5"),
    ("accent6", "Accent 6"),
    ("accent1Grad", "Gradient Range - Accent 1"),
    ("accent2Grad", "Gradient Range - Accent 2"),
    ("accent3Grad", "Gradient Range - Accent 3"),
    ("accent4Grad", "Gradient Range - Accent 4"),
    ("accent5Grad", "Gradient Range - Accent 5"),
    ("accent6Grad", "Gradient Range - Accent 6"),
];

/// A layout's gallery picture: the graphic drawn with sample nodes (or `nodes`) in a 320 × 200 pt
/// group at the origin, in the style and colours given, with no text in the samples.
pub fn preview(kind: &str, style: &str, colors: &str, nodes: Option<&[DiagramNode]>) -> Shape {
    let sample = |levels: &[u8]| -> Vec<DiagramNode> { levels.iter().map(|l| DiagramNode { level: *l, ..Default::default() }).collect() };
    let nodes = match nodes {
        Some(n) if !n.is_empty() => n.to_vec(),
        _ if !catalog::is_classic(kind) => catalog::sample(kind).into_iter().map(|(level, _)| DiagramNode { level, ..Default::default() }).collect(),
        _ => match category(kind) {
            "hierarchy" => sample(&[0, 1, 2, 2, 1]),
            "matrix" => sample(&[0, 0, 0, 0, 0]),
            "list" if kind != "blockList" && kind != "tableList" => sample(&[0, 1, 0, 1, 0, 1]),
            _ => sample(&[0, 0, 0, 0]),
        },
    };
    let d = Diagram { kind: kind.into(), nodes, style: style.into(), colors: colors.into(), ..Default::default() };
    let area = Xfrm::new(0.0, 0.0, 320.0, 200.0);
    let mut children = layout(&d, area);
    for (k, c) in children.iter_mut().enumerate() {
        c.id = ShapeId(10_000 + k as u32);
    }
    Shape {
        id: ShapeId(9_999),
        name: "Diagram preview".into(),
        xfrm: Some(area),
        kind: ShapeKind::Group { children, child: area },
        ..Default::default()
    }
}

pub fn is_kind(k: &str) -> bool {
    LAYOUTS.iter().any(|(id, _)| *id == k)
}

// Session::execute_unguarded defers explicit ids to the handlers only for selection errors.
fn selected_diagram(s: &Session) -> std::result::Result<Diagram, String> {
    has_doc(s)?;
    s.active().and_then(selected).map(|(_, diagram)| diagram).ok_or_else(|| NOTHING_SELECTED.into())
}

fn has_diagram(s: &Session) -> std::result::Result<(), String> {
    selected_diagram(s).map(|_| ())
}

fn has_diagram_node(s: &Session) -> std::result::Result<(), String> {
    selected_diagram(s).and_then(|diagram| if diagram.nodes.is_empty() { Err(NOTHING_SELECTED.into()) } else { Ok(()) })
}

/// `smartArt.layouts`: the gallery's layouts, those a search or category picks.
fn list_layouts(_: &mut Session, p: &Value) -> Result<Value> {
    let query = str_param(p, "search").unwrap_or("");
    let cat = str_param(p, "category").unwrap_or("");
    Ok(Value::Array(
        LAYOUTS
            .iter()
            .filter(|(kind, _)| (cat.is_empty() || category(kind) == cat) && matches(kind, query))
            .map(|(kind, label)| {
                let cap = capacity(kind);
                json!({
                    "kind": kind,
                    "label": label,
                    "category": category(kind),
                    "keywords": keywords(kind),
                    "maxItems": (cap < MAX_SHAPES).then_some(cap),
                })
            })
            .collect(),
    ))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            query "smartArt.layouts",
            "Diagram Layouts",
            ["Insert", "Illustrations"],
            None,
            "{search?, category?: list|process|timeline|cycle|hierarchy|relationship|matrix|pyramid|comparison|statistics|clinical|picture} → [{kind, label, category, keywords, maxItems?}] (maxItems: the top-level items the layout draws)",
            always,
            list_layouts
        ),
        cmd!(
            query "smartArt.nodes",
            "Text Pane",
            ["Diagram Design", "Create Graphic"],
            None,
            "{id?} → {id, kind, nodes: [{text, level}]} (id: the Diagram group or one of its shapes; default the selection)",
            has_diagram,
            nodes
        ),
        cmd!(
            "smartArt.setNodes",
            "Edit Diagram Text",
            ["Diagram Design", "Create Graphic"],
            None,
            "{id?, nodes?: [{text, level}], lines?: [string] (leading tabs set the level), index?, text?, title?} (index + text edits one node; title: its Name and Title box)",
            has_diagram,
            set_nodes
        ),
        cmd!(
            "smartArt.addNode",
            "Add Shape",
            ["Diagram Design", "Create Graphic"],
            None,
            "{id?, index?, position?: after|before|below|above|assistant, text?} → {index} (default: after the last node)",
            has_diagram,
            add_node
        ),
        cmd!(
            "smartArt.removeNode",
            "Remove Shape",
            ["Diagram Design", "Create Graphic"],
            None,
            "{id?, index} (its sub-points move up one level)",
            has_diagram,
            remove_node
        ),
        cmd!("smartArt.promote", "Promote", ["Diagram Design", "Create Graphic"], None, "{id?, index}", has_diagram_node, promote),
        cmd!("smartArt.demote", "Demote", ["Diagram Design", "Create Graphic"], None, "{id?, index}", has_diagram_node, demote),
        cmd!(
            "smartArt.layout",
            "Change Layout",
            ["Diagram Design", "Layouts"],
            None,
            "{id?, kind: a layout of smartArt.layouts (list, process, timeline, swot, venn3, percentRings, parallelStudy, …)} → {id, ids: the regenerated shapes}",
            has_diagram,
            change_layout
        ),
        cmd!(
            "smartArt.fromText",
            "Convert to Diagram",
            ["Home", "Paragraph"],
            None,
            "{id?, kind?} → {id} (a text box or placeholder becomes a Diagram graphic in its place: one node per paragraph, indent levels kept)",
            has_selection,
            from_text
        ),
        cmd!(
            "smartArt.toText",
            "Convert to Text",
            ["Diagram Design", "Reset"],
            None,
            "{id?} → {id} (the graphic becomes a text box of its outline, bulleted by level)",
            has_diagram,
            to_text
        ),
        cmd!(
            "smartArt.toShapes",
            "Convert to Shapes",
            ["Diagram Design", "Reset"],
            None,
            "{id?} (the graphic becomes a plain group of its shapes; the outline is dropped)",
            has_diagram,
            to_shapes
        ),
        cmd!(
            "smartArt.picture",
            "Insert Picture in Diagram",
            ["Diagram Design", "Create Graphic"],
            None,
            "{id?, index, data?: base64 | path?: string | reset?: bool} (the node's picture placeholder in picture layouts)",
            has_diagram,
            set_picture
        ),
        cmd!(
            "smartArt.style",
            "Diagram Styles",
            ["Diagram Design", "Diagram Styles"],
            None,
            "{id?, style: flat|subtle|intense|outline|polished|inset|cartoon|powder|brick} → {id, ids: the regenerated shapes}",
            has_diagram,
            change_style
        ),
        cmd!(
            "smartArt.colors",
            "Change Colors",
            ["Diagram Design", "Diagram Styles"],
            None,
            "{id?, colors: colorful|range23|range34|range45|range56|accent1|…|accent6|accent1Grad|…|accent6Grad} → {id, ids: the regenerated shapes}",
            has_diagram,
            change_colors
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lv(n: &[DiagramNode]) -> Vec<u8> {
        n.iter().map(|x| x.level).collect()
    }
    fn mk(levels: &[u8]) -> Vec<DiagramNode> {
        levels
            .iter()
            .enumerate()
            .map(|(i, l)| DiagramNode { text: format!("n{i}"), level: *l, picture: None, assistant: false, title: String::new() })
            .collect()
    }

    #[test]
    fn command_eligibility_follows_the_selected_diagram_and_its_nodes() -> Result<()> {
        let edits = [
            "smartArt.nodes",
            "smartArt.setNodes",
            "smartArt.addNode",
            "smartArt.removeNode",
            "smartArt.layout",
            "smartArt.toText",
            "smartArt.toShapes",
            "smartArt.picture",
            "smartArt.style",
            "smartArt.colors",
        ];
        let node_edits = ["smartArt.promote", "smartArt.demote"];
        let enabled = |s: &Session, id: &str| crate::find_command(id).is_some_and(|spec| spec.info(s).enabled);
        let mut s = Session::with_new();
        s.execute("slide.new", &json!({"layout": "blank"}))?;
        assert!(edits.iter().chain(&node_edits).all(|id| !enabled(&s, id)));
        assert!(enabled(&s, "insert.smartArt"));

        s.execute("insert.textBox", &json!({"text": "Plan\nBuild"}))?;
        assert!(edits.iter().chain(&node_edits).all(|id| !enabled(&s, id)));
        assert!(enabled(&s, "smartArt.fromText"));
        let graphic = s.execute("smartArt.fromText", &json!({"kind": "process"}))?["id"].clone();
        assert!(edits.iter().chain(&node_edits).all(|id| enabled(&s, id)));

        let child = s
            .doc()?
            .selected_shapes()
            .into_iter()
            .find_map(|shape| match &shape.kind {
                ShapeKind::Group { children, .. } => children.first().map(|child| child.id.0),
                _ => None,
            })
            .ok_or_else(|| EngineError::Other("diagram has no child".into()))?;
        s.execute("selection.select", &json!({"id": child}))?;
        assert!(edits.iter().chain(&node_edits).all(|id| enabled(&s, id)));
        assert_eq!(s.execute("smartArt.nodes", &json!({}))?["id"], graphic);

        s.execute("smartArt.setNodes", &json!({"nodes": []}))?;
        assert!(edits.iter().all(|id| enabled(&s, id)));
        assert!(node_edits.iter().all(|id| !enabled(&s, id)));
        assert!(s.execute("smartArt.promote", &json!({"index": 0})).is_err());
        assert!(s.execute("smartArt.demote", &json!({"index": 0})).is_err());
        s.execute("selection.select", &json!({"id": graphic, "toggle": true}))?;
        assert!(edits.iter().chain(&node_edits).all(|id| !enabled(&s, id)));
        assert_eq!(s.execute("smartArt.nodes", &json!({"id": graphic}))?["id"], graphic);
        assert!(s.execute("smartArt.promote", &json!({"id": graphic, "index": 0})).is_err());
        assert!(s.execute("smartArt.demote", &json!({"id": graphic, "index": 0})).is_err());
        s.execute("smartArt.addNode", &json!({"id": graphic, "index": null, "text": "Ship"}))?;
        assert!(node_edits.iter().all(|id| enabled(&s, id)));

        let text = s.execute("insert.textBox", &json!({"text": "Notes"}))?["id"].clone();
        assert!(edits.iter().chain(&node_edits).all(|id| !enabled(&s, id)));
        assert!(s.execute("smartArt.style", &json!({"id": text, "style": "outline"})).is_err());
        s.execute("smartArt.style", &json!({"id": graphic, "style": "outline"}))?;
        assert!(selected(s.doc()?).is_some_and(|(_, diagram)| diagram.style == "outline"));
        assert!(s.execute("smartArt.promote", &json!({"id": graphic, "index": 100})).is_err());
        s.execute("selection.select", &json!({"id": graphic, "toggle": true}))?;
        assert!(edits.iter().chain(&node_edits).all(|id| !enabled(&s, id)));
        s.execute("smartArt.nodes", &json!({"id": graphic}))?;
        assert!(enabled(&s, "insert.smartArt"));
        s.execute("insert.smartArt", &json!({"kind": "cycle", "items": ["A", "B"]}))?;
        assert!(edits.iter().chain(&node_edits).all(|id| enabled(&s, id)));
        Ok(())
    }

    #[test]
    fn outline_edits() {
        let mut n = mk(&[0, 1, 1, 0]);
        assert_eq!(add(&mut n, Some(0), "after", "x"), 3, "after the node's sub-points");
        assert_eq!(lv(&n), [0, 1, 1, 0, 0]);
        assert_eq!(add(&mut n, Some(0), "below", "y"), 3);
        assert_eq!(lv(&n), [0, 1, 1, 1, 0, 0]);
        assert_eq!(add(&mut n, Some(0), "above", "z"), 0);
        assert_eq!(lv(&n), [0, 1, 2, 2, 2, 0, 0]);
        assert!(remove(&mut n, 1));
        assert_eq!(lv(&n), [0, 1, 1, 1, 0, 0]);
        assert!(!promote_node(&mut n, 0));
        assert!(!demote_node(&mut n, 0), "nothing above the first node");
        assert!(!demote_node(&mut n, 2) || lv(&n)[2] == 2);
        let mut m = mk(&[0, 0, 1]);
        assert!(demote_node(&mut m, 1));
        assert_eq!(lv(&m), [0, 1, 2], "sub-points move with their node");
        assert!(promote_node(&mut m, 1));
        assert_eq!(lv(&m), [0, 0, 1]);
        let mut bad = mk(&[2, 4, 0]);
        normalize(&mut bad);
        assert_eq!(lv(&bad), [0, 1, 0]);
        assert_eq!(lv(&nodes_from_lines(["A", "\tB", "\t\tC", "", "D"])), [0, 1, 2, 0]);
    }

    #[test]
    fn layouts_map_nodes_to_shapes() {
        let area = Xfrm::new(0.0, 0.0, 800.0, 400.0);
        let d = Diagram { kind: "blockList".into(), nodes: mk(&[0, 1, 1, 0]), ..Default::default() };
        let v = layout(&d, area);
        assert_eq!(v.len(), 2);
        let t = v[0].text.as_ref().map(|b| b.paragraphs.len());
        assert_eq!(t, Some(3), "sub-points are bullets in their parent's shape");
        let h = Diagram { kind: "hierarchy".into(), nodes: mk(&[0, 1, 2, 1]), ..Default::default() };
        let v = layout(&h, area);
        assert_eq!(v.len(), 4 + 3, "a box per node and a line per parent link");
        for sh in &v {
            let x = sh.xfrm.unwrap_or_default();
            assert!(x.x >= -0.01 && x.x + x.w <= 800.01 && x.y >= -0.01 && x.y + x.h <= 400.01, "{x:?}");
        }
        assert!(layout(&Diagram { kind: "cycle".into(), ..Default::default() }, area).is_empty());
        // Vertical Bullet List: a bar per top node, its sub-points in a box below.
        let v = layout_items(&Diagram { kind: "list".into(), nodes: mk(&[0, 1, 1, 0]), ..Default::default() }, area);
        let maps: Vec<Vec<usize>> = v.into_iter().map(|(_, m)| m).collect();
        assert_eq!(maps, [vec![0], vec![1, 2], vec![3]]);
    }

    #[test]
    fn every_layout_shows_every_node_inside_its_area() {
        let area = Xfrm::new(50.0, 40.0, 800.0, 400.0);
        for &(kind, _) in LAYOUTS {
            for style in std::iter::once("").chain(STYLES.iter().map(|(k, _)| *k)) {
                let d = Diagram {
                    kind: kind.into(),
                    nodes: mk(&[0, 1, 0, 0, 1, 0]),
                    style: style.into(),
                    colors: "accent2".into(),
                    ..Default::default()
                };
                let items = layout_items(&d, area);
                let mut shown: Vec<usize> = items.iter().flat_map(|(_, m)| m.clone()).collect();
                shown.sort_unstable();
                // Layouts drawing a fixed number of items leave the rest undrawn (Gear draws three
                // gears, as PowerPoint does).
                let groups_end = [2, 3, 5, 6];
                let want: Vec<usize> = (0..groups_end[capacity(kind).min(4) - 1]).collect();
                assert_eq!(shown, want, "{kind}");
                for (sh, _) in &items {
                    let x = sh.xfrm.unwrap_or_default();
                    let (cx, cy) = (x.x + x.w / 2.0, x.y + x.h / 2.0);
                    assert!(x.w.is_finite() && x.h.is_finite() && x.w >= 0.0 && x.h >= 0.0, "{kind} {x:?}");
                    assert!((49.0..=851.0).contains(&cx) && (39.0..=441.0).contains(&cy), "{kind} {x:?}");
                }
            }
        }
    }

    #[test]
    fn the_gallery_has_over_a_hundred_and_twenty_layouts_in_categories() {
        assert!(LAYOUTS.len() >= 120, "{} layouts", LAYOUTS.len());
        let mut seen = std::collections::HashSet::new();
        for &(kind, label) in LAYOUTS {
            assert!(seen.insert(kind), "{kind} listed once");
            assert!(!label.is_empty() && !label.contains("SmartArt"), "{kind}: {label}");
            assert!(CATEGORIES.iter().any(|(c, _)| *c == category(kind)), "{kind} has a gallery category");
            assert!(!keywords(kind).is_empty(), "{kind} has search words");
            assert!(matches(kind, label), "{kind} is found by its name");
        }
        assert_eq!(LAYOUTS.iter().filter(|(k, _)| is_classic(k)).count(), 45, "PowerPoint's layouts keep their built-in ids");
        for (cat, _) in CATEGORIES {
            let k = LAYOUTS.iter().filter(|(kind, _)| category(kind) == cat).count();
            assert!(k >= 4, "{cat}: {k} layouts");
        }
        let found = |q: &str| LAYOUTS.iter().filter(|(k, _)| matches(k, q)).map(|(k, _)| *k).collect::<Vec<_>>();
        assert!(found("venn").contains(&"venn3") && found("venn").contains(&"venn"));
        assert!(found("randomisation").contains(&"parallelStudy"));
        assert!(found("clinical").contains(&"patientJourney"), "a category heading finds its layouts");
        assert!(found("gantt").contains(&"ganttPhases"));
        assert!(found("zzzz").is_empty());
        for kind in ["swot", "prosCons", "studyTimeline", "participantFlow", "bigNumbers"] {
            assert!(sample(kind).iter().any(|(_, t)| *t != "Text"), "{kind} starts with telling words");
        }
    }

    #[test]
    fn every_new_layout_draws_its_items_inside_its_area_for_many_items_and_one() {
        let area = Xfrm::new(20.0, 30.0, 640.0, 360.0);
        for &(kind, _) in LAYOUTS.iter().filter(|(k, _)| !is_classic(k)) {
            for levels in [&[0u8, 1, 1, 0, 1, 0, 0, 1, 0, 0, 0][..], &[0][..], &[0, 1, 2, 1, 0, 1][..]] {
                for colors in ["", "accent3Grad", "range45"] {
                    let d = Diagram { kind: kind.into(), nodes: mk(levels), colors: colors.into(), style: "subtle".into(), ..Default::default() };
                    let items = layout_items(&d, area);
                    let gs = nodes::groups(&d);
                    let want: Vec<usize> = gs.iter().take(capacity(kind)).flatten().copied().collect();
                    let mut shown: Vec<usize> = items.iter().flat_map(|(_, m)| m.clone()).collect();
                    shown.sort_unstable();
                    assert_eq!(shown, want, "{kind} {levels:?}");
                    for (sh, _) in &items {
                        let x = sh.xfrm.unwrap_or_default();
                        assert!(x.w.is_finite() && x.h.is_finite() && x.w >= 0.0 && x.h >= 0.0, "{kind} {x:?}");
                        let (cx, cy) = (x.x + x.w / 2.0, x.y + x.h / 2.0);
                        assert!((19.0..=661.0).contains(&cx) && (29.0..=391.0).contains(&cy), "{kind} {levels:?} {x:?}");
                    }
                    // The same outline gives the same shapes whatever the size: typed text maps back.
                    assert_eq!(layout_items(&d, Xfrm::new(0.0, 0.0, 100.0, 100.0)).len(), items.len(), "{kind}");
                }
            }
        }
    }

    #[test]
    fn new_layouts_insert_with_their_sample_save_and_reopen() -> Result<()> {
        let mut s = Session::with_new();
        for &(kind, _) in LAYOUTS.iter().filter(|(k, _)| !is_classic(k)) {
            s.execute("slide.new", &json!({"layout": "blank"}))?;
            let id = s.execute("insert.smartArt", &json!({"kind": kind}))?["id"].clone();
            let got = s.execute("smartArt.nodes", &json!({"id": id}))?;
            assert_eq!(got["kind"], kind);
            assert_eq!(got["nodes"].as_array().map(Vec::len), Some(sample(kind).len()), "{kind}");
        }
        let bytes = turappt_pptx::export(&s.doc()?.doc).map_err(|e| EngineError::Other(e.to_string()))?;
        let back = turappt_pptx::import(&bytes).map_err(|e| EngineError::Other(e.to_string()))?;
        let kinds: Vec<String> =
            back.slides.iter().flat_map(|sl| sl.shapes.iter()).filter_map(|sh| sh.diagram.as_ref().map(|d| d.kind.clone())).collect();
        let want: Vec<String> = LAYOUTS.iter().filter(|(k, _)| !is_classic(k)).map(|(k, _)| k.to_string()).collect();
        assert_eq!(kinds, want, "every layout comes back as itself from .pptx");
        Ok(())
    }

    #[test]
    fn statistics_layouts_follow_the_figures_in_the_text() {
        let area = Xfrm::new(0.0, 0.0, 600.0, 300.0);
        let bar = |text: &str| {
            let d = Diagram { kind: "progressBars".into(), nodes: nodes_from_lines([text]), ..Default::default() };
            let items = layout_items(&d, area);
            items
                .iter()
                .filter(|(s, m)| m.is_empty() && s.geom.preset_name() == Some("roundRect"))
                .map(|(s, _)| s.xfrm.unwrap_or_default().w)
                .collect::<Vec<_>>()
        };
        let (a, b) = (bar("Adherence 25%"), bar("Adherence 75%"));
        assert_eq!(a.len(), 2);
        assert!((a[1] / a[0] - 0.25).abs() < 0.01 && (b[1] / b[0] - 0.75).abs() < 0.01, "{a:?} {b:?}");
        let people = |text: &str| {
            let d = Diagram { kind: "peopleChart".into(), nodes: nodes_from_lines([text]), ..Default::default() };
            layout_items(&d, area)
                .iter()
                .filter(|(s, _)| matches!(s.geom, Geom::Custom { .. }))
                .filter(|(s, _)| s.fill == Some(Fill::solid(ColorRef::scheme(SchemeSlot::Accent1))))
                .count()
        };
        assert_eq!(people("Responders 70%"), 7);
        assert_eq!(people("Responders 10%"), 1);
    }

    #[test]
    fn long_words_shrink_to_fit_their_shape() {
        let d = Diagram { kind: "pyramid".into(), nodes: nodes_from_lines(["Internationalisation", "Build", "Test"]), ..Default::default() };
        let items = layout_items(&d, Xfrm::new(0.0, 0.0, 600.0, 300.0));
        let size = |k: usize| items[k].0.text.as_ref().and_then(|b| b.paragraphs[0].runs[0].props.size).unwrap_or(0.0);
        assert!(size(0) < 20.0 && size(0) >= 20.0 * MIN_SCALE - 0.5, "the tip's long word shrinks: {}", size(0));
        assert!((size(1) - 20.0).abs() < 1e-9, "short words keep their size");
    }

    #[test]
    fn colour_variants_pick_accents() {
        let d = |c: &str| Diagram { colors: c.into(), ..Default::default() };
        assert_eq!(
            (accent(&d("range45"), 0), accent(&d("range45"), 1), accent(&d("range45"), 2)),
            (SchemeSlot::Accent4, SchemeSlot::Accent5, SchemeSlot::Accent4)
        );
        assert_eq!(accent(&d("accent3Grad"), 4), SchemeSlot::Accent3);
        assert!(shade(&d("accent3Grad"), 1).is_some() && shade(&d("accent3"), 1).is_none());
    }

    #[test]
    fn assistants_sit_beside_their_parent() {
        let mut v = mk(&[0, 1, 1]);
        let a = add(&mut v, Some(0), "assistant", "Aide");
        assert_eq!((a, v[1].level, v[1].assistant), (1, 1, true));
        let d = Diagram { kind: "orgChart".into(), nodes: v, ..Default::default() };
        let items = layout_items(&d, Xfrm::new(0.0, 0.0, 600.0, 400.0));
        let boxed = |k: usize| items.iter().find(|(_, m)| m == &vec![k]).and_then(|(s, _)| s.xfrm).unwrap_or_default();
        let (ceo, aide, kid) = (boxed(0), boxed(1), boxed(2));
        assert!(aide.y > ceo.y && aide.y < kid.y, "the assistant's row is between its parent and the children");
        assert!(aide.x > ceo.x, "beside the parent's trunk");
    }
}
