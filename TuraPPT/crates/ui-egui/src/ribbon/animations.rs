use super::design::{grid_pick, tile_groups};
use crate::{SlideApp, icons::Icon};
use craft::keymap::CommandRef;
use craft::menu::ribbon::{Gallery, GalleryFace, GalleryItem, GalleryMore, RibbonGroup, RibbonRow};
use craft::ui::buttons::{Arrangement, Button, ToggleButton};
use craft::ui::contract::{Bind, BodyCx, Entry, PopupKind, Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::form::Field;
use craft::ui::layout_components::Stack;
use craft::ui::list::{ThumbAspect, ThumbSize};
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::pickers::Select;
use craft::ui::primitives::{ContentPainterCx, IconSpec};
use craft::ui::text::{NumberField, StepArrows};
use craft::ui::tile_grid::{CaptionPlace, Tile, TileGrid};
use egui::{Rect, Ui, pos2, vec2};
use serde_json::json;
use turappt_model::AnimClass;

/// The effect the Animations tab works on: with one object selected, the effect picked for it in
/// the Animation Pane, else its first effect, as `(index into the slide's animations, effect)`.
/// With several objects selected there is no single effect; the first effect of the first object
/// is shown and commands go to every selected object.
pub(crate) fn current_effect(app: &SlideApp) -> (Option<usize>, Option<turappt_model::Animation>) {
    let Some(d) = app.session.active() else { return (None, None) };
    let Some(slide) = d.current_slide() else { return (None, None) };
    let Some(id) = d.selection.shapes.first() else { return (None, None) };
    let picked = app.anim_pane.picked(d.uid, d.selection.slide).filter(|&i| slide.animations.get(i).is_some_and(|a| a.shape == *id));
    let index = picked.or_else(|| slide.animations.iter().position(|a| a.shape == *id));
    let cur = index.and_then(|i| slide.animations.get(i).cloned());
    let single = d.selection.shapes.len() == 1;
    (index.filter(|_| single), cur)
}

/// `params` aimed at effect `index` when the tab works on one effect.
fn at_effect(mut params: serde_json::Value, index: Option<usize>) -> serde_json::Value {
    if let (Some(i), Some(map)) = (index, params.as_object_mut()) {
        map.insert("index".into(), json!(i));
    }
    params
}

/// The effects of the selected objects on the current slide.
fn selected_effects(app: &SlideApp) -> Vec<usize> {
    let Some(d) = app.session.active() else { return vec![] };
    let Some(slide) = d.current_slide() else { return vec![] };
    slide.animations.iter().enumerate().filter(|(_, a)| d.selection.shapes.contains(&a.shape)).map(|(i, _)| i).collect()
}

/// Runs an Animations-tab command that changes effects, then plays what changed (AutoPreview).
fn apply_and_preview(app: &mut SlideApp, id: &str, params: serde_json::Value, index: Option<usize>) {
    if app.run(id, params).is_err() {
        return;
    }
    let anims = match (id, index) {
        ("animation.add", _) => {
            app.session.active().and_then(|d| d.current_slide()).map(|s| s.animations.len()).and_then(|n| n.checked_sub(1)).into_iter().collect()
        }
        (_, Some(i)) => vec![i],
        _ => selected_effects(app),
    };
    app.auto_preview_effects(&anims);
}

/// Opens the animation controls for the selected shape.
pub(crate) fn animations(app: &mut SlideApp, row: &mut RibbonRow<'_>) {
    let has_sel = app.session.active().is_some_and(|d| !d.selection.shapes.is_empty());
    let (index, cur) = current_effect(app);
    row.group(RibbonGroup::new("preview", tl!("Preview"), Icon::Preview.id().into()), |ui| {
        ui.horizontal(|ui| {
            ToggleButton::command("animation.preview")
                .label(tl!("Preview"))
                .icon(Icon::Preview.id())
                .arrangement(Arrangement::Stacked)
                .tooltip(tl!("Play this slide's animations on the canvas"))
                .show(ui);
            // Beside the button, so the group keeps the ribbon's height.
            Stack::new().show(ui, |ui, _| auto_preview_box(app, ui));
        });
    });
    row.group(RibbonGroup::new("animations", tl!("Animation"), Icon::AnimEntrance.id().into()), |ui| {
        ui.horizontal(|ui| {
            let quick: Vec<_> = turappt_model::anim::ANIMATIONS
                .iter()
                .filter(|a| {
                    matches!(
                        a.0,
                        "appear"
                            | "fade"
                            | "fly"
                            | "float"
                            | "split"
                            | "wipe"
                            | "zoom"
                            | "pulse"
                            | "spin"
                            | "growShrink"
                            | "fadeOut"
                            | "flyOut"
                            | "lines"
                    )
                })
                .collect();
            // Every effect, by class and then by PowerPoint's groups (Basic, Subtle, Moderate,
            // Exciting; Lines & Curves, Special for motion paths).
            let all = gallery_effects();
            let titles: Vec<(String, usize)> = gallery_sections(&all);
            let sections: Vec<(&str, usize)> = titles.iter().map(|(t, n)| (t.as_str(), *n)).collect();
            let groups = tile_groups(&sections);
            // Tile 0 is None: chosen when the selected object has no animation.
            let selected = match &cur {
                Some(c) => quick.iter().position(|a| a.0 == c.effect && a.2 == c.class).map(|i| i + 1),
                None => has_sel.then_some(0),
            };
            let more_selected = cur.as_ref().and_then(|c| all.iter().position(|a| a.0 == c.effect && a.2 == c.class));
            let none_paint = |cx: &ContentPainterCx, r: Rect| paint_none_tile(cx, r);
            let mut paints: Vec<Box<dyn Fn(&ContentPainterCx, Rect) + '_>> = vec![Box::new(none_paint)];
            paints.extend(
                quick.iter().map(|a| Box::new(move |cx: &ContentPainterCx, r| paint_anim_tile(cx, r, a.2)) as Box<dyn Fn(&ContentPainterCx, Rect)>),
            );
            let labels: Vec<String> = std::iter::once(tl!("None").to_string()).chain(quick.iter().map(|a| tl!(a.1).to_string())).collect();
            let items: Vec<_> = labels
                .iter()
                .zip(&paints)
                .enumerate()
                .map(|(i, (label, paint))| GalleryItem { key: i, label: label.clone().into(), face: GalleryFace::Paint(&**paint) })
                .collect();
            let mut more_pick = None;
            let mut more = |ui: &mut Ui, cx: &mut BodyCx<'_>| {
                // At the large thumbnail, as the Transitions popup beside it, not the card size: at card size
                // only a few rows stand in the window and the rest of the list is a long blind scroll (#2692).
                // The row cap keeps the popup itself inside the window on tall screens; the window's room
                // bounds it on short ones, and the grid scrolls the remaining rows.
                if let Some(index) = grid_pick(
                    ui,
                    TileGrid::new(tl!("Animations")).groups(&groups).card_columns(7).thumb_size(ThumbSize::Large).max_rows(8).enabled(has_sel),
                    all.len(),
                    more_selected,
                    |i| {
                        let a = all[i];
                        Tile::new(tl!(a.1)).thumb(ThumbAspect::new(1, 1), move |cx, r| paint_anim_tile(cx, r, a.2))
                    },
                ) {
                    more_pick = Some(index);
                    cx.request_close();
                }
            };
            let output = Gallery::new(tl!("Animations"), &items, selected.as_ref())
                .tiles(14, 4)
                // Tiles as wide as the old ribbon's (50 by 56 points), so the effect names under them read whole.
                .aspect(ThumbAspect::new(7, 5))
                .caption(CaptionPlace::Below)
                .enabled(has_sel)
                .more(GalleryMore::Body(&mut more))
                .show(ui);
            let picked = output.picked;
            if picked == Some(0) {
                if cur.is_some() {
                    let _ = app.run("animation.set", at_effect(json!({"effect": "none"}), index));
                }
            } else if let Some(a) =
                picked.and_then(|i| i.checked_sub(1)).and_then(|i| quick.get(i).copied()).or_else(|| more_pick.and_then(|i| all.get(i).copied()))
            {
                apply_and_preview(app, "animation.set", at_effect(json!({"effect": a.0, "class": a.2.xml()}), index), index);
            }
            let effect_rows = cur.as_ref().map(|c| animation_effect_rows(&c.effect, c.class, Some(c.option.as_str()))).unwrap_or_default();
            let effect = cur.as_ref().map(|c| c.effect.as_str()).unwrap_or_default();
            let build = cur.as_ref().map(|c| text_build_id(c.sequence()));
            let unit = cur.as_ref().map(|c| text_unit_id(c.unit()));
            let button = Button::new(tl!("Effect\nOptions"))
                .icon(Icon::EffectOptions.id())
                .arrangement(Arrangement::Stacked)
                .enabled(cur.is_some())
                .popup(PopupKind::Menu)
                .show(ui);
            let amounts = turappt_model::anim::animation_amounts(effect);
            let amount = cur.as_ref().and_then(|c| c.amount);
            let takes_color = turappt_model::anim::animation_takes_color(effect);
            let has_text = app.session.active().is_some_and(|d| {
                let id = d.selection.shapes.first().copied();
                d.shapes().iter().any(|s| Some(s.id) == id && s.text.as_ref().is_some_and(|t| !t.is_empty()))
            });
            Menu::new(tl!("Effect Options")).opened_by(&button.response, Trigger::Click).show(ui, |ui, _| {
                if !effect_rows.is_empty() {
                    MenuItem::heading(tl!(option_heading(effect))).show(ui);
                }
                for &(option, on) in &effect_rows {
                    let label = animation_option_label(effect, option);
                    if MenuItem::new(tl!(&label).to_owned()).radio_mark(on).show(ui).ran {
                        apply_and_preview(app, "animation.options", at_effect(json!({"option": option}), index), index);
                    }
                }
                // Spin's turn, Grow/Shrink's size, Transparency's amount.
                if !amounts.is_empty() {
                    MenuItem::heading(tl!("Amount")).show(ui);
                    for &(value, label) in amounts {
                        let on = amount.is_some_and(|a| (a.abs() - value).abs() < 1e-6);
                        if MenuItem::new(tl!(label)).radio_mark(on).show(ui).ran {
                            apply_and_preview(app, "animation.options", at_effect(json!({"amount": value}), index), index);
                        }
                    }
                }
                if takes_color {
                    MenuItem::heading(tl!("Color")).show(ui);
                    for (id, label) in EFFECT_COLORS {
                        if MenuItem::new(tl!(label)).show(ui).ran {
                            apply_and_preview(app, "animation.options", at_effect(json!({"color": id}), index), index);
                        }
                    }
                }
                if has_text {
                    MenuItem::heading(tl!("Sequence")).show(ui);
                    for (id, on) in marked_options(&["asOne", "allAtOnce", "byParagraph"], build) {
                        let label = match id {
                            "byParagraph" => "By Paragraph",
                            "allAtOnce" => "All at Once",
                            _ => "As One Object",
                        };
                        if MenuItem::new(tl!(label)).radio_mark(on).show(ui).ran {
                            apply_and_preview(app, "animation.options", at_effect(json!({"textBuild": id}), index), index);
                        }
                    }
                    // PowerPoint keeps Animate Text in its Effect dialog; there is no such dialog
                    // here yet, so it sits under Sequence (the delay is `animation.options`'
                    // `textDelay`, 10% by default).
                    MenuItem::heading(tl!("Animate Text")).show(ui);
                    for (id, on) in marked_options(&["all", "byWord", "byLetter"], unit) {
                        let label = match id {
                            "byWord" => "By Word",
                            "byLetter" => "By Letter",
                            _ => "All at Once",
                        };
                        if MenuItem::new(tl!(label)).radio_mark(on).show(ui).ran {
                            apply_and_preview(app, "animation.options", at_effect(json!({"animateText": id}), index), index);
                        }
                    }
                }
            });
        });
    });
    row.group(RibbonGroup::new("advanced-animation", "Advanced Animation", Icon::AddAnimation.id().into()), |ui| {
        ui.horizontal(|ui| {
            let button = Button::new(tl!("Add\nAnimation"))
                .icon(Icon::AddAnimation.id())
                .arrangement(Arrangement::Stacked)
                .enabled(has_sel)
                .popup(PopupKind::Menu)
                .show(ui);
            Menu::new(tl!("Add Animation")).opened_by(&button.response, Trigger::Click).show(ui, |ui, _| {
                // Every effect under its class and group ("Entrance: Basic"), as PowerPoint's More
                // Effects lists group them.
                let all = gallery_effects();
                let mut at = 0;
                for (title, count) in gallery_sections(&all) {
                    // `&&`: "Lines & Curves" keeps its ampersand from marking a mnemonic.
                    MenuItem::heading(title.replace('&', "&&")).show(ui);
                    for a in all.iter().skip(at).take(count) {
                        // An effect's name shows as written: `&&` keeps its ampersand from marking a mnemonic.
                        if MenuItem::new(tl!(a.1).replace('&', "&&")).show(ui).ran {
                            apply_and_preview(app, "animation.add", json!({"effect": a.0, "class": a.2.xml()}), None);
                        }
                    }
                    at += count;
                }
            });
            Button::command(CommandRef::with_params("view.pane", json!({"pane": "animation"})))
                .label(tl!("Animation\nPane"))
                .icon(Icon::AnimationPane.id())
                .arrangement(Arrangement::Stacked)
                .show(ui);
            let button = Button::new(tl!("Trigger"))
                .icon(Icon::Trigger.id())
                .arrangement(Arrangement::Stacked)
                .enabled(cur.is_some())
                .popup(PopupKind::Menu)
                .show(ui);
            Menu::new(tl!("Trigger")).opened_by(&button.response, Trigger::Click).show(ui, |ui, _| {
                if MenuItem::new(tl!("On Click of… (none)")).show(ui).ran {
                    let _ = app.run("animation.timing", at_effect(json!({"trigger": null}), index));
                }
                let shapes: Vec<_> = app.session.active().map(|d| d.shapes().iter().map(|s| (s.id.0, s.name.clone())).collect()).unwrap_or_default();
                Menu::submenu_row(ui, tl!("On Click Of"), |ui, _| {
                    for (id, name) in &shapes {
                        if MenuItem::new(name.clone()).show(ui).ran {
                            let _ = app.run("animation.timing", at_effect(json!({"trigger": id}), index));
                        }
                    }
                });
            });
            let armed = app.session.anim_painter.is_some();
            super::home::painter_toggle(
                app,
                ui,
                (Icon::AnimationPainter, Arrangement::Stacked),
                tl!("Animation\nPainter"),
                "animation.painter",
                armed,
                tl!("Animation Painter (double-click to keep it on)"),
            );
        });
    });
    row.group(RibbonGroup::new("timing", tl!("Timing"), Icon::Duration.id().into()), |ui| {
        let starts = [
            Entry::new("onClick".to_string(), tl!("On Click")),
            Entry::new("withPrevious".to_string(), tl!("With Previous")),
            Entry::new("afterPrevious".to_string(), tl!("After Previous")),
        ];
        let start = cur
            .as_ref()
            .map(|c| match c.start {
                turappt_model::AnimStart::OnClick => "onClick",
                turappt_model::AnimStart::WithPrevious => "withPrevious",
                turappt_model::AnimStart::AfterPrevious => "afterPrevious",
            })
            .unwrap_or("")
            .to_string();
        // Start, Duration and Delay stand in three rows, as the old ribbon stacked them.
        Stack::new().show(ui, |ui, _| timing(app, ui, (index, cur.as_ref()), &starts, &start));
    });
}

