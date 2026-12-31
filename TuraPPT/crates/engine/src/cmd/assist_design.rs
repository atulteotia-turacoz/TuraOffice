//! AI-assisted slide design with the assistant of `assist.rs`: generate slides from a prompt or
//! an outline, design ideas for the current slide, and rewriting a bulleted text box as a
//! diagram. The request is an `ask` with an instruction built here (our diagram layouts and icon
//! names are listed in it, read from their registries when the request is made); the model answers
//! in JSON, which is checked here (unknown layouts, diagram kinds and icons are mapped to ours or
//! dropped, lengths are capped) and built with our own commands (`slide.new`, `insert.smartArt`,
//! `insert.icon`, `smartArt.fromText`…), each apply command one undo step. Nothing is sent before
//! the person agreed to the server's data notice, as for every request of the assistant.

use serde_json::{Value, json};
use turappt_geom::Xfrm;

use super::smartart::{COLORS, LAYOUTS, STYLES, category, is_kind};
use super::{CommandSpec, always, bad, cmd, current_shapes, has_doc, has_slide, str_param, targets, usize_param, xfrm_of};
use crate::{Result, Session};

/// At most this many slides are built from one answer.
pub const MAX_SLIDES: usize = 30;
/// At most this many bullets (or diagram items) on one slide.
pub const MAX_BULLETS: usize = 12;
/// At most this many icons on one slide.
pub const MAX_ICONS: usize = 6;
/// At most this many ideas are offered.
pub const MAX_IDEAS: usize = 6;
/// Ideas offered at least, when the slide has text a diagram can show.
pub const MIN_IDEAS: usize = 3;
const MAX_TITLE: usize = 200;
const MAX_LINE: usize = 300;
const MAX_NOTES: usize = 4_000;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            query "assist.designCatalog",
            "AI Design Catalog",
            [],
            None,
            "{} → {diagrams: [{kind, name, group}], icons: [{name, category}], styles, colors} (what the AI design requests offer the model; nothing is sent)",
            always,
            catalog
        ),
        cmd!(
            "assist.buildSlides",
            "Build Slides from AI Answer",
            [],
            None,
            "{text: the answer of assist.run {task: generateSlides}} → {first, slides, dropped: [what was unknown and left out], mapped: [{from, to}]} (slides after the current one: title, section, content, diagram; speaker notes; icons from our sets beside the text; one undo step)",
            has_doc,
            build_slides
        ),
        cmd!(
            query "assist.designIdeas",
            "AI Design Ideas",
            [],
            None,
            "{text: the answer of assist.run {task: designIdeas}, slide?} → {ideas: [{label, diagram?, style?, colors?, icons?, layout?, offline?}], dropped} (3 to 6 checked ideas for the slide; ideas computed here fill up a short answer; nothing is changed)",
            has_slide,
            design_ideas
        ),
        cmd!(
            "assist.applyDesignIdea",
            "Apply AI Design Idea",
            [],
            None,
            "{idea: one of assist.designIdeas' ideas} → {id?, icons} (turns the slide's bulleted text into the idea's diagram with its style and colours, or puts its icons beside the text, or changes the slide's layout; one undo step)",
            has_slide,
            apply_idea
        ),
        cmd!(
            "assist.rewriteDiagram",
            "Rewrite as Diagram",
            [],
            None,
            "{text: the answer of assist.run {task: rewriteDiagram}, id?: the text box (default the selected one)} → {id, kind} (the text box becomes the diagram the answer chose, with its items; one undo step)",
            has_slide,
            rewrite_diagram
        ),
    ]
}

// ------------------------------------------------------------------------------------- prompts

/// The diagram layouts, one per line: `id: name (group)`.
fn diagram_list() -> String {
    LAYOUTS.iter().map(|(id, name)| format!("{id}: {name} ({})", category(id))).collect::<Vec<_>>().join("\n")
}

/// The filled icon set's names by category, one category per line.
fn icon_list() -> String {
    let mut by_cat: Vec<(&'static str, Vec<&'static str>)> = Vec::new();
    for i in crate::icon_set::search("") {
        let label = i.category.label();
        match by_cat.iter_mut().find(|(c, _)| *c == label) {
            Some((_, names)) => names.push(i.name),
            None => by_cat.push((label, vec![i.name])),
        }
    }
    by_cat.iter().map(|(c, names)| format!("{c}: {}", names.join(", "))).collect::<Vec<_>>().join("\n")
}

