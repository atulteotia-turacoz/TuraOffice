//! Edit Data on a chart that came with an embedded workbook: the workbook is kept and only the
//! cells of the chart's data are updated, so its other sheets, formulas, styles and tables survive.
//! The data block is the one the chart's formulas named ([`Chart::data_range`]); the new data goes
//! in from the same corner, cells of the old block the new one no longer covers are emptied, the
//! table over the block (if any) is resized, and Excel is asked to recalculate on opening.

use craft_drawingml::chart::range::SheetRange;
use craft_opc::Package;
use craft_xml::{El, Local, Node};

use crate::chart::{Chart, ChartType};

/// Most cells an update writes; a larger chart gets a fresh workbook instead.
const MAX_CELLS: usize = 1_000_000;

/// A cell's new content.
enum Cell<'a> {
    Text(&'a str),
    Number(f64),
    Blank,
}

/// The workbook part a chart's kept parts hold (`c:externalData`'s package), and its bytes.
fn kept_workbook(c: &Chart) -> Option<&[u8]> {
    let rel =
        c.kept.rels.iter().find(|r| !r.external && craft_opc::type_is(&r.rel_type, "package") && r.part.to_ascii_lowercase().ends_with(".xlsx"))?;
    let want = craft_opc::normalize(&rel.part);
    c.kept.parts.iter().find(|p| craft_opc::normalize(&p.name) == want).map(|p| p.bytes.as_slice()).filter(|b| !b.is_empty())
}

/// The chart's kept workbook with its data cells updated to the chart's data, and the corner the
/// block starts at (for the chart's formulas). `None` when the chart has no workbook, its data
/// block is unknown, or the workbook can't be updated safely: the caller then writes a fresh one.
pub fn updated_workbook(c: &Chart) -> Option<(Vec<u8>, SheetRange)> {
    if c.kind.is_chartex() || c.kind == ChartType::Bubble || c.series.iter().any(|s| s.kind == Some(ChartType::Bubble)) {
        return None;
    }
    let old = SheetRange::parse(c.data_range.as_deref()?)?;
    let book = kept_workbook(c)?;
    let corner = SheetRange { c1: old.c0, r1: old.r0, ..old.clone() };
    match update(book, c, &old) {
        Some(bytes) => Some((bytes, corner)),
        None => {
            log::warn!("pptx: the chart's embedded workbook could not be updated in place; a fresh one is written");
            None
        }
    }
}

/// The cells of the chart's data: (column, row) from the block's corner, and the content. The
/// corner itself is left as it is.
fn grid(c: &Chart) -> Option<Vec<(u32, u32, Cell<'_>)>> {
    let scatter = c.kind == ChartType::Scatter;
    let rows = c.series.iter().map(|s| s.values.len()).chain(std::iter::once(c.categories.len())).max().unwrap_or(0);
    if rows.saturating_add(1).saturating_mul(c.series.len() + 1) > MAX_CELLS {
        return None;
    }
    let numeric_categories = c.category_format.is_some();
    let first_x = c.series.first().map(|s| s.x_values.as_slice()).unwrap_or_default();
    let mut out = Vec::new();
    for (i, s) in c.series.iter().enumerate() {
        out.push((u32::try_from(i + 1).ok()?, 0, Cell::Text(s.name.as_str())));
    }
    for r in 0..rows {
        let row = u32::try_from(r + 1).ok()?;
        let head = if scatter {
            if first_x.is_empty() { Cell::Number(r as f64 + 1.0) } else { first_x.get(r).copied().flatten().map_or(Cell::Blank, Cell::Number) }
        } else {
            match c.categories.get(r) {
                Some(t) => match t.trim().parse::<f64>() {
                    Ok(v) if numeric_categories && v.is_finite() => Cell::Number(v),
                    _ => Cell::Text(t.as_str()),
                },
                None => Cell::Blank,
            }
        };
        out.push((0, row, head));
        for (i, s) in c.series.iter().enumerate() {
            let cell = s.values.get(r).copied().flatten().filter(|v| v.is_finite()).map_or(Cell::Blank, Cell::Number);
            out.push((u32::try_from(i + 1).ok()?, row, cell));
        }
    }
    Some(out)
}

fn parse(bytes: &[u8]) -> Option<El> {
    craft_drawingml::xmlx::parse(bytes).ok()
}

fn xml_bytes(root: &El) -> Vec<u8> {
    let mut w = craft_xml::Writer::document();
    w.raw(&root.to_xml());
    w.into_bytes()
}

/// `name` with the prefix `like` has (`x:row` for `x:sheetData`).
fn named(like: &El, local: &str) -> String {
    match like.prefix() {
        "" => local.to_string(),
        p => format!("{p}:{local}"),
    }
}

