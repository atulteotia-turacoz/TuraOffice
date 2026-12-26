//! The sheet records `craft-xls` leaves out, read from the (decrypted) Workbook stream: frozen
//! and split panes, the scroll position, the selection and zoom, outline and page-break view
//! flags, the default column width, hyperlinks, page setup (margins, paper, orientation, scale,
//! fit to pages, page order, first page number, headers and footers, gridlines, headings,
//! centring, manual page breaks), sheet protection, the tab colour, and workbook structure
//! protection. Each record is [MS-XLS] 2.4.x as named at its reader.

use std::collections::BTreeMap;

use turaexcel_core::{CellRef, RangeRef};
use turaexcel_model::{
    Color, ErrorPrintMode, Hyperlink, NotePrintMode, Orientation, PageOrder, PasswordHash, Sheet, SheetProtection, SheetViewMode, Workbook,
};

use super::biff::{self, Cur, Rec};
use super::hlink;
use crate::ReadReport;

/// The most cells one workbook's hyperlinks are spread over (a link on a whole column would
/// otherwise make 65,536 entries).
pub(super) const MAX_LINK_CELLS: usize = 1_000_000;

/// Page setup records (Setup, 2.4.257) as read.
#[derive(Clone, Copy, Debug, Default)]
struct Setup {
    paper: u16,
    scale: u16,
    page_start: i16,
    fit_width: u16,
    fit_height: u16,
    flags: u16,
    header_margin: f64,
    footer_margin: f64,
}

/// Pane (2.4.189).
#[derive(Clone, Copy, Debug, Default)]
struct Pane {
    x: u16,
    y: u16,
    top: u16,
    left: u16,
    active: u8,
}

/// What one worksheet's records say beyond what `craft-xls` reads.
#[derive(Clone, Debug, Default)]
pub(super) struct SheetExtras {
    window2: Option<(u16, u16, u16)>,
    pane: Option<Pane>,
    /// Selection records: pane, active row, active column.
    selections: Vec<(u8, u16, u16)>,
    zoom: Option<u16>,
    wsbool: Option<u16>,
    standard_width: Option<u16>,
    def_col_width: Option<u16>,
    header: Option<String>,
    footer: Option<String>,
    margins: [Option<f64>; 4],
    setup: Option<Setup>,
    print_grid: bool,
    print_headings: bool,
    center_h: bool,
    center_v: bool,
    row_breaks: Vec<(u16, u16, u16)>,
    col_breaks: Vec<(u16, u16, u16)>,
    links: Vec<(RangeRef, Hyperlink)>,
    tips: Vec<(RangeRef, String)>,
    protect: bool,
    password: u16,
    objects_protected: bool,
    scenarios_protected: bool,
    enhanced: Option<u32>,
    tab: Option<u16>,
    unread_links: bool,
}

/// What the workbook's sheet records add, by sheet name, and the structure protection.
#[derive(Clone, Debug, Default)]
pub(super) struct Extras {
    pub sheets: BTreeMap<String, SheetExtras>,
    palette: Vec<u32>,
    protected: bool,
    password: u16,
}

/// Reads the extras of every worksheet of a plain (decrypted) BIFF8 Workbook stream.
pub(super) fn read(stream: &[u8]) -> Extras {
    let g = biff::globals(stream);
    let mut sheets = BTreeMap::new();
    for bs in g.sheets.iter().filter(|b| b.kind == 0) {
        if let Some(recs) = biff::substream(stream, bs.pos) {
            sheets.insert(bs.name.clone(), sheet(&recs, false));
        }
    }
    Extras { sheets, palette: g.palette, protected: g.protected, password: g.password }
}