fn ids(list: &[(&str, &str)]) -> String {
    list.iter().map(|(id, _)| *id).collect::<Vec<_>>().join(", ")
}

const JSON_ONLY: &str = "Reply with one JSON object only: no other text, no markdown code fences.";
const FACTS: &str = "Keep every fact, number and name from the request and the document text exactly; do not invent data, results or \
references (write [placeholder] where something is missing).";

/// What `generateSlides` asks for.
pub fn generate_instruction() -> String {
    format!(
        "Plan presentation slides for the request below; when document text is given it is an outline or source text to build them \
from. {JSON_ONLY} Its shape:\n\
{{\"slides\": [{{\"layout\": \"title|section|content|diagram\", \"title\": \"…\", \"subtitle\": \"…\", \"bullets\": [\"point\", \"  sub-point\"], \
\"notes\": \"speaker notes\", \"diagram\": {{\"kind\": \"<diagram id>\", \"items\": [\"item\", \"  sub-item\"]}}, \"icons\": [\"<icon name>\"]}}]}}\n\
Rules: 3 to 12 slides unless the request asks for another number (at most {MAX_SLIDES}); the first slide is a title slide with a subtitle; \
at most 6 short bullets a slide, two leading spaces per sub-level; give a diagram (layout \"diagram\") only when the content is a \
process, timeline, cycle, hierarchy, comparison, matrix or similar, with 3 to 8 short items; 0 to 3 icons a content slide, only names \
from the icon list; diagram kinds only from the diagram list; short speaker notes for every slide. {FACTS}\n\n\
Diagram kinds (id: name (group)):\n{}\n\nIcon names by category:\n{}",
        diagram_list(),
        icon_list()
    )
}

/// What `designIdeas` asks for.
pub fn ideas_instruction() -> String {
    format!(
        "Suggest {MIN_IDEAS} to {MAX_IDEAS} different designs for the slide whose text is the document text, using our diagram layouts, \
styles, colours and icons. {JSON_ONLY} Its shape:\n\
{{\"ideas\": [{{\"label\": \"a short description\", \"diagram\": \"<diagram id or empty>\", \"style\": \"<style id or empty>\", \
\"colors\": \"<colour id or empty>\", \"icons\": [\"<icon name>\"]}}]}}\n\
An idea either turns the slide's bulleted text into a diagram (diagram, with an optional style and colours), or keeps the text and \
puts icons beside it (icons: one per main point, at most {MAX_ICONS}, and no diagram). Choose diagrams that fit the content's \
structure; vary the ideas.\n\nDiagram kinds (id: name (group)):\n{}\n\nStyles: {}\nColours: {}\n\nIcon names by category:\n{}",
        diagram_list(),
        ids(&STYLES),
        ids(&COLORS),
        icon_list()
    )
}

/// What `rewriteDiagram` asks for.
pub fn diagram_instruction() -> String {
    format!(
        "Turn the bulleted text in the document text into a diagram: choose the diagram kind from the list that fits its structure best \
and give its items. {JSON_ONLY} Its shape:\n{{\"kind\": \"<diagram id>\", \"items\": [\"item\", \"  sub-item\"]}}\n\
Use 2 to 10 top-level items with two leading spaces per sub-level; keep the wording, shortening long items to about 12 words. {FACTS}\n\n\
Diagram kinds (id: name (group)):\n{}",
        diagram_list()
    )
}

fn catalog(_: &mut Session, _: &Value) -> Result<Value> {
    let diagrams: Vec<Value> = LAYOUTS.iter().map(|(id, name)| json!({"kind": id, "name": name, "group": category(id)})).collect();
    let icons: Vec<Value> = crate::icon_set::search("").map(|i| json!({"name": i.name, "category": i.category.label()})).collect();
    Ok(json!({"diagrams": diagrams, "icons": icons, "styles": ids(&STYLES), "colors": ids(&COLORS)}))
}

// ------------------------------------------------------------------------------------- checking

/// The JSON object in a reply: the reply itself, or the part between its first `{` and last `}`
/// (a model may add a code fence or a sentence around it).
pub fn json_in(reply: &str) -> Option<Value> {
    let t = reply.trim();
    if let Ok(v @ Value::Object(_)) = serde_json::from_str::<Value>(t) {
        return Some(v);
    }
    let (a, b) = (t.find('{')?, t.rfind('}')?);
    match serde_json::from_str::<Value>(t.get(a..=b)?) {
        Ok(v @ Value::Object(_)) => Some(v),
        _ => None,
    }
}

