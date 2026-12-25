//! The formulas of a kept chart and the values stored beside them: both follow edits of the
//! workbook.

use std::collections::{BTreeSet, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use craft_xml::{El, Local, Node};
use turaexcel_core::{CellError, CellRef, RangeRef, Value};
use turaexcel_formula::{Expr, SheetSel};
use turaexcel_model::{Chart, Preserved, PreservedChart, PreservedChartSource, Sheet, Workbook};

use super::tree::{CACHE, has, kid, named, place, series_at_mut, series_places, set_text, set_title_text, set_val, take, val};
use crate::chart::{chart_ref_from_file, chart_ref_to_file};
use crate::passthrough::{same_sheet, sheet_names_in, unplaced};
use crate::xml::num;

/// The most cells read for one stored list of values. A longer one is left out of the file once
/// its cells change: it is rebuilt from the cells when the chart is opened.
const MAX_CELLS: u64 = 1 << 20;

/// Calls `visit` with every element that holds a formula, depth first, and whether its values are
/// categories (or the x values of a scatter chart), which can be text.
fn visit_formulas(e: &mut El, visit: &mut dyn FnMut(&mut El, bool)) {
    fn inner(e: &mut El, categories: bool, visit: &mut dyn FnMut(&mut El, bool)) {
        if e.elements().any(is_formula) {
            visit(e, categories);
        }
        let categories = matches!(e.local(), "cat" | "xVal");
        for c in e.elements_mut() {
            inner(c, categories, visit);
        }
    }
    inner(e, false, visit);
}

/// `c:f`, its copies in extensions, and the `c15:sqref` a filtered chart keeps its full ranges in.
fn is_formula(e: &El) -> bool {
    matches!(e.local(), "f" | "sqref") && !e.text().trim().is_empty()
}

fn formula_of(holder: &El) -> String {
    holder.elements().find(|e| is_formula(e)).map(|f| chart_ref_from_file(&f.text())).unwrap_or_default()
}

fn set_formula(holder: &mut El, text: &str) {
    if let Some(f) = holder.elements_mut().find(|e| is_formula(e)) {
        set_text(f, text);
    }
}

/// The element the values are stored in (`numCache`, `strCache`, `multiLvlStrCache`…).
fn cache_name(holder: &El) -> Option<String> {
    holder.elements().find(|e| e.local().ends_with("Cache")).map(|c| c.local().to_string())
}

fn drop_cache(holder: &mut El) {
    if let Some(name) = cache_name(holder) {
        take(holder, &name);
    }
}

/// What a chart formula reads.
enum Covered<'a> {
    Cells {
        areas: Vec<(&'a Sheet, RangeRef)>,
        /// Whole columns or rows end with the cells in use: the reference says more than `areas`.
        trimmed: bool,
    },
    /// Cells of this workbook that only a calculation finds (`OFFSET`…), or too many of them.
    Unknown,
    /// Another workbook.
    Elsewhere,
}

fn covered<'a>(wb: &'a Workbook, si: usize, f: &str) -> Covered<'a> {
    // `[0]!` is this workbook, also inside parentheses or a union.
    if f.replace(turaexcel_formula::WORKBOOK_NAME_PREFIX, "").contains('[') {
        return Covered::Elsewhere;
    }
    let Some(refs) = wb.reference_areas(si, f) else { return Covered::Unknown };
    let mut trimmed = false;
    let mut areas = vec![];
    for (at, mut r) in refs {
        let Some(sheet) = wb.sheet(at) else { return Covered::Unknown };
        if let Some(u) = sheet.used_range() {
            if r.is_full_cols() && u.end.row < r.end.row {
                r.end.row = u.end.row.max(r.start.row);
                trimmed = true;
            }
            if r.is_full_rows() && u.end.col < r.end.col {
                r.end.col = u.end.col.max(r.start.col);
                trimmed = true;
            }
        }
        areas.push((sheet, r));
    }
    let cells = areas.iter().try_fold(0u64, |n, (_, r)| n.checked_add(r.count()));
    if cells.is_none_or(|n| n > MAX_CELLS) { Covered::Unknown } else { Covered::Cells { areas, trimmed } }
}

