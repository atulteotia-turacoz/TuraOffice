//! Format Shape ▸ 3-D Format and 3-D Rotation: a shape's `a:scene3d` / `a:sp3d`, kept as XML on
//! the model (`Effects::raw3d`), read into fields, changed, and written back.

use serde_json::Value;

/// Camera presets PowerPoint offers (3-D Rotation ▸ Presets).
pub const CAMERAS: &[&str] = &[
    "orthographicFront",
    "isometricTopUp",
    "isometricTopDown",
    "isometricBottomUp",
    "isometricBottomDown",
    "isometricLeftUp",
    "isometricLeftDown",
    "isometricRightUp",
    "isometricRightDown",
    "obliqueTopLeft",
    "obliqueTopRight",
    "obliqueBottomLeft",
    "obliqueBottomRight",
    "perspectiveFront",
    "perspectiveLeft",
    "perspectiveRight",
    "perspectiveAbove",
    "perspectiveBelow",
    "perspectiveAboveLeftFacing",
    "perspectiveAboveRightFacing",
    "perspectiveContrastingLeftFacing",
    "perspectiveContrastingRightFacing",
    "perspectiveHeroicLeftFacing",
    "perspectiveHeroicRightFacing",
    "perspectiveHeroicExtremeLeftFacing",
    "perspectiveHeroicExtremeRightFacing",
    "perspectiveRelaxed",
    "perspectiveRelaxedModerately",
];

/// Bevel presets (`ST_BevelPresetType`).
pub const BEVELS: &[&str] =
    &["circle", "relaxedInset", "cross", "coolSlant", "angle", "softRound", "convex", "slope", "divot", "riblet", "hardEdge", "artDeco"];

/// Materials (`ST_PresetMaterialType`).
pub const MATERIALS: &[&str] =
    &["warmMatte", "matte", "plastic", "metal", "dkEdge", "softEdge", "flat", "legacyWireframe", "powder", "translucentPowder", "clear", "softmetal"];

/// Light rigs (`ST_LightRigType`) PowerPoint offers.
pub const LIGHTS: &[&str] = &[
    "threePt",
    "balanced",
    "soft",
    "harsh",
    "flood",
    "contrasting",
    "morning",
    "sunrise",
    "sunset",
    "chilly",
    "freezing",
    "flat",
    "twoPt",
    "glow",
    "brightRoom",
];

/// Every camera preset the file format defines (`ST_PresetCameraType`); a file's camera is kept
/// only when it is one of these.
pub const ALL_CAMERAS: &[&str] = &[
    "legacyObliqueTopLeft",
    "legacyObliqueTop",
    "legacyObliqueTopRight",
    "legacyObliqueLeft",
    "legacyObliqueFront",
    "legacyObliqueRight",
    "legacyObliqueBottomLeft",
    "legacyObliqueBottom",
    "legacyObliqueBottomRight",
    "legacyPerspectiveTopLeft",
    "legacyPerspectiveTop",
    "legacyPerspectiveTopRight",
    "legacyPerspectiveLeft",
    "legacyPerspectiveFront",
    "legacyPerspectiveRight",
    "legacyPerspectiveBottomLeft",
    "legacyPerspectiveBottom",
    "legacyPerspectiveBottomRight",
    "orthographicFront",
    "isometricTopUp",
    "isometricTopDown",
    "isometricBottomUp",
    "isometricBottomDown",
    "isometricLeftUp",
    "isometricLeftDown",
    "isometricRightUp",
    "isometricRightDown",
    "isometricOffAxis1Left",
    "isometricOffAxis1Right",
    "isometricOffAxis1Top",
    "isometricOffAxis2Left",
    "isometricOffAxis2Right",
    "isometricOffAxis2Top",
    "isometricOffAxis3Left",
    "isometricOffAxis3Right",
    "isometricOffAxis3Bottom",
    "isometricOffAxis4Left",
    "isometricOffAxis4Right",
    "isometricOffAxis4Bottom",
    "obliqueTopLeft",
    "obliqueTop",
    "obliqueTopRight",
    "obliqueLeft",
    "obliqueRight",
    "obliqueBottomLeft",
    "obliqueBottom",
    "obliqueBottomRight",
    "perspectiveFront",
    "perspectiveLeft",
    "perspectiveRight",
    "perspectiveAbove",
    "perspectiveBelow",
    "perspectiveAboveLeftFacing",
    "perspectiveAboveRightFacing",
    "perspectiveContrastingLeftFacing",
    "perspectiveContrastingRightFacing",
    "perspectiveHeroicLeftFacing",
    "perspectiveHeroicRightFacing",
    "perspectiveHeroicExtremeLeftFacing",
    "perspectiveHeroicExtremeRightFacing",
    "perspectiveRelaxed",
    "perspectiveRelaxedModerately",
];

