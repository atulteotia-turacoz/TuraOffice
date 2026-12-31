//! Making and sharing templates: the template builder (`template.build`), "Make a template from
//! this presentation" (`template.fromPresentation`) and "Publish to organisation templates"
//! (`templates.org.publish`, template managers).

use craft::ui::contract::Bind;
use craft::ui::dialog::DialogHost;
use craft::ui::patterns::form_dialogs::{
    DialogFields, HostedParamDialog, Param, ParamDialog, ParamKind, ParamLayout, ParamResult, ParamTab, PreviewState,
};
use craft::ui::runtime::env::Label;
use egui::Context;
use serde_json::{Value, json};
use turappt_engine::cmd::template_builder::{COLOR_SLOTS, LAYOUTS};

use crate::SlideApp;

/// The builder's colour rows: (key, label).
const COLOR_ROWS: &[(&str, &str)] = &[
    ("dk1", "Text (dark 1)"),
    ("lt1", "Background (light 1)"),
    ("dk2", "Dark 2"),
    ("lt2", "Light 2"),
    ("accent1", "Accent 1"),
    ("accent2", "Accent 2"),
    ("accent3", "Accent 3"),
    ("accent4", "Accent 4"),
    ("accent5", "Accent 5"),
    ("accent6", "Accent 6"),
];

/// The builder's layout rows: (key, label).
const LAYOUT_ROWS: &[(&str, &str)] = &[
    ("title", "Title slide"),
    ("titleAndContent", "Title and content"),
    ("sectionHeader", "Section header"),
    ("twoContent", "Two content"),
    ("comparison", "Comparison"),
    ("titleOnly", "Title only"),
    ("blank", "Blank"),
    ("contentWithCaption", "Content with caption"),
    ("pictureWithCaption", "Picture with caption"),
];