/// `s` trimmed, on one line, at most `max` characters.
fn clean(s: &str, max: usize) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max { one } else { format!("{}…", one.chars().take(max.saturating_sub(1)).collect::<String>().trim_end()) }
}

/// Lines with leading tabs for the level, from `["point", "  sub-point"]` or
/// `[{text, level}]`; empty items dropped, at most [`MAX_BULLETS`].
fn lines(v: Option<&Value>) -> Vec<String> {
    let Some(items) = v.and_then(Value::as_array) else { return vec![] };
    items
        .iter()
        .filter_map(|it| {
            let (text, level) = match it {
                Value::String(s) => {
                    let lead = s.chars().take_while(|c| *c == ' ' || *c == '\t').fold(0usize, |n, c| n + if c == '\t' { 2 } else { 1 });
                    let body = s.trim_start().trim_start_matches(['-', '*', '•']).trim_start();
                    (body.to_string(), lead / 2)
                }
                Value::Object(o) => (
                    o.get("text").and_then(Value::as_str).unwrap_or_default().to_string(),
                    o.get("level").and_then(Value::as_u64).map_or(0, |l| usize::try_from(l).unwrap_or(0)),
                ),
                _ => return None,
            };
            let text = clean(&text, MAX_LINE);
            (!text.is_empty()).then(|| format!("{}{text}", "\t".repeat(level.min(4))))
        })
        .take(MAX_BULLETS)
        .collect()
}

/// What was left out of an answer and what was changed into one of ours.
#[derive(Default)]
struct Report {
    dropped: Vec<String>,
    mapped: Vec<Value>,
}

impl Report {
    fn map(&mut self, from: &str, to: &str) {
        if !from.eq_ignore_ascii_case(to) {
            self.mapped.push(json!({"from": from, "to": to}));
        }
    }
}

/// Our diagram kind for what a model wrote: the id itself, a layout's name, or a kind its words
/// point to (`swot` → a matrix, `org chart` → a hierarchy…). `None` when nothing fits.
pub fn diagram_kind(raw: &str) -> Option<&'static str> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some((id, _)) = LAYOUTS.iter().find(|(id, name)| id.eq_ignore_ascii_case(raw) || name.eq_ignore_ascii_case(raw)) {
        return Some(id);
    }
    let lower = raw.to_lowercase();
    // A word's own layout comes first where the catalogue has one; the general kind after it.
    const WORDS: [(&str, &str); 22] = [
        ("timeline", "timeline"),
        ("roadmap", "roadmap"),
        ("roadmap", "timeline"),
        ("milestone", "timeline"),
        ("chevron", "chevron"),
        ("funnel", "funnel"),
        ("gear", "gear"),
        ("venn", "venn"),
        ("target", "target"),
        ("hub", "radial"),
        ("radial", "radial"),
        ("org", "orgChart"),
        ("hierarch", "hierarchy"),
        ("pyramid", "pyramid"),
        ("swot", "swot"),
        ("swot", "matrix"),
        ("quadrant", "matrix"),
        ("matrix", "matrix"),
        ("cycle", "cycle"),
        ("journey", "process"),
        ("process", "process"),
        ("step", "process"),
    ];
    let by_word = WORDS.iter().find(|(w, k)| lower.contains(w) && is_kind(k)).map(|(_, k)| *k);
    let found = by_word.or_else(|| {
        ["flow", "list", "compar"].iter().any(|w| lower.contains(w)).then_some(if lower.contains("flow") { "process" } else { "blockList" })
    });
    found.and_then(|k| LAYOUTS.iter().find(|(id, _)| *id == k).map(|(id, _)| *id))
}

/// An icon of ours for a name a model wrote: `(set, name)`, the filled set first; else the first
/// icon a search for the words finds.
pub fn icon_name(raw: &str) -> Option<(&'static str, &'static str)> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(i) = crate::icon_set::icon(raw).or_else(|| crate::icon_set::icon(&raw.replace(['-', '_'], " "))) {
        return Some(("tura", i.name));
    }
    if let Some(i) = crate::icons::find(raw) {
        return Some(("line", i.name));
    }
    crate::icon_set::search(&raw.replace(['-', '_'], " ")).next().map(|i| ("tura", i.name))
}