/// The Timing group's labelled Start, Duration and Delay fields over the current animation `cur`.
fn timing(app: &mut SlideApp, ui: &mut Ui, (index, cur): (Option<usize>, Option<&turappt_model::Animation>), starts: &[Entry<String>], start: &str) {
    let mut field = Field::new(tl!("Start")).id_salt("start").show(ui, |ui, _| {
        Select::new(tl!("Start"), Bind::given(start.to_owned()), starts).enabled(cur.is_some()).show(ui).events.committed().cloned()
    });
    if let Some(start) = field.settle(|_, value| value.take()).flatten() {
        let _ = app.run("animation.timing", at_effect(json!({"start": start}), index));
    }
    for (label, key, seconds) in [
        ("Duration", "duration", cur.map(|c| c.duration_ms as f64 / 1000.0).unwrap_or(0.5)),
        ("Delay", "delay", cur.map(|c| c.delay_ms as f64 / 1000.0).unwrap_or(0.0)),
    ] {
        // `key` keeps the field's identity; only the caption follows the language.
        let label = tl!(label);
        let mut field = Field::new(label).id_salt(key).show(ui, |ui, _| {
            NumberField::new(label, Bind::given(Some(seconds)))
                .range(0.0..=f64::MAX)
                .step(0.25)
                .unit("s")
                .step_arrows(StepArrows::Trailing)
                .enabled(cur.is_some())
                .show(ui)
                .events
                .committed()
                .copied()
                .flatten()
        });
        if let Some(seconds) = field.settle(|_, value| value.take()).flatten() {
            let _ = app.run("animation.timing", at_effect(json!({(key): (seconds * 1000.0).round() as u64}), index));
        }
    }
}