fn hash_value(v: &Value, h: &mut DefaultHasher) {
    match v {
        Value::Empty => 0u8.hash(h),
        Value::Number(n) => (1u8, n.to_bits()).hash(h),
        Value::Text(t) => (2u8, &**t).hash(h),
        Value::Bool(b) => (3u8, *b).hash(h),
        Value::Error(e) => (4u8, e.as_str()).hash(h),
        Value::Array(_) => 5u8.hash(h),
    }
}

/// What the cells a chart formula reads hold (and whether they are hidden: hidden cells are not
/// drawn), as one number: the values stored in the file are out of date once it changes. `None`
/// when that can't be told, as for another workbook's cells.
fn fingerprint(wb: &Workbook, si: usize, f: &str) -> Option<u64> {
    let mut h = DefaultHasher::new();
    match covered(wb, si, f) {
        Covered::Elsewhere => return None,
        Covered::Cells { areas, .. } => {
            for (sheet, r) in areas {
                (r.height(), r.width()).hash(&mut h);
                for c in r.iter() {
                    hidden(sheet, c).hash(&mut h);
                    hash_value(&sheet.value(c), &mut h);
                }
            }
        }
        // Where the cells are isn't known: any edit of the sheets the formula reads counts.
        Covered::Unknown => {
            let sheets = sheets_read(wb, si, f);
            if sheets.is_empty() {
                return None;
            }
            for sheet in sheets.into_iter().filter_map(|i| wb.sheet(i)) {
                // Independent of the order the cells are stored in.
                let mut sum = 0u64;
                for (c, cell) in sheet.cells.iter() {
                    let mut one = DefaultHasher::new();
                    (c.row, c.col).hash(&mut one);
                    hash_value(&cell.value, &mut one);
                    sum = sum.wrapping_add(one.finish());
                }
                sum.hash(&mut h);
            }
        }
    }
    Some(h.finish())
}

fn hidden(sheet: &Sheet, c: CellRef) -> bool {
    sheet.is_row_hidden(c.row) || sheet.is_col_hidden(c.col)
}

/// The sheets `f` reads, also through defined names.
fn sheets_read(wb: &Workbook, si: usize, f: &str) -> BTreeSet<usize> {
    let mut sheets = BTreeSet::new();
    let mut seen = HashSet::new();
    let mut pending: Vec<(usize, Expr)> = turaexcel_formula::parse(f.trim()).ok().map(|e| (si, e)).into_iter().collect();
    while let Some((home, e)) = pending.pop() {
        e.walk(&mut |x| match x {
            Expr::Ref(r) => match &r.sheet {
                SheetSel::Current => {
                    sheets.insert(home);
                }
                SheetSel::Named(n) => sheets.extend(wb.sheet_index(n)),
                SheetSel::Span(..) => sheets.extend(0..wb.sheets.len()),
            },
            Expr::Name(n) => {
                if let Some((_, _, Some(d))) = wb.parsed_name_reference(home, n)
                    && seen.insert((d.scope, d.name.to_lowercase()))
                    && let Ok(e) = turaexcel_formula::parse_name(&d.formula)
                {
                    pending.push((d.scope.unwrap_or(home), e));
                }
            }
            _ => {}
        });
    }
    sheets
}

/// Notes what the kept charts' formulas are and read, once the whole workbook is in: a save
/// compares it with what they are and read then. The chart each was read as is taken again,
/// since names and a PivotChart's stored points were still to be resolved when it was kept.
pub(crate) fn remember(wb: &mut Workbook) {
    for si in 0..wb.sheets.len() {
        let noted = wb.sheet(si).and_then(|sheet| noted(wb, si, sheet.preserved.as_deref()?, &sheet.charts));
        if let Some(sheet) = wb.sheet_mut(si).filter(|_| noted.is_some()) {
            sheet.preserved = noted;
        }
    }
    // The charts of chart sheets name the sheet of every cell they read.
    if let Some(p) = wb.preserved.as_deref().and_then(|p| noted(wb, 0, p, &[])) {
        wb.preserved = Some(p);
    }
}