/// The icons of an answer that are ours, at most `max`; the rest go in `report`.
fn icons_of(v: Option<&Value>, max: usize, report: &mut Report) -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&str, &str)> = Vec::new();
    // Names, or `{set, name}` as `assist.designIdeas` gives them.
    for raw in v.and_then(Value::as_array).into_iter().flatten().filter_map(|i| i.as_str().or_else(|| i["name"].as_str())) {
        match icon_name(raw) {
            Some(found) if !out.contains(&found) => {
                report.map(raw, found.1);
                out.push(found);
            }
            Some(_) => {}
            None => report.dropped.push(format!("icon {raw}")),
        }
    }
    out.truncate(max);
    out
}

// ------------------------------------------------------------------------------------- building

/// A slide of a generated deck, checked.
struct SlidePlan {
    layout: &'static str,
    title: String,
    subtitle: String,
    bullets: Vec<String>,
    notes: String,
    diagram: Option<(&'static str, Vec<String>)>,
    icons: Vec<(&'static str, &'static str)>,
}

fn plan_slide(v: &Value, report: &mut Report) -> Option<SlidePlan> {
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
    let title = clean(s("title"), MAX_TITLE);
    let subtitle = clean(s("subtitle"), MAX_TITLE);
    let bullets = lines(v.get("bullets"));
    let notes: String = s("notes").trim().chars().take(MAX_NOTES).collect();
    let diagram = v.get("diagram").filter(|d| d.is_object()).and_then(|d| {
        let raw = d.get("kind").and_then(Value::as_str).unwrap_or_default();
        let items = lines(d.get("items"));
        let items = if items.is_empty() { bullets.clone() } else { items };
        match diagram_kind(raw) {
            Some(k) if !items.is_empty() => {
                report.map(raw, k);
                Some((k, items))
            }
            Some(_) => None,
            None => {
                report.dropped.push(format!("diagram {raw}"));
                None
            }
        }
    });
    let layout = match s("layout").to_ascii_lowercase().as_str() {
        "title" | "titleslide" | "title slide" => "title",
        "section" | "sectionheader" | "section header" => "sectionHeader",
        _ if diagram.is_some() => "titleOnly",
        _ => "titleAndContent",
    };
    let icons = if layout == "titleAndContent" { icons_of(v.get("icons"), 3, report) } else { vec![] };
    if title.is_empty() && subtitle.is_empty() && bullets.is_empty() && diagram.is_none() {
        return None;
    }
    Some(SlidePlan { layout, title, subtitle, bullets, notes, diagram, icons })
}

/// The slide's main text shape: a non-title placeholder or text box with text, the largest.
fn body_shape(s: &Session, slide: usize) -> Option<(u64, Xfrm)> {
    let st = s.active()?;
    let doc = &st.doc;
    let sl = doc.slides.get(slide)?;
    let mut sel = st.selection.clone();
    sel.slide = slide;
    sl.shapes
        .iter()
        .filter(|sh| !sh.hidden && !sh.locked && !sh.ph_type().is_some_and(|k| k.is_title()) && sh.diagram.is_none())
        .filter(|sh| matches!(sh.kind, turappt_model::ShapeKind::Shape))
        .filter(|sh| sh.text.as_ref().is_some_and(|t| !t.text().trim().is_empty()))
        .map(|sh| (u64::from(sh.id.0), xfrm_of(doc, &sel, sh)))
        .max_by(|a, b| (a.1.w * a.1.h).total_cmp(&(b.1.w * b.1.h)))
}

/// Narrows the text shape `body` and puts `icons` in a column on its right, one under another.
fn icons_beside(s: &mut Session, body: Option<(u64, Xfrm)>, icons: &[(&str, &str)]) -> Result<Vec<Value>> {
    if icons.is_empty() {
        return Ok(vec![]);
    }
    let size = s.doc()?.doc.slide_size;
    let r = match body {
        Some((id, r)) => {
            s.execute("shape.setBounds", &json!({"ids": [id], "x": r.x, "y": r.y, "w": r.w * 0.78, "h": r.h}))?;
            r
        }
        None => Xfrm::new(size.width * 0.1, size.height * 0.28, size.width * 0.8, size.height * 0.6),
    };
    let n = icons.len() as f64;
    let side = (r.w * 0.16).min(r.h / n * 0.8).clamp(18.0, 72.0);
    let gap = ((r.h - side * n) / n).max(0.0);
    let x = r.x + r.w * 0.82 + (r.w * 0.18 - side) / 2.0;
    let mut out = Vec::new();
    for (k, (set, name)) in icons.iter().enumerate() {
        let y = r.y + gap / 2.0 + (side + gap) * k as f64;
        let v = s.execute("insert.icon", &json!({"name": name, "set": set, "rect": [x, y, side, side]}))?;
        out.push(v["id"].clone());
    }
    Ok(out)
}

fn build_one(s: &mut Session, plan: &SlidePlan) -> Result<u64> {
    let mut p = json!({"layout": plan.layout, "title": plan.title});
    match plan.layout {
        "title" | "sectionHeader" => p["body"] = json!(plan.subtitle),
        "titleAndContent" => p["body"] = json!(plan.bullets.join("\n")),
        _ => {}
    }
    let index = s.execute("slide.new", &p)?["index"].as_u64().unwrap_or(0);
    if let Some((kind, items)) = &plan.diagram {
        s.execute("insert.smartArt", &json!({"kind": kind, "items": items}))?;
    }
    if !plan.icons.is_empty() {
        let body = body_shape(s, usize::try_from(index).unwrap_or(0));
        icons_beside(s, body, &plan.icons)?;
    }
    if !plan.notes.is_empty() {
        s.execute("slide.notes", &json!({"index": index, "text": plan.notes}))?;
    }
    Ok(index)
}

fn text_param<'a>(p: &'a Value, cmd: &str) -> Result<&'a str> {
    str_param(p, "text").filter(|t| !t.trim().is_empty()).ok_or_else(|| bad(cmd, "missing `text`"))
}