fn rgb(c: turappt_model::Rgba) -> [f32; 3] {
    [f32::from(c.r) / 255.0, f32::from(c.g) / 255.0, f32::from(c.b) / 255.0]
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to 0..=255 before the cast")]
fn hex([r, g, b]: [f32; 3]) -> String {
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("{:02X}{:02X}{:02X}", c(r), c(g), c(b))
}

/// The template builder: a name and client, colours, fonts, logo and slide furniture, layouts.
pub(crate) mod builder {
    use super::{
        Bind, COLOR_ROWS, COLOR_SLOTS, Context, DialogFields, DialogHost, HostedParamDialog, LAYOUT_ROWS, LAYOUTS, Label, Param, ParamDialog,
        ParamKind, ParamLayout, ParamResult, ParamTab, PreviewState, SlideApp, Value, hex, json, rgb,
    };

    pub(crate) fn open(app: &SlideApp, ctx: &Context, _: &Value) -> HostedParamDialog {
        let theme = turappt_model::Theme::default();
        let manager = app.session.org_templates.library().is_some_and(|l| l.can_manage);
        let mut fields = DialogFields::new();
        fields.set("headingFont", theme.fonts.major.latin.clone());
        fields.set("bodyFont", theme.fonts.minor.latin.clone());
        let colors: Vec<Param> = COLOR_ROWS
            .iter()
            .map(|(key, label)| {
                let slot = COLOR_SLOTS.iter().find(|(k, _)| k == key).map_or(turappt_model::SchemeSlot::Dk1, |(_, s)| *s);
                Param::new(*key, crate::i18n::t(label), ParamKind::color(Some(rgb(theme.colors.get(slot)))))
            })
            .collect();
        let placements = vec![
            ("topRight".to_string(), Label::from(tl!("Top right"))),
            ("topLeft".to_string(), Label::from(tl!("Top left"))),
            ("bottomRight".to_string(), Label::from(tl!("Bottom right"))),
            ("bottomLeft".to_string(), Label::from(tl!("Bottom left"))),
        ];
        let mut furniture = vec![
            Param::new("logo", tl!("Logo picture (PNG or JPEG file)"), ParamKind::text("")).hint(tl!("Path to the logo file")),
            Param::new("placement", tl!("Logo placement"), ParamKind::choice(placements, Some("topRight".into()))),
            Param::new("onTitle", tl!("Logo on the title slide"), ParamKind::bool(true)),
            Param::new("useTitleBackground", tl!("Colour the title slide's background"), ParamKind::bool(false)),
            Param::new(
                "titleBackground",
                tl!("Title slide background"),
                ParamKind::color(Some(rgb(theme.colors.get(turappt_model::SchemeSlot::Accent1)))),
            ),
            Param::new("footer", tl!("Footer text"), ParamKind::text("")),
            Param::new("confidentiality", tl!("Confidentiality line"), ParamKind::text("")),
            Param::new("slideNumbers", tl!("Slide numbers"), ParamKind::bool(true)),
            Param::new("date", tl!("Date"), ParamKind::bool(false)),
        ];
        if manager {
            furniture.push(Param::new("publish", tl!("Publish to organisation templates"), ParamKind::bool(false)));
            furniture.push(Param::new("category", tl!("Category"), ParamKind::text("")));
        }
        let layouts: Vec<Param> =
            LAYOUT_ROWS.iter().map(|(key, label)| Param::new(format!("layout.{key}"), crate::i18n::t(label), ParamKind::bool(true))).collect();
        let shared = vec![
            Param::new("name", tl!("Template name"), ParamKind::text("")).hint(tl!("Template name")),
            Param::new("client", tl!("Client"), ParamKind::text("")),
        ];
        HostedParamDialog::new(ctx, "templateBuilder", fields, move |fields| {
            let tabs = vec![
                ParamTab::new("Colours", colors.clone()),
                ParamTab::new(
                    "Fonts",
                    vec![
                        Param::new("headingFont", tl!("Heading font"), ParamKind::text("")),
                        Param::new("bodyFont", tl!("Body font"), ParamKind::text("")),
                    ],
                ),
                ParamTab::new("Logo and slides", furniture.clone()),
                ParamTab::new("Layouts", layouts.clone()),
            ];
            ParamDialog::new("templateBuilder", tl!("Template Builder"), shared.clone())
                .tabs(tabs)
                .layout(ParamLayout::Beside)
                .previews(true)
                .caption_column(true)
                .ok_label(Label::from(tl!("Create")))
                .values(Bind::bound(fields))
        })
        .held_ok()
    }

    /// The `template.build` parameters the form's values make.
    pub(crate) fn params(fields: &DialogFields) -> Value {
        let mut colors = serde_json::Map::new();
        for (key, _) in COLOR_ROWS {
            if let Some(c) = fields.color(key) {
                colors.insert((*key).to_string(), json!(hex(c)));
            }
        }
        let layouts: Vec<&str> = LAYOUTS.iter().map(|(k, _)| *k).filter(|k| fields.bool(&format!("layout.{k}")).unwrap_or(true)).collect();
        let mut p = json!({
            "name": fields.text("name").unwrap_or_default().trim(),
            "client": fields.text("client").unwrap_or_default().trim(),
            "colors": colors,
            "headingFont": fields.text("headingFont").unwrap_or_default().trim(),
            "bodyFont": fields.text("bodyFont").unwrap_or_default().trim(),
            "footer": fields.text("footer").unwrap_or_default(),
            "confidentiality": fields.text("confidentiality").unwrap_or_default(),
            "slideNumbers": fields.bool("slideNumbers").unwrap_or(true),
            "date": fields.bool("date").unwrap_or(false),
            "layouts": layouts,
        });
        let logo = fields.text("logo").unwrap_or_default().trim();
        if !logo.is_empty() {
            p["logo"] =
                json!({"path": logo, "placement": fields.text("placement").unwrap_or("topRight"), "onTitle": fields.bool("onTitle").unwrap_or(true)});
        }
        if fields.bool("useTitleBackground").unwrap_or(false)
            && let Some(c) = fields.color("titleBackground")
        {
            p["titleBackground"] = json!(hex(c));
        }
        p
    }

    /// The preview and the checks follow the values.
    pub(crate) fn each_pass(app: &mut SlideApp, ctx: &Context, dialog: &mut HostedParamDialog) {
        let fields = dialog.fields().clone();
        if app.dialogs.template_fields.as_ref() == Some(&fields) {
            return;
        }
        app.dialogs.template_fields = Some(fields.clone());
        let mut p = params(&fields);
        if p["name"].as_str().unwrap_or_default().is_empty() {
            p["name"] = json!("Preview");
        }
        p["dryRun"] = json!(true);
        p["preview"] = json!(true);
        match app.session.execute("template.build", &p) {
            Ok(v) => {
                let notes: Vec<Label> =
                    v["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|w| Label::from(w.to_string())).collect();
                dialog.set_notes(notes);
                let picture =
                    v["preview"][0].as_str().and_then(turappt_engine::cmd::base64_decode).and_then(|png| turappt_render::decode_image(&png));
                match picture {
                    Some(image) => {
                        let size = [image.width() as usize, image.height() as usize];
                        let color = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
                        let tex = ctx.load_texture("template-builder-preview", color, egui::TextureOptions::LINEAR);
                        #[expect(clippy::cast_precision_loss, reason = "preview sizes are small")]
                        let sized = egui::load::SizedTexture::new(tex.id(), egui::vec2(size[0] as f32, size[1] as f32));
                        dialog.set_preview(Some(PreviewState::Ready(sized)));
                        app.dialogs.template_preview = Some(tex);
                    }
                    None => dialog.set_preview(None),
                }
            }
            Err(e) => {
                dialog.set_notes(vec![Label::from(e.to_string())]);
                dialog.set_preview(Some(PreviewState::Failed(Label::from(tl!("No preview")))));
            }
        }
    }

    pub(crate) fn finish(app: &mut SlideApp, result: &ParamResult, _host: &mut DialogHost) -> Result<(), String> {
        let fields = &result.fields;
        let p = params(fields);
        if p["name"].as_str().unwrap_or_default().is_empty() {
            return Err(tl!("Give the template a name.").into());
        }
        app.dialogs.template_fields = None;
        app.dialogs.template_preview = None;
        app.run("template.build", p.clone())?;
        if fields.bool("publish").unwrap_or(false) {
            let publish = json!({"name": p["name"], "client": p["client"], "category": fields.text("category").unwrap_or_default()});
            app.run("templates.org.publish", publish)?;
        } else {
            app.set_status(tl!("The template is open as a new presentation. Save it with File › Save as Template."));
        }
        Ok(())
    }
}

/// Publish the active presentation to the organisation's templates (template managers).
pub(crate) mod publish {
    use super::{
        Bind, Context, DialogFields, DialogHost, HostedParamDialog, Label, Param, ParamDialog, ParamKind, ParamLayout, ParamResult, SlideApp, Value,
        json,
    };

    pub(crate) fn open(app: &SlideApp, ctx: &Context, _: &Value) -> HostedParamDialog {
        let mut fields = DialogFields::new();
        if let Some(d) = app.session.active() {
            fields.set("name", d.title());
        }
        let rows = vec![
            Param::new("name", tl!("Template name"), ParamKind::text("")),
            Param::new("client", tl!("Client"), ParamKind::text("")),
            Param::new("category", tl!("Category"), ParamKind::text("")),
            Param::new("description", tl!("Description"), ParamKind::text("")).multiline(3),
            Param::new("people", tl!("Only these people (emails, comma-separated; empty: everyone)"), ParamKind::text("")),
        ];
        HostedParamDialog::new(ctx, "publishTemplate", fields, move |fields| {
            ParamDialog::new("publishTemplate", tl!("Publish to Organisation Templates"), rows.clone())
                .layout(ParamLayout::Document)
                .caption_column(true)
                .ok_label(Label::from(tl!("Publish")))
                .values(Bind::bound(fields))
        })
        .held_ok()
    }

    pub(crate) fn finish(app: &mut SlideApp, result: &ParamResult, _host: &mut DialogHost) -> Result<(), String> {
        let f = &result.fields;
        let people: Vec<String> =
            f.text("people").unwrap_or_default().split([',', ';', ' ']).map(str::trim).filter(|e| !e.is_empty()).map(str::to_string).collect();
        let mut p = json!({
            "name": f.text("name").unwrap_or_default(),
            "client": f.text("client").unwrap_or_default(),
            "category": f.text("category").unwrap_or_default(),
            "description": f.text("description").unwrap_or_default(),
        });
        if !people.is_empty() {
            p["people"] = json!(people);
        }
        let v = app.run("templates.org.publish", p)?;
        if v.get("published").is_some() {
            app.set_status(tl!("The template is in the organisation's library."));
        }
        Ok(())
    }
}

/// Make a template from this presentation.
pub(crate) mod from_presentation {
    use super::{
        Bind, Context, DialogFields, DialogHost, HostedParamDialog, Label, Param, ParamDialog, ParamKind, ParamLayout, ParamResult, SlideApp, Value,
        json,
    };

    pub(crate) fn open(app: &SlideApp, ctx: &Context, _: &Value) -> HostedParamDialog {
        let mut fields = DialogFields::new();
        let masters = app.session.active().map_or(1, |d| d.doc.masters.len());
        if let Some(d) = app.session.active() {
            fields.set("name", d.title());
        }
        let mut options = vec![("all".to_string(), Label::from(tl!("Every slide master")))];
        options.extend((0..masters).map(|i| (i.to_string(), Label::from(crate::i18n::fmt(tl!("Slide master {n}"), &[("n", &(i + 1).to_string())])))));
        let rows = vec![
            Param::new("name", tl!("Template name"), ParamKind::text("")),
            Param::new("master", tl!("Keep"), ParamKind::choice(options, Some("all".into()))),
            Param::new("keepSlides", tl!("Sample slides to keep"), ParamKind::int(Some(0), Some(50), 0)),
        ];
        HostedParamDialog::new(ctx, "templateFromPresentation", fields, move |fields| {
            ParamDialog::new("templateFromPresentation", tl!("Make a Template from This Presentation"), rows.clone())
                .layout(ParamLayout::Document)
                .caption_column(true)
                .ok_label(Label::from(tl!("Make Template")))
                .values(Bind::bound(fields))
        })
        .held_ok()
    }

    pub(crate) fn finish(app: &mut SlideApp, result: &ParamResult, _host: &mut DialogHost) -> Result<(), String> {
        let f = &result.fields;
        let mut p = json!({"name": f.text("name").unwrap_or_default(), "keepSlides": f.int("keepSlides").unwrap_or(0)});
        if let Some(i) = f.text("master").and_then(|m| m.parse::<u64>().ok()) {
            p["master"] = json!(i);
        }
        app.run("template.fromPresentation", p)?;
        app.set_status(tl!("The template is open as a new presentation without the slides' content. Save it with File › Save as Template."));
        Ok(())
    }
}