/// `kept` with what its charts' formulas are and read, seen from sheet `si` with these `charts`.
fn noted(wb: &Workbook, si: usize, kept: &Preserved, charts: &[Chart]) -> Option<Arc<Preserved>> {
    if kept.charts.is_empty() {
        return None;
    }
    let mut kept = kept.clone();
    // The newer kinds of chart the model doesn't have are read by names, resolved before.
    for k in kept.charts.iter_mut() {
        if !k.sources.is_empty() {
            k.sources.iter_mut().for_each(|s| s.seen = fingerprint(wb, si, &s.formula));
            continue;
        }
        if let Some(ch) = charts.iter().find(|c| c.id == k.id) {
            k.chart = unplaced(ch);
        }
        let Some(mut root) = super::chart_tree(k) else { continue };
        visit_formulas(&mut root, &mut |holder, _| {
            let formula = formula_of(holder);
            k.sources.push(PreservedChartSource { seen: fingerprint(wb, si, &formula), formula });
        });
    }
    Some(Arc::new(kept))
}

/// Whether the cells a kept formula reads hold what they did when the file was read.
pub(crate) fn unchanged(wb: &Workbook, si: usize, s: &PreservedChartSource) -> bool {
    s.seen.is_none() || fingerprint(wb, si, &s.formula) == s.seen
}

/// The text of one stored point: the file's while it says what the cell does, else the cell's. A
/// list of numbers holds only numbers and `#N/A`: Excel stores 0 for another error, and refuses a
/// file that names the error there.
fn point_text(v: &Value, old: Option<&str>, numeric: bool) -> Option<String> {
    match v {
        Value::Empty | Value::Array(_) => None,
        Value::Number(n) => {
            let close = |o: f64| o == *n || (o - n).abs() <= 1e-14 * o.abs().max(n.abs());
            let same = old.filter(|t| t.trim().parse::<f64>().is_ok_and(close));
            Some(same.map_or_else(|| if numeric { num(*n) } else { v.display() }, str::to_string))
        }
        Value::Error(e) if numeric && *e != CellError::NA => Some(num(0.0)),
        Value::Error(e) => Some(e.as_str().to_string()),
        _ if numeric => None,
        v => Some(v.display()),
    }
}

/// Puts `values` in `list` (a cache, or one level of one).
fn set_points(list: &mut El, values: &[Value], numeric: bool) {
    let old = take(list, "pt");
    // The points are called like the count beside them: the list of an extension has another prefix.
    let like = kid(list, "ptCount").unwrap_or(list);
    let name = old.first().map_or_else(|| named(like, "pt"), |p| p.name.clone());
    let value = old.first().and_then(|p| kid(p, "v")).map_or_else(|| named(like, "v"), |v| v.name.clone());
    // Points come in order; a point the file left out is an empty one.
    let mut was = old.iter().filter_map(|p| Some((p.attr("idx")?.trim().parse::<usize>().ok()?, p))).peekable();
    let mut fresh = vec![];
    for (i, v) in values.iter().enumerate() {
        while was.next_if(|(at, _)| *at < i).is_some() {}
        let old = was.next_if(|(at, _)| *at == i).map(|(_, p)| p);
        let text = old.and_then(|p| kid(p, "v")).map(El::text);
        let Some(text) = point_text(v, text.as_deref(), numeric) else { continue };
        let mut p = El::new(name.as_str()).with_attr("idx", i);
        if let Some(format) = old.filter(|_| numeric).and_then(|p| p.attr("formatCode")) {
            p.set_attr("formatCode", format);
        }
        fresh.push(Node::El(p.with_child(El::new(value.as_str()).with_text(text))));
    }
    let at = list.children.iter().position(|c| matches!(c, Node::El(x) if x.local() == "extLst")).unwrap_or(list.children.len());
    list.children.splice(at..at, fresh);
}

/// What a list of categories is stored as.
enum Kind {
    /// With the number format of the cells.
    Numbers(String),
    Texts,
}

