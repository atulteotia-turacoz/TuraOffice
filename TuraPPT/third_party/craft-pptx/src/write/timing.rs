//! Transitions and the animation timing tree.

use crate::anim::{AnimClass, AnimStart, Animation, BuildRole, TextBuild, TextUnit, Transition, build_filled, paragraph_build_roles};
use crate::{Shape, ShapeId, ShapeKind};

use super::shapes::IdMap;
use super::{Exp, Out};
use craft_drawingml::write as dml;
use craft_drawingml::xmlx::{A, TagExt};
use craft_xml::Writer;

use super::{NS_MC, NS_P14};

const NS_P15: &str = "http://schemas.microsoft.com/office/powerpoint/2012/main";
const NS_P159: &str = "http://schemas.microsoft.com/office/powerpoint/2015/09/main";

pub fn transition(w: &mut Writer, x: &mut Exp, o: &mut Out, t: &Transition) {
    let adv_click = (!t.advance_on_click).then_some("0");
    let adv_tm = t.advance_after_ms.map(|v| v.min(86_400_000));
    let spd = match t.duration_ms {
        0..=600 => "fast",
        601..=900 => "med",
        _ => "slow",
    };
    let sound = t.sound.and_then(|m| x.media_rel(o, m, "audio").map(|r| (r, x.media(m).map(|i| i.name.clone()).unwrap_or_default())));
    let snd = |w: &mut Writer| {
        if let Some((r, name)) = &sound {
            w.open("p:sndAc", &[]);
            w.tag("p:stSnd").attr_opt("loop", (t.sound_loop).then_some(1)).open();
            let name = if name.is_empty() { "sound.wav" } else { name.as_str() };
            w.tag("p:snd").attr("r:embed", r).attr("name", name).empty();
            w.close();
            w.close();
        } else if t.stop_sound {
            w.open("p:sndAc", &[]);
            w.empty("p:endSnd", &[]);
            w.close();
        }
    };
    let mut effect = Writer::new();
    let ns = if t.kind == "none" { Some("p") } else { crate::maps::transition_to_xml(&mut effect, &t.kind, &t.option) };
    let ns = match ns {
        Some(ns) => ns,
        None => {
            // Unknown kind: write the kept element if there is one, else a fade.
            if let Some(raw) = &t.raw
                && let Ok(d) = crate::package::parse(raw.as_bytes())
                && let Some(e) = d.root.elements().find(|e| !matches!(e.local(), "sndAc" | "extLst"))
                && !craft_drawingml::xmlx::has_rel_refs(e)
            {
                let prefix = e.prefix().to_string();
                let mut ns_decl = d.ns_decls();
                ns_decl.retain(|(k, _)| k == &format!("xmlns:{prefix}"));
                let mut e2 = e.clone();
                for (k, v) in ns_decl {
                    e2.attrs.push((k, v));
                }
                effect.raw(&e2.to_xml());
                match prefix.as_str() {
                    "p14" => "p14",
                    "p15" => "p15",
                    "p159" => "p159",
                    "p" => "p",
                    _ => {
                        effect = Writer::new();
                        effect.empty("p:fade", &[]);
                        "p"
                    }
                }
            } else {
                effect.empty("p:fade", &[]);
                "p"
            }
        }
    };
    let is_none = t.kind == "none";
    let dur = t.duration_ms.min(60_000);
    w.tag("mc:AlternateContent").attr("xmlns:mc", NS_MC).open();
    let mut ch = A::new().a("xmlns:p14", NS_P14);
    let req = match ns {
        "p15" => {
            ch = ch.a("xmlns:p15", NS_P15);
            "p15"
        }
        "p159" => {
            ch = ch.a("xmlns:p159", NS_P159);
            "p159"
        }
        _ => "p14",
    };
    w.tag("mc:Choice").list(ch.a("Requires", req)).open();
    w.tag("p:transition")
        .attr("spd", spd)
        .attr_opt("p14:dur", (!is_none).then_some(dur))
        .attr_opt("advClick", adv_click)
        .attr_opt("advTm", adv_tm)
        .open();
    if !is_none {
        w.raw(effect.as_str());
    }
    snd(w);
    w.close();
    w.close();
    w.open("mc:Fallback", &[]);
    w.tag("p:transition").attr("spd", spd).attr_opt("advClick", adv_click).attr_opt("advTm", adv_tm).open();
    if !is_none {
        if ns == "p" {
            w.raw(effect.as_str());
        } else {
            w.empty("p:fade", &[]);
        }
    }
    snd(w);
    w.close();
    w.close();
    w.close();
}

/// One effect to write (an animation, or one paragraph of a by-paragraph build).
struct Eff<'a> {
    a: &'a Animation,
    spid: u32,
    start: AnimStart,
    paragraph: Option<u32>,
    grp: u32,
}

struct Ids(u32);

impl Ids {
    fn next(&mut self) -> u32 {
        self.0 = self.0.saturating_add(1);
        self.0
    }
}

fn tgt(w: &mut Writer, spid: u32, para: Option<u32>) {
    w.open("p:tgtEl", &[]);
    match para {
        Some(p) => {
            w.tag("p:spTgt").attr("spid", spid).open();
            w.open("p:txEl", &[]);
            w.tag("p:pRg").attr("st", p).attr("end", p).empty();
            w.close();
            w.close();
        }
        None => w.tag("p:spTgt").attr("spid", spid).empty(),
    }
    w.close();
}

fn cbhvr(w: &mut Writer, ids: &mut Ids, e: &Eff, dur: u32, delay: Option<u32>, attrs: &[&str], additive: Option<&str>) {
    w.tag("p:cBhvr").attr_opt("additive", additive).open();
    let a = A::new().a("id", ids.next()).a("dur", dur.max(1)).a("fill", "hold");
    match delay {
        Some(d) => {
            w.tag("p:cTn").list(a).open();
            w.open("p:stCondLst", &[]);
            w.tag("p:cond").attr("delay", d).empty();
            w.close();
            w.close();
        }
        None => w.tag("p:cTn").list(a).empty(),
    }
    tgt(w, e.spid, e.paragraph);
    if !attrs.is_empty() {
        w.open("p:attrNameLst", &[]);
        for n in attrs {
            w.leaf("p:attrName", &[], n);
        }
        w.close();
    }
    w.close();
}