/// Every light rig the file format defines (`ST_LightRigType`).
pub const ALL_LIGHTS: &[&str] = &[
    "legacyFlat1",
    "legacyFlat2",
    "legacyFlat3",
    "legacyFlat4",
    "legacyNormal1",
    "legacyNormal2",
    "legacyNormal3",
    "legacyNormal4",
    "legacyHarsh1",
    "legacyHarsh2",
    "legacyHarsh3",
    "legacyHarsh4",
    "threePt",
    "balanced",
    "soft",
    "harsh",
    "flood",
    "contrasting",
    "morning",
    "sunrise",
    "sunset",
    "chilly",
    "freezing",
    "flat",
    "twoPt",
    "glow",
    "brightRoom",
];

/// Light rig directions (`ST_LightRigDirection`).
pub const LIGHT_DIRS: &[&str] = &["tl", "t", "tr", "l", "r", "bl", "b", "br"];

/// Every material the file format defines (`ST_PresetMaterialType`).
pub const ALL_MATERIALS: &[&str] = &[
    "legacyMatte",
    "legacyPlastic",
    "legacyMetal",
    "legacyWireframe",
    "matte",
    "plastic",
    "metal",
    "warmMatte",
    "translucentPowder",
    "powder",
    "dkEdge",
    "softEdge",
    "clear",
    "flat",
    "softmetal",
];

/// One bevel: preset, width and height in points.
#[derive(Clone, Debug, PartialEq)]
pub struct Bevel {
    pub preset: String,
    pub w: f64,
    pub h: f64,
}

/// The 3-D settings of a shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape3d {
    pub camera: String,
    /// Camera rotation (X, Y, Z in degrees, as PowerPoint shows them), when set.
    pub rot: Option<(f64, f64, f64)>,
    pub light: String,
    pub light_dir: String,
    pub top: Option<Bevel>,
    pub bottom: Option<Bevel>,
    /// Depth (extrusion), contour width and distance from ground, in points.
    pub depth: f64,
    pub contour: f64,
    pub z: f64,
    pub material: String,
    /// Depth and contour colours: the colour element inside `a:extrusionClr` / `a:contourClr`
    /// (`<a:srgbClr …/>`, `<a:schemeClr …>…</a:schemeClr>`); `None`: Automatic (the shape's fill).
    pub depth_color: Option<String>,
    pub contour_color: Option<String>,
    /// Lighting ▸ Angle: the light rig turned about the view axis (`a:lightRig/a:rot@rev`), degrees.
    pub light_angle: f64,
    /// 3-D Rotation ▸ Perspective: the camera's field of view (`a:camera@fov`) in degrees, when set.
    pub fov: Option<f64>,
}

impl Default for Shape3d {
    fn default() -> Self {
        Shape3d {
            camera: "orthographicFront".into(),
            rot: None,
            light: "threePt".into(),
            light_dir: "t".into(),
            top: None,
            bottom: None,
            depth: 0.0,
            contour: 0.0,
            z: 0.0,
            material: "warmMatte".into(),
            depth_color: None,
            contour_color: None,
            light_angle: 0.0,
            fov: None,
        }
    }
}

const EMU: f64 = 12700.0;
const ANGLE: f64 = 60000.0;
/// Largest length kept, in points (PowerPoint's own limit).
const MAX_PT: f64 = 1584.0;

/// `value` when it is one of `known`, else `default`. Values from a file are written back into
/// XML as they are, so nothing outside these lists may pass.
fn known(value: Option<&str>, known: &[&str], default: &str) -> String {
    value.filter(|v| known.contains(v)).unwrap_or(default).to_string()
}

fn num(e: &turappt_pptx::XmlEl, name: &str) -> Option<f64> {
    e.attr(name).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite())
}