/// The classes of the Animations gallery and of Add Animation, in PowerPoint's order.
const CLASSES: [(AnimClass, &str); 4] =
    [(AnimClass::Entrance, "Entrance"), (AnimClass::Emphasis, "Emphasis"), (AnimClass::Exit, "Exit"), (AnimClass::Path, "Motion Paths")];

/// The colours Effect Options offers to colour effects: the theme's accents, then the standard
/// colours.
const EFFECT_COLORS: [(&str, &str); 16] = [
    ("accent1", "Accent 1"),
    ("accent2", "Accent 2"),
    ("accent3", "Accent 3"),
    ("accent4", "Accent 4"),
    ("accent5", "Accent 5"),
    ("accent6", "Accent 6"),
    ("#C00000", "Dark Red"),
    ("#FF0000", "Red"),
    ("#FFC000", "Orange"),
    ("#FFFF00", "Yellow"),
    ("#92D050", "Light Green"),
    ("#00B050", "Green"),
    ("#00B0F0", "Light Blue"),
    ("#0070C0", "Blue"),
    ("#002060", "Dark Blue"),
    ("#7030A0", "Purple"),
];

/// The order of the groups in PowerPoint's More Effects lists.
fn group_rank(group: &str) -> usize {
    ["Basic", "Subtle", "Moderate", "Exciting", "Lines & Curves", "Special", "Custom"].iter().position(|g| *g == group).unwrap_or(7)
}