fn set_vis(w: &mut Writer, ids: &mut Ids, e: &Eff, delay: u32, visible: bool) {
    w.open("p:set", &[]);
    cbhvr(w, ids, e, 1, Some(delay), &["style.visibility"], None);
    w.open("p:to", &[]);
    w.tag("p:strVal").attr("val", if visible { "visible" } else { "hidden" }).empty();
    w.close();
    w.close();
}

fn anim_effect(w: &mut Writer, ids: &mut Ids, e: &Eff, dur: u32, filter: &str, out: bool) {
    w.tag("p:animEffect").attr("transition", if out { "out" } else { "in" }).attr("filter", filter).open();
    cbhvr(w, ids, e, dur, None, &[], None);
    w.close();
}

fn anim_prop(w: &mut Writer, ids: &mut Ids, e: &Eff, dur: u32, attr: &str, from: &str, to: &str) {
    w.tag("p:anim").attr("calcmode", "lin").attr("valueType", "num").open();
    cbhvr(w, ids, e, dur, None, &[attr], Some("base"));
    w.open("p:tavLst", &[]);
    for (tm, v) in [(0, from), (100_000, to)] {
        w.tag("p:tav").attr("tm", tm).open();
        w.open("p:val", &[]);
        w.tag("p:strVal").attr("val", v).empty();
        w.close();
        w.close();
    }
    w.close();
    w.close();
}

fn filter_for(effect: &str, option: &str) -> &'static str {
    match effect {
        "wipe" | "wipeOut" => match option {
            "t" => "wipe(down)",
            "l" => "wipe(right)",
            "r" => "wipe(left)",
            _ => "wipe(up)",
        },
        "split" | "splitOut" => match option {
            "horzOut" => "barn(outHorizontal)",
            "vertIn" => "barn(inVertical)",
            "vertOut" => "barn(outVertical)",
            _ => "barn(inHorizontal)",
        },
        "randomBars" | "randomBarsOut" => {
            if option == "vert" {
                "randombar(vertical)"
            } else {
                "randombar(horizontal)"
            }
        }
        "blinds" | "blindsOut" => {
            if option == "vert" {
                "blinds(vertical)"
            } else {
                "blinds(horizontal)"
            }
        }
        "box" | "boxOut" => {
            if option == "out" {
                "box(out)"
            } else {
                "box(in)"
            }
        }
        "circle" => {
            if option == "out" {
                "circle(out)"
            } else {
                "circle(in)"
            }
        }
        "diamond" | "diamondOut" => {
            if option == "out" {
                "diamond(out)"
            } else {
                "diamond(in)"
            }
        }
        "shape" | "shapeOut" => match option {
            "circleOut" => "circle(out)",
            "boxIn" => "box(in)",
            "boxOut" => "box(out)",
            "diamondIn" => "diamond(in)",
            "diamondOut" => "diamond(out)",
            "plusIn" => "plus(in)",
            "plusOut" => "plus(out)",
            _ => "circle(in)",
        },
        "checkerboard" | "checkerboardOut" => {
            if option == "down" {
                "checkerboard(down)"
            } else {
                "checkerboard(across)"
            }
        }
        "dissolve" | "dissolveOut" => "dissolve",
        "wheel" | "wheelOut" => match option {
            "2" => "wheel(2)",
            "3" => "wheel(3)",
            "4" => "wheel(4)",
            "8" => "wheel(8)",
            _ => "wheel(1)",
        },
        "strips" | "stripsOut" => match option {
            "ru" => "strips(upRight)",
            "ld" => "strips(downLeft)",
            "rd" => "strips(downRight)",
            _ => "strips(upLeft)",
        },
        "peek" | "peekOut" => match option {
            "t" => "slide(fromTop)",
            "l" => "slide(fromLeft)",
            "r" => "slide(fromRight)",
            _ => "slide(fromBottom)",
        },
        _ => "fade",
    }
}

fn fly_from(option: &str) -> (&'static str, &'static str) {
    let x = if option.contains('l') {
        "0-#ppt_w/2"
    } else if option.contains('r') {
        "1+#ppt_w/2"
    } else {
        "#ppt_x"
    };
    let y = if option.contains('t') {
        "0-#ppt_h/2"
    } else if option.contains('b') || option.is_empty() {
        "1+#ppt_h/2"
    } else {
        "#ppt_y"
    };
    (x, y)
}

/// The entrance an exit effect mirrors (an entrance id maps to itself).
fn entrance_of(effect: &str) -> &str {
    match effect {
        "disappear" => "appear",
        "fadeOut" => "fade",
        "flyOut" => "fly",
        "floatOut" => "float",
        "splitOut" => "split",
        "wipeOut" => "wipe",
        "shapeOut" => "shape",
        "wheelOut" => "wheel",
        "randomBarsOut" => "randomBars",
        "shrinkTurn" => "grow",
        "zoomOut" => "zoom",
        "swivelOut" => "swivel",
        "bounceOut" => "bounce",
        "dissolveOut" => "dissolve",
        "blindsOut" => "blinds",
        "boxOut" => "box",
        "checkerboardOut" => "checkerboard",
        "diamondOut" => "diamond",
        "peekOut" => "peek",
        "stripsOut" => "strips",
        "sinkDown" => "rise",
        "spinnerOut" => "spinner",
        "contract" => "expand",
        "plusOut" => "plus",
        "wedgeOut" => "wedge",
        "basicZoomOut" => "basicZoom",
        "centerRevolveOut" => "centerRevolve",
        "collapse" => "compress",
        "stretchy" => "stretch",
        "basicSwivelOut" => "basicSwivel",
        "boomerangOut" => "boomerang",
        "creditsOut" => "credits",
        "curveDown" => "curveUp",
        "flipOut" => "flip",
        "floatEffectOut" => "floatEffect",
        "pinwheelOut" => "pinwheel",
        "spiralOut" => "spiralIn",
        "whipOut" => "whip",
        "dropOut" => "drop",
        other => other,
    }
}

