//! File content TuraExcel does not model, carried through unchanged so that saving a workbook
//! never silently drops it (XLSX pass-through: custom XML, external links, connections, query
//! tables, form controls, OLE objects, chart sheets, groups of drawn objects, and the original XML
//! of embedded charts).
//!
//! The data is opaque to everything except the file-format crate: the model only holds it, so a
//! sheet's kept content disappears with the sheet. Only workbook chart-sheet graphs are also
//! retained in native JSON; other unmodelled content remains XLSX-only. (The look of shapes and
//! pictures is part of the JSON format, with the object itself: see [`crate::drawn`].)

use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub(crate) mod chart_sheets;

use crate::features::Chart;
use crate::sheet::Visibility;
use crate::style::Style;

/// Most opaque bytes retained for one workbook (also the XLSX pass-through limit).
pub const MAX_PRESERVED_BYTES: usize = 256 * 1024 * 1024;
/// Largest individual opaque package part.
pub const MAX_PRESERVED_PART_BYTES: usize = 64 * 1024 * 1024;
/// Most retained package parts.
pub const MAX_PRESERVED_PARTS: usize = 4096;
/// Most relationships of one owner (also the limit for one XLSX relationships part).
pub const MAX_PRESERVED_RELS: usize = 10_000;
/// Longest chain of relationships followed from an owner (also the XLSX pass-through limit).
pub const MAX_PRESERVED_CHAIN: usize = 16;

/// Relationship kinds rewritten by TuraExcel or dependent on rewritten content.
pub const REWRITTEN_RELATIONSHIPS: &[&str] = &[
    "officedocument",
    "core-properties",
    "extended-properties",
    "worksheet",
    "chartsheet",
    "dialogsheet",
    "xlmacrosheet",
    "drawing",
    "chart",
    "chartex",
    "chartstyle",
    "chartcolorstyle",
    "chartusershapes",
    "table",
    "pivottable",
    "pivotcachedefinition",
    "pivotcacherecords",
    "comments",
    "vmldrawing",
    "threadedcomment",
    "person",
    "sharedstrings",
    "styles",
    "theme",
    "sheetmetadata",
    "calcchain",
    "vbaproject",
    "rdrichvalue",
    "rdrichvaluestructure",
    "rdrichvaluetypes",
    "rdrichvaluewebimage",
    "rdarray",
    "rdsupportingpropertybag",
    "rdsupportingpropertybagstructure",
    "richvaluerel",
    "slicer",
    "slicercache",
    "timeline",
    "timelinecache",
];

/// Rewritten kinds allowed inside an opaque chart-sheet graph.
pub const CHART_SHEET_RELATIONSHIPS: &[&str] = &["chartsheet", "drawing", "chart", "chartex", "chartstyle", "chartcolorstyle", "chartusershapes"];

/// A relationship from an owning part (the package root, the workbook or a sheet, or a kept part)
/// to a kept part or to an external target.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreservedRel {
    /// The id in the source file (`rId7`). Ids of an owner TuraExcel writes are reassigned on save.
    pub id: String,
    /// The full relationship type URI.
    pub rel_type: String,
    /// The original part name of the target (no leading `/`), or the raw target of an external
    /// relationship. External targets are never opened.
    pub target: String,
    pub external: bool,
}

/// A kept package part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreservedPart {
    /// Part name in the source file (no leading `/`).
    pub name: String,
    pub content_type: String,
    pub data: Arc<[u8]>,
    /// The part's own relationships, ids unchanged (the part's bytes refer to them).
    pub rels: Vec<PreservedRel>,
    /// Differential formats its XML refers to by `dxfId`, by their id in the source file's styles
    /// part. TuraExcel rewrites the styles part, so the ids are renumbered on save (kept
    /// PivotTables).
    pub dxfs: Vec<(u32, Style)>,
    /// Custom number formats its XML refers to by `numFmtId` (code by id in the source file),
    /// renumbered on save like [`Self::dxfs`] (kept PivotTables and pivot caches).
    pub num_fmts: Vec<(u32, String)>,
}