impl Shape3d {
    /// Reads kept 3-D XML (`a:scene3d` and `a:sp3d`); unknown or invalid parts take their defaults.
    pub fn parse(raw: &str) -> Shape3d {
        let mut s = Shape3d::default();
        let Ok(doc) = turappt_pptx::parse_xml(format!("<r>{raw}</r>").as_bytes()) else { return s };
        let root = &doc.root;
        if let Some(cam) = root.path(&["scene3d", "camera"]) {
            s.camera = known(cam.attr("prst"), ALL_CAMERAS, "orthographicFront");
            s.fov = num(cam, "fov").map(|v| (v / ANGLE).clamp(0.0, MAX_FOV));
            if let Some(rot) = cam.child("rot") {
                let d = |n| num(rot, n).unwrap_or(0.0) / ANGLE;
                s.rot = Some((d("lon"), d("lat"), d("rev")));
            }
        }
        if let Some(l) = root.path(&["scene3d", "lightRig"]) {
            s.light = known(l.attr("rig"), ALL_LIGHTS, "threePt");
            s.light_dir = known(l.attr("dir"), LIGHT_DIRS, "t");
            s.light_angle = l.child("rot").and_then(|r| num(r, "rev")).map_or(0.0, |v| (v / ANGLE).rem_euclid(360.0));
        }
        if let Some(sp) = root.child("sp3d") {
            let pt = |n, lo: f64| (num(sp, n).unwrap_or(0.0) / EMU).clamp(lo, MAX_PT);
            s.depth = pt("extrusionH", 0.0);
            s.contour = pt("contourW", 0.0);
            s.z = pt("z", -MAX_PT);
            s.material = known(sp.attr("prstMaterial"), ALL_MATERIALS, "warmMatte");
            for (name, slot) in [("bevelT", &mut s.top), ("bevelB", &mut s.bottom)] {
                if let Some(b) = sp.child(name) {
                    let len = |n| (num(b, n).unwrap_or(76200.0) / EMU).clamp(0.0, MAX_PT);
                    *slot = Some(Bevel { preset: known(b.attr("prst"), BEVELS, "circle"), w: len("w"), h: len("h") });
                }
            }
            // Colours are re-serialized by the XML writer (escaped); only `a:`-prefixed ones,
            // since they are written back inside our own `a:sp3d`.
            let color = |name: &str| {
                let holder = sp.elements().find(|c| c.is(name) && c.prefix() == "a")?;
                holder.elements().find(|c| c.prefix() == "a" && COLOR_ELEMENTS.contains(&c.local())).map(|c| c.to_xml())
            };
            s.depth_color = color("extrusionClr");
            s.contour_color = color("contourClr");
        }
        s
    }

    /// Whether this is a flat shape with no 3-D at all.
    pub fn is_flat(&self) -> bool {
        self.camera == "orthographicFront"
            && self.rot.is_none_or(|(x, y, z)| x == 0.0 && y == 0.0 && z == 0.0)
            && self.top.is_none()
            && self.bottom.is_none()
            && self.depth == 0.0
            && self.contour == 0.0
            && self.z == 0.0
    }

    /// The `a:scene3d` and `a:sp3d` XML, or `None` for a flat shape.
    pub fn to_xml(&self) -> Option<String> {
        if self.is_flat() {
            return None;
        }
        let e = |pt: f64| (pt * EMU).round() as i64;
        let mut x = format!("<a:scene3d><a:camera prst=\"{}\"", self.camera);
        if let Some(fov) = self.fov {
            x += &format!(" fov=\"{}\"", (fov.clamp(0.0, MAX_FOV) * ANGLE).round() as i64);
        }
        match self.rot {
            Some((rx, ry, rz)) => {
                let a = |d: f64| (d.rem_euclid(360.0) * ANGLE).round() as i64 % 21_600_000;
                x += &format!("><a:rot lat=\"{}\" lon=\"{}\" rev=\"{}\"/></a:camera>", a(ry), a(rx), a(rz));
            }
            None => x += "/>",
        }
        x += &format!("<a:lightRig rig=\"{}\" dir=\"{}\"", self.light, self.light_dir);
        if self.light_angle != 0.0 {
            let rev = (self.light_angle.rem_euclid(360.0) * ANGLE).round() as i64 % 21_600_000;
            x += &format!("><a:rot lat=\"0\" lon=\"0\" rev=\"{rev}\"/></a:lightRig>");
        } else {
            x += "/>";
        }
        x += "</a:scene3d><a:sp3d";
        if self.z != 0.0 {
            x += &format!(" z=\"{}\"", e(self.z));
        }
        if self.depth > 0.0 {
            x += &format!(" extrusionH=\"{}\"", e(self.depth));
        }
        if self.contour > 0.0 {
            x += &format!(" contourW=\"{}\"", e(self.contour));
        }
        if self.material != "warmMatte" {
            x += &format!(" prstMaterial=\"{}\"", self.material);
        }
        x += ">";
        for (tag, b) in [("bevelT", &self.top), ("bevelB", &self.bottom)] {
            if let Some(b) = b {
                x += &format!("<a:{tag} w=\"{}\" h=\"{}\" prst=\"{}\"/>", e(b.w), e(b.h), b.preset);
            }
        }
        if let Some(c) = &self.depth_color {
            x += &format!("<a:extrusionClr>{c}</a:extrusionClr>");
        }
        if let Some(c) = &self.contour_color {
            x += &format!("<a:contourClr>{c}</a:contourClr>");
        }
        x += "</a:sp3d>";
        Some(x)
    }