/// An `p:anim` over `attr` through keyframes (time in 1/1000 %, value formula).
fn anim_keys(w: &mut Writer, ids: &mut Ids, e: &Eff, dur: u32, attr: &str, keys: &[(u32, String)]) {
    w.tag("p:anim").attr("calcmode", "lin").attr("valueType", "num").open();
    cbhvr(w, ids, e, dur, None, &[attr], Some("base"));
    w.open("p:tavLst", &[]);
    for (tm, v) in keys {
        w.tag("p:tav").attr("tm", *tm).open();
        w.open("p:val", &[]);
        w.tag("p:strVal").attr("val", v).empty();
        w.close();
        w.close();
    }
    w.close();
    w.close();
}

/// `n + 1` evenly spaced keyframes of `f` over progress 0..=1, reversed in time for an exit.
fn sampled(n: u32, out: bool, f: impl Fn(f64) -> String) -> Vec<(u32, String)> {
    (0..=n)
        .map(|k| {
            let p = f64::from(k) / f64::from(n.max(1));
            (k * 100_000 / n.max(1), f(if out { 1.0 - p } else { p }))
        })
        .collect()
}

/// How far above its place Drop's shape is at progress `p`, in slide heights: a fall from a slide
/// above, a bounce of a twentieth of the slide, then rest.
pub(crate) fn drop_fall(p: f64) -> f64 {
    let p = if p.is_finite() { p.clamp(0.0, 1.0) } else { 1.0 };
    if p < 0.455 {
        let f = p / 0.455;
        1.0 - f * f
    } else if p < 0.767 {
        0.05 * (std::f64::consts::PI * (p - 0.455) / 0.312).sin()
    } else {
        0.0
    }
}

/// Drop's tilt in degrees at progress `p`: −45 while it falls, swung to 45 and back level.
pub(crate) fn drop_tilt(p: f64) -> f64 {
    let p = if p.is_finite() { p.clamp(0.0, 1.0) } else { 1.0 };
    if p < 0.455 {
        -45.0
    } else {
        let f = (p - 0.455) / 0.545;
        if f < 0.699 { -45.0 + 90.0 * f / 0.699 } else { 45.0 * (1.0 - (f - 0.699) / 0.301) }
    }
}

/// `v` with its sign, for a formula such as `#ppt_y-0.2`.
fn signed(v: f64) -> String {
    if v < 0.0 { format!("{v:.4}") } else { format!("+{v:.4}") }
}