fn build_slides(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "assist.buildSlides";
    let v = json_in(text_param(p, CMD)?).ok_or_else(|| bad(CMD, "the answer isn't the slide plan asked for (no JSON in it)"))?;
    let mut report = Report::default();
    let plans: Vec<SlidePlan> =
        v.get("slides").and_then(Value::as_array).into_iter().flatten().take(MAX_SLIDES).filter_map(|sl| plan_slide(sl, &mut report)).collect();
    if plans.is_empty() {
        return Err(bad(CMD, "the answer has no slides"));
    }
    let mut first = None;
    for plan in &plans {
        let i = build_one(s, plan)?;
        first.get_or_insert(i);
    }
    let first = first.unwrap_or(0);
    s.execute("slide.go", &json!({"index": first}))?;
    Ok(json!({"first": first, "slides": plans.len(), "dropped": report.dropped, "mapped": report.mapped}))
}

// ------------------------------------------------------------------------------------- ideas

/// One idea, checked: the JSON `assist.applyDesignIdea` takes.
fn check_idea(v: &Value, report: &mut Report) -> Option<Value> {
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::trim).unwrap_or_default();
    let mut out = json!({"label": clean(s("label"), 120)});
    let raw = s("diagram");
    if let Some(kind) = diagram_kind(raw) {
        report.map(raw, kind);
        out["diagram"] = json!(kind);
        if let Some((id, _)) = STYLES.iter().find(|(id, _)| id.eq_ignore_ascii_case(s("style"))) {
            out["style"] = json!(id);
        }
        if let Some((id, _)) = COLORS.iter().find(|(id, _)| id.eq_ignore_ascii_case(s("colors"))) {
            out["colors"] = json!(id);
        }
    } else {
        if !raw.is_empty() {
            report.dropped.push(format!("diagram {raw}"));
        }
        let icons = icons_of(v.get("icons"), MAX_ICONS, report);
        if !icons.is_empty() {
            out["icons"] = json!(icons.iter().map(|(set, name)| json!({"set": set, "name": name})).collect::<Vec<_>>());
        }
    }
    if let Some(l) = v.get("layout").and_then(Value::as_str).filter(|l| !l.trim().is_empty()) {
        out["layout"] = json!(clean(l, 60));
    }
    if out.get("diagram").is_none() && out.get("icons").is_none() && out.get("layout").is_none() {
        return None;
    }
    if out["label"].as_str().is_some_and(str::is_empty) {
        out["label"] = json!(match (out["diagram"].as_str(), out.get("icons")) {
            (Some(k), _) => LAYOUTS.iter().find(|(id, _)| *id == k).map_or(k, |(_, n)| *n).to_string(),
            (None, Some(_)) => "Icons beside the text".to_string(),
            _ => "Another layout".to_string(),
        });
    }
    Some(out)
}

/// Diagrams that suit most bulleted slides, offered when an answer gave fewer than
/// [`MIN_IDEAS`] usable ideas.
const FILL_UP: [&str; 5] = ["blockList", "process", "verticalBoxList", "chevron", "hBulletList"];