/// A raw XML element of an owning part that refers to kept parts, re-emitted on save with its
/// relationship ids rewritten, or that Excel needs back unchanged (the workbook's `fileVersion`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreservedXml {
    /// Which slot of the owner it belongs in (`externalReferences`, `fileVersion`, `ext`,
    /// `oleObjects`, `controls`).
    pub slot: String,
    /// The element, namespace declarations it needs included.
    pub xml: String,
}

/// Formatted text for an unchanged legacy XLSX note without replies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreservedNoteText {
    pub author: String,
    /// The plain text TuraExcel displayed on import.
    pub text: String,
    /// The XLSX string codec's `<text>` element with phonetic children removed.
    pub xml: String,
}

/// A chart sheet (a sheet that holds one chart and no cells) kept as it was in the source file. Its
/// part, drawing, chart, style and colour parts are in [`Preserved::parts`]; the workbook
/// relationship to it is in [`Preserved::rels`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreservedSheet {
    pub name: String,
    pub visibility: Visibility,
    /// The id of the workbook relationship to the chart sheet part, in the source file.
    pub rel_id: String,
    /// How many worksheets come before it: its position among the model's sheets.
    pub before: usize,
    /// Its `sheetId` in the source file.
    pub sheet_id: u32,
}

/// An embedded chart (a chart in a sheet's drawing) kept as it was in the source file, so that
/// what the model doesn't hold (fonts, point colours, axis bounds, line dashes…) survives a save.
/// It is written in place of TuraExcel's own chart part, with what changed in the chart since
/// ([`Self::chart`] is what it was) and in the cells it reads ([`Self::sources`]) written into it.
#[derive(Clone, Debug, PartialEq)]
pub struct PreservedChart {
    /// The id of the model chart read from it; 0 for a chart inside a [`PreservedGroup`] or on a
    /// [`PreservedSheet`], which has none.
    pub id: u32,
    /// The chart as TuraExcel read it from the kept part (id 0, default anchor), its references
    /// following edits of the workbook as the sheet's own chart's do.
    pub chart: Chart,
    /// Every formula of the chart part in document order, also following edits.
    pub sources: Vec<PreservedChartSource>,
    /// Part name of the chart part in the source file (no leading `/`).
    pub part: String,
    /// The chart part and every part its relationships reach (style, colours, user shapes…).
    pub parts: Vec<PreservedPart>,
}

/// A formula of a kept chart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreservedChartSource {
    pub formula: String,
    /// What the cells it reads held when the file was read, as a hash: the values the chart part
    /// stores for them are out of date once it differs. `None` when that can't be told.
    pub seen: Option<u64>,
}

/// A reference in the kept form controls of a sheet (a linked cell, a list's range), in the
/// properties parts, the sheet's `<controls>` and the VML drawing alike, or in its groups.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreservedRef {
    /// As the kept content has it.
    pub was: String,
    /// What it is now: it follows edits of the workbook as a formula on the sheet does.
    pub now: String,
}

/// A group of drawn objects (shapes, pictures, charts, controls, other groups) kept as the file
/// has it: TuraExcel doesn't show it, and writes it back into the sheet's drawing. Or the hidden
/// shape that stands there for a form control or embedded object kept the same way.
#[derive(Clone, Debug, PartialEq)]
pub struct PreservedGroup {
    /// Its id among those of the sheet's objects.
    pub id: u32,
    /// Whether it stands for a control or embedded object, and is no group.
    pub control: bool,
    /// The group's anchor (or the `mc:AlternateContent` around it), namespace declarations it
    /// needs included.
    pub xml: String,
    /// The width and height it had, in pixels, when its far corner has to follow them because it
    /// doesn't size with the cells.
    pub size: Option<[f32; 2]>,
}

