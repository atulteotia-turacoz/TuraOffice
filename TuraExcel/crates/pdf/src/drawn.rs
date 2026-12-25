//! Currency signs neither WinAnsiEncoding nor the CJK CID font can show, drawn in code as a Type3
//! font: one resource per standard face, so weight and slant follow the text around them. The
//! outlines are strokes laid out here; no font data is copied from anywhere.
//!
//! The standard fonts have no glyph for the Indian rupee sign (U+20B9) or the Turkish lira sign
//! (U+20BA) and Adobe-GB1 has none either, so a reader would show nothing or a substitute.
use std::fmt::Write as _;

use crate::{Error, Font, arabic, n};

/// Characters drawn here, in code order (code 1 is the first).
const CHARS: [char; 2] = ['\u{20B9}', '\u{20BA}'];

/// The code of `c` in the drawn font, when it is drawn here.
pub(crate) fn code(c: char) -> Option<u8> {
    CHARS.iter().position(|&d| d == c).and_then(|i| u8::try_from(i + 1).ok())
}

/// A PDF hex string `< … >` of `text` in the drawn font's encoding.
pub(crate) fn pdf_string(text: &str) -> String {
    let mut s = String::with_capacity(text.len() * 2 + 2);
    s.push('<');
    for c in text.chars() {
        let _ = write!(s, "{:02X}", code(c).unwrap_or(1));
    }
    s.push('>');
    s
}

type Stroke = (Vec<[f32; 2]>, f32);

/// Points along a cubic Bézier curve, without its first.
fn curve(p: [[f32; 2]; 4]) -> impl Iterator<Item = [f32; 2]> {
    (1..=12).map(move |i| {
        let u = i as f32 / 12.0;
        let v = 1.0 - u;
        let k = [v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u];
        [0, 1].map(|axis| p.iter().zip(k).map(|(q, k)| q[axis] * k).sum())
    })
}

/// The strokes of `c`, `t` units heavy, in a box 556 units wide (a Helvetica digit), y up.
fn strokes(c: char, t: f32) -> Vec<Stroke> {
    let half = t / 2.0;
    let thin = t * 0.85;
    if c == '\u{20B9}' {
        // Two bars across the top. The bowl leaves the first, bulges through the second and
        // returns to the left, where the leg starts down to the right.
        // The bars stay light enough in bold for a gap between them.
        let thin = thin.min(88.0);
        let (top, second) = (718.0 - thin / 2.0, 505.0);
        let (turn, edge) = (190.0, 404.0);
        let mut bowl = vec![[70.0, top], [turn, top]];
        bowl.extend(curve([[turn, top], [330.0, top], [edge, 620.0], [edge, second]]));
        bowl.extend(curve([[edge, second], [edge, 410.0], [320.0, 350.0], [turn, 350.0]]));
        bowl.push([70.0, 350.0]);
        let bar = |y: f32| (vec![[70.0, y], [490.0, y]], thin);
        return vec![(bowl, thin), bar(top), bar(second), (vec![[140.0, 366.0], [420.0, t * 0.33]], t)];
    }
    let mut stem = vec![[200.0, 718.0], [200.0, half]];
    // The foot sweeps right and curves up to the middle of the right side.
    stem.extend(curve([[200.0, half], [400.0, half], [500.0 - half, 120.0], [500.0 - half, 340.0]]));
    vec![(stem, t), (vec![[70.0, 290.0], [400.0, 420.0]], thin), (vec![[70.0, 450.0], [400.0, 580.0]], thin)]
}

/// A filled outline of `c` for `face`, `width` units wide (1000 units to the em, y up), and its
/// bounds. Strokes are turned into polygons wound the same way, so a nonzero fill joins them; a
/// Type3 `d0` glyph then takes the text's fill colour.
pub(crate) fn outline(c: char, face: Font) -> (String, [f32; 4]) {
    let shear = if arabic::italic(face) { 0.212_556_56 } else { 0.0 };
    // Drawn in a 556-unit box and scaled to the face's digit width.
    let sx = f32::from(face.char_width(c)) / 556.0;
    let mut path = String::new();
    let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for (line, w) in strokes(c, if arabic::bold(face) { 130.0 } else { 84.0 }) {
        for (i, [x, y]) in stroke_outline(&line, w).into_iter().enumerate() {
            let x = x * sx + y * shear;
            bounds = [bounds[0].min(x), bounds[1].min(y), bounds[2].max(x), bounds[3].max(y)];
            let _ = writeln!(path, "{} {} {}", n(x), n(y), if i == 0 { "m" } else { "l" });
        }
        path.push_str("h\n");
    }
    (path, bounds)
}