/// The extras of one sheet's records. `biff5`: the records of an Excel 5.0/95 sheet, whose
/// header and footer texts are byte strings and whose page breaks cross the whole sheet.
pub(super) fn sheet(recs: &[Rec<'_>], biff5: bool) -> SheetExtras {
    let mut x = SheetExtras::default();
    for (i, r) in recs.iter().enumerate() {
        if !view_record(&mut x, r) && !print_record(&mut x, r, biff5) {
            other_record(&mut x, recs, i);
        }
    }
    x
}

/// Window2, Pane, Selection, Scl, WsBool, DefColWidth, StandardWidth, SheetExt.
fn view_record(x: &mut SheetExtras, r: &Rec<'_>) -> bool {
    let mut c = Cur::new(r.data);
    match r.id {
        0x023E => {
            if let (Some(f), Some(top), Some(left)) = (c.u16(), c.u16(), c.u16()) {
                x.window2 = Some((f, top, left));
            }
        }
        0x0041 => {
            if let (Some(px), Some(py), Some(top), Some(left), Some(active)) = (c.u16(), c.u16(), c.u16(), c.u16(), c.u8()) {
                x.pane = Some(Pane { x: px, y: py, top, left, active });
            }
        }
        0x001D => {
            if let (Some(pane), Some(row), Some(col)) = (c.u8(), c.u16(), c.u16()) {
                x.selections.push((pane, row, col));
            }
        }
        0x00A0 => {
            if let (Some(n), Some(d)) = (c.u16(), c.u16())
                && d > 0
            {
                x.zoom = Some((u32::from(n) * 100 / u32::from(d)).clamp(10, 400) as u16);
            }
        }
        0x0081 => x.wsbool = c.u16(),
        0x0099 => x.standard_width = c.u16(),
        0x0055 => x.def_col_width = c.u16(),
        0x0862 => {
            // FrtHeader, cb, then icvPlain in the low 7 bits.
            if c.skip(16).is_some()
                && let Some(v) = c.u32()
            {
                let icv = (v & 0x7F) as u16;
                x.tab = (icv != 0x7F).then_some(icv);
            }
        }
        _ => return false,
    }
    true
}

/// Header, Footer, the margins, Setup, PrintGrid, PrintRowCol, HCenter, VCenter, page breaks.
fn print_record(x: &mut SheetExtras, r: &Rec<'_>, biff5: bool) -> bool {
    let mut c = Cur::new(r.data);
    let text = |c: &mut Cur<'_>| {
        if r.data.is_empty() {
            String::new()
        } else if biff5 {
            let n = usize::from(c.u8().unwrap_or(0));
            c.bytes(n.min(c.remaining())).map(super::biff5::decode_1252).unwrap_or_default()
        } else {
            c.xl_string().unwrap_or_default()
        }
    };
    match r.id {
        0x0014 => x.header = Some(text(&mut c)),
        0x0015 => x.footer = Some(text(&mut c)),
        0x0026..=0x0029 => {
            if let Some(slot) = x.margins.get_mut(usize::from(r.id - 0x0026)) {
                *slot = c.f64().filter(|v| v.is_finite() && (0.0..49.0).contains(v));
            }
        }
        0x00A1 => x.setup = setup(&mut c),
        0x002B => x.print_grid = c.u16() == Some(1),
        0x002A => x.print_headings = c.u16() == Some(1),
        0x0083 => x.center_h = c.u16() == Some(1),
        0x0084 => x.center_v = c.u16() == Some(1),
        0x001B => x.row_breaks = breaks(&mut c, biff5.then_some(255)),
        0x001A => x.col_breaks = breaks(&mut c, biff5.then_some(65_535)),
        _ => return false,
    }
    true
}