/// The behaviours of an entrance (`out` false) or of the exit that plays it backwards: the
/// properties PowerPoint animates for the effect (`ppt_x`, `ppt_y`, `ppt_w`, `ppt_h`,
/// `style.rotation`) and its fade or reveal filter.
fn enter_or_leave(w: &mut Writer, ids: &mut Ids, e: &Eff, dur: u32, effect: &str, option: &str, out: bool) {
    // A property from `from` to its own value, or back for an exit.
    let prop = |w: &mut Writer, ids: &mut Ids, attr: &str, from: &str, to: &str| {
        if out { anim_prop(w, ids, e, dur, attr, to, from) } else { anim_prop(w, ids, e, dur, attr, from, to) }
    };
    let fade = |w: &mut Writer, ids: &mut Ids| anim_effect(w, ids, e, dur, "fade", out);
    let n = |v: f64| format!("{v:.4}");
    match effect {
        "appear" => {}
        "fly" => {
            let (fx, fy) = fly_from(option);
            prop(w, ids, "ppt_x", fx, "#ppt_x");
            prop(w, ids, "ppt_y", fy, "#ppt_y");
        }
        "zoom" | "grow" | "expand" | "spinner" => {
            prop(w, ids, "ppt_w", "0", "#ppt_w");
            prop(w, ids, "ppt_h", "0", "#ppt_h");
            // Zoom › Slide Center grows out of the middle of the slide.
            if effect == "zoom" && option == "slideCenter" {
                prop(w, ids, "ppt_x", "0.5", "#ppt_x");
                prop(w, ids, "ppt_y", "0.5", "#ppt_y");
            }
            fade(w, ids);
        }
        // Drop leaves tilting a quarter of a right angle and falling off the bottom of the slide.
        "drop" if out => {
            anim_prop(w, ids, e, dur, "style.rotation", "0", "45");
            anim_prop(w, ids, e, dur, "ppt_y", "#ppt_y", "#ppt_y+1");
        }
        // Drop falls in from above the slide tilted, swings level and bounces once.
        "drop" => {
            let keys_y = sampled(20, false, |p| format!("#ppt_y{}", signed(-drop_fall(p))));
            let keys_r = sampled(20, false, |p| n(drop_tilt(p)));
            anim_keys(w, ids, e, dur, "ppt_y", &keys_y);
            anim_keys(w, ids, e, dur, "style.rotation", &keys_r);
        }
        "float" | "rise" if out => {
            // Float Up leaves upward, Float Down and Sink Down downward.
            let to = if effect == "rise" || option == "d" { "#ppt_y+.1" } else { "#ppt_y-.1" };
            anim_prop(w, ids, e, dur, "ppt_y", "#ppt_y", to);
            fade(w, ids);
        }
        "float" | "rise" => {
            prop(w, ids, "ppt_y", if option == "d" { "#ppt_y-.1" } else { "#ppt_y+.1" }, "#ppt_y");
            fade(w, ids);
        }
        "plus" => anim_effect(w, ids, e, dur, if option == "out" { "plus(out)" } else { "plus(in)" }, out),
        "wedge" => anim_effect(w, ids, e, dur, "wedge", out),
        "basicZoom" => {
            let (from, y) = match option {
                "out" => ("#ppt_w*4", None),
                "inSlightly" => ("#ppt_w*0.7", None),
                "outSlightly" => ("#ppt_w*1.3", None),
                "inCenter" => ("0", Some("0.5")),
                "outBottom" => ("#ppt_w*4", Some("1+#ppt_h*2")),
                _ => ("0", None),
            };
            let from_h = from.replace("ppt_w", "ppt_h");
            prop(w, ids, "ppt_w", from, "#ppt_w");
            prop(w, ids, "ppt_h", &from_h, "#ppt_h");
            if option == "inCenter" {
                prop(w, ids, "ppt_x", "0.5", "#ppt_x");
            }
            if let Some(y) = y {
                prop(w, ids, "ppt_y", y, "#ppt_y");
            }
        }
        "centerRevolve" => {
            // Round a point below the shape into place.
            let keys_x = sampled(8, out, |p| format!("#ppt_x+{}*#ppt_w", n(-0.6 * (std::f64::consts::PI * (1.0 - p)).sin())));
            let keys_y = sampled(8, out, |p| format!("#ppt_y+{}*#ppt_h", n(0.6 * (1.0 - (std::f64::consts::PI * (1.0 - p)).cos()))));
            anim_keys(w, ids, e, dur, "ppt_x", &keys_x);
            anim_keys(w, ids, e, dur, "ppt_y", &keys_y);
            fade(w, ids);
        }
        "compress" => {
            prop(w, ids, "ppt_w", "#ppt_w*2", "#ppt_w");
            fade(w, ids);
        }
        "stretch" => match option {
            "t" | "b" => {
                prop(w, ids, "ppt_h", "0", "#ppt_h");
                prop(w, ids, "ppt_y", if option == "t" { "#ppt_y-#ppt_h/2" } else { "#ppt_y+#ppt_h/2" }, "#ppt_y");
            }
            "l" | "r" => {
                prop(w, ids, "ppt_w", "0", "#ppt_w");
                prop(w, ids, "ppt_x", if option == "l" { "#ppt_x-#ppt_w/2" } else { "#ppt_x+#ppt_w/2" }, "#ppt_x");
            }
            _ => prop(w, ids, "ppt_w", "0", "#ppt_w"),
        },
        "basicSwivel" => {
            let attr = if option == "vert" { "ppt_h" } else { "ppt_w" };
            let keys = sampled(10, out, |p| format!("{}*#{attr}", n((2.5 * std::f64::consts::PI * (1.0 - p)).cos())));
            anim_keys(w, ids, e, dur, attr, &keys);
        }
        "boomerang" => {
            prop(w, ids, "style.rotation", "-90", "0");
            prop(w, ids, "ppt_w", "0", "#ppt_w");
            let keys_x = sampled(8, out, |p| format!("#ppt_x+{}", n(0.3 * (1.0 - p) * (std::f64::consts::PI * p / 2.0).cos())));
            let keys_y = sampled(8, out, |p| format!("#ppt_y-{}", n(0.1 * (std::f64::consts::PI * p).sin())));
            anim_keys(w, ids, e, dur, "ppt_x", &keys_x);
            anim_keys(w, ids, e, dur, "ppt_y", &keys_y);
            fade(w, ids);
        }
        "credits" if out => anim_prop(w, ids, e, dur, "ppt_y", "#ppt_y", "0-#ppt_h/2"),
        "credits" => prop(w, ids, "ppt_y", "1+#ppt_h/2", "#ppt_y"),
        "curveUp" => {
            prop(w, ids, "ppt_w", "#ppt_w*1.5", "#ppt_w");
            prop(w, ids, "ppt_h", "#ppt_h*1.5", "#ppt_h");
            let keys_x = sampled(8, out, |p| format!("#ppt_x-{}", n(0.15 * (1.0 - p))));
            let keys_y = sampled(8, out, |p| format!("#ppt_y+{}", n(0.2 * (1.0 - p) * (1.0 - p))));
            anim_keys(w, ids, e, dur, "ppt_x", &keys_x);
            anim_keys(w, ids, e, dur, "ppt_y", &keys_y);
            fade(w, ids);
        }
        "flip" => {
            let keys = sampled(8, out, |p| format!("{}*#ppt_h", n((std::f64::consts::PI * (1.0 - p)).cos())));
            anim_keys(w, ids, e, dur, "ppt_h", &keys);
            fade(w, ids);
        }
        "floatEffect" => {
            prop(w, ids, "ppt_y", "#ppt_y+.15", "#ppt_y");
            prop(w, ids, "style.rotation", "-15", "0");
            fade(w, ids);
        }
        "pinwheel" => {
            prop(w, ids, "style.rotation", "720", "0");
            prop(w, ids, "ppt_w", "0", "#ppt_w");
            prop(w, ids, "ppt_h", "0", "#ppt_h");
            fade(w, ids);
        }
        "spiralIn" => {
            let r = |p: f64| 0.6 * (1.0 - p);
            let a = |p: f64| 2.5 * std::f64::consts::PI * (1.0 - p);
            let keys_x = sampled(16, out, |p| format!("#ppt_x+{}", n(r(p) * a(p).cos())));
            let keys_y = sampled(16, out, |p| format!("#ppt_y-{}", n(r(p) * a(p).sin())));
            anim_keys(w, ids, e, dur, "ppt_x", &keys_x);
            anim_keys(w, ids, e, dur, "ppt_y", &keys_y);
            prop(w, ids, "ppt_w", "0", "#ppt_w");
            prop(w, ids, "ppt_h", "0", "#ppt_h");
        }
        "whip" => {
            let keys_x = sampled(8, out, |p| format!("#ppt_x+{}", n(0.6 * (1.0 - p) * (1.0 - p) - 0.05 * (std::f64::consts::PI * p).sin())));
            anim_keys(w, ids, e, dur, "ppt_x", &keys_x);
            prop(w, ids, "ppt_w", "#ppt_w*0.3", "#ppt_w");
            fade(w, ids);
        }
        other => anim_effect(w, ids, e, dur, filter_for(other, option), out),
    }
}

