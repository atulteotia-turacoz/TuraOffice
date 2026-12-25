//! Table slicers ([MS-XLSX] 2.1.26 and 2.1.27). One is spread over several parts:
//! - the slicer part of a sheet lists its slicers; the sheet's `extLst` points at the part;
//! - a slicer cache part, which the workbook's `extLst` points at, names the table and column;
//! - a frame in the sheet's drawing places it;
//! - a workbook name for each cache, `#N/A`, which Excel needs to open the file without a repair.
//!
//! What is selected is not stored with the slicer: it is the filter of the table's column.
//! Everything is written anew from the model, so slicers follow renamed tables and columns. One
//! whose table or column is gone is left out with all its parts.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use turaexcel_model::{Anchor, FileFrame, FilterCriterion, Slicer, SlicerFile, Workbook};

use crate::IoError;
use crate::package::Rel;
use crate::read::Ctx;
use crate::write::{NS_MAIN, Out, Rels, XML_DECL};
use crate::xml::{El, esc_attr};

const REL_SLICER: &str = "http://schemas.microsoft.com/office/2007/relationships/slicer";
const REL_SLICER_CACHE: &str = "http://schemas.microsoft.com/office/2007/relationships/slicerCache";
const CT_SLICER: &str = "application/vnd.ms-excel.slicer+xml";
const CT_SLICER_CACHE: &str = "application/vnd.ms-excel.slicerCache+xml";
const NS_X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const NS_X15: &str = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";
const NS_MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
/// `x15:slicerCaches` of the workbook: the caches of table slicers.
const EXT_WORKBOOK_CACHES: &str = "{46BE6895-7355-4a93-B00E-2C351335B9C9}";
/// `x14:slicerList` of a sheet, for table slicers.
const EXT_SHEET_SLICERS: &str = "{3A4CF648-6AED-40f4-86FF-DC5316D8AED3}";
/// `x15:tableSlicerCache` of a cache.
const EXT_TABLE_CACHE: &str = "{2F2917AC-EB37-4324-AD4E-5DD8C200BD13}";
/// A slicer's button height when the file states none, in EMU.
const ROW_HEIGHT: &str = "241300";
/// Most slicers read from a workbook.
const MAX_SLICERS: usize = 4096;
/// Longest slicer or cache name kept (defined names end at 255 characters).
const MAX_NAME: usize = 200;

// ---------------------------------------------------------------- reading

struct Listed {
    sheet: usize,
    name: String,
    cache: String,
    caption: Option<String>,
    columns: u32,
    attrs: Vec<(String, String)>,
    /// Its id, its place and what else the drawing says of it.
    frame: Option<(u32, Anchor, FileFrame)>,
}

/// What the sheets said about slicers, until the caches tell which column each one filters.
#[derive(Default)]
pub struct SlicersIn {
    /// Slicer frames of the drawing of the sheet being read.
    frames: Vec<(String, (u32, Anchor, FileFrame))>,
    /// Table id in the file → its id in the model and the ids of its columns.
    tables: HashMap<u32, (u32, Vec<Option<u32>>)>,
    listed: Vec<Listed>,
}

impl SlicersIn {
    pub fn frame(&mut self, name: &str, id: u32, anchor: Anchor, file: FileFrame) {
        if self.frames.len() < MAX_SLICERS {
            self.frames.push((name.to_string(), (id, anchor, file)));
        }
    }
    pub fn table(&mut self, file_id: u32, model_id: u32, columns: Vec<Option<u32>>) {
        self.tables.entry(file_id).or_insert((model_id, columns));
    }
}