/// Every effect of the gallery: by class, then by group, then by name, as PowerPoint lists them.
pub(super) fn gallery_effects() -> Vec<&'static turappt_model::anim::AnimationInfo> {
    let mut all: Vec<_> = Vec::new();
    for (class, _) in CLASSES {
        let mut of: Vec<_> = turappt_model::anim::ANIMATIONS.iter().filter(|a| a.2 == class).collect();
        of.sort_by_key(|a| (group_rank(turappt_model::anim::animation_category(a.0, a.2)), a.1));
        all.extend(of);
    }
    all
}

/// The gallery's section titles ("Entrance: Basic") with how many effects each holds.
fn gallery_sections(all: &[&turappt_model::anim::AnimationInfo]) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    let mut last: Option<(AnimClass, &str)> = None;
    for a in all {
        let group = turappt_model::anim::animation_category(a.0, a.2);
        if last == Some((a.2, group)) {
            if let Some(o) = out.last_mut() {
                o.1 += 1;
            }
            continue;
        }
        last = Some((a.2, group));
        let class = CLASSES.iter().find(|c| c.0 == a.2).map(|c| c.1).unwrap_or("Entrance");
        out.push((format!("{}: {}", tl!(class), tl!(group)), 1));
    }
    out
}

/// The heading over an effect's own options in Effect Options.
fn option_heading(effect: &str) -> &'static str {
    match effect {
        "wheel" | "wheelOut" => "Spokes",
        "shapes" | "shape" | "shapeOut" => "Shape",
        "zoom" | "zoomOut" => "Vanishing Point",
        _ => "Direction",
    }
}