fn behaviors(w: &mut Writer, x: &mut Exp, ids: &mut Ids, e: &Eff) {
    let a = e.a;
    let dur = a.duration_ms.clamp(1, 3_600_000);
    match a.class {
        AnimClass::Entrance => {
            set_vis(w, ids, e, 0, true);
            enter_or_leave(w, ids, e, dur, entrance_of(&a.effect), &a.option, false);
        }
        AnimClass::Exit => {
            enter_or_leave(w, ids, e, dur, entrance_of(&a.effect), &a.option, true);
            set_vis(w, ids, e, if a.effect == "disappear" { 0 } else { dur.saturating_sub(1) }, false);
        }
        AnimClass::Emphasis => match a.effect.as_str() {
            "spin" | "teeter" => {
                let deg = a.amount.unwrap_or(if a.effect == "teeter" { 4.0 } else { 360.0 });
                let deg = if a.option == "counterClockwise" { -deg.abs() } else { deg };
                let by = (deg.clamp(-36_000.0, 36_000.0) * 60_000.0).round() as i64;
                w.tag("p:animRot").attr("by", by).open();
                cbhvr(w, ids, e, dur, None, &["r"], None);
                w.close();
            }
            "transparency" => {
                w.open("p:set", &[]);
                cbhvr(w, ids, e, dur, None, &["style.opacity"], None);
                w.open("p:to", &[]);
                w.tag("p:strVal").attr("val", format!("{:.2}", (1.0 - a.amount.unwrap_or(0.5)).clamp(0.0, 1.0))).empty();
                w.close();
                w.close();
            }
            "colorPulse" => {
                // As PowerPoint writes it: text and fill go to the colour and back (autoRev). The behaviour
                // duration is the one import reads as the effect duration.
                let c = a.color.clone().unwrap_or(crate::ColorRef::rgb(craft_drawingml::color::Rgba::rgb(0xC0, 0x00, 0x00)));
                for (attr, child) in [("style.color", true), ("fillcolor", false)] {
                    w.tag("p:animClr").attr("clrSpc", "rgb").attr("dir", "cw").open();
                    w.tag("p:cBhvr").attr_opt("override", child.then_some("childStyle")).open();
                    w.tag("p:cTn").attr("id", ids.next()).attr("dur", dur.max(1)).attr("autoRev", "1").attr("fill", "remove").empty();
                    tgt(w, e.spid, e.paragraph);
                    w.open("p:attrNameLst", &[]);
                    w.leaf("p:attrName", &[], attr);
                    w.close();
                    w.close();
                    w.open("p:to", &[]);
                    dml::color(w, &c);
                    w.close();
                    w.close();
                }
            }
            // As PowerPoint writes them: a relative HSL shift of text, fill and line colour.
            "darken" | "desaturate" => {
                let (s, l) = if a.effect == "darken" { (0, -25_098) } else { (-70_588, 0) };
                for attr in ["style.color", "fillcolor", "stroke.color"] {
                    w.tag("p:animClr").attr("clrSpc", "hsl").attr("dir", "cw").open();
                    cbhvr(w, ids, e, dur, None, &[attr], None);
                    w.open("p:by", &[]);
                    w.tag("p:hsl").attr("h", 0).attr("s", s).attr("l", l).empty();
                    w.close();
                    w.close();
                }
            }
            // A hue turn of text, fill and line colour: a third of the wheel, or half of it.
            "complementaryColor2" | "contrastingColor" => {
                let h = if a.effect == "contrastingColor" { 10_800_000 } else { 7_200_000 };
                for attr in ["style.color", "fillcolor", "stroke.color"] {
                    w.tag("p:animClr").attr("clrSpc", "hsl").attr("dir", "cw").open();
                    cbhvr(w, ids, e, dur, None, &[attr], None);
                    w.open("p:by", &[]);
                    w.tag("p:hsl").attr("h", h).attr("s", 0).attr("l", 0).empty();
                    w.close();
                    w.close();
                }
            }
            // Hidden for the effect's length, then shown again.
            "blink" => {
                w.open("p:set", &[]);
                w.tag("p:cBhvr").open();
                w.tag("p:cTn").attr("id", ids.next()).attr("dur", dur.max(1)).attr("fill", "remove").empty();
                tgt(w, e.spid, e.paragraph);
                w.open("p:attrNameLst", &[]);
                w.leaf("p:attrName", &[], "style.visibility");
                w.close();
                w.close();
                w.open("p:to", &[]);
                w.tag("p:strVal").attr("val", "hidden").empty();
                w.close();
                w.close();
            }
            "boldReveal" => {
                w.open("p:set", &[]);
                cbhvr(w, ids, e, dur, None, &["style.fontWeight"], None);
                w.open("p:to", &[]);
                w.tag("p:strVal").attr("val", "bold").empty();
                w.close();
                w.close();
            }
            // Grows a little and back while the text takes the colour; Shimmer swells and narrows.
            "growWithColor" | "shimmer" => {
                let (sx, sy) = if a.effect == "shimmer" { (105_000, 95_000) } else { (110_000, 110_000) };
                w.open("p:animScale", &[]);
                w.tag("p:cBhvr").open();
                w.tag("p:cTn").attr("id", ids.next()).attr("dur", (dur / 2).max(1)).attr("autoRev", "1").attr("fill", "hold").empty();
                tgt(w, e.spid, e.paragraph);
                w.close();
                w.tag("p:by").attr("x", sx).attr("y", sy).empty();
                w.close();
                if a.effect == "growWithColor" {
                    let c = a.color.clone().unwrap_or(crate::ColorRef::scheme(craft_drawingml::color::SchemeSlot::Accent2));
                    w.tag("p:animClr").attr("clrSpc", "rgb").attr("dir", "cw").open();
                    cbhvr(w, ids, e, dur, None, &["style.color"], None);
                    w.open("p:to", &[]);
                    dml::color(w, &c);
                    w.close();
                    w.close();
                }
            }
            "fillColor" | "objectColor" | "fontColor" | "brushColor" | "lineColor" | "complementaryColor" | "lighten" => {
                let attr = match a.effect.as_str() {
                    "fontColor" | "brushColor" => "style.color",
                    "lineColor" => "stroke.color",
                    _ => "fillcolor",
                };
                let c = a.color.clone().unwrap_or(crate::ColorRef::scheme(craft_drawingml::color::SchemeSlot::Accent2));
                w.tag("p:animClr").attr("clrSpc", "rgb").attr("dir", "cw").open();
                cbhvr(w, ids, e, dur, None, &[attr], None);
                w.open("p:to", &[]);
                dml::color(w, &c);
                w.close();
                w.close();
            }
            _ => {
                let s = a.amount.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(if a.effect == "growShrink" { 1.5 } else { 1.1 });
                let (sx, sy) = match a.option.as_str() {
                    "horz" => (s, 1.0),
                    "vert" => (1.0, s),
                    _ => (s, s),
                };
                w.open("p:animScale", &[]);
                cbhvr(w, ids, e, dur, None, &[], None);
                w.tag("p:by")
                    .attr("x", (sx.clamp(0.01, 100.0) * 100_000.0).round() as i64)
                    .attr("y", (sy.clamp(0.01, 100.0) * 100_000.0).round() as i64)
                    .empty();
                w.close();
            }
        },
        AnimClass::Path => {
            let path = a
                .path
                .clone()
                .filter(|p| !p.trim().is_empty() && p.chars().all(|c| c.is_ascii() && c != '"' && c != '<' && c != '&'))
                .unwrap_or_else(|| {
                    if a.effect == "loops" {
                        return crate::anim::LOOPS_PATH.to_string();
                    }
                    match a.option.as_str() {
                        "up" => "M 0 0 L 0 -0.25 E",
                        "right" => "M 0 0 L 0.25 0 E",
                        "left" => "M 0 0 L -0.25 0 E",
                        _ => "M 0 0 L 0 0.25 E",
                    }
                    .to_string()
                });
            w.tag("p:animMotion").attr("origin", "layout").attr("path", path).attr("pathEditMode", "relative").attr("ptsTypes", "").open();
            cbhvr(w, ids, e, dur, None, &["ppt_x", "ppt_y"], None);
            w.close();
        }
        AnimClass::Media => {
            let cmd = match a.effect.as_str() {
                "pause" => "togglePause",
                "stop" => "stop",
                _ => "playFrom(0.0)",
            };
            w.tag("p:cmd").attr("type", "call").attr("cmd", cmd).open();
            cbhvr(w, ids, e, 1, None, &[], None);
            w.close();
        }
    }
    let _ = x;
}