/// Is this attribute value one of the simple kinds the schema gives it?
fn valid(name: &str, value: &str) -> bool {
    match name {
        "showCaption" | "lockedPosition" | "customListSort" => matches!(value, "0" | "1" | "true" | "false"),
        "rowHeight" | "level" => value.parse::<u32>().is_ok(),
        // A style of the file's own isn't kept, so only the built-in names mean something.
        "style" => value.starts_with("SlicerStyle") && value.chars().all(|c| c.is_ascii_alphanumeric()),
        "sortOrder" => matches!(value, "ascending" | "descending"),
        "crossFilter" => matches!(value, "none" | "showItemsWithDataAtTop" | "showItemsWithNoData"),
        _ => false,
    }
}

fn kept_attrs(e: &El, names: &[&str]) -> Vec<(String, String)> {
    names.iter().filter_map(|n| e.attr(n).filter(|v| valid(n, v)).map(|v| (n.to_string(), v.to_string()))).collect()
}

/// Is this extension, of the workbook or a sheet, one that points at table slicers? They are read
/// through the parts' relationships, and those that can't be kept are reported by name.
pub fn reads(ext: &El) -> bool {
    let holds = |uri: &str, child: &str| {
        ext.attr("uri").is_some_and(|u| u.trim().eq_ignore_ascii_case(uri)) && ext.children.len() == 1 && ext.child(child).is_some()
    };
    holds(EXT_SHEET_SLICERS, "slicerList") || holds(EXT_WORKBOOK_CACHES, "slicerCaches")
}

/// Reads the slicers a sheet lists, with the places its drawing gave them.
pub fn read_sheet(cx: &mut Ctx<'_>, part: &str, sheet: usize) -> Result<(), IoError> {
    let mut frames = std::mem::take(&mut cx.slicers.frames);
    let rels = cx.pkg.rels(part).unwrap_or_default();
    for rel in rels.iter().filter(|r| r.kind == "slicer" && !r.external) {
        let Some(x) = cx.optional_xml(&rel.target)? else { continue };
        for e in x.kids("slicer") {
            let (Some(name), Some(cache)) = (e.attr("name"), e.attr("cache")) else { continue };
            if cx.slicers.listed.len() >= MAX_SLICERS {
                cx.warn(format!("the workbook has more than {MAX_SLICERS} slicers; the rest were dropped"));
                return Ok(());
            }
            let frame = frames.iter().position(|(n, _)| n == name).map(|i| frames.swap_remove(i).1);
            cx.slicers.listed.push(Listed {
                sheet,
                name: name.to_string(),
                cache: cache.to_string(),
                caption: e.attr("caption").map(str::to_string),
                columns: e.attr_u32("columnCount").unwrap_or(1).clamp(1, 20_000),
                attrs: kept_attrs(e, &["showCaption", "level", "style", "lockedPosition", "rowHeight"]),
                frame,
            });
        }
    }
    if !frames.is_empty() {
        cx.warn("a slicer without its slicer part was skipped");
    }
    Ok(())
}

