use super::arrange::arrange_group;
use super::insert::chart_menu_types;
use super::{Icon, SlideApp, Ui, Value, json};
use craft::menu::ribbon::{RibbonGroup, RibbonRow};
use craft::ui::buttons::{Arrangement, Button};
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::controls::disclosure::DisclosureGlyph;
use craft::ui::display::Divider;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::runtime::commands::CommandRef;
use turappt_model::chart::{Chart, ChartType, TrendlineType};

/// The selected chart and its shape id.
fn selected_chart(app: &SlideApp) -> Option<(Chart, u32)> {
    let doc = app.session.active()?;
    doc.selected_shapes().into_iter().find_map(|shape| match &shape.kind {
        turappt_model::ShapeKind::Chart(c) => Some(((**c).clone(), shape.id.0)),
        _ => None,
    })
}

/// A checked row of Add Chart Element that runs `chart.options` with `params` on chart `id`.
fn element_row(app: &mut SlideApp, ui: &mut Ui, id: u32, label: String, on: bool, mut params: Value) {
    params["id"] = json!(id);
    if MenuItem::new(label).check(on).keep_open(true).show(ui).ran {
        let _ = app.run("chart.options", params);
    }
}

/// PowerPoint's Add Chart Element menu: each element of the selected chart, on or off or placed.
/// Charts without axes (pie, doughnut, funnel, treemap, sunburst) offer only the title, labels
/// and legend.
fn chart_elements_menu(app: &mut SlideApp, ui: &mut Ui) {
    let Some((c, id)) = selected_chart(app) else {
        MenuItem::new(tl!("Select a chart first.")).show(ui);
        return;
    };
    let axes =
        !matches!(c.kind, ChartType::Pie | ChartType::Doughnut | ChartType::Funnel | ChartType::Treemap | ChartType::Sunburst | ChartType::RegionMap);
    let classic = !c.kind.is_chartex();
    // On a bar chart the horizontal axis is the value axis.
    let (h_value, v_value) = if c.kind.horizontal() { (true, false) } else { (false, true) };
    let axis_key = |value: bool| if value { "valueAxis" } else { "categoryAxis" };
    let shown = |value: bool| if value { !c.y_hidden } else { !c.x_hidden };
    let title_key = |value: bool| if value { "valueAxisTitle" } else { "categoryAxisTitle" };
    let titled = |value: bool| if value { c.axis_titles.1.is_some() } else { c.axis_titles.0.is_some() };
    if axes && classic {
        Menu::submenu_row(ui, tl!("Axes"), |ui, _| {
            for (label, value) in [(tl!("Primary Horizontal"), h_value), (tl!("Primary Vertical"), v_value)] {
                element_row(app, ui, id, label.to_string(), shown(value), json!({ axis_key(value): !shown(value) }));
            }
        });
        Menu::submenu_row(ui, tl!("Axis Titles"), |ui, _| {
            for (label, value) in [(tl!("Primary Horizontal"), h_value), (tl!("Primary Vertical"), v_value)] {
                element_row(app, ui, id, label.to_string(), titled(value), json!({ title_key(value): !titled(value) }));
            }
        });
    }
    Menu::submenu_row(ui, tl!("Chart Title"), |ui, _| {
        element_row(app, ui, id, tl!("None").to_string(), c.title.is_none(), json!({"title": null}));
        let title = c.title.clone().unwrap_or_else(|| tl!("Chart Title").to_string());
        element_row(app, ui, id, tl!("Above Chart").to_string(), c.title.is_some(), json!({"title": title}));
    });
    Menu::submenu_row(ui, tl!("Data Labels"), |ui, _| {
        element_row(app, ui, id, tl!("None").to_string(), !c.data_labels, json!({"dataLabels": false}));
        element_row(app, ui, id, tl!("Show").to_string(), c.data_labels, json!({"dataLabels": true}));
    });
    if axes && classic {
        Menu::submenu_row(ui, tl!("Data Table"), |ui, _| {
            let keys = c.data_table.map(|t| t.show_keys);
            element_row(app, ui, id, tl!("None").to_string(), keys.is_none(), json!({"dataTable": "none"}));
            element_row(app, ui, id, tl!("With Legend Keys").to_string(), keys == Some(true), json!({"dataTable": "keys"}));
            element_row(app, ui, id, tl!("No Legend Keys").to_string(), keys == Some(false), json!({"dataTable": "noKeys"}));
        });
    }
    if axes {
        Menu::submenu_row(ui, tl!("Gridlines"), |ui, _| {
            element_row(app, ui, id, tl!("Primary Major Horizontal").to_string(), c.gridlines, json!({"gridlines": !c.gridlines}));
            if classic {
                element_row(
                    app,
                    ui,
                    id,
                    tl!("Primary Minor Horizontal").to_string(),
                    c.minor_gridlines,
                    json!({"minorGridlines": !c.minor_gridlines}),
                );
            }
        });
    }
    Menu::submenu_row(ui, tl!("Legend"), |ui, _| {
        let at = c.legend.as_deref();
        element_row(app, ui, id, tl!("None").to_string(), at.is_none(), json!({"legend": null}));
        for (label, pos) in [(tl!("Right"), "r"), (tl!("Top"), "t"), (tl!("Left"), "l"), (tl!("Bottom"), "b")] {
            element_row(app, ui, id, label.to_string(), at == Some(pos), json!({"legend": pos}));
        }
    });
    let trend_kinds =
        [ChartType::Column, ChartType::Bar, ChartType::Line, ChartType::LineMarkers, ChartType::Area, ChartType::Scatter, ChartType::Bubble];
    if c.series.iter().any(|s| trend_kinds.contains(&c.series_kind(s))) {
        Menu::submenu_row(ui, tl!("Trendline"), |ui, _| {
            let first = c.series.iter().flat_map(|s| s.trendlines.first()).next();
            let is = |kind: TrendlineType, forecast: bool| first.is_some_and(|t| t.kind == kind && t.forward.is_some_and(|f| f > 0.0) == forecast);
            element_row(app, ui, id, tl!("None").to_string(), first.is_none(), json!({"trendline": "none"}));
            for (label, name, on) in [
                (tl!("Linear"), "linear", is(TrendlineType::Linear, false)),
                (tl!("Exponential"), "exp", is(TrendlineType::Exp, false)),
                (tl!("Linear Forecast"), "linearForecast", is(TrendlineType::Linear, true)),
                (tl!("Moving Average"), "movingAvg", is(TrendlineType::MovingAvg, false)),
            ] {
                element_row(app, ui, id, label.to_string(), on, json!({"trendline": name}));
            }
        });
    }
}

