use turaexcel_model::ThemeFace;
use turaexcel_model::named_styles::covering;

use super::{
    ACCOUNTING, BorderLine, BorderStyle, Borders, COMMA, CellRef, Color, Fill, Json, NumFmt, RangeRef, Result, Session, Style, StyleId, Theme,
    apply_styles, bad, str_param,
};

/// Built-in cell styles (our own palette).
pub fn builtin_cell_style(name: &str, theme: &Theme) -> Option<Style> {
    let mut s = Style::default();
    s.font.name.clone_from(&theme.minor_font);
    let accent = |i: u8, tint: i16| Color::Theme(i, tint);
    match name {
        "Normal" => {}
        "Good" => {
            s.fill = Fill::solid(Color::rgb(0xC6, 0xEF, 0xCE));
            s.font.color = Color::rgb(0x00, 0x61, 0x00);
        }
        "Bad" => {
            s.fill = Fill::solid(Color::rgb(0xFF, 0xC7, 0xCE));
            s.font.color = Color::rgb(0x9C, 0x00, 0x06);
        }
        "Neutral" => {
            s.fill = Fill::solid(Color::rgb(0xFF, 0xEB, 0x9C));
            s.font.color = Color::rgb(0x9C, 0x57, 0x00);
        }
        "Calculation" => {
            s.fill = Fill::solid(Color::rgb(0xF2, 0xF2, 0xF2));
            s.font.color = Color::rgb(0xFA, 0x7D, 0x00);
            s.font.bold = true;
            let l = BorderLine { style: BorderStyle::Thin, color: Color::rgb(0x7F, 0x7F, 0x7F) };
            s.borders = Borders { left: l, right: l, top: l, bottom: l, ..Default::default() };
        }
        "Check Cell" => {
            s.fill = Fill::solid(Color::rgb(0xA5, 0xA5, 0xA5));
            s.font.color = Color::rgb(0xFF, 0xFF, 0xFF);
            s.font.bold = true;
            let l = BorderLine { style: BorderStyle::Double, color: Color::rgb(0x3F, 0x3F, 0x3F) };
            s.borders = Borders { left: l, right: l, top: l, bottom: l, ..Default::default() };
        }
        "Explanatory Text" => {
            s.font.italic = true;
            s.font.color = Color::rgb(0x7F, 0x7F, 0x7F);
        }
        "Input" => {
            s.fill = Fill::solid(Color::rgb(0xFF, 0xCC, 0x99));
            s.font.color = Color::rgb(0x3F, 0x3F, 0x76);
            let l = BorderLine { style: BorderStyle::Thin, color: Color::rgb(0x7F, 0x7F, 0x7F) };
            s.borders = Borders { left: l, right: l, top: l, bottom: l, ..Default::default() };
        }
        "Linked Cell" => {
            s.font.color = Color::rgb(0xFA, 0x7D, 0x00);
            s.borders.bottom = BorderLine { style: BorderStyle::Double, color: Color::rgb(0xFF, 0x80, 0x01) };
        }
        "Note" => {
            s.fill = Fill::solid(Color::rgb(0xFF, 0xFF, 0xCC));
            let l = BorderLine { style: BorderStyle::Thin, color: Color::rgb(0xB2, 0xB2, 0xB2) };
            s.borders = Borders { left: l, right: l, top: l, bottom: l, ..Default::default() };
        }
        "Output" => {
            s.fill = Fill::solid(Color::rgb(0xF2, 0xF2, 0xF2));
            s.font.color = Color::rgb(0x3F, 0x3F, 0x3F);
            s.font.bold = true;
            let l = BorderLine { style: BorderStyle::Thin, color: Color::rgb(0x3F, 0x3F, 0x3F) };
            s.borders = Borders { left: l, right: l, top: l, bottom: l, ..Default::default() };
        }
        "Warning Text" => s.font.color = Color::rgb(0xFF, 0x00, 0x00),
        "Title" => {
            s.font.size = 18.0;
            s.font.color = Color::Theme(3, 0);
            s.font.name.clone_from(&theme.major_font);
            s.font.theme_face = Some(ThemeFace::Major);
        }
        "Heading 1" => {
            s.font.size = 15.0;
            s.font.bold = true;
            s.font.color = Color::Theme(3, 0);
            s.borders.bottom = BorderLine { style: BorderStyle::Thick, color: accent(4, 0) };
        }
        "Heading 2" => {
            s.font.size = 13.0;
            s.font.bold = true;
            s.font.color = Color::Theme(3, 0);
            s.borders.bottom = BorderLine { style: BorderStyle::Thick, color: accent(4, 500) };
        }
        "Heading 3" => {
            s.font.bold = true;
            s.font.color = Color::Theme(3, 0);
            s.borders.bottom = BorderLine { style: BorderStyle::Medium, color: accent(4, 400) };
        }
        "Heading 4" => {
            s.font.bold = true;
            s.font.color = Color::Theme(3, 0);
        }
        "Total" => {
            s.font.bold = true;
            s.borders.top = BorderLine { style: BorderStyle::Thin, color: accent(4, 0) };
            s.borders.bottom = BorderLine { style: BorderStyle::Double, color: accent(4, 0) };
        }
        "Currency" => s.num_fmt = NumFmt::new(ACCOUNTING),
        "Comma" => s.num_fmt = NumFmt::new(COMMA),
        "Percent" => s.num_fmt = NumFmt::new("0%"),
        "Currency [0]" => s.num_fmt = NumFmt::new("_(\"$\"* #,##0_);_(\"$\"* \\(#,##0\\);_(\"$\"* \"-\"_);_(@_)"),
        "Comma [0]" => s.num_fmt = NumFmt::new("_(* #,##0_);_(* \\(#,##0\\);_(* \"-\"_);_(@_)"),
        n => {
            // AccentN, 20%/40%/60% - AccentN
            let (pct, rest) = match n.split_once("% - ") {
                Some((p, r)) => (p.parse::<i16>().ok(), r),
                None => (None, n),
            };
            let i: u8 = rest.strip_prefix("Accent")?.parse().ok()?;
            if !(1..=6).contains(&i) {
                return None;
            }
            match pct {
                None => {
                    s.fill = Fill::solid(accent(3 + i, 0));
                    s.font.color = Color::Theme(0, 0);
                }
                Some(p) => {
                    s.fill = Fill::solid(accent(3 + i, (1000 - p * 10).clamp(0, 1000)));
                    s.font.color = if p >= 60 { Color::Theme(0, 0) } else { Color::Theme(1, 0) };
                }
            }
        }
    }
    Some(covering(s, builtin_parts(name)))
}