/// Puts the table slicers read from the sheets into the model. Returns the lower-case names of the
/// workbook's slicer caches, whose `#N/A` names belong to the caches and are not the user's.
pub fn attach(cx: &mut Ctx<'_>, wb: &mut Workbook, wb_rels: &[Rel]) -> Result<HashSet<String>, IoError> {
    struct Source {
        table: u32,
        column: u32,
        attrs: Vec<(String, String)>,
    }
    let mut names = HashSet::new();
    let mut sources: HashMap<String, Source> = HashMap::new();
    for rel in wb_rels.iter().filter(|r| r.kind == "slicerCache" && !r.external) {
        let Some(x) = cx.optional_xml(&rel.target)? else { continue };
        let Some(name) = x.attr("name") else { continue };
        names.insert(name.to_ascii_lowercase());
        let table = x.child("extLst").and_then(|l| l.kids("ext").find_map(|e| e.child("tableSlicerCache")));
        if let Some(t) = table
            && let (Some(table), Some(column)) = (t.attr_u32("tableId"), t.attr_u32("column"))
        {
            let attrs = kept_attrs(t, &["sortOrder", "customListSort", "crossFilter"]);
            sources.entry(name.to_ascii_lowercase()).or_insert(Source { table, column, attrs });
        }
    }
    let read = std::mem::take(&mut cx.slicers);
    let by_id: HashMap<u32, (usize, usize)> =
        wb.sheets.iter().enumerate().flat_map(|(si, s)| s.tables.iter().enumerate().map(move |(ti, t)| (t.id, (si, ti)))).collect();
    let mut dropped = Vec::new();
    let mut sheets = HashSet::new();
    for l in read.listed {
        let found = sources.get(&l.cache.to_ascii_lowercase()).zip(l.frame).and_then(|(source, frame)| {
            let (id, columns) = read.tables.get(&source.table)?;
            let (si, ti) = by_id.get(id)?;
            let t = wb.sheets.get(*si)?.tables.get(*ti)?;
            let ci = columns.iter().position(|c| *c == Some(source.column))?;
            let selected = t.filter.iter().find(|(o, _)| *o as usize == ci).and_then(|(_, c)| match c {
                FilterCriterion::Values { values, .. } => Some(values.clone()),
                _ => None,
            });
            Some((t.name.clone(), t.columns.get(ci)?.name.clone(), selected, source.attrs.clone(), frame))
        });
        let Some((table, column, selected, source_attrs, (id, anchor, frame))) = found else {
            dropped.push(l.name);
            continue;
        };
        let file = SlicerFile { name: l.name, cache: l.cache, attrs: l.attrs, source_attrs, frame };
        let slicer = Slicer {
            id,
            caption: l.caption.unwrap_or_else(|| column.clone()),
            table,
            column,
            anchor,
            selected,
            columns: l.columns,
            file: Some(Box::new(file)),
        };
        if let Some(sheet) = wb.sheet_mut(l.sheet) {
            sheet.slicers.push(slicer);
            sheets.insert(l.sheet);
        }
    }
    // The parts list them in an order of their own.
    for si in sheets {
        if let Some(sheet) = wb.sheet_mut(si) {
            sheet.sort_objects();
        }
    }
    if let Some(first) = dropped.first() {
        let more = if dropped.len() > 1 { format!(" and {} more", dropped.len() - 1) } else { String::new() };
        cx.warn(format!("slicer \"{first}\"{more}: only complete slicers of tables are supported; dropped"));
    }
    Ok(names)
}

// ---------------------------------------------------------------- writing

/// The names a slicer is written with.
struct Planned {
    name: String,
    cache: String,
}

/// The slicers a save writes and the ids of the tables they filter.
#[derive(Default)]
pub struct SlicersOut {
    /// By sheet and place in its list; `None` where the slicer has nothing left to filter.
    plan: Vec<Vec<Option<Planned>>>,
    /// Lower-case names of the tables with slicers, with the table's id once it is written.
    tables: HashMap<String, u32>,
    parts: u32,
}

/// `base`, or `base 1`, `base 2`…, whichever is not `taken` yet.
fn free(base: &str, separator: &str, taken: &mut HashSet<String>) -> String {
    let base: String = base.chars().take(MAX_NAME).collect();
    let mut name = base.clone();
    let mut k = 1u32;
    while !taken.insert(name.to_lowercase()) {
        name = format!("{base}{separator}{k}");
        k += 1;
    }
    name
}