fn design_ideas(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "assist.designIdeas";
    let v = json_in(text_param(p, CMD)?).ok_or_else(|| bad(CMD, "the answer isn't the design ideas asked for (no JSON in it)"))?;
    let mut report = Report::default();
    let mut ideas: Vec<Value> = Vec::new();
    for raw in v.get("ideas").and_then(Value::as_array).into_iter().flatten() {
        if let Some(idea) = check_idea(raw, &mut report)
            && !ideas.iter().any(|i| i["diagram"] == idea["diagram"] && i["icons"] == idea["icons"] && i["layout"] == idea["layout"])
        {
            ideas.push(idea);
        }
    }
    ideas.truncate(MAX_IDEAS);
    let slide = usize_param(p, "slide").unwrap_or(s.doc()?.selection.slide);
    if ideas.len() < MIN_IDEAS && body_shape(s, slide).is_some() {
        for k in FILL_UP.iter().filter(|k| is_kind(k)) {
            if ideas.len() >= MIN_IDEAS {
                break;
            }
            if !ideas.iter().any(|i| i["diagram"] == json!(k)) {
                let name = LAYOUTS.iter().find(|(id, _)| id == k).map_or(*k, |(_, n)| *n);
                ideas.push(json!({"label": name, "diagram": k, "offline": true}));
            }
        }
    }
    if ideas.is_empty() {
        return Err(bad(CMD, "the answer has no ideas that fit this slide"));
    }
    Ok(json!({"ideas": ideas, "dropped": report.dropped}))
}

fn apply_idea(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "assist.applyDesignIdea";
    let given = p.get("idea").filter(|v| v.is_object()).ok_or_else(|| bad(CMD, "missing `idea`"))?;
    let mut report = Report::default();
    // Checked again: the idea may come from outside (the MCP, a script).
    let idea = check_idea(given, &mut report).ok_or_else(|| bad(CMD, "the idea has no diagram, icons or layout of ours"))?;
    let slide = s.doc()?.selection.slide;
    if let Some(layout) = idea["layout"].as_str() {
        s.execute("slide.layout", &json!({"layout": layout, "index": slide}))?;
    }
    let body = body_shape(s, slide);
    if let Some(kind) = idea["diagram"].as_str() {
        let (id, _) = body.ok_or_else(|| bad(CMD, "the slide has no text to show as a diagram"))?;
        let gid = s.execute("smartArt.fromText", &json!({"id": id, "kind": kind}))?["id"].clone();
        if let Some(style) = idea["style"].as_str() {
            s.execute("smartArt.style", &json!({"id": gid, "style": style}))?;
        }
        if let Some(colors) = idea["colors"].as_str() {
            s.execute("smartArt.colors", &json!({"id": gid, "colors": colors}))?;
        }
        return Ok(json!({"id": gid, "icons": []}));
    }
    let icons: Vec<(&str, &str)> = idea["icons"].as_array().into_iter().flatten().filter_map(|i| i["name"].as_str()).filter_map(icon_name).collect();
    let ids = icons_beside(s, body, &icons)?;
    Ok(json!({"icons": ids}))
}

// ------------------------------------------------------------------------------------- rewrite

/// Whether a text shape is selected (or named) for Rewrite as Diagram.
pub fn has_text_shape(s: &Session) -> std::result::Result<(), String> {
    has_doc(s)?;
    let st = s.active().ok_or("no presentation open")?;
    let shapes = current_shapes(&st.doc, &st.selection).ok_or("no slide")?;
    if st
        .selection
        .shapes
        .iter()
        .any(|id| shapes.iter().any(|sh| sh.id == *id && sh.diagram.is_none() && sh.text.as_ref().is_some_and(|t| !t.text().trim().is_empty())))
    {
        Ok(())
    } else {
        Err("select a text box with bullets".into())
    }
}

fn rewrite_diagram(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "assist.rewriteDiagram";
    let v = json_in(text_param(p, CMD)?).ok_or_else(|| bad(CMD, "the answer isn't the diagram asked for (no JSON in it)"))?;
    let id = *targets(s, p)?.first().ok_or_else(|| bad(CMD, "select a text box"))?;
    let raw = v.get("kind").and_then(Value::as_str).unwrap_or_default();
    let kind = diagram_kind(raw).unwrap_or("list");
    let items = lines(v.get("items"));
    if !items.is_empty() {
        s.execute("text.set", &json!({"id": id.0, "text": items.join("\n")}))?;
    }
    let gid = s.execute("smartArt.fromText", &json!({"id": id.0, "kind": kind}))?["id"].clone();
    Ok(json!({"id": gid, "kind": kind}))
}

#[cfg(test)]
#[path = "assist_design_tests.rs"]
mod tests;
