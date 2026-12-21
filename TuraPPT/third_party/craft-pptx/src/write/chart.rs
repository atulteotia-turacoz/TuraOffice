//! Charts: the parts an unchanged chart carried (workbook, styles, colours), written back under
//! fresh names, and the workbook an edited or new chart gets in their place.

use craft_drawingml::chart::write::sidecar_part;
pub(crate) use craft_drawingml::chart::write::{chart_xml, chart_xml_with_workbook_at, chartex_part};
use craft_xml::Writer;

use crate::chart::{Chart, ChartType};

/// A fresh name for a kept part: `ppt/<folder>/keptN.<ext>`. The writer generates no `kept…`
/// names and `n` is unique within the package, so a kept part never lands on (or duplicates) a
/// part the writer makes, whatever the source file called it.
fn kept_name(original: &str, n: u32) -> String {
    let norm = craft_opc::normalize(original);
    let area = norm.split('/').nth(1).unwrap_or("embeddings");
    let area = if matches!(area, "embeddings" | "charts" | "drawings" | "media") { area } else { "embeddings" };
    let file = craft_opc::file_of(&norm);
    let ext = file
        .rsplit_once('.')
        .map(|(_, e)| e)
        .filter(|e| !e.is_empty() && e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("bin");
    format!("ppt/{area}/kept{n}.{ext}")
}

/// Write an unchanged chart's own relationships and the parts they reach. Each kept part is
/// written under a fresh name ([`kept_name`]) and the relationships between kept parts are
/// rewritten to those names; a relationship to anything that was not kept is dropped.
/// `n_kept` numbers kept parts across the package.
pub fn write_kept(pkg: &mut craft_opc::PackageOut, chart_name: &str, c: &Chart, n_kept: &mut u32) {
    use std::collections::HashMap;

    use craft_opc::{RelOut, RelsOut, normalize as norm, relative, rels_path};

    if c.kept.rels.is_empty() {
        return;
    }
    // Original part name (normalized) → the name written.
    let mut names: HashMap<String, String> = HashMap::new();
    for p in c.kept.parts.iter().filter(|p| kept_payload(&p.name)) {
        let key = norm(&p.name);
        if names.contains_key(&key) {
            continue;
        }
        *n_kept += 1;
        let new = kept_name(&p.name, *n_kept);
        let ct = if !p.content_type.is_empty() { p.content_type.clone() } else { crate::mime_for(&p.name).to_string() };
        // An override per part: a kept part never sets the package-wide default for its extension.
        pkg.xml_part(&new, &ct, p.bytes.clone());
        names.insert(key, new);
    }
    let mut rels = RelsOut::default();
    for r in &c.kept.rels {
        if r.external {
            rels.items.push(RelOut { id: r.id.clone(), ty: r.rel_type.clone(), target: r.target.clone(), external: true });
        } else if let Some(new) = names.get(&norm(&r.part)) {
            rels.items.push(RelOut { id: r.id.clone(), ty: r.rel_type.clone(), target: relative(chart_name, new), external: false });
        } else {
            log::warn!("pptx: chart relationship {} has no kept part; dropped", r.id);
        }
    }
    pkg.rels(chart_name, &rels);
    let mut parts_by_norm = std::collections::HashMap::new();
    for p in &c.kept.parts {
        parts_by_norm.entry(norm(&p.name)).or_insert(p);
    }
    let mut seen_payloads = std::collections::HashSet::new();
    // The kept parts' own relationships, pointed at the new names.
    for p in c.kept.parts.iter().filter(|p| kept_payload(&p.name)) {
        let norm_name = norm(&p.name);
        if !seen_payloads.insert(norm_name.clone()) {
            continue;
        }
        let Some(new_source) = names.get(&norm_name) else { continue };
        let rp = norm(&rels_path(&p.name));
        let Some(rels_part) = parts_by_norm.get(&rp) else { continue };
        let mut out = RelsOut::default();
        for r in craft_opc::Rels::parse(&rels_part.bytes, &p.name).list {
            if r.external {
                out.items.push(RelOut { id: r.id, ty: r.ty, target: r.target_raw, external: true });
            } else if let Some(new) = names.get(&norm(&r.target)) {
                out.items.push(RelOut { id: r.id, ty: r.ty, target: relative(new_source, new), external: false });
            } else {
                log::warn!("pptx: relationship {} of kept chart part {} has no kept target; dropped", r.id, p.name);
            }
        }
        pkg.rels(new_source, &out);
    }
}

/// The style and colour parts of a chart written from the model (`n` numbers them): the colour
/// palette always, the look when one was picked. Their relationships go into `rels`. The plain
/// chart standing in for an Office 2016 chart (`chartEx`) gets none: it is only a fallback.
pub fn write_style_parts(pkg: &mut craft_opc::PackageOut, chart_name: &str, c: &Chart, n: u32, rels: &mut craft_opc::RelsOut) {
    if c.kind.is_chartex() {
        return;
    }
    use craft_drawingml::chart::styleparts::{CT_CHART_COLORS, CT_CHART_STYLE, RT_CHART_COLORS, RT_CHART_STYLE, chart_style_xml, color_style_xml};
    if let Some(look) = c.chart_style {
        let style = format!("ppt/charts/style{n}.xml");
        pkg.xml_part(&style, CT_CHART_STYLE, chart_style_xml(c, look));
        rels.add_new(RT_CHART_STYLE, &craft_opc::relative(chart_name, &style), false);
    }
    let colors = format!("ppt/charts/colors{n}.xml");
    pkg.xml_part(&colors, CT_CHART_COLORS, color_style_xml(&c.palette));
    rels.add_new(RT_CHART_COLORS, &craft_opc::relative(chart_name, &colors), false);
}

/// A kept part to write itself (relationships parts are rewritten from the relationships).
fn kept_payload(name: &str) -> bool {
    !name.to_ascii_lowercase().ends_with(".rels") && sidecar_part(name)
}

const NS_SHEET: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const CT_SHEET_MAIN: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
const CT_WORKSHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const CT_STYLES: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml";
const CT_SHARED_STRINGS: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml";
/// Most cells an embedded workbook is written with; a larger chart is saved without one.
const MAX_BOOK_CELLS: usize = 1_000_000;

/// A sheet cell being written.
enum Cell<'a> {
    Text(&'a str),
    Number(f64),
}

/// Excel's column letters for a 0-based column (`0` → `A`, `26` → `AA`).
fn column_name(mut i: usize) -> String {
    let mut out = Vec::new();
    loop {
        out.push(b'A' + (i % 26) as u8);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// The embedded workbook (`.xlsx`) PowerPoint's Edit Data opens for an edited or new chart: one
/// sheet, `Sheet1`, laid out the way [`chart_xml_with_workbook_at`] points the series at it. Row 1
/// holds the series names from column B; column A the categories (a scatter chart's X values)
/// from row 2; each series' values sit under its name. `None` for charts whose data has no such
/// grid (bubble sizes, the Office 2016 types) or too many cells.
pub fn chart_workbook(c: &Chart) -> Option<Vec<u8>> {
    if c.kind.is_chartex() || c.kind == ChartType::Bubble || c.series.iter().any(|s| s.kind == Some(ChartType::Bubble)) {
        return None;
    }
    let scatter = c.kind == ChartType::Scatter;
    let rows = c.series.iter().map(|s| s.values.len()).chain(std::iter::once(c.categories.len())).max().unwrap_or(0);
    if rows.saturating_add(1).saturating_mul(c.series.len() + 1) > MAX_BOOK_CELLS {
        return None;
    }
    let first_x = c.series.first().map(|s| s.x_values.as_slice()).unwrap_or_default();
    let numeric_categories = c.category_format.is_some();
    let mut strings: Vec<&str> = Vec::new();
    let mut index: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut sheet = Writer::document();
    sheet.open("worksheet", &[("xmlns", NS_SHEET)]);
    let last = format!("{}{}", column_name(c.series.len()), rows + 1);
    sheet.tag("dimension").attr("ref", format!("A1:{last}")).empty();
    sheet.open("sheetData", &[]);
    for r in 0..=rows {
        let cells: Vec<Option<Cell<'_>>> = if r == 0 {
            std::iter::once(None).chain(c.series.iter().map(|s| Some(Cell::Text(s.name.as_str())))).collect()
        } else {
            let head = if scatter {
                // Without X values PowerPoint numbers the points 1, 2, 3…
                if first_x.is_empty() { Some(Cell::Number(r as f64)) } else { first_x.get(r - 1).copied().flatten().map(Cell::Number) }
            } else {
                c.categories.get(r - 1).map(|t| match t.trim().parse::<f64>() {
                    Ok(v) if numeric_categories && v.is_finite() => Cell::Number(v),
                    _ => Cell::Text(t.as_str()),
                })
            };
            std::iter::once(head).chain(c.series.iter().map(|s| s.values.get(r - 1).copied().flatten().map(Cell::Number))).collect()
        };
        sheet.tag("row").attr("r", r + 1).open();
        for (col, cell) in cells.into_iter().enumerate() {
            let at = format!("{}{}", column_name(col), r + 1);
            match cell {
                Some(Cell::Text(t)) if !t.is_empty() => {
                    let n = *index.entry(t).or_insert_with(|| {
                        strings.push(t);
                        strings.len() - 1
                    });
                    sheet.tag("c").attr("r", at).attr("t", "s").open();
                    sheet.tag("v").text(&n.to_string());
                    sheet.close();
                }
                Some(Cell::Number(v)) if v.is_finite() => {
                    sheet.tag("c").attr("r", at).open();
                    sheet.tag("v").text(&v.to_string());
                    sheet.close();
                }
                _ => {}
            }
        }
        sheet.close();
    }
    sheet.close();
    sheet.close();

    let mut shared = Writer::document();
    shared.open("sst", &[("xmlns", NS_SHEET)]);
    for t in &strings {
        shared.open("si", &[]);
        // Leading or trailing spaces are kept only with xml:space.
        if t.trim() != *t {
            shared.tag("t").attr("xml:space", "preserve").text(t);
        } else {
            shared.tag("t").text(t);
        }
        shared.close();
    }
    shared.close();

    let mut book = Writer::document();
    book.tag("workbook").attr("xmlns", NS_SHEET).attr("xmlns:r", craft_drawingml::ns::NS_R).open();
    book.open("sheets", &[]);
    book.tag("sheet").attr("name", "Sheet1").attr("sheetId", 1).attr("r:id", "rId1").empty();
    book.close();
    book.close();

    let mut styles = Writer::document();
    styles.open("styleSheet", &[("xmlns", NS_SHEET)]);
    styles.raw(concat!(
        r#"<fonts count="1"><font><sz val="11"/><name val="Calibri"/><family val="2"/></font></fonts>"#,
        r#"<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>"#,
        r#"<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>"#,
        r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#,
        r#"<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>"#,
        r#"<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>"#,
    ));
    styles.close();

    let mut pkg = craft_opc::PackageOut::default();
    pkg.xml_part("xl/workbook.xml", CT_SHEET_MAIN, book.into_bytes());
    pkg.xml_part("xl/worksheets/sheet1.xml", CT_WORKSHEET, sheet.into_bytes());
    pkg.xml_part("xl/styles.xml", CT_STYLES, styles.into_bytes());
    pkg.xml_part("xl/sharedStrings.xml", CT_SHARED_STRINGS, shared.into_bytes());
    let mut root = craft_opc::RelsOut::default();
    root.add_new("officeDocument", "xl/workbook.xml", false);
    pkg.rels("", &root);
    let mut rels = craft_opc::RelsOut::default();
    rels.add_new("worksheet", "worksheets/sheet1.xml", false);
    rels.add_new("styles", "styles.xml", false);
    rels.add_new("sharedStrings", "sharedStrings.xml", false);
    pkg.rels("xl/workbook.xml", &rels);
    match pkg.finish() {
        Ok(bytes) => Some(bytes),
        Err(e) => {
            log::warn!("pptx: chart workbook not written: {e}");
            None
        }
    }
}

#[cfg(test)]
mod workbook_tests {
    use super::*;

    #[test]
    fn column_names_run_past_z() {
        assert_eq!([0, 1, 25, 26, 27, 51, 52, 701, 702].map(column_name), ["A", "B", "Z", "AA", "AB", "AZ", "BA", "ZZ", "AAA"]);
    }
}