impl SlicersOut {
    pub fn new(wb: &Workbook) -> SlicersOut {
        let mut out = SlicersOut::default();
        let mut names = HashSet::new();
        // A cache's name is a workbook name too.
        let mut caches: HashSet<String> = wb.names.iter().map(|n| n.name.to_lowercase()).collect();
        caches.extend(wb.sheets.iter().flat_map(|s| &s.tables).map(|t| t.name.to_lowercase()));
        for sheet in &wb.sheets {
            let plan = sheet.slicers.iter().map(|sl| {
                wb.slicer_source(sl)?;
                out.tables.insert(sl.table.to_lowercase(), 0);
                let file = sl.file.as_deref();
                let name = file.map(|f| f.name.as_str()).filter(|n| !n.is_empty()).unwrap_or(&sl.column);
                let cache = match file.map(|f| f.cache.as_str()) {
                    Some(c) if c.starts_with(|c: char| c.is_alphabetic() || c == '_') && identifier(c) == c => c.to_string(),
                    _ => format!("Slicer_{}", identifier(&sl.column)),
                };
                Some(Planned { name: free(name, " ", &mut names), cache: free(&cache, "", &mut caches) })
            });
            let plan = plan.collect();
            out.plan.push(plan);
        }
        out
    }

    pub fn filters(&self, table: &str) -> bool {
        self.tables.contains_key(&table.to_lowercase())
    }

    pub fn table_written(&mut self, table: &str, id: u32) {
        if let Some(t) = self.tables.get_mut(&table.to_lowercase()) {
            *t = id;
        }
    }

    /// Each slicer of sheet `si` that is written, with its name, for the sheet's drawing.
    pub fn of_sheet<'a>(&self, wb: &'a Workbook, si: usize) -> Vec<(String, &'a Slicer)> {
        self.planned(wb, si).map(|(p, sl)| (p.name.clone(), sl)).collect()
    }

    fn planned<'a, 'b>(&'b self, wb: &'a Workbook, si: usize) -> impl Iterator<Item = (&'b Planned, &'a Slicer)> {
        let slicers = wb.sheet(si).map(|s| s.slicers.as_slice()).unwrap_or_default();
        self.plan.get(si).into_iter().flatten().zip(slicers).filter_map(|(p, sl)| Some((p.as_ref()?, sl)))
    }
}

/// `s` with everything a defined name can't hold replaced.
fn identifier(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect()
}

fn attrs(list: &[(String, String)]) -> String {
    list.iter().filter(|(n, v)| valid(n, v)).fold(String::new(), |mut s, (n, v)| {
        let _ = write!(s, " {n}=\"{}\"", esc_attr(v));
        s
    })
}

/// Writes the slicer part of a sheet and returns the `extLst` entry that points at it.
pub fn write_sheet(wb: &Workbook, si: usize, rels: &mut Rels, out: &mut Out) -> String {
    let mut list = String::new();
    for (p, sl) in out.slicers.planned(wb, si) {
        let kept = sl.file.as_deref().map(|f| f.attrs.as_slice()).unwrap_or_default();
        let _ = write!(list, "<slicer name=\"{}\" cache=\"{}\" caption=\"{}\"", esc_attr(&p.name), esc_attr(&p.cache), esc_attr(&sl.caption));
        if sl.columns > 1 {
            let _ = write!(list, " columnCount=\"{}\"", sl.columns.min(20_000));
        }
        list.push_str(&attrs(kept));
        if !kept.iter().any(|(n, v)| n == "rowHeight" && valid(n, v)) {
            let _ = write!(list, " rowHeight=\"{ROW_HEIGHT}\"");
        }
        list.push_str("/>");
    }
    if list.is_empty() {
        return String::new();
    }
    out.slicers.parts += 1;
    let n = out.slicers.parts;
    let xml = format!("{XML_DECL}<slicers xmlns=\"{NS_X14}\" xmlns:mc=\"{NS_MC}\" mc:Ignorable=\"x\" xmlns:x=\"{NS_MAIN}\">{list}</slicers>");
    out.part(&format!("xl/slicers/slicer{n}.xml"), Some(CT_SLICER), xml.into_bytes());
    let rid = rels.add_uri(REL_SLICER, &format!("../slicers/slicer{n}.xml"));
    format!(
        "<ext uri=\"{EXT_SHEET_SLICERS}\" xmlns:x15=\"{NS_X15}\"><x14:slicerList xmlns:x14=\"{NS_X14}\"><x14:slicer r:id=\"{rid}\"/></x14:slicerList></ext>"
    )
}

