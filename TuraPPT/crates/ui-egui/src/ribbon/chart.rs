use super::arrange::arrange_group;
use super::insert::chart_menu_types;
use super::{Icon, SlideApp, Ui, Value, json};
use craft::menu::ribbon::{Gallery, GalleryFace, GalleryItem, RibbonGroup, RibbonRow};
use craft::ui::buttons::{Arrangement, Button};
use craft::ui::contract::Entry;
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::controls::disclosure::DisclosureGlyph;
use craft::ui::display::Divider;
use craft::ui::list::ThumbAspect;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::runtime::commands;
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
    // A funnel's only axis is its categories', up the side.
    let funnel = c.kind == ChartType::Funnel;
    // On a bar chart the horizontal axis is the value axis.
    let (h_value, v_value) = if c.kind.horizontal() { (true, false) } else { (false, true) };
    let axis_key = |value: bool| if value { "valueAxis" } else { "categoryAxis" };
    let shown = |value: bool| if value { !c.y_hidden } else { !c.x_hidden };
    let title_key = |value: bool| if value { "valueAxisTitle" } else { "categoryAxisTitle" };
    let titled = |value: bool| if value { c.axis_titles.1.is_some() } else { c.axis_titles.0.is_some() };
    if axes || funnel {
        Menu::submenu_row(ui, tl!("Axes"), |ui, _| {
            if funnel {
                element_row(app, ui, id, tl!("Primary Vertical").to_string(), shown(false), json!({ "categoryAxis": !shown(false) }));
                return;
            }
            for (label, value) in [(tl!("Primary Horizontal"), h_value), (tl!("Primary Vertical"), v_value)] {
                element_row(app, ui, id, label.to_string(), shown(value), json!({ axis_key(value): !shown(value) }));
            }
        });
    }
    if axes && classic {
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
    Menu::submenu_row(ui, tl!("Data Labels"), |ui, _| data_labels_menu(app, ui, &c, id));
    if axes && classic {
        Menu::submenu_row(ui, tl!("Data Table"), |ui, _| {
            let keys = c.data_table.map(|t| t.show_keys);
            element_row(app, ui, id, tl!("None").to_string(), keys.is_none(), json!({"dataTable": "none"}));
            element_row(app, ui, id, tl!("With Legend Keys").to_string(), keys == Some(true), json!({"dataTable": "keys"}));
            element_row(app, ui, id, tl!("No Legend Keys").to_string(), keys == Some(false), json!({"dataTable": "noKeys"}));
        });
    }
    if c.series.iter().any(|s| c.series_kind(s).takes_error_bars()) {
        Menu::submenu_row(ui, tl!("Error Bars"), |ui, _| error_bars_menu(app, ui, &c, id));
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
    let line = |k: ChartType| matches!(k, ChartType::Line | ChartType::LineMarkers | ChartType::StackedLine);
    let lines = c.series.iter().filter(|s| line(c.series_kind(s))).count();
    let area = c.series.iter().any(|s| matches!(c.series_kind(s), ChartType::Area | ChartType::StackedArea));
    if lines > 0 || area {
        Menu::submenu_row(ui, tl!("Lines"), |ui, _| {
            element_row(app, ui, id, tl!("None").to_string(), !c.drop_lines && !c.hi_low_lines, json!({"dropLines": false, "highLowLines": false}));
            element_row(app, ui, id, tl!("Drop Lines").to_string(), c.drop_lines, json!({"dropLines": !c.drop_lines}));
            if lines > 0 {
                element_row(app, ui, id, tl!("High-Low Lines").to_string(), c.hi_low_lines, json!({"highLowLines": !c.hi_low_lines}));
            }
        });
    }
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
    if lines >= 2 || c.kind == ChartType::Stock {
        Menu::submenu_row(ui, tl!("Up/Down Bars"), |ui, _| {
            element_row(app, ui, id, tl!("None").to_string(), !c.up_down_bars, json!({"upDownBars": false}));
            element_row(app, ui, id, tl!("Up/Down Bars").to_string(), c.up_down_bars, json!({"upDownBars": true}));
        });
    }
}

/// Add Chart Element › Data Labels: none, each place the chart's types take, or callouts.
fn data_labels_menu(app: &mut SlideApp, ui: &mut Ui, c: &Chart, id: u32) {
    element_row(app, ui, id, tl!("None").to_string(), !c.data_labels, json!({"dataLabels": false}));
    let mut places: Vec<&str> = vec![];
    for s in &c.series {
        for p in c.series_kind(s).label_positions() {
            if !places.contains(p) {
                places.push(p);
            }
        }
    }
    if places.is_empty() {
        element_row(app, ui, id, tl!("Show").to_string(), c.data_labels && !c.label_callout, json!({"dataLabels": true}));
    }
    // PowerPoint's order: centre, inside end, inside base, outside end, best fit; left, right, above, below.
    let order = ["ctr", "inEnd", "inBase", "outEnd", "bestFit", "l", "r", "t", "b"];
    places.sort_by_key(|p| order.iter().position(|o| o == p));
    for p in places {
        let label = match p {
            "ctr" => tl!("Center"),
            "inEnd" => tl!("Inside End"),
            "inBase" => tl!("Inside Base"),
            "outEnd" => tl!("Outside End"),
            "bestFit" => tl!("Best Fit"),
            "l" => tl!("Left"),
            "r" => tl!("Right"),
            "t" => tl!("Above"),
            _ => tl!("Below"),
        };
        let on = c.data_labels && !c.label_callout && c.label_pos.as_deref() == Some(p);
        element_row(app, ui, id, label.to_string(), on, json!({"dataLabels": p}));
    }
    if !c.kind.is_chartex() {
        element_row(app, ui, id, tl!("Data Callout").to_string(), c.data_labels && c.label_callout, json!({"dataLabels": "callout"}));
    }
}

/// Add Chart Element › Error Bars: the kind, then the direction and end style of the bars there are.
fn error_bars_menu(app: &mut SlideApp, ui: &mut Ui, c: &Chart, id: u32) {
    let first = c.series.iter().find_map(|s| s.error_bars.as_ref());
    let kind = first.map(|e| e.val_type.as_str());
    element_row(app, ui, id, tl!("None").to_string(), first.is_none(), json!({"errorBars": "none"}));
    for (label, name, val) in [
        (tl!("Standard Error"), "standardError", "stdErr"),
        (tl!("Percentage"), "percentage", "percentage"),
        (tl!("Standard Deviation"), "standardDeviation", "stdDev"),
        (tl!("Fixed Value"), "fixed", "fixedVal"),
    ] {
        element_row(app, ui, id, label.to_string(), kind == Some(val), json!({"errorBars": name}));
    }
    let Some(e) = first else { return };
    Divider::horizontal().show(ui);
    for (label, dir) in [(tl!("Both"), "both"), (tl!("Plus"), "plus"), (tl!("Minus"), "minus")] {
        element_row(app, ui, id, label.to_string(), e.bar_type == dir, json!({"errorDirection": dir}));
    }
    Divider::horizontal().show(ui);
    element_row(app, ui, id, tl!("Cap").to_string(), e.end_cap, json!({"errorEndStyle": "cap"}));
    element_row(app, ui, id, tl!("No Cap").to_string(), !e.end_cap, json!({"errorEndStyle": "noCap"}));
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
    chart_styles_group(app, row);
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

/// Chart Design › Chart Styles: Change Colors' palettes and a gallery of the selected chart drawn in
/// each look.
fn chart_styles_group(app: &mut SlideApp, row: &mut RibbonRow<'_>) {
    use turappt_model::chart_style::{PALETTES, STYLES};
    let selected = app.session.active().and_then(|doc| {
        let slide = doc.selection.slide;
        doc.selected_shapes().into_iter().find_map(|shape| match &shape.kind {
            turappt_model::ShapeKind::Chart(c) => Some((doc.doc.clone(), slide, shape.clone(), (**c).clone())),
            _ => None,
        })
    });
    let (palette, current) = selected.as_ref().map_or((String::new(), None), |(_, _, _, c)| (c.palette.clone(), c.chart_style));
    let id = selected.as_ref().map(|(_, _, shape, _)| shape.id.0);
    row.group(RibbonGroup::new("chart.styles", tl!("Chart Styles"), Icon::QuickStyles.id().into()), |ui| {
        let opener = Button::new(tl!("Change Colors"))
            .icon(Icon::ChangeChartType.id())
            .arrangement(Arrangement::Stacked)
            .trailing_icon(DisclosureGlyph::menu_button())
            .enabled(commands::resolve(ui.ctx(), CommandRef::new("chart.colors")).enabled)
            .show(ui);
        let mut entries = Vec::new();
        for (key, label) in PALETTES {
            if key == "monochrome1" {
                entries.push(Entry::separator());
                entries.push(Entry::heading(tl!("Monochromatic")));
            }
            entries.push(Entry::new(key, crate::i18n::t(label)).checked(palette == key));
        }
        if let Some(picked) = Menu::new(tl!("Change Colors")).values().opened_by(&opener.response, Trigger::Click).pick(ui, &entries).picked {
            let _ = app.run("chart.colors", json!({"id": id, "palette": picked}));
        }
        let thumbs = super::chart_thumbs::thumbnails(ui.ctx());
        let Some((doc, slide, shape, chart)) = &selected else {
            // No chart: the gallery has nothing to draw, and its command is greyed.
            Button::command(CommandRef::with_params("chart.style", json!({"style": 1})))
                .icon(Icon::QuickStyles.id())
                .label(tl!("Chart Styles"))
                .arrangement(Arrangement::Stacked)
                .show(ui);
            return;
        };
        let pictures = super::chart_thumbs::ChartThumbs::new(doc, *slide, shape, chart);
        let items: Vec<GalleryItem<'_, u32>> = STYLES
            .iter()
            .map(|(n, label)| GalleryItem {
                key: *n,
                label: crate::i18n::t(label).into(),
                face: GalleryFace::rendered(pictures.key(*n), &thumbs, &pictures).checker(false),
            })
            .collect();
        let out = Gallery::<u32>::new(tl!("Chart Styles"), &items, current.as_ref()).tiles(6, 3).aspect(ThumbAspect::new(56, 40)).show(ui);
        if let Some(n) = out.picked {
            let _ = app.run("chart.style", json!({"id": id, "style": n}));
        }
    });
}