/// HLink, HLinkTooltip, Protect, Password, ObjProtect, ScenProtect, FeatHdr.
fn other_record(x: &mut SheetExtras, recs: &[Rec<'_>], i: usize) {
    let Some(r) = recs.get(i) else { return };
    let mut c = Cur::new(r.data);
    match r.id {
        0x01B8 => match hlink::hlink(&biff::with_continues(recs, i)) {
            Some(link) => x.links.push(link),
            None => x.unread_links = true,
        },
        0x0800 => x.tips.extend(hlink::tooltip(r.data)),
        0x0012 => x.protect = c.u16() == Some(1),
        0x0013 => x.password = c.u16().unwrap_or(0),
        0x0063 => x.objects_protected = c.u16() == Some(1),
        0x00DD => x.scenarios_protected = c.u16() == Some(1),
        // FrtHeader, isf (2 = protection), reserved, cbHdrData, then EnhancedProtection.
        0x0867 if c.skip(12).is_some() && c.u16() == Some(2) && c.skip(1).is_some() && c.u32().is_some_and(|n| n != 0) => {
            x.enhanced = c.u32();
        }
        _ => {}
    }
}

fn setup(c: &mut Cur<'_>) -> Option<Setup> {
    let (paper, scale, page_start, fit_width, fit_height, flags) = (c.u16()?, c.u16()?, c.u16()? as i16, c.u16()?, c.u16()?, c.u16()?);
    c.skip(4)?; // iRes, iVRes
    let (header_margin, footer_margin) = (c.f64()?, c.f64()?);
    Some(Setup { paper, scale, page_start, fit_width, fit_height, flags, header_margin, footer_margin })
}

/// HorizontalPageBreaks or VerticalPageBreaks: the line after each break and the lines across.
/// An Excel 5.0/95 break is only its line, across the whole sheet (`whole` is the last line).
fn breaks(c: &mut Cur<'_>, whole: Option<u16>) -> Vec<(u16, u16, u16)> {
    let n = usize::from(c.u16().unwrap_or(0));
    if let Some(last) = whole {
        return (0..n.min(c.remaining() / 2)).map_while(|_| Some((c.u16()?, 0, last))).collect();
    }
    (0..n.min(c.remaining() / 6)).map_while(|_| Some((c.u16()?, c.u16()?, c.u16()?))).collect()
}

impl Extras {
    /// Applies the structure protection; the sheets are done one by one with [`SheetExtras::apply`].
    pub(super) fn apply_workbook(&self, wb: &mut Workbook) {
        if self.protected {
            wb.protected_structure = true;
            wb.structure_password = (self.password != 0).then_some(PasswordHash::Legacy(self.password));
        }
    }

    pub(super) fn palette(&self) -> &[u32] {
        &self.palette
    }
}

impl SheetExtras {
    /// The default column width in pixels the sheet sets (StandardWidth, else DefColWidth).
    pub(super) fn default_col_width(&self) -> Option<f32> {
        if let Some(w) = self.standard_width.filter(|&w| w > 0) {
            return Some(crate::tables::col_width_to_px(f64::from(w) / 256.0));
        }
        self.def_col_width.map(|w| crate::sizes::base_width_px(u32::from(w)))
    }

    /// Sets what the records say on `sheet`. `links_left` counts down the hyperlink cells the
    /// workbook may still take.
    pub(super) fn apply(&self, sheet: &mut Sheet, palette: &[u32], links_left: &mut usize, report: &mut ReadReport) {
        self.apply_view(sheet);
        self.apply_print(sheet);
        self.apply_breaks(sheet);
        self.apply_links(sheet, links_left, report);
        self.apply_protection(sheet);
        if let Some(rgb) = self.tab.and_then(|icv| biff::palette_color(icv, palette)) {
            sheet.tab_color = Some(Color::Rgb(rgb));
        }
    }

    fn apply_view(&self, sheet: &mut Sheet) {
        let flags = self.window2.map_or(0, |(f, _, _)| f);
        if let Some((_, top, left)) = self.window2 {
            sheet.view_top_left = CellRef::new(u32::from(top), u32::from(left));
        }
        if self.window2.is_some() {
            sheet.show_outline_symbols = flags & 0x0080 != 0;
            if flags & 0x0800 != 0 {
                sheet.view = SheetViewMode::PageBreakPreview;
            }
        }
        if let Some(z) = self.zoom {
            sheet.zoom = z;
        }
        if let Some(w) = self.wsbool {
            sheet.summary_below = w & 0x0040 != 0;
            sheet.summary_right = w & 0x0080 != 0;
        }
        let frozen = flags & 0x0008 != 0;
        let active_pane = self.pane.map_or(3, |p| p.active);
        if let Some(p) = self.pane {
            apply_pane(sheet, p, frozen);
        }
        if let Some(&(_, row, col)) = self.selections.iter().find(|s| s.0 == active_pane).or(self.selections.last()) {
            sheet.view_active = CellRef::new(u32::from(row), u32::from(col));
        }
    }

    fn apply_print(&self, sheet: &mut Sheet) {
        let pr = &mut sheet.print;
        // The margins Excel uses for a sheet without the records: 0.75" left and right, 1" top
        // and bottom, 0.5" header and footer.
        let [l, r, t, b] = self.margins;
        let (hdr, ftr) = self.setup.map_or((0.5, 0.5), |s| (s.header_margin, s.footer_margin));
        pr.margins =
            [l.unwrap_or(0.75), r.unwrap_or(0.75), t.unwrap_or(1.0), b.unwrap_or(1.0), hdr.clamp(0.0, 49.0), ftr.clamp(0.0, 49.0)].map(|v| v as f32);
        if let Some(h) = &self.header {
            pr.header = h.chars().take(255).collect();
        }
        if let Some(f) = &self.footer {
            pr.footer = f.chars().take(255).collect();
        }
        pr.gridlines = self.print_grid;
        pr.headings = self.print_headings;
        pr.center_h = self.center_h;
        pr.center_v = self.center_v;
        let fit = self.wsbool.is_some_and(|w| w & 0x0100 != 0);
        if let Some(s) = self.setup {
            apply_setup(sheet, s, fit);
        }
    }

    fn apply_breaks(&self, sheet: &mut Sheet) {
        let pr = &mut sheet.print;
        (pr.row_breaks, pr.row_break_extents) = break_lines(&self.row_breaks, 255);
        (pr.col_breaks, pr.col_break_extents) = break_lines(&self.col_breaks, 65_535);
    }

    fn apply_links(&self, sheet: &mut Sheet, left: &mut usize, report: &mut ReadReport) {
        if self.unread_links {
            report.warn("Some hyperlinks in this .xls file could not be read and were skipped.");
        }
        for (range, link) in &self.links {
            let mut link = link.clone();
            link.tooltip = self.tips.iter().find(|(r, _)| r == range).map(|(_, t)| t.clone());
            for cell in range.iter() {
                if *left == 0 {
                    report.warn("Hyperlinks past the first 1,000,000 cells of this .xls file were skipped.");
                    return;
                }
                *left -= 1;
                sheet.hyperlinks.insert(cell, link.clone());
            }
        }
    }

    fn apply_protection(&self, sheet: &mut Sheet) {
        if !self.protect {
            return;
        }
        // Without the EnhancedProtection of a FeatHdr, a protected sheet allows selecting cells
        // and nothing else.
        let allow = |bit: u32, default: bool| self.enhanced.map_or(default, |e| e & bit != 0);
        sheet.protection = Some(SheetProtection {
            password: (self.password != 0).then_some(PasswordHash::Legacy(self.password)),
            legacy_password_hash: None,
            select_locked: allow(1 << 10, true),
            select_unlocked: allow(1 << 14, true),
            format_cells: allow(1 << 2, false),
            format_columns: allow(1 << 3, false),
            format_rows: allow(1 << 4, false),
            insert_hyperlinks: allow(1 << 7, false),
            insert_columns: allow(1 << 5, false),
            insert_rows: allow(1 << 6, false),
            delete_columns: allow(1 << 8, false),
            delete_rows: allow(1 << 9, false),
            sort: allow(1 << 11, false),
            autofilter: allow(1 << 12, false),
            edit_objects: !self.objects_protected,
            edit_scenarios: !self.scenarios_protected,
        });
    }
}

/// A frozen pane counts rows and columns; a split one twips.
fn apply_pane(sheet: &mut Sheet, p: Pane, frozen: bool) {
    let top_left = CellRef::new(u32::from(p.top), u32::from(p.left));
    if frozen {
        if p.x > 0 || p.y > 0 {
            sheet.freeze = Some((u32::from(p.y), u32::from(p.x)));
            sheet.view_top_left = top_left;
        }
        return;
    }
    if p.x > 0 || p.y > 0 {
        let pane = ["bottomRight", "topRight", "bottomLeft", "topLeft"].get(usize::from(p.active)).map(|s| (*s).to_string());
        sheet.split_pane = Some(turaexcel_model::sheet::SplitPane {
            x: (p.x > 0).then_some(f64::from(p.x)),
            y: (p.y > 0).then_some(f64::from(p.y)),
            top_left: Some(top_left),
            active_pane: pane,
        });
    }
}

fn apply_setup(sheet: &mut Sheet, s: Setup, fit: bool) {
    let pr = &mut sheet.print;
    let flag = |bit: u16| s.flags & bit != 0;
    pr.page_order = if flag(0x0001) { PageOrder::OverThenDown } else { PageOrder::DownThenOver };
    pr.draft = flag(0x0010);
    if !flag(0x0004) {
        if let Some(p) = crate::tables::paper_name(u32::from(s.paper)) {
            pr.paper = p.to_string();
        }
        if (10..=400).contains(&s.scale) {
            pr.scale = s.scale;
        }
        if !flag(0x0040) {
            pr.orientation = if flag(0x0002) { Orientation::Portrait } else { Orientation::Landscape };
        }
        pr.black_and_white = Some(flag(0x0008));
    }
    if flag(0x0020) {
        pr.note_print_mode = Some(if flag(0x0200) { NotePrintMode::AtEnd } else { NotePrintMode::AsDisplayed });
    }
    pr.first_page_number = (flag(0x0080) && s.page_start >= 0).then(|| u32::from(s.page_start.unsigned_abs()));
    pr.error_print_mode = match (s.flags >> 10) & 3 {
        1 => Some(ErrorPrintMode::Blank),
        2 => Some(ErrorPrintMode::Dash),
        3 => Some(ErrorPrintMode::Na),
        _ => None,
    };
    if fit {
        pr.fit_to = Some((s.fit_width.min(32_767), s.fit_height.min(32_767)));
    }
}

/// The break lines and, for a break that crosses only part of the sheet, the lines it crosses.
/// `across_last` is the last line across in BIFF8 (column 255 or row 65,535).
fn break_lines(list: &[(u16, u16, u16)], across_last: u16) -> (Vec<u32>, BTreeMap<u32, (u32, u32)>) {
    let mut lines = Vec::new();
    let mut extents = BTreeMap::new();
    for &(at, first, last) in list.iter().filter(|b| b.0 > 0) {
        lines.push(u32::from(at));
        if first <= last && (first, last) != (0, across_last) {
            extents.insert(u32::from(at), (u32::from(first), u32::from(last)));
        }
    }
    (lines, extents)
}