    /// Applies `{camera?, rotX?, rotY?, rotZ?, perspective?, z?, bevelTop?, bevelTopW?, bevelTopH?,
    /// bevelBottom?, bevelBottomW?, bevelBottomH?, depth?, depthColor?, contour?, contourColor?,
    /// material?, lighting?, lightAngle?}`. A colour is as `shape.fill` takes it; `null` is
    /// Automatic.
    pub fn apply(&mut self, p: &Value) {
        let f = |k: &str| p.get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
        let pick = |k: &str, list: &[&str]| p.get(k).and_then(Value::as_str).filter(|v| list.contains(v)).map(str::to_string);
        if let Some(c) = pick("camera", CAMERAS) {
            self.camera = c;
            // A preset sets its own angles and field of view.
            self.rot = None;
            self.fov = None;
        }
        if let Some(v) = f("perspective") {
            self.fov = Some(v.clamp(0.0, MAX_FOV));
        }
        let (rx, ry, rz) = (f("rotX"), f("rotY"), f("rotZ"));
        if rx.is_some() || ry.is_some() || rz.is_some() {
            let (ox, oy, oz) = self.rot.unwrap_or((0.0, 0.0, 0.0));
            let d = |v: Option<f64>, o: f64| v.map_or(o, |v| v.rem_euclid(360.0));
            self.rot = Some((d(rx, ox), d(ry, oy), d(rz, oz)));
        }
        if let Some(v) = f("z") {
            self.z = v.clamp(-1584.0, 1584.0);
        }
        for (key, slot) in [("bevelTop", &mut self.top), ("bevelBottom", &mut self.bottom)] {
            match p.get(key).and_then(Value::as_str) {
                Some("none") => *slot = None,
                Some(b) if BEVELS.contains(&b) => {
                    let old = slot.take().unwrap_or(Bevel { preset: String::new(), w: 6.0, h: 6.0 });
                    *slot = Some(Bevel { preset: b.to_string(), ..old });
                }
                _ => {}
            }
            if let Some(b) = slot.as_mut() {
                if let Some(w) = f(&format!("{key}W")) {
                    b.w = w.clamp(0.0, 1584.0);
                }
                if let Some(h) = f(&format!("{key}H")) {
                    b.h = h.clamp(0.0, 1584.0);
                }
            }
        }
        if let Some(v) = f("depth") {
            self.depth = v.clamp(0.0, 1584.0);
        }
        if let Some(v) = f("contour") {
            self.contour = v.clamp(0.0, 1584.0);
        }
        if let Some(m) = pick("material", MATERIALS) {
            self.material = m;
        }
        if let Some(l) = pick("lighting", LIGHTS) {
            self.light = l;
        }
        if let Some(a) = f("lightAngle") {
            self.light_angle = a.rem_euclid(360.0);
        }
        for (key, slot) in [("depthColor", &mut self.depth_color), ("contourColor", &mut self.contour_color)] {
            match p.get(key) {
                None => {}
                Some(Value::Null) => *slot = None,
                Some(v) => {
                    if let Some(xml) = crate::cmd::color_value(v).as_ref().and_then(color_xml) {
                        *slot = Some(xml);
                    }
                }
            }
        }
    }