/// Updates the workbook `book` in place; `old` is the block the chart's data used to fill.
fn update(book: &[u8], c: &Chart, old: &SheetRange) -> Option<Vec<u8>> {
    let pkg = Package::open(book, &crate::package::LIMITS).ok()?;
    if !pkg.skipped().is_empty() {
        return None;
    }
    let wb_part = pkg.rels("").first("officeDocument")?.target.clone();
    let mut workbook = parse(pkg.get(&wb_part)?)?;
    let wb_rels = pkg.rels(&wb_part);
    let sheet_rid = workbook
        .child(Local("sheets"))?
        .children(Local("sheet"))
        .find(|s| s.attr_local("name").is_some_and(|n| n.eq_ignore_ascii_case(&old.sheet)))?
        .attr_local("id")?
        .to_string();
    let sheet_part = wb_rels.by_id(&sheet_rid)?.target.clone();
    let mut sheet = parse(pkg.get(&sheet_part)?)?;

    let cells = grid(c)?;
    let n_series = u32::try_from(c.series.len()).ok()?;
    let rows = cells.iter().map(|(_, r, _)| *r).max().unwrap_or(0);
    let new = SheetRange { sheet: old.sheet.clone(), c0: old.c0, r0: old.r0, c1: old.c0.checked_add(n_series)?, r1: old.r0.checked_add(rows)? };
    if new.c1 >= craft_drawingml::chart::range::MAX_COLUMNS || new.r1 >= craft_drawingml::chart::range::MAX_ROWS {
        return None;
    }
    // Tables on the sheet that start at the block's corner follow its new size.
    let sheet_rels = pkg.rels(&sheet_part);
    let tables: Vec<(String, El)> = sheet_rels
        .all("table")
        .filter_map(|t| Some((t.target.clone(), pkg.get(&t.target).and_then(parse)?)))
        .filter(|(_, t)| t.attr_local("ref").and_then(|r| SheetRange::parse(&format!("S!{r}"))).is_some_and(|r| (r.c0, r.r0) == (old.c0, old.r0)))
        .collect();
    // A table's headers must be unique and not empty: under a table the names are made so.
    let headers: Vec<String> = if tables.is_empty() { c.series.iter().map(|s| s.name.clone()).collect() } else { table_headers(c) };
    let mut writes: Vec<(u32, u32, Cell<'_>)> = cells
        .into_iter()
        .map(|(col, row, cell)| match (row, &cell) {
            (0, _) => (old.c0 + col, old.r0, headers.get(col as usize - 1).map_or(Cell::Blank, |h| Cell::Text(h.as_str()))),
            _ => (old.c0 + col, old.r0 + row, cell),
        })
        .collect();
    // The old block's cells outside the new one are emptied (rows and series that were deleted).
    for r in old.r0..=old.r1 {
        for col in old.c0..=old.c1 {
            if !new.contains(col, r) {
                writes.push((col, r, Cell::Blank));
            }
        }
    }
    let sheet_data = sheet.child_mut(Local("sheetData"))?;
    write_cells(sheet_data, &mut writes)?;
    widen_dimension(&mut sheet, &new);

    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    for (name, mut table) in tables {
        resize_table(&mut table, &new, &headers)?;
        parts.push((name, xml_bytes(&table)));
    }
    // Formulas elsewhere that read the data have stale results: Excel recalculates on opening.
    recalc_on_load(&mut workbook);
    parts.push((wb_part.clone(), xml_bytes(&workbook)));
    parts.push((sheet_part.clone(), xml_bytes(&sheet)));
    // The calculation chain may list a formula cell that now holds a value; Excel rebuilds it.
    let chain = wb_rels.first("calcChain").map(|r| r.target.clone());
    let mut drop: Vec<String> = Vec::new();
    if let Some(chain) = &chain {
        drop.push(craft_opc::normalize(chain));
        let rels_name = craft_opc::rels_path(&wb_part);
        let bytes = pkg.get(&rels_name)?;
        parts.push((rels_name, without_rel_to(bytes, "calcChain")?));
        let types = pkg.get("[Content_Types].xml")?;
        parts.push(("[Content_Types].xml".into(), without_override(types, chain)?));
    }
    repack(&pkg, &parts, &drop)
}

/// Unique, non-empty header names for the series columns, as a table requires: a blank name is
/// `Series N`, a repeated one gets a number.
fn table_headers(c: &Chart) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    c.series
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let base = if s.name.trim().is_empty() { format!("Series {}", i + 1) } else { s.name.clone() };
            let mut name = base.clone();
            let mut n = 2;
            while seen.iter().any(|x| x.eq_ignore_ascii_case(&name)) {
                name = format!("{base}{n}");
                n += 1;
            }
            seen.push(name.clone());
            name
        })
        .collect()
}