impl Kind {
    fn prefix(&self) -> &'static str {
        match self {
            Kind::Numbers(_) => "num",
            Kind::Texts => "str",
        }
    }
}

/// What the categories in `areas`, stored in a `cache`, have to be stored as now: numbers while
/// the cells hold nothing else, or else texts. `None` when they are already.
fn categories_kind(wb: &Workbook, areas: &[(&Sheet, RangeRef)], cache: &str) -> Option<Kind> {
    let mut filled =
        areas.iter().flat_map(|(sheet, r)| r.iter().map(move |c| (*sheet, c, sheet.value(c)))).filter(|(.., v)| !v.is_empty()).peekable();
    let format = filled.peek().map(|(sheet, c, _)| wb.styles.get(sheet.style_id(*c)).num_fmt.as_str().to_string())?;
    match (cache, filled.all(|(.., v)| matches!(v, Value::Number(_)))) {
        ("numCache", false) => Some(Kind::Texts),
        ("strCache", true) => Some(Kind::Numbers(format)),
        _ => None,
    }
}

/// Turns a `numRef` into a `strRef` or back, without the points: a number format comes first in a
/// list of numbers, and has no place in a list of texts.
fn set_kind(holder: &mut El, kind: &Kind) {
    for e in holder.elements_mut().filter(|e| matches!(e.local(), "numCache" | "strCache")) {
        e.name = named(e, &format!("{}Cache", kind.prefix()));
        take(e, "formatCode");
        take(e, "pt");
        if let Kind::Numbers(format) = kind {
            let code = El::new(named(e, "formatCode")).with_text(format.as_str());
            place(e, code, CACHE);
        }
    }
    holder.name = named(holder, &format!("{}Ref", kind.prefix()));
}

/// Brings the values stored beside a formula up to date with its cells. When the cells can't be
/// told, the values are left out, which makes the program that opens the chart read the cells.
fn refresh(wb: &Workbook, si: usize, holder: &mut El, categories: bool, visible_only: bool) {
    let Some(mut name) = cache_name(holder) else { return };
    let Covered::Cells { areas, trimmed } = covered(wb, si, &formula_of(holder)) else { return drop_cache(holder) };
    if categories && let Some(kind) = categories_kind(wb, &areas, &name) {
        set_kind(holder, &kind);
        name = format!("{}Cache", kind.prefix());
    }
    let Some(cache) = holder.child_mut(Local(&name)) else { return };
    let count = val(cache, "ptCount").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
    if name != "multiLvlStrCache" {
        let shown = areas.iter().flat_map(|(sheet, r)| r.iter().filter(|c| !visible_only || !hidden(sheet, *c)).map(|c| sheet.value(c)));
        let values: Vec<Value> = shown.collect();
        let count = if trimmed { count.max(values.len()) } else { values.len() };
        set_val(cache, "ptCount", &count.to_string(), CACHE);
        set_points(cache, &values, name == "numCache");
        return;
    }
    // A label for each point in every level, the innermost level first.
    let levels = cache.children(Local("lvl")).count() as u32;
    let [(sheet, r)] = areas[..] else { return drop_cache(holder) };
    let (by_columns, by_rows) = (r.width() == levels, r.height() == levels);
    if !by_columns && !by_rows {
        return drop_cache(holder);
    }
    let by_columns = by_columns && (!by_rows || count == r.height() as usize);
    let points: Vec<u32> = if by_columns {
        (r.start.row..=r.end.row).filter(|row| !visible_only || !sheet.is_row_hidden(*row)).collect()
    } else {
        (r.start.col..=r.end.col).filter(|col| !visible_only || !sheet.is_col_hidden(*col)).collect()
    };
    set_val(cache, "ptCount", &points.len().to_string(), CACHE);
    for (k, level) in (0u32..).zip(cache.elements_mut().filter(|e| e.local() == "lvl")) {
        let cell = |p: &u32| {
            if by_columns { CellRef::new(*p, r.end.col.saturating_sub(k)) } else { CellRef::new(r.end.row.saturating_sub(k), *p) }
        };
        let values: Vec<Value> = points.iter().map(|p| sheet.value(cell(p))).collect();
        set_points(level, &values, false);
    }
}