/// The polygon of a polyline stroked `w` wide with butt ends and mitred joins: the left side
/// forwards, then the right side backwards.
fn stroke_outline(line: &[[f32; 2]], w: f32) -> Vec<[f32; 2]> {
    let normals: Vec<[f32; 2]> = line
        .windows(2)
        .filter_map(|p| {
            let [a, b] = p else { return None };
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len = dx.hypot(dy).max(f32::EPSILON);
            Some([-dy / len, dx / len])
        })
        .collect();
    let half = w / 2.0;
    let offsets = line.iter().enumerate().map(|(i, p)| {
        let before = i.checked_sub(1).and_then(|i| normals.get(i)).or_else(|| normals.get(i)).copied().unwrap_or([0.0, 1.0]);
        let after = normals.get(i).copied().unwrap_or(before);
        let (mx, my) = (before[0] + after[0], before[1] + after[1]);
        let len = mx.hypot(my);
        // A miter is the bisector, lengthened by 1 / cos(half the turn); capped for sharp turns.
        let reach = half / (len / 2.0).max(0.25);
        let [ox, oy] = if len <= f32::EPSILON { before.map(|v| v * half) } else { [mx / len * reach, my / len * reach] };
        ([p[0] + ox, p[1] + oy], [p[0] - ox, p[1] - oy])
    });
    let (mut left, right): (Vec<_>, Vec<_>) = offsets.unzip();
    left.extend(right.into_iter().rev());
    left
}

/// Objects one drawn font takes: the font, its ToUnicode CMap and a procedure per glyph.
pub(crate) const OBJECTS: u32 = 2 + CHARS.len() as u32;

/// Writes the drawn font of `face` as the [`OBJECTS`] objects from `id`.
pub(crate) fn write_font(out: &mut craft_pdf::classic::Writer, id: u32, face: Font) -> Result<(), Error> {
    let cmap_id = id + 1;
    let mut bounds = [0.0_f32; 4];
    let (mut procs, mut names, mut widths, mut mappings) = (String::new(), String::new(), String::new(), String::new());
    let mut bodies = Vec::new();
    for (proc_id, (code, c)) in (id + 2..).zip((1..).zip(CHARS)) {
        let width = n(f32::from(face.char_width(c)));
        let (path, b) = outline(c, face);
        bounds = [bounds[0].min(b[0]), bounds[1].min(b[1]), bounds[2].max(b[2]), bounds[3].max(b[3])];
        let _ = write!(procs, "/g{code} {proc_id} 0 R ");
        let _ = write!(names, "/g{code} ");
        let _ = write!(widths, "{width} ");
        let _ = writeln!(mappings, "<{code:02X}> <{:04X}>", u32::from(c));
        bodies.push((proc_id, format!("{width} 0 d0\n{path}f\n")));
    }
    out.object(
        id,
        &format!(
            "<< /Type /Font /Subtype /Type3 /Name /TuraExcelDrawn /FontBBox [{} {} {} {}] /FontMatrix [0.001 0 0 0.001 0 0] /CharProcs << {procs}>> /Encoding << /Type /Encoding /Differences [1 {names}] >> /FirstChar 1 /LastChar {} /Widths [{widths}] /Resources << >> /ToUnicode {cmap_id} 0 R >>",
            n(bounds[0].floor()),
            n(bounds[1].floor()),
            n(bounds[2].ceil()),
            n(bounds[3].ceil()),
            CHARS.len()
        ),
    )?;
    let cmap = format!(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /TuraExcelDrawnUnicode def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n{} beginbfchar\n{mappings}endbfchar\nendcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n",
        CHARS.len()
    );
    out.stream(cmap_id, "", cmap.as_bytes())?;
    for (proc_id, body) in bodies {
        out.stream(proc_id, "", body.as_bytes())?;
    }
    Ok(())
}