/// The workbook's share: the `extLst` entry naming the caches, and the caches' defined names.
#[derive(Default)]
pub struct WorkbookSlicers {
    pub ext: String,
    pub names: String,
}

/// Writes the slicer caches, once every table has its id.
pub fn write_caches(wb: &Workbook, rels: &mut Rels, out: &mut Out) -> WorkbookSlicers {
    let mut parts = Vec::new();
    let mut names = String::new();
    for si in 0..wb.sheets.len() {
        for (p, sl) in out.slicers.planned(wb, si) {
            let Some((ts, ti, ci)) = wb.slicer_source(sl) else { continue };
            let Some(t) = wb.sheet(ts).and_then(|s| s.tables.get(ti)) else { continue };
            let id = out.slicers.tables.get(&t.name.to_lowercase()).copied().unwrap_or(0);
            let source = t.columns.get(ci).map(|c| c.name.as_str()).unwrap_or(&sl.column);
            let kept = sl.file.as_deref().map(|f| f.source_attrs.as_slice()).unwrap_or_default();
            let cache = esc_attr(&p.cache);
            parts.push(format!(
                "{XML_DECL}<slicerCacheDefinition xmlns=\"{NS_X14}\" xmlns:mc=\"{NS_MC}\" mc:Ignorable=\"x\" xmlns:x=\"{NS_MAIN}\" name=\"{cache}\" sourceName=\"{}\"><extLst><x:ext uri=\"{EXT_TABLE_CACHE}\" xmlns:x15=\"{NS_X15}\"><x15:tableSlicerCache tableId=\"{id}\" column=\"{}\"{}/></x:ext></extLst></slicerCacheDefinition>",
                esc_attr(source),
                ci + 1,
                attrs(kept)
            ));
            let _ = write!(names, "<definedName name=\"{cache}\">#N/A</definedName>");
        }
    }
    if parts.is_empty() {
        return WorkbookSlicers::default();
    }
    let mut ext = format!("<ext uri=\"{EXT_WORKBOOK_CACHES}\" xmlns:x15=\"{NS_X15}\"><x15:slicerCaches xmlns:x14=\"{NS_X14}\">");
    for (i, xml) in parts.into_iter().enumerate() {
        let n = i + 1;
        out.part(&format!("xl/slicerCaches/slicerCache{n}.xml"), Some(CT_SLICER_CACHE), xml.into_bytes());
        let rid = rels.add_uri(REL_SLICER_CACHE, &format!("slicerCaches/slicerCache{n}.xml"));
        let _ = write!(ext, "<x14:slicerCache r:id=\"{rid}\"/>");
    }
    ext.push_str("</x15:slicerCaches></ext>");
    WorkbookSlicers { ext, names }
}

/// A slicer's frame in the drawing, with a plain box for programs without slicers.
pub fn frame(name: &str, id: usize, xfrm: &str) -> String {
    let name = esc_attr(name);
    format!(
        "<mc:AlternateContent xmlns:mc=\"{NS_MC}\"><mc:Choice xmlns:sle15=\"http://schemas.microsoft.com/office/drawing/2012/slicer\" Requires=\"sle15\"><xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"{id}\" name=\"{name}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm><a:graphic><a:graphicData uri=\"http://schemas.microsoft.com/office/drawing/2010/slicer\"><sle:slicer xmlns:sle=\"http://schemas.microsoft.com/office/drawing/2010/slicer\" name=\"{name}\"/></a:graphicData></a:graphic></xdr:graphicFrame></mc:Choice><mc:Fallback><xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"0\" name=\"\"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr>{xfrm}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr><xdr:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang=\"en-US\"/><a:t>This slicer can't be shown by this application.</a:t></a:r></a:p></xdr:txBody></xdr:sp></mc:Fallback></mc:AlternateContent>"
    )
}