/// The 0-based (column, row) of a cell's `r` (`B2`).
fn cell_pos(e: &El) -> Option<(u32, u32)> {
    craft_drawingml::chart::range::parse_cell(e.attr_local("r")?)
}

/// Writes `writes` into `sheetData`, creating rows and cells in order where needed. `None` when
/// a row or cell has no `r` reference (its place would be a guess).
fn write_cells(data: &mut El, writes: &mut [(u32, u32, Cell<'_>)]) -> Option<()> {
    writes.sort_by_key(|(c, r, _)| (*r, *c));
    let row_name = named(data, "row");
    let cell_name = named(data, "c");
    let mut i = 0;
    while i < writes.len() {
        let row = writes.get(i)?.1;
        let end = writes.iter().skip(i).position(|w| w.1 != row).map_or(writes.len(), |n| i + n);
        // The row element, created in order when missing.
        let mut at = None;
        for (k, n) in data.children.iter().enumerate() {
            let Node::El(e) = n else { continue };
            if !e.is(Local("row")) {
                continue;
            }
            let r = e.attr_local("r").and_then(|v| v.parse::<u32>().ok())?.checked_sub(1)?;
            if r == row {
                at = Some((k, true));
                break;
            }
            if r > row {
                at = Some((k, false));
                break;
            }
        }
        let k = match at {
            Some((k, true)) => k,
            Some((k, false)) => {
                data.children.insert(k, Node::El(El::new(row_name.as_str()).with_attr("r", u64::from(row) + 1)));
                k
            }
            None => {
                data.children.push(Node::El(El::new(row_name.as_str()).with_attr("r", u64::from(row) + 1)));
                data.children.len() - 1
            }
        };
        let Some(Node::El(row_el)) = data.children.get_mut(k) else { return None };
        // `spans` is an optional hint the new cells may no longer match.
        row_el.remove_attr("spans");
        for (col, _, cell) in writes.get(i..end)? {
            set_cell(row_el, &cell_name, *col, row, cell)?;
        }
        i = end;
    }
    Some(())
}

/// Sets one cell of `row`: its value replaced (formula and type with it), its style kept.
fn set_cell(row: &mut El, cell_name: &str, col: u32, r: u32, cell: &Cell<'_>) -> Option<()> {
    let mut at = None;
    for (k, n) in row.children.iter().enumerate() {
        let Node::El(e) = n else { continue };
        if !e.is(Local("c")) {
            continue;
        }
        let (c, _) = cell_pos(e)?;
        if c == col {
            at = Some((k, true));
            break;
        }
        if c > col {
            at = Some((k, false));
            break;
        }
    }
    let reference = format!("{}{}", craft_drawingml::chart::range::column_name(col), u64::from(r) + 1);
    let k = match (at, cell) {
        (Some((k, true)), _) => k,
        // Nothing to empty.
        (_, Cell::Blank) => return Some(()),
        (Some((k, false)), _) => {
            row.children.insert(k, Node::El(El::new(cell_name).with_attr("r", &reference)));
            k
        }
        (None, _) => {
            row.children.push(Node::El(El::new(cell_name).with_attr("r", &reference)));
            row.children.len() - 1
        }
    };
    let Some(Node::El(e)) = row.children.get_mut(k) else { return None };
    e.remove_attr("t");
    e.children.retain(|n| !matches!(n, Node::El(x) if x.is(Local("f")) || x.is(Local("v")) || x.is(Local("is"))));
    let (v_name, t_name, is_name) = (named(e, "v"), named(e, "t"), named(e, "is"));
    match cell {
        Cell::Number(v) => e.push(El::new(v_name).with_text(v.to_string())),
        Cell::Text(t) => {
            e.set_attr("t", "inlineStr");
            let mut text = El::new(t_name).with_text(*t);
            if t.trim() != *t {
                text.set_attr("xml:space", "preserve");
            }
            e.push(El::new(is_name).with_child(text));
        }
        // A cell with no style left says nothing: it goes.
        Cell::Blank if e.attr_local("s").is_none() => {
            row.children.remove(k);
        }
        Cell::Blank => {}
    }
    Some(())
}

/// `<dimension ref>` grown to cover `block`.
fn widen_dimension(sheet: &mut El, block: &SheetRange) {
    let Some(dim) = sheet.child_mut(Local("dimension")) else { return };
    let Some(r) = dim.attr_local("ref").and_then(|r| SheetRange::parse(&format!("S!{r}"))) else { return };
    let grown = SheetRange { sheet: String::new(), c0: r.c0.min(block.c0), r0: r.r0.min(block.r0), c1: r.c1.max(block.c1), r1: r.r1.max(block.r1) };
    dim.set_attr("ref", grown.plain());
}

/// A table's range, filter and columns set to `block`: the first column keeps its name, the
/// series columns are named `headers`. `None` for a table with a totals row or no header row,
/// whose layout this doesn't rewrite.
fn resize_table(table: &mut El, block: &SheetRange, headers: &[String]) -> Option<()> {
    let flag = |name: &str| table.attr_local(name).and_then(|v| v.parse::<u32>().ok());
    if flag("totalsRowCount").unwrap_or(0) > 0 || flag("headerRowCount") == Some(0) {
        return None;
    }
    table.set_attr("ref", block.plain());
    if let Some(f) = table.child_mut(Local("autoFilter")) {
        f.set_attr("ref", block.plain());
    }
    let cols = table.child_mut(Local("tableColumns"))?;
    let col_name = named(cols, "tableColumn");
    let mut kept: Vec<El> = cols.elements().filter(|e| e.is(Local("tableColumn"))).cloned().collect();
    let mut next_id = kept.iter().filter_map(|e| e.attr_local("id").and_then(|v| v.parse::<u32>().ok())).max().unwrap_or(0);
    kept.truncate(headers.len() + 1);
    if kept.is_empty() {
        next_id += 1;
        kept.push(El::new(col_name.as_str()).with_attr("id", next_id).with_attr("name", "Column1"));
    }
    for (i, h) in headers.iter().enumerate() {
        match kept.get_mut(i + 1) {
            Some(e) => e.set_attr("name", h),
            None => {
                next_id += 1;
                kept.push(El::new(col_name.as_str()).with_attr("id", next_id).with_attr("name", h));
            }
        }
    }
    cols.set_attr("count", kept.len());
    cols.children.retain(|n| !matches!(n, Node::El(e) if e.is(Local("tableColumn"))));
    cols.children.extend(kept.into_iter().map(Node::El));
    Some(())
}

/// `<calcPr fullCalcOnLoad="1"/>` on the workbook, in its place in the schema's order.
fn recalc_on_load(workbook: &mut El) {
    if let Some(calc) = workbook.child_mut(Local("calcPr")) {
        calc.set_attr("fullCalcOnLoad", 1);
        return;
    }
    let name = named(workbook, "calcPr");
    // After the last of the elements that come before it.
    let before = [
        "fileVersion",
        "fileSharing",
        "workbookPr",
        "workbookProtection",
        "bookViews",
        "sheets",
        "functionGroups",
        "externalReferences",
        "definedNames",
    ];
    let at =
        workbook.children.iter().rposition(|n| matches!(n, Node::El(e) if before.contains(&e.local()))).map_or(workbook.children.len(), |k| k + 1);
    workbook.children.insert(at, Node::El(El::new(name).with_attr("fullCalcOnLoad", 1)));
}

/// A relationships part without its relationships of type `ty`.
fn without_rel_to(bytes: &[u8], ty: &str) -> Option<Vec<u8>> {
    let mut root = parse(bytes)?;
    root.children.retain(|n| !matches!(n, Node::El(e) if e.attr_local("Type").is_some_and(|t| craft_opc::type_is(t, ty))));
    Some(xml_bytes(&root))
}

/// `[Content_Types].xml` without the override of `part`.
fn without_override(bytes: &[u8], part: &str) -> Option<Vec<u8>> {
    let mut root = parse(bytes)?;
    let want = craft_opc::normalize(part);
    root.children.retain(
        |n| !matches!(n, Node::El(e) if e.is(Local("Override")) && e.attr_local("PartName").is_some_and(|p| craft_opc::normalize(p) == want)),
    );
    Some(xml_bytes(&root))
}

/// The package again with `parts` replaced and `drop` left out, `[Content_Types].xml` first.
fn repack(pkg: &Package, parts: &[(String, Vec<u8>)], drop: &[String]) -> Option<Vec<u8>> {
    let mut names: Vec<&str> = pkg.names().collect();
    names.sort_by_key(|n| *n != "[Content_Types].xml");
    let mut entries: Vec<(String, Vec<u8>)> = Vec::with_capacity(names.len());
    for name in names {
        let key = craft_opc::normalize(name);
        if drop.contains(&key) {
            continue;
        }
        let bytes = match parts.iter().find(|(n, _)| craft_opc::normalize(n) == key) {
            Some((_, b)) => b.clone(),
            None => pkg.get(name)?.to_vec(),
        };
        entries.push((name.to_string(), bytes));
    }
    craft_opc::zip_entries(&entries).ok()
}