/// Opens the chart's editing and arrangement groups.
pub(crate) fn chart_design(app: &mut SlideApp, row: &mut RibbonRow<'_>) {
    row.group(RibbonGroup::new("chart.layouts", tl!("Chart Layouts"), Icon::ChartElements.id().into()), |ui| {
        let opener = Button::new(tl!("Add Chart Element"))
            .icon(Icon::ChartElements.id())
            .arrangement(Arrangement::Stacked)
            .trailing_icon(DisclosureGlyph::menu_button())
            .show(ui);
        Menu::new(tl!("Add Chart Element")).opened_by(&opener.response, Trigger::Click).show(ui, |ui, _| chart_elements_menu(app, ui));
    });
    row.group(RibbonGroup::new("chart.design", tl!("Chart"), Icon::ChangeChartType.id().into()), |ui| {
        let opener = Button::new(tl!("Change Chart Type"))
            .icon(Icon::ChangeChartType.id())
            .arrangement(Arrangement::Stacked)
            .trailing_icon(DisclosureGlyph::menu_button())
            .show(ui);
        Menu::new(tl!("Change Chart Type")).opened_by(&opener.response, Trigger::Click).show(ui, |ui, cx| {
            let id = app.session.active().and_then(|d| d.selection.shapes.first().copied());
            for kind in chart_menu_types() {
                let Some(kind) = kind else {
                    Divider::horizontal().show(ui);
                    continue;
                };
                let mut params = json!({"type": format!("{kind:?}")});
                if let Some(id) = id {
                    params["id"] = json!(id.0);
                }
                if MenuItem::command(CommandRef::with_params("chart.type", params)).label(kind.label()).show(ui).ran {
                    cx.request_close();
                }
            }
        });
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "chartData"})))
            .icon(Icon::EditData.id())
            .label(tl!("Edit Data"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
    arrange_group(app, row);
}
