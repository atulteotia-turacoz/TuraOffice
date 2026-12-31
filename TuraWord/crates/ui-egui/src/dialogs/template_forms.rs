//! File › New › Template builder and File › Save As › Publish to organisation templates. Each
//! dialog's OK runs one engine command (`file.buildTemplate`, `file.publishTemplate`), so agents
//! and the CLI get the same result without the dialogs.

use egui::Context;
use serde_json::{Value, json};

use craft::ui::contract::Bind;
use craft::ui::dialog::DialogId;
use craft::ui::patterns::form_dialogs::{DialogFields, HostedParamDialog, Param, ParamDialog, ParamKind, ParamResult};
use craft::ui::runtime::env::Label;

use super::host::Settle;
use super::simple_forms::{open_hosted, settle_with};
use crate::WordApp;

/// The dialog keys.
pub(crate) const BUILDER: &str = "templateBuilder";
pub(crate) const PUBLISH: &str = "publishTemplate";

/// Opens the dialog `name` when it is one of this file's.
pub(crate) fn open(app: &mut WordApp, name: &str, _params: &Value, parent: Option<DialogId>) -> Option<DialogId> {
    let ctx = app.ctx.clone().unwrap_or_default();
    match name {
        BUILDER => Some(open_builder(app, &ctx, parent)),
        PUBLISH => Some(open_publish(app, &ctx, parent)),
        _ => None,
    }
}

fn options(list: &[(&str, &str)]) -> Vec<(String, Label)> {
    list.iter().map(|(id, name)| ((*id).to_string(), Label::from(tl!(name).to_string()))).collect()
}

fn text(key: &str, name: &str, chars: usize) -> Param {
    Param::new(key, tl!(name).to_string(), ParamKind::text("")).max_chars(chars).field_chars(38)
}

/// The colour as `RRGGBB`.
fn hex(rgb: [f32; 3]) -> String {
    let c = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("{:02X}{:02X}{:02X}", c(rgb[0]), c(rgb[1]), c(rgb[2]))
}

fn open_builder(app: &mut WordApp, ctx: &Context, parent: Option<DialogId>) -> DialogId {
    let fields = DialogFields::from_pairs([("name", "")]);
    let dialog = HostedParamDialog::new(ctx, BUILDER, fields, |fields| {
        let ready = fields.text("name").is_some_and(|s| !s.trim().is_empty());
        let starters: Vec<(&str, &str)> = turaword_engine::cmd::template_builder::STARTERS.to_vec();
        let params = vec![
            Param::section(Label::from(tl!("Template").to_string())),
            text("name", "Template name", 200),
            text("client", "Client or brand", 100),
            text("category", "Category", 60),
            Param::section(Label::from(tl!("Colours and fonts").to_string())),
            Param::new("primary", tl!("Primary colour").to_string(), ParamKind::color(Some([0.12, 0.35, 0.48]))),
            Param::new("secondary", tl!("Secondary colour").to_string(), ParamKind::color(None)),
            Param::new("accent", tl!("Accent colour").to_string(), ParamKind::color(None)),
            text("headingFont", "Heading font", 64),
            text("bodyFont", "Body font", 64),
            Param::section(Label::from(tl!("Page").to_string())),
            Param::new("size", tl!("Paper size").to_string(), ParamKind::choice(options(&[("A4", "A4"), ("Letter", "Letter")]), Some("A4".into()))),
            Param::new("margins", tl!("Margins (pt)").to_string(), ParamKind::number(Some(18.0), Some(216.0), 72.0, 6.0, 0)),
            Param::section(Label::from(tl!("Header and footer").to_string())),
            text("logo", "Logo picture file", 1000).hint(Label::from(tl!("A PNG or JPEG file on this computer; leave empty for none.").to_string())),
            Param::new(
                "logoPages",
                tl!("Logo on").to_string(),
                ParamKind::choice(options(&[("first", "The first page only"), ("all", "Every page")]), Some("first".into())),
            ),
            Param::new(
                "logoAlign",
                tl!("Logo position").to_string(),
                ParamKind::choice(options(&[("left", "Left"), ("center", "Centre"), ("right", "Right")]), Some("right".into())),
            ),
            text("header", "Running header text", 1000),
            text("confidentiality", "Confidentiality line", 1000),
            text("code", "Document code", 200),
            Param::new("pageNumbers", tl!("Page numbers (Page X of Y)").to_string(), ParamKind::bool(true)),
            Param::section(Label::from(tl!("Content").to_string())),
            Param::new("cover", tl!("Cover page with title, subtitle, version, date and author fields").to_string(), ParamKind::bool(true)),
            Param::new("headingNumbers", tl!("Numbered headings (1, 1.1, 1.1.1)").to_string(), ParamKind::bool(false)),
            Param::new("tableStyle", tl!("A table style in the template's colours").to_string(), ParamKind::bool(true)),
            Param::new("starter", tl!("Starter content").to_string(), ParamKind::choice(options(&starters), Some("none".into()))),
        ];
        ParamDialog::command(BUILDER, tl!("Template Builder").to_string(), params)
            .ok_label(Label::from(tl!("Create")))
            .ok_enabled(ready)
            .footer_note(Label::from(tl!("The template opens as a new document. Save it with File › Save As › Save as Word Template.")))
            .values(Bind::bound(fields))
            .alt_resets(false)
    });
    open_hosted(app, parent, dialog, settle_builder)
}