/// Whether an edit left a formula with nothing to read (its sheet or its cells were deleted).
fn is_dead(f: &str) -> bool {
    turaexcel_formula::parse(f).is_ok_and(|e| {
        let mut hit = false;
        e.walk(&mut |x| hit |= matches!(x, Expr::Error(CellError::Ref)));
        hit
    })
}

/// Marks, while a part is updated, a formula whose stored values stay.
const STAYS: &str = "turaexcel-stays";

/// A PivotChart plots its stored points where the cells don't hold them: the model has those as
/// literals, and they stay.
fn mark_stored_points(k: &PreservedChart, root: &mut El) {
    if k.chart.pivot.is_none() {
        return;
    }
    for (s, at) in k.chart.series.iter().zip(series_places(root)) {
        let Some(ser) = series_at_mut(root, at) else { continue };
        for (tag, literal) in [
            ("tx", s.name.as_deref().is_some_and(|n| n.starts_with('"'))),
            ("cat", s.categories.as_deref().is_some_and(|c| c.starts_with('{'))),
            ("val", s.values.starts_with('{')),
        ] {
            let holder = ser.child_mut(Local(tag)).and_then(|e| e.elements_mut().find(|h| h.elements().any(is_formula)));
            if let Some(holder) = holder.filter(|_| literal) {
                holder.set_attr(STAYS, "1");
            }
        }
    }
}

/// Writes the kept formulas as edits of the workbook left them, and what their cells hold now.
pub(super) fn follow_cells(wb: &Workbook, si: usize, k: &PreservedChart, root: &mut El) {
    let visible_only = kid(root, "chart").and_then(|c| val(c, "plotVisOnly")).is_none_or(|v| !matches!(v.trim(), "0" | "false"));
    mark_stored_points(k, root);
    let mut sources = k.sources.iter();
    let mut died = false;
    visit_formulas(root, &mut |holder, categories| {
        let stays = holder.remove_attr(STAYS).is_some();
        let Some(source) = sources.next() else { return };
        let changed = formula_of(holder) != source.formula;
        if changed {
            set_formula(holder, &chart_ref_to_file(wb, si, &source.formula));
        }
        if is_dead(&source.formula) {
            died |= changed;
            return;
        }
        if !stays && source.seen.is_some() && fingerprint(wb, si, &source.formula) != source.seen {
            refresh(wb, si, holder, categories, visible_only);
        }
    });
    if died {
        // The model holds its own series' formulas.
        bury(root, false, &|f| is_dead(f));
    }
}

/// The formulas that name a sheet this workbook hasn't: a title keeps its text, other content the
/// model doesn't hold says `#REF!`. `false` when one of the chart's own series has such a formula.
pub(super) fn drop_missing_sheets(wb: &Workbook, root: &mut El) -> bool {
    bury(root, false, &|f| names_missing_sheet(wb, f))
}

pub(super) fn names_missing_sheet(wb: &Workbook, f: &str) -> bool {
    sheet_names_in(f).iter().any(|n| !wb.sheets.iter().any(|w| same_sheet(&w.name, n)))
}

fn bury(e: &mut El, in_series: bool, dead: &dyn Fn(&str) -> bool) -> bool {
    let shown = e.path(&[Local("tx"), Local("strRef")]).filter(|r| e.local() != "ser" && dead(&formula_of(r)));
    if let Some(shown) = shown {
        let text = shown.path(&["strCache", "pt", "v"].map(Local)).map(|v| v.text().into_owned()).unwrap_or_default();
        if has(e, "tx") {
            set_title_text(e, &text);
        }
    }
    let name = e.local().to_string();
    let mut ok = true;
    for c in e.elements_mut() {
        if c.elements().any(is_formula) && dead(&formula_of(c)) {
            if in_series && matches!(name.as_str(), "tx" | "cat" | "val" | "xVal" | "yVal" | "bubbleSize") {
                ok = false;
            } else {
                set_formula(c, "#REF!");
            }
            drop_cache(c);
        }
        ok &= bury(c, name == "ser", dead);
    }
    ok
}