/// A link on a drawn object, or the look of one, that the reader couldn't take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LostLink {
    /// The id of the object it was on; `None` when that object isn't in the model either.
    pub object: Option<u32>,
    /// What messages call the place it was at.
    pub at: String,
}

/// A row or column that kept content is anchored to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreservedLine {
    /// As the kept content has it.
    pub was: u32,
    /// Where it is now.
    pub now: u32,
    /// It was deleted: `now` is the line that took its place.
    pub cut: bool,
}

/// Option buttons of which one at a time is chosen, linked to a cell. The file stores the chosen
/// one, and applications that open it put its number into the cell, so a save has to store the
/// button the cell names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreservedOptions {
    /// The linked cell as the kept content has it ([`PreservedRef::was`]).
    pub link: String,
    /// The buttons in the order of their numbers: 1 is the first.
    pub buttons: Vec<PreservedOption>,
    pub order: OptionOrder,
    /// The button the linked cell named when the file was read: 0 for none, and `None` for text,
    /// which leaves the choice as it is.
    pub seen: Option<usize>,
}

/// A button of [`PreservedOptions`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreservedOption {
    /// Its VML shape number.
    pub shape: u64,
    /// Its properties part, one of [`Preserved::parts`]; `None` when only the VML drawing has it.
    pub part: Option<String>,
}

/// How sure it is that [`PreservedOptions::buttons`] are the set's and in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionOrder {
    Known,
    /// Taken as known unless the choice and the cell in the file say otherwise.
    Likely,
    /// Known only if the choice and the cell in the file say so.
    Unclear,
    Unknown,
}

/// The XLSX custom table styles and the original formatting they refer to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PreservedTableStyles {
    pub default_table: Option<String>,
    pub default_pivot: Option<String>,
    pub styles: Vec<PreservedTableStyle>,
    /// XML for each referenced differential format, with its resolved number format if stated.
    /// A locale-dependent built-in number format without a code has none: its XML is written as is.
    pub dxfs: Vec<(String, Option<crate::NumFmt>)>,
    /// Prefixed namespace declarations inherited from the source style sheet and DXF list.
    pub dxf_namespaces: Vec<(String, String)>,
    pub indexed_colors: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreservedTableStyle {
    pub name: String,
    pub table: Option<bool>,
    pub pivot: Option<bool>,
    pub elements: Vec<PreservedTableStyleElement>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreservedTableStyleElement {
    pub kind: String,
    pub size: Option<u32>,
    /// Index into the kept differential formats, when the element has formatting.
    pub dxf: Option<usize>,
}

/// Unmodelled content kept for one owner (the workbook, which also holds package-root content,
/// or one sheet).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preserved {
    /// Relationships of the package root (`_rels/.rels`) to kept parts (workbook owner only).
    pub package_rels: Vec<PreservedRel>,
    /// Relationships of the owning workbook or sheet part to kept parts.
    pub rels: Vec<PreservedRel>,
    /// Every kept part reachable from `package_rels` and `rels`.
    pub parts: Vec<PreservedPart>,
    /// Owner XML elements that refer to kept parts.
    pub elements: Vec<PreservedXml>,
    /// The sheet's legacy VML drawing when kept elements need its shapes (form controls, OLE
    /// objects). Its own relationships point into `parts`.
    pub vml: Option<PreservedPart>,
    /// Chart sheets, in file order (workbook owner only).
    pub sheets: Vec<PreservedSheet>,
    /// The original parts of the sheet's embedded charts. For the workbook, the charts of its chart
    /// sheets (id 0), whose parts are in [`Self::parts`] too.
    pub charts: Vec<PreservedChart>,
    /// A native JSON file held chart sheets that could not be read, so none were kept. Set only
    /// by the JSON reader, for the open to report; never written.
    pub chart_sheets_unreadable: bool,
    /// The groups of the sheet's drawing (sheet owner only). Their charts are in
    /// [`Self::charts`], the other parts they need in [`Self::parts`].
    pub groups: Vec<PreservedGroup>,
    /// The drawing's relationships the groups refer to, ids unchanged.
    pub group_rels: Vec<PreservedRel>,
    /// What the reader had to leave out (objects of the sheet's drawing, the workbook's chart
    /// sheets): a save loses it for good.
    pub lost: Vec<String>,
    /// The links on the sheet's drawn objects among that (sheet owner only).
    pub lost_links: Vec<LostLink>,
    /// The sheet's drawn objects whose look or frame in the file couldn't be kept whole (sheet
    /// owner only).
    pub lost_looks: Vec<LostLink>,
    /// The rows and columns that groups, form controls and embedded objects are anchored to.
    pub rows: Vec<PreservedLine>,
    pub cols: Vec<PreservedLine>,
    /// The references in the sheet's kept form controls and groups (sheet owner only).
    pub refs: Vec<PreservedRef>,
    /// The sets of option buttons among them (sheet owner only).
    pub options: Vec<PreservedOptions>,
}