/// The None tile: an empty frame with a slash.
fn paint_none_tile(cx: &ContentPainterCx<'_>, r: Rect) {
    let c = pos2(r.center().x, r.min.y + 18.0);
    cx.with_draw(|draw| {
        let ink = draw.role(|c| c.text.muted);
        let width = craft::ui::primitives::StrokeWidth::Thin;
        draw.stroke(&craft::ui::primitives::PaintShape::Circle(c, 11.0), width, ink);
        draw.stroke(&craft::ui::primitives::PaintShape::Path(vec![c + vec2(-8.0, 8.0), c + vec2(8.0, -8.0)]), width, ink);
    });
}

/// Preview on Apply (PowerPoint's AutoPreview): whether applying an effect plays it.
pub(super) fn auto_preview_box(app: &mut SlideApp, ui: &mut Ui) {
    let output = craft::ui::choice::Checkbox::new(Bind::given(app.ui.auto_preview)).label(tl!("Preview on Apply")).show(ui);
    if let Some(on) = output.events.committed() {
        app.ui.auto_preview = *on;
    }
}

fn paint_anim_tile(cx: &ContentPainterCx<'_>, r: Rect, class: AnimClass) {
    let icon = match class {
        AnimClass::Entrance => Icon::AnimEntrance,
        AnimClass::Emphasis => Icon::AnimEmphasis,
        AnimClass::Exit => Icon::AnimExit,
        _ => Icon::AnimPath,
    };
    // PLAN: plan error: the icon-only tile signature delegates its removed label to the gallery caption.
    cx.icon(Rect::from_center_size(pos2(r.center().x, r.min.y + 18.0), vec2(28.0, 28.0)), &IconSpec::from(icon.id()));
}