fn effect_par(w: &mut Writer, x: &mut Exp, ids: &mut Ids, e: &Eff, first_in_click: bool) {
    let a = e.a;
    let node = match e.start {
        AnimStart::OnClick => "clickEffect",
        AnimStart::WithPrevious => "withEffect",
        AnimStart::AfterPrevious => "afterEffect",
    };
    let _ = first_in_click;
    let preset = crate::maps::preset_for(a);
    let sub = if crate::maps::variant_for_preset(a.class, preset).is_some_and(|v| v.0 == a.effect) {
        0
    } else {
        crate::maps::subtype_from_option(&a.effect, &a.option).or(a.preset_subtype.filter(|_| a.preset_id == Some(preset))).unwrap_or(0)
    };
    let repeat = match a.repeat {
        u32::MAX => Some("indefinite".to_string()),
        0 | 1 => None,
        n => Some((n.min(10_000) * 1000).to_string()),
    };
    let accel = (a.smooth_start > 0.0).then(|| (a.smooth_start.clamp(0.0, 1.0) * 100_000.0).round() as i64);
    let decel = (a.smooth_end > 0.0).then(|| (a.smooth_end.clamp(0.0, 1.0) * 100_000.0).round() as i64);
    // `bounceEnd` is a positive percentage (100000 = 100%), same scale as accel/decel. The model stores 0–1.
    let bounce =
        (a.bounce_end.is_finite() && a.bounce_end > 0.0).then(|| (a.bounce_end.clamp(0.0, 1.0) * 100_000.0).round() as i64).filter(|n| *n > 0);
    w.open("p:par", &[]);
    w.tag("p:cTn")
        .attr("id", ids.next())
        .attr("presetID", preset)
        .attr("presetClass", a.class.xml())
        .attr("presetSubtype", sub)
        .attr_opt("repeatCount", repeat)
        .attr_opt("accel", accel)
        .attr_opt("decel", decel)
        .attr_opt("bounceEnd", bounce)
        .attr_opt("autoRev", (a.auto_reverse).then_some(1))
        .attr("fill", if a.rewind { "remove" } else { "hold" })
        .attr("grpId", e.grp)
        .attr("nodeType", node)
        .open();
    w.open("p:stCondLst", &[]);
    w.tag("p:cond").attr("delay", a.delay_ms.min(3_600_000)).empty();
    w.close();
    // Animate text by word or by letter, with the delay between them as a share of the duration
    // (`p:tmPct`, 10000 = 10%) or in milliseconds (`p:tmAbs`).
    let unit = match a.unit() {
        TextUnit::Word => Some("wd"),
        TextUnit::Letter => Some("lt"),
        TextUnit::All => None,
    };
    if let Some(kind) = unit {
        w.tag("p:iterate").attr("type", kind).open();
        match a.text_unit_delay_ms {
            Some(ms) => w.tag("p:tmAbs").attr("val", ms.min(3_600_000)).empty(),
            None => {
                let pct = if a.text_unit_delay.is_finite() { a.text_unit_delay.clamp(0.0, 10.0) } else { crate::anim::DEFAULT_UNIT_DELAY };
                w.tag("p:tmPct").attr("val", (pct * 100_000.0).round() as i64).empty();
            }
        }
        w.close();
    }
    w.open("p:childTnLst", &[]);
    behaviors(w, x, ids, e);
    w.close();
    w.close();
    w.close();
}