/// The `file.buildTemplate` parameters the builder's fields make.
pub(crate) fn builder_params(result: &ParamResult) -> Value {
    let f = &result.fields;
    let t = |k: &str| f.text(k).unwrap_or_default().trim().to_string();
    let mut colors = serde_json::Map::new();
    for key in ["primary", "secondary", "accent"] {
        if let Some(c) = f.color(key) {
            colors.insert(key.into(), json!(hex(c)));
        }
    }
    let mut v = json!({
        "name": t("name"),
        "colors": colors,
        "page": {"size": f.text("size").unwrap_or("A4"), "margins": f.number("margins").unwrap_or(72.0)},
        "footer": {"pageNumbers": f.bool("pageNumbers").unwrap_or(true)},
        "cover": f.bool("cover").unwrap_or(true),
        "headingNumbers": f.bool("headingNumbers").unwrap_or(false),
        "tableStyle": f.bool("tableStyle").unwrap_or(true),
        "starter": f.text("starter").unwrap_or("none"),
    });
    let put = |v: &mut Value, path: &[&str], value: String| {
        if value.is_empty() {
            return;
        }
        let mut at = v;
        for key in &path[..path.len() - 1] {
            if at.get(*key).is_none() {
                at[*key] = json!({});
            }
            at = &mut at[*key];
        }
        at[path[path.len() - 1]] = json!(value);
    };
    put(&mut v, &["client"], t("client"));
    put(&mut v, &["category"], t("category"));
    put(&mut v, &["fonts", "heading"], t("headingFont"));
    put(&mut v, &["fonts", "body"], t("bodyFont"));
    put(&mut v, &["header"], t("header"));
    put(&mut v, &["footer", "confidentiality"], t("confidentiality"));
    put(&mut v, &["footer", "documentCode"], t("code"));
    let logo = t("logo");
    if !logo.is_empty() {
        v["logo"] = json!({"path": logo, "pages": f.text("logoPages").unwrap_or("first"), "align": f.text("logoAlign").unwrap_or("right")});
    }
    v
}

fn settle_builder(app: &mut WordApp, _: &Context, id: DialogId) -> Settle {
    settle_with(app, id, |app, result| {
        app.run("file.buildTemplate", builder_params(result))?;
        app.ui.backstage = false;
        app.canvas.focus_page_after_pass();
        Ok(())
    })
}

fn open_publish(app: &mut WordApp, ctx: &Context, parent: Option<DialogId>) -> DialogId {
    let name = app.title_stem();
    let fields = DialogFields::from_pairs([("name", name.as_str())]);
    let dialog = HostedParamDialog::new(ctx, PUBLISH, fields, |fields| {
        let ready = fields.text("name").is_some_and(|s| !s.trim().is_empty());
        let params = vec![
            text("name", "Template name", 200),
            text("client", "Client or brand", 100),
            text("category", "Category", 60),
            text("description", "Description", 1000),
            text("people", "Only these people (emails, separated by commas)", 4000)
                .hint(Label::from(tl!("Leave empty to share it with everyone in the organisation who uses TuraWord.").to_string())),
            Param::new("thumbnail", tl!("Show a picture of page 1 in the gallery").to_string(), ParamKind::bool(true)),
        ];
        ParamDialog::command(PUBLISH, tl!("Publish to Organisation Templates").to_string(), params)
            .ok_label(Label::from(tl!("Publish")))
            .ok_enabled(ready)
            .footer_note(Label::from(tl!("The document is uploaded as a .dotx template to your organisation's library on the TuraOffice server.")))
            .values(Bind::bound(fields))
            .alt_resets(false)
    });
    open_hosted(app, parent, dialog, settle_publish)
}

/// The `file.publishTemplate` parameters the publish dialog's fields make.
pub(crate) fn publish_params(result: &ParamResult) -> Value {
    let f = &result.fields;
    let t = |k: &str| f.text(k).unwrap_or_default().trim().to_string();
    let people: Vec<String> = t("people").split([',', ';']).map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    let mut v = json!({"name": t("name"), "client": t("client"), "category": t("category"), "description": t("description"), "thumbnail": f.bool("thumbnail").unwrap_or(true)});
    if !people.is_empty() {
        v["people"] = json!(people);
    }
    v
}

fn settle_publish(app: &mut WordApp, _: &Context, id: DialogId) -> Settle {
    settle_with(app, id, |app, result| app.run("file.publishTemplate", publish_params(result)).map(|_| ()))
}