    /// Whether the camera is a perspective one (3-D Rotation ▸ Perspective applies to it).
    pub fn perspective(&self) -> bool {
        self.camera.starts_with("perspective") || self.camera.starts_with("legacyPerspective")
    }
}

/// Widest field of view PowerPoint takes (3-D Rotation ▸ Perspective), in degrees.
const MAX_FOV: f64 = 180.0;

/// The colour elements a depth or contour colour may be (`EG_ColorChoice`).
const COLOR_ELEMENTS: &[&str] = &["scrgbClr", "srgbClr", "hslClr", "sysClr", "schemeClr", "prstClr"];

/// `c` as a DrawingML colour element: an RGB or theme colour with its transforms.
pub fn color_xml(c: &turappt_model::ColorRef) -> Option<String> {
    use turappt_model::style::ColorBase;
    let (tag, val) = match &c.base {
        ColorBase::Rgb { rgb } => ("srgbClr", format!("{:02X}{:02X}{:02X}", rgb.r, rgb.g, rgb.b)),
        ColorBase::Scheme { slot } => ("schemeClr", slot.xml_name().to_string()),
        _ => return None,
    };
    let mods: String = c
        .mods
        .iter()
        .map(|m| match m.value() {
            Some(v) => format!("<a:{} val=\"{v}\"/>", m.xml_name()),
            None => format!("<a:{}/>", m.xml_name()),
        })
        .collect();
    Some(if mods.is_empty() { format!("<a:{tag} val=\"{val}\"/>") } else { format!("<a:{tag} val=\"{val}\">{mods}</a:{tag}>") })
}

/// Whether a text body's 3-D XML (`a:bodyPr`'s `a:scene3d`, `a:sp3d`, `a:flatTx`) keeps the text
/// flat: 3-D Rotation ▸ Keep text flat.
pub fn keeps_text_flat(raw: Option<&str>) -> bool {
    raw.is_some_and(|r| r.contains("flatTx"))
}

/// A text body's 3-D XML with Keep text flat on (its own `a:sp3d` replaced by `a:flatTx`) or off.
pub fn with_flat_text(raw: Option<&str>, flat: bool) -> Option<String> {
    let raw = raw.unwrap_or("");
    let cut = ["sp3d", "flatTx"].iter().filter_map(|tag| raw.find(&format!("<a:{tag}"))).min().unwrap_or(raw.len());
    let (scene, rest) = raw.split_at(cut);
    let out = if flat {
        format!("{scene}<a:flatTx/>")
    } else if rest.starts_with("<a:flatTx") {
        scene.to_string()
    } else {
        raw.to_string()
    };
    (!out.is_empty()).then_some(out)
}