fn end_time(e: &Eff) -> u32 {
    let rep = match e.a.repeat {
        0 | 1 => 1,
        u32::MAX => 1,
        n => n.min(100),
    };
    e.a.delay_ms.saturating_add(e.a.duration_ms.saturating_mul(rep)).min(3_600_000)
}

/// click groups → after-groups → effects
type Groups<'a> = Vec<(bool, Vec<Vec<Eff<'a>>>)>;

fn group<'a>(effects: Vec<Eff<'a>>) -> Groups<'a> {
    let mut clicks: Groups = vec![];
    for e in effects {
        match e.start {
            AnimStart::OnClick => clicks.push((false, vec![vec![e]])),
            AnimStart::WithPrevious => match clicks.last_mut().and_then(|c| c.1.last_mut()) {
                Some(g) => g.push(e),
                None => clicks.push((true, vec![vec![e]])),
            },
            AnimStart::AfterPrevious => match clicks.last_mut() {
                Some(c) => c.1.push(vec![e]),
                None => clicks.push((true, vec![vec![e]])),
            },
        }
    }
    clicks
}

fn click_pars(w: &mut Writer, x: &mut Exp, ids: &mut Ids, clicks: &Groups, interactive: bool) {
    for (ci, (auto, afters)) in clicks.iter().enumerate() {
        w.open("p:par", &[]);
        w.tag("p:cTn").attr("id", ids.next()).attr("fill", "hold").open();
        w.open("p:stCondLst", &[]);
        if interactive && ci == 0 {
            w.tag("p:cond").attr("delay", 0).empty();
        } else {
            w.tag("p:cond").attr("delay", "indefinite").empty();
            if *auto {
                w.tag("p:cond").attr("evt", "onBegin").attr("delay", 0).open();
                w.tag("p:tn").attr("val", 2).empty();
                w.close();
            }
        }
        w.close();
        w.open("p:childTnLst", &[]);
        let mut t = 0u32;
        for g in afters {
            w.open("p:par", &[]);
            w.tag("p:cTn").attr("id", ids.next()).attr("fill", "hold").open();
            w.open("p:stCondLst", &[]);
            w.tag("p:cond").attr("delay", t).empty();
            w.close();
            w.open("p:childTnLst", &[]);
            for (i, e) in g.iter().enumerate() {
                effect_par(w, x, ids, e, i == 0);
            }
            w.close();
            w.close();
            w.close();
            t = t.saturating_add(g.iter().map(end_time).max().unwrap_or(0));
        }
        w.close();
        w.close();
        w.close();
    }
}

/// Most effects one slide's timing writes; animations past it are left out.
const MAX_EFFECTS: usize = 100_000;

/// The shapes of the tree by id, the first in document order for a repeated id (as `find_shape`
/// finds it), so each animation resolves its shape without a tree walk.
fn shape_index<'a>(shapes: &'a [Shape], depth: usize, out: &mut std::collections::HashMap<ShapeId, &'a Shape>) {
    if depth > 64 {
        return;
    }
    for s in shapes {
        out.entry(s.id).or_insert(s);
        shape_index(s.children(), depth + 1, out);
    }
}