/// The stored id is the one marked row. Every other id stays unmarked.
pub(super) fn marked_options<'a>(options: &'a [&'a str], current: Option<&str>) -> Vec<(&'a str, bool)> {
    options.iter().copied().map(|o| (o, current == Some(o))).collect()
}

/// One row of Animations ▸ Effect Options for the selected effect.
pub(super) fn animation_effect_rows(effect: &str, class: AnimClass, current: Option<&str>) -> Vec<(&'static str, bool)> {
    let opts = turappt_model::anim::animation_info(effect, class).map(|x| x.5).unwrap_or(&[]);
    marked_options(opts, current)
}

/// The English label of an Effect Options row (the catalog key its translation is looked up by).
pub(super) fn animation_option_label(effect: &str, option: &str) -> String {
    let direction = match option {
        "b" => Some("From Bottom"),
        "lb" => Some("From Bottom-Left"),
        "l" => Some("From Left"),
        "lt" => Some("From Top-Left"),
        "t" => Some("From Top"),
        "rt" => Some("From Top-Right"),
        "r" => Some("From Right"),
        "rb" => Some("From Bottom-Right"),
        _ => None,
    };
    if matches!(effect, "fly" | "flyOut" | "wipe" | "wipeOut" | "peek" | "peekOut" | "crawl" | "crawlOut" | "stretch" | "stretchy")
        && let Some(label) = direction
    {
        if matches!(effect, "flyOut" | "peekOut" | "crawlOut" | "stretchy") {
            return label.replacen("From", "To", 1);
        }
        return label.into();
    }

    let to = |label: &str| if effect.ends_with("Out") { label.replacen("From", "To", 1) } else { label.to_string() };
    match (effect, option) {
        ("basicZoom" | "basicZoomOut", "in") => "In".into(),
        ("basicZoom" | "basicZoomOut", "out") => "Out".into(),
        ("basicZoom" | "basicZoomOut", "inCenter") => to("In From Screen Center"),
        ("basicZoom" | "basicZoomOut", "outBottom") => to("Out From Screen Bottom"),
        ("basicZoom" | "basicZoomOut", "inSlightly") => "In Slightly".into(),
        ("basicZoom" | "basicZoomOut", "outSlightly") => "Out Slightly".into(),
        ("plus" | "plusOut", "in") => "In".into(),
        ("plus" | "plusOut", "out") => "Out".into(),
        ("turns", "down") => "Turn Down".into(),
        ("turns", "downRight") => "Turn Down Right".into(),
        ("turns", "up") => "Turn Up".into(),
        ("turns", "upRight") => "Turn Up Right".into(),
        ("shapes", "triangle") => "Equal Triangle".into(),
        ("shapes", o) => title_first(o),
        ("float" | "floatOut", "u") => "Up".into(),
        ("float" | "floatOut", "d") => "Down".into(),
        ("split" | "splitOut", "horzIn") => "Horizontal In".into(),
        ("split" | "splitOut", "horzOut") => "Horizontal Out".into(),
        ("split" | "splitOut", "vertIn") => "Vertical In".into(),
        ("split" | "splitOut", "vertOut") => "Vertical Out".into(),
        ("shape" | "shapeOut", o) if o.ends_with("In") => format!("{} In", title_first(shape_option_name(o))),
        ("shape" | "shapeOut", o) if o.ends_with("Out") => format!("{} Out", title_first(shape_option_name(o))),
        ("wheel" | "wheelOut", "1") => "1 Spoke".into(),
        ("wheel" | "wheelOut", n) => format!("{n} Spokes"),
        ("box" | "boxOut" | "circle" | "diamond" | "diamondOut", "in") => format!("{} In", title_first(effect.trim_end_matches("Out"))),
        ("box" | "boxOut" | "circle" | "diamond" | "diamondOut", "out") => format!("{} Out", title_first(effect.trim_end_matches("Out"))),
        ("zoom" | "zoomOut", "objectCenter") => "Object Center".into(),
        ("zoom" | "zoomOut", "slideCenter") => "Slide Center".into(),
        ("zoom" | "zoomOut", "in") => "Zoom In".into(),
        ("zoom" | "zoomOut", "out") => "Zoom Out".into(),
        ("strips" | "stripsOut", "lu") => "Left Up".into(),
        ("strips" | "stripsOut", "ru") => "Right Up".into(),
        ("strips" | "stripsOut", "ld") => "Left Down".into(),
        ("strips" | "stripsOut", "rd") => "Right Down".into(),
        (_, "horz") => "Horizontal".into(),
        (_, "vert") => "Vertical".into(),
        (_, "across") => "Across".into(),
        (_, "down") => "Down".into(),
        (_, "up") => "Up".into(),
        (_, "right") => "Right".into(),
        (_, "left") => "Left".into(),
        (_, "clockwise") => "Clockwise".into(),
        (_, "counterClockwise") => "Counterclockwise".into(),
        (_, "in") => "In".into(),
        (_, "out") => "Out".into(),
        (_, other) => option_label(other),
    }
}