/// Sets a shape's 3-D settings on its effects, keeping `bevel` (the top bevel's preset) in step.
pub fn store(e: &mut turappt_model::Effects, s: &Shape3d) {
    e.raw3d = s.to_xml();
    e.bevel = if e.raw3d.is_some() { s.top.as_ref().map(|b| b.preset.clone()) } else { None };
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

    /// Preset names from a file are written back into XML; anything outside the format's lists
    /// (here, values that would close the tag and inject markup once unescaped) falls back to the
    /// default instead.
    #[test]
    fn unknown_presets_from_a_file_are_not_written_back() {
        let evil = "x&quot;/&gt;&lt;a:evil/&gt;";
        let raw = format!(
            r#"<a:scene3d {NS}><a:camera prst="{evil}"/><a:lightRig rig="{evil}" dir="{evil}"/></a:scene3d><a:sp3d {NS} extrusionH="12700" prstMaterial="{evil}"><a:bevelT w="25400" h="25400" prst="{evil}"/><a:extrusionClr><a:srgbClr val="{evil}"/></a:extrusionClr></a:sp3d>"#
        );
        let s = Shape3d::parse(&raw);
        assert_eq!(
            (s.camera.as_str(), s.light.as_str(), s.light_dir.as_str(), s.material.as_str()),
            ("orthographicFront", "threePt", "t", "warmMatte")
        );
        assert_eq!(s.top.as_ref().map(|b| b.preset.as_str()), Some("circle"));
        assert_eq!(s.depth, 1.0);
        let xml = s.to_xml().expect("not flat");
        assert!(!xml.contains("<a:evil"), "{xml}");
        // What is written is well-formed XML with the colour's value escaped.
        let doc = turappt_pptx::parse_xml(format!("<r {NS}>{xml}</r>").as_bytes()).expect("well-formed");
        assert_eq!(doc.root.path(&["sp3d", "extrusionClr", "srgbClr"]).and_then(|c| c.attr("val")), Some(r#"x"/><a:evil/>"#));
    }

    #[test]
    fn known_presets_round_trip() {
        let raw = format!(
            r#"<a:scene3d {NS}><a:camera prst="legacyObliqueTopLeft"><a:rot lat="1200000" lon="600000" rev="0"/></a:camera><a:lightRig rig="legacyHarsh2" dir="tl"/></a:scene3d><a:sp3d {NS} z="-12700" contourW="12700" prstMaterial="legacyMetal"><a:bevelB w="38100" h="12700" prst="artDeco"/></a:sp3d>"#
        );
        let s = Shape3d::parse(&raw);
        assert_eq!(s.camera, "legacyObliqueTopLeft");
        assert_eq!(s.rot, Some((10.0, 20.0, 0.0)));
        assert_eq!((s.light.as_str(), s.light_dir.as_str(), s.material.as_str()), ("legacyHarsh2", "tl", "legacyMetal"));
        assert_eq!((s.z, s.contour), (-1.0, 1.0));
        assert_eq!(s.bottom, Some(Bevel { preset: "artDeco".into(), w: 3.0, h: 1.0 }));
        assert_eq!(Shape3d::parse(&s.to_xml().expect("3-D")), s);
        // Not XML at all: defaults.
        assert_eq!(Shape3d::parse("<a:scene3d><a:camera"), Shape3d::default());
    }

    /// Depth and contour colours, the lighting angle and the perspective are fields that survive
    /// a write and a read, and `apply` sets them.
    #[test]
    fn colours_lighting_angle_and_perspective_round_trip() {
        let mut s = Shape3d::default();
        s.apply(&serde_json::json!({"camera": "perspectiveFront", "depth": 12.0, "contour": 2.0, "depthColor": "#C00000", "contourColor": {"scheme": "accent2", "lumMod": 75000}, "lightAngle": 370.0, "perspective": 80.0, "material": "metal"}));
        assert_eq!(s.depth_color.as_deref(), Some(r#"<a:srgbClr val="C00000"/>"#));
        assert_eq!(s.contour_color.as_deref(), Some(r#"<a:schemeClr val="accent2"><a:lumMod val="75000"/></a:schemeClr>"#));
        assert_eq!((s.light_angle, s.fov, s.material.as_str()), (10.0, Some(80.0), "metal"));
        assert!(s.perspective());
        let xml = s.to_xml().expect("3-D");
        assert!(xml.contains(r#"fov="4800000""#) && xml.contains(r#"<a:rot lat="0" lon="0" rev="600000"/></a:lightRig>"#), "{xml}");
        assert_eq!(Shape3d::parse(&xml), s);
        // Automatic again, and a new preset drops the field of view.
        s.apply(&serde_json::json!({"depthColor": null, "camera": "isometricTopUp"}));
        assert_eq!((s.depth_color.as_deref(), s.fov), (None, None));
        assert!(!s.to_xml().expect("3-D").contains("extrusionClr"));
    }

    #[test]
    fn keep_text_flat_swaps_the_body_sp3d_for_flat_tx() {
        assert_eq!(with_flat_text(None, true).as_deref(), Some("<a:flatTx/>"));
        let raw = r#"<a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="threePt" dir="t"/></a:scene3d><a:sp3d extrusionH="12700"/>"#;
        let flat = with_flat_text(Some(raw), true).expect("flat");
        assert!(flat.ends_with("</a:scene3d><a:flatTx/>") && !flat.contains("sp3d"), "{flat}");
        assert!(keeps_text_flat(Some(&flat)));
        let off = with_flat_text(Some(&flat), false).expect("the scene stays");
        assert!(!keeps_text_flat(Some(&off)) && off.ends_with("</a:scene3d>"), "{off}");
        assert_eq!(with_flat_text(Some("<a:flatTx/>"), false), None);
        assert_eq!(with_flat_text(Some(raw), false).as_deref(), Some(raw), "nothing to undo");
    }
}