/// Write `p:timing` for a slide's animations.
pub fn timing(w: &mut Writer, x: &mut Exp, anims: &[Animation], shapes: &[Shape], idmap: &IdMap) {
    let mut grp_count: std::collections::HashMap<u32, u32> = Default::default();
    let mut main: Vec<Eff> = vec![];
    let mut triggered: Vec<(u32, Vec<Eff>)> = vec![];
    let mut bld: Vec<(u32, u32, bool)> = vec![];
    // The last paragraph effect written: (shape, class, trigger, grpId).
    let mut prev_para: Option<(ShapeId, AnimClass, Option<ShapeId>, u32)> = None;
    let mut by_id = std::collections::HashMap::new();
    shape_index(shapes, 0, &mut by_id);
    let mut roles_of: std::collections::HashMap<ShapeId, Vec<BuildRole>> = Default::default();
    let mut effect_count = 0usize;
    let mut warned = false;
    for a in anims.iter().take(10_000) {
        if effect_count >= MAX_EFFECTS {
            if !warned {
                log::warn!("pptx: more than {MAX_EFFECTS} animation effects; the rest are left out");
            }
            break;
        }
        let Some(spid) = idmap.get(a.shape) else {
            log::warn!("pptx: animation on missing shape {} skipped", a.shape);
            continue;
        };
        let Some(&shape) = by_id.get(&a.shape) else { continue };
        let text_sp = matches!(shape.kind, ShapeKind::Shape) && shape.text.is_some();
        let is_text_sp = matches!(shape.kind, ShapeKind::Shape) && shape.text.as_ref().is_some_and(|t| !t.is_empty());
        let sequence = a.sequence();
        let text = shape.text.as_ref().filter(|_| matches!(sequence, TextBuild::ByParagraph | TextBuild::AllAtOnce) && is_text_sp);
        let no_roles = Vec::new();
        let roles = match text {
            Some(t) => roles_of.entry(a.shape).or_insert_with(|| paragraph_build_roles(t)),
            None => &no_roles,
        };
        let by_para = roles.contains(&BuildRole::Top);
        // PowerPoint keeps a shape's consecutive paragraph effects in one build (`grpId`) marked
        // `build="p"`; the reader turns them back into a by-paragraph build only if that plays them
        // the same way.
        let para_effect = !by_para && text_sp && a.paragraph.is_some();
        let joins = para_effect && prev_para.is_some_and(|(s, c, t, _)| s == a.shape && c == a.class && t == a.trigger);
        let grp = match prev_para {
            Some((.., g)) if joins => g,
            _ => {
                let c = grp_count.entry(spid).or_insert(0);
                let g = *c;
                *c += 1;
                g
            }
        };
        prev_para = para_effect.then_some((a.shape, a.class, a.trigger, grp));
        let mut effs = vec![];
        if by_para {
            // One effect per paragraph the build animates on its own, deeper ones with their
            // parent; indices in the file count empty paragraphs too.
            let mut tops = 0;
            for (i, role) in roles.iter().enumerate() {
                let start = match role {
                    BuildRole::Top => {
                        tops += 1;
                        if tops == 1 {
                            a.start
                        } else if sequence == TextBuild::AllAtOnce {
                            // All at Once: every paragraph starts with the first.
                            AnimStart::WithPrevious
                        } else if a.start == AnimStart::OnClick {
                            AnimStart::OnClick
                        } else {
                            AnimStart::AfterPrevious
                        }
                    }
                    BuildRole::Member(_) if text.and_then(|t| t.paragraphs.get(i)).is_some_and(build_filled) => AnimStart::WithPrevious,
                    _ => continue,
                };
                let Ok(pi) = u32::try_from(i) else { break };
                if effect_count + effs.len() >= MAX_EFFECTS {
                    if !warned {
                        log::warn!("pptx: more than {MAX_EFFECTS} animation effects; the rest are left out");
                        warned = true;
                    }
                    break;
                }
                effs.push(Eff { a, spid, start, paragraph: Some(pi), grp });
            }
        } else {
            effs.push(Eff { a, spid, start: a.start, paragraph: a.paragraph, grp });
        }
        effect_count += effs.len();
        if text_sp && !joins {
            bld.push((spid, grp, by_para || para_effect));
        }
        match a.trigger.and_then(|t| idmap.get(t)) {
            Some(t) => match triggered.iter_mut().find(|(s, _)| *s == t) {
                Some((_, v)) => v.extend(effs),
                None => triggered.push((t, effs)),
            },
            None => main.extend(effs),
        }
    }
    if main.is_empty() && triggered.is_empty() {
        return;
    }
    let mut ids = Ids(0);
    w.open("p:timing", &[]);
    w.open("p:tnLst", &[]);
    w.open("p:par", &[]);
    w.tag("p:cTn").attr("id", ids.next()).attr("dur", "indefinite").attr("restart", "never").attr("nodeType", "tmRoot").open();
    w.open("p:childTnLst", &[]);
    if !main.is_empty() {
        let clicks = group(main);
        w.tag("p:seq").attr("concurrent", 1).attr("nextAc", "seek").open();
        w.tag("p:cTn").attr("id", ids.next()).attr("dur", "indefinite").attr("nodeType", "mainSeq").open();
        w.open("p:childTnLst", &[]);
        click_pars(w, x, &mut ids, &clicks, false);
        w.close();
        w.close();
        w.open("p:prevCondLst", &[]);
        w.tag("p:cond").attr("evt", "onPrev").attr("delay", 0).open();
        w.open("p:tgtEl", &[]);
        w.empty("p:sldTgt", &[]);
        w.close();
        w.close();
        w.close();
        w.open("p:nextCondLst", &[]);
        w.tag("p:cond").attr("evt", "onNext").attr("delay", 0).open();
        w.open("p:tgtEl", &[]);
        w.empty("p:sldTgt", &[]);
        w.close();
        w.close();
        w.close();
        w.close();
    }
    for (trig, effs) in triggered {
        // The first step starts with the button's click. Later On Click effects must remain
        // separate steps; With/After Previous effects still belong to their preceding step.
        let effs: Vec<Eff> =
            effs.into_iter().enumerate().map(|(i, e)| Eff { start: if i == 0 { AnimStart::OnClick } else { e.start }, ..e }).collect();
        let clicks = group(effs);
        let trig_cond = |w: &mut Writer| {
            w.tag("p:cond").attr("evt", "onClick").attr("delay", 0).open();
            w.open("p:tgtEl", &[]);
            w.tag("p:spTgt").attr("spid", trig).empty();
            w.close();
            w.close();
        };
        w.tag("p:seq").attr("concurrent", 1).attr("nextAc", "seek").open();
        w.tag("p:cTn")
            .attr("id", ids.next())
            .attr("restart", "whenNotActive")
            .attr("fill", "hold")
            .attr("evtFilter", "cancelBubble")
            .attr("nodeType", "interactiveSeq")
            .open();
        w.open("p:stCondLst", &[]);
        trig_cond(w);
        w.close();
        w.tag("p:endSync").attr("evt", "end").attr("delay", 0).open();
        w.tag("p:rtn").attr("val", "all").empty();
        w.close();
        w.open("p:childTnLst", &[]);
        click_pars(w, x, &mut ids, &clicks, true);
        w.close();
        w.close();
        w.open("p:nextCondLst", &[]);
        trig_cond(w);
        w.close();
        w.close();
    }
    w.close();
    w.close();
    w.close();
    w.close();
    if !bld.is_empty() {
        w.open("p:bldLst", &[]);
        for (spid, grp, build_p) in bld {
            w.tag("p:bldP")
                .attr("spid", spid)
                .attr("grpId", grp)
                .attr_opt("build", build_p.then_some("p"))
                .attr_opt("animBg", (!build_p).then_some(1))
                .empty();
        }
        w.close();
    }
    w.close();
}