impl Preserved {
    /// The chart sheets keep their place among the tabs when the model's worksheet `i` is deleted:
    /// those after it have one worksheet fewer before them.
    pub fn worksheet_removed(&mut self, i: usize) {
        for s in self.sheets.iter_mut().filter(|s| s.before > i) {
            s.before -= 1;
        }
    }

    /// The same when a worksheet is inserted as the model's sheet `at`: the chart sheets after the
    /// worksheet that was there have one more before them. One right before it stays before the
    /// new sheet, as Excel's Insert Sheet puts the new sheet right before the active one.
    pub fn worksheet_inserted(&mut self, at: usize) {
        for s in self.sheets.iter_mut().filter(|s| s.before > at) {
            s.before += 1;
        }
    }

    /// Whether [`Self::worksheet_removed`] or [`Self::worksheet_inserted`] at `i` changes anything.
    pub fn has_chart_sheets_after(&self, i: usize) -> bool {
        self.sheets.iter().any(|s| s.before > i)
    }

    pub fn is_empty(&self) -> bool {
        self.package_rels.is_empty()
            && self.rels.is_empty()
            && self.parts.is_empty()
            && self.elements.is_empty()
            && self.vml.is_none()
            && self.sheets.is_empty()
            && self.charts.is_empty()
            && self.groups.is_empty()
            && self.lost.is_empty()
            && self.lost_links.is_empty()
            && self.lost_looks.is_empty()
    }
    /// Total bytes held.
    pub fn byte_len(&self) -> usize {
        self.parts
            .iter()
            .chain(self.vml.iter())
            .chain(self.charts.iter().flat_map(|c| c.parts.iter()))
            .map(|p| p.data.len())
            .chain(self.groups.iter().map(|g| g.xml.len()))
            .fold(0usize, usize::saturating_add)
    }
    /// Moves what is anchored to rows (or else columns) when lines are inserted or deleted at
    /// `at`: `map` says where a line goes, `None` for a deleted one.
    pub fn move_lines(&mut self, rows: bool, at: u32, map: impl Fn(u32) -> Option<u32>) {
        for line in if rows { &mut self.rows } else { &mut self.cols } {
            match map(line.now) {
                Some(now) => line.now = now,
                None => (line.now, line.cut) = (at, true),
            }
        }
    }
}

/// A kept part the reader could not keep: its package name, its unpacked size and why it was
/// dropped.
///
/// TuraExcel keeps unmodelled content so that a save never loses it. A part above the per-part
/// limit, or one that no longer fits the keep budget (the kept bytes or the part slots another
/// kept part already used), can't be kept, and unlike a part it can rebuild, it can't be put back
/// either, so the writer refuses to save a workbook holding one of these instead of silently
/// losing the part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DroppedPart {
    /// The package part name (`xl/model/item.data`).
    pub name: String,
    /// Its unpacked size in bytes, `None` when the package has no size for it (a missing part).
    pub size: Option<u64>,
    /// Why the keep failed: the limit or the budget it exhausted.
    pub reason: String,
}