fn shape_option_name(option: &str) -> &str {
    option.strip_suffix("In").or_else(|| option.strip_suffix("Out")).unwrap_or(option)
}

fn title_first(value: &str) -> String {
    let mut chars = value.chars();
    chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}

pub(super) fn text_build_id(build: turappt_model::anim::TextBuild) -> &'static str {
    match build {
        turappt_model::anim::TextBuild::ByParagraph => "byParagraph",
        turappt_model::anim::TextBuild::AllAtOnce => "allAtOnce",
        turappt_model::anim::TextBuild::ByWord => "byWord",
        turappt_model::anim::TextBuild::ByLetter => "byLetter",
        turappt_model::anim::TextBuild::AsOne => "asOne",
    }
}

/// The `animateText` id of Animate Text's setting.
pub(super) fn text_unit_id(unit: turappt_model::anim::TextUnit) -> &'static str {
    match unit {
        turappt_model::anim::TextUnit::Word => "byWord",
        turappt_model::anim::TextUnit::Letter => "byLetter",
        turappt_model::anim::TextUnit::All => "all",
    }
}

fn option_label(o: &str) -> String {
    match o {
        "l" => "From Left".into(),
        "r" => "From Right".into(),
        "u" => "From Top".into(),
        "d" => "From Bottom".into(),
        "horz" => "Horizontal".into(),
        "vert" => "Vertical".into(),
        "in" => "In".into(),
        "out" => "Out".into(),
        other => {
            let mut s = String::new();
            for (i, c) in other.chars().enumerate() {
                if i == 0 {
                    s.extend(c.to_uppercase());
                } else if c.is_uppercase() {
                    s.push(' ');
                    s.push(c);
                } else {
                    s.push(c);
                }
            }
            s
        }
    }
}