pub const CELL_STYLE_NAMES: &[&str] = &[
    "Normal",
    "Bad",
    "Good",
    "Neutral",
    "Calculation",
    "Check Cell",
    "Explanatory Text",
    "Input",
    "Linked Cell",
    "Note",
    "Output",
    "Warning Text",
    "Heading 1",
    "Heading 2",
    "Heading 3",
    "Heading 4",
    "Title",
    "Total",
    "20% - Accent1",
    "20% - Accent2",
    "20% - Accent3",
    "20% - Accent4",
    "20% - Accent5",
    "20% - Accent6",
    "40% - Accent1",
    "40% - Accent2",
    "40% - Accent3",
    "40% - Accent4",
    "40% - Accent5",
    "40% - Accent6",
    "60% - Accent1",
    "60% - Accent2",
    "60% - Accent3",
    "60% - Accent4",
    "60% - Accent5",
    "60% - Accent6",
    "Accent1",
    "Accent2",
    "Accent3",
    "Accent4",
    "Accent5",
    "Accent6",
    "Comma",
    "Comma [0]",
    "Currency",
    "Currency [0]",
    "Percent",
];

/// The parts Excel's own style covers: number format, font, fill and border. The others stay as the
/// cell has them.
fn builtin_parts(name: &str) -> [bool; 4] {
    match name {
        "Comma" | "Comma [0]" | "Currency" | "Currency [0]" | "Percent" => [true, false, false, false],
        "Explanatory Text" | "Warning Text" | "Title" | "Heading 4" => [false, true, false, false],
        "Heading 1" | "Heading 2" | "Heading 3" | "Total" | "Linked Cell" => [false, true, false, true],
        "Note" => [false, false, true, true],
        "Calculation" | "Check Cell" | "Input" | "Output" => [false, true, true, true],
        _ => [false, true, true, false],
    }
}

pub(super) fn cell_style(s: &mut Session, p: &Json) -> Result<Json> {
    let asked = str_param(p, "name").unwrap_or("Normal").to_string();
    let wb = &s.doc()?.wb;
    // The style of that name in this workbook, or else the built-in one, which is added to it.
    let (name, style, new) = match wb.find_cell_style(&asked) {
        Some(None) => return normal_style(s, p),
        Some(Some(name)) => (name.to_string(), wb.named_style(name).cloned().unwrap_or_default(), false),
        None => {
            let Some(style) = builtin_cell_style(&asked, &wb.theme) else {
                return Err(bad("home.cellStyle", format!("unknown cell style `{asked}`")));
            };
            (asked.clone(), style, true)
        }
    };
    apply_styles(
        s,
        p,
        |wb, id| {
            let st = wb.styles.get(id).with_named(&name, &style);
            wb.styles.intern(st)
        },
        |cx, sheet, ranges| {
            if new {
                cx.wb.add_builtin_style(&name, style.clone());
            }
            name_table_columns(cx, sheet, ranges, Some(&name))
        },
    )
}

/// The style "Normal": the cells become plain, whatever they had.
fn normal_style(s: &mut Session, p: &Json) -> Result<Json> {
    apply_styles(s, p, |_, _| StyleId::DEFAULT, |cx, sheet, ranges| name_table_columns(cx, sheet, ranges, None))
}

/// A style chosen for all data cells of a table's column is the column's too, for the rows that
/// come later.
pub(crate) fn name_table_columns(cx: &mut crate::cmd::Ctx, sheet: usize, ranges: &[RangeRef], name: Option<&str>) -> Result<()> {
    let chosen = |t: &turaexcel_model::Table| -> Vec<usize> {
        let Some(data) = t.data_range() else { return vec![] };
        let whole = |col: u32| {
            let cells = RangeRef::new(CellRef::new(data.start.row, col), CellRef::new(data.end.row, col));
            ranges.iter().any(|r| r.contains(cells.start) && r.contains(cells.end))
        };
        (0..t.columns.len()).filter(|i| whole(data.start.col.saturating_add(*i as u32))).collect()
    };
    let columns: Vec<Vec<usize>> = cx.wb.sheet(sheet).map(|sh| sh.tables.iter().map(chosen).collect()).unwrap_or_default();
    if columns.iter().all(Vec::is_empty) {
        return Ok(());
    }
    for (table, columns) in cx.sheet_mut(sheet)?.tables.iter_mut().zip(columns) {
        for i in columns {
            if let Some(column) = table.columns.get_mut(i) {
                column.formats.data_style = name.map(str::to_string);
            }
        }
    }
    Ok(())
}
