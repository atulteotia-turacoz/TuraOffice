//! Cell formats, number formats, column widths and row heights of an OpenDocument spreadsheet
//! (OASIS ODF 1.3 part 3: `style:style`, the `number:*-style` data styles, `table:table-column`
//! and `table:table-row`).

use std::collections::HashMap;

use turaexcel_model::{BorderLine, BorderStyle, Color, Fill, HAlign, NumFmt, Style, Underline, VAlign};

use crate::xml::El;

/// What the styles say, by style name.
#[derive(Default)]
pub struct OdsStyles {
    /// `table-cell` styles, resolved through their parents, with their data style's format.
    pub cells: HashMap<String, Style>,
    /// `table-column` styles: width in pixels.
    columns: HashMap<String, f32>,
    /// `table-row` styles: height in pixels, when not the optimal height.
    rows: HashMap<String, f32>,
}

/// A sheet's columns and rows as the file lists them.
#[derive(Default)]
pub struct Lines {
    /// (first column, count, width in pixels, default cell style)
    pub columns: Vec<(u32, u32, Option<f32>, Option<String>)>,
    /// (first row, count, height in pixels)
    pub rows: Vec<(u32, u32, f32)>,
}

/// A length (`2.258cm`, `0.178in`, `12pt`) in pixels at 96 per inch.
pub fn length_px(s: &str) -> Option<f32> {
    let s = s.trim();
    let split = s.find(|c: char| c.is_ascii_alphabetic() || c == '%')?;
    let (n, unit) = s.split_at(split);
    let n: f32 = n.trim().parse().ok()?;
    let px = match unit {
        "cm" => n * 96.0 / 2.54,
        "mm" => n * 96.0 / 25.4,
        "in" | "inch" => n * 96.0,
        "pt" => n * 96.0 / 72.0,
        "pc" => n * 16.0,
        "px" => n,
        _ => return None,
    };
    (px.is_finite() && px >= 0.0).then_some(px)
}

fn points(s: &str) -> Option<f32> {
    length_px(s).map(|px| px * 72.0 / 96.0)
}

fn color(s: &str) -> Option<Color> {
    let hex = s.trim().strip_prefix('#')?;
    (hex.len() == 6).then(|| u32::from_str_radix(hex, 16).ok().map(Color::Rgb)).flatten()
}

impl OdsStyles {
    /// Reads `styles.xml` (common styles and their data styles) and `content.xml` (automatic
    /// styles), in that order: an automatic style may name a common one as its parent.
    pub fn read(styles_xml: Option<&El>, content: &El) -> OdsStyles {
        let mut defs: HashMap<String, &El> = HashMap::new();
        let mut data: HashMap<String, String> = HashMap::new();
        let mut default_cell: Option<&El> = None;
        let mut out = OdsStyles::default();
        for root in styles_xml.into_iter().chain(Some(content)) {
            for section in root.children.iter().filter(|c| matches!(c.name.as_str(), "styles" | "automatic-styles")) {
                for e in &section.children {
                    match e.name.as_str() {
                        "style" => {
                            let Some(name) = e.attr("name") else { continue };
                            match e.attr("family") {
                                Some("table-cell") => {
                                    defs.insert(name.to_string(), e);
                                }
                                Some("table-column") => {
                                    if let Some(w) = e.child("table-column-properties").and_then(|p| p.attr("column-width")).and_then(length_px) {
                                        out.columns.insert(name.to_string(), w);
                                    }
                                }
                                Some("table-row") => {
                                    let p = e.child("table-row-properties");
                                    let optimal = p.and_then(|p| p.attr("use-optimal-row-height")) == Some("true");
                                    if let Some(h) = p.and_then(|p| p.attr("row-height")).and_then(length_px).filter(|_| !optimal) {
                                        out.rows.insert(name.to_string(), h);
                                    }
                                }
                                _ => {}
                            }
                        }
                        "default-style" if e.attr("family") == Some("table-cell") => default_cell = Some(e),
                        n if n.ends_with("-style") && n != "default-style" => {
                            if let (Some(name), Some(code)) = (e.attr("name"), data_style_code(e)) {
                                data.insert(name.to_string(), code);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        let mut base = Style::default();
        if let Some(d) = default_cell {
            apply_properties(&mut base, d);
        }
        for name in defs.keys() {
            let mut chain = Vec::new();
            let mut at = Some(name.as_str());
            while let Some(n) = at {
                let Some(e) = defs.get(n) else { break };
                if chain.len() > 32 || chain.iter().any(|x: &&El| std::ptr::eq(*x, *e)) {
                    break;
                }
                chain.push(*e);
                at = e.attr("parent-style-name");
            }
            let mut st = base.clone();
            for e in chain.iter().rev() {
                apply_properties(&mut st, e);
                if let Some(code) = e.attr("data-style-name").and_then(|d| data.get(d)) {
                    st.num_fmt = NumFmt::new(code);
                }
            }
            out.cells.insert(name.clone(), st);
        }
        out
    }

    /// The columns and rows of each `table:table` of `content.xml`, in order.
    pub fn lines(&self, content: &El) -> Vec<Lines> {
        let Some(sheet) = content.child("body").and_then(|b| b.child("spreadsheet")) else { return vec![] };
        sheet.kids("table").map(|t| self.table_lines(t)).collect()
    }

    fn table_lines(&self, table: &El) -> Lines {
        let mut lines = Lines::default();
        let (mut col, mut row) = (0u32, 0u32);
        let mut stack: Vec<&El> = table.children.iter().rev().collect();
        while let Some(e) = stack.pop() {
            match e.name.as_str() {
                "table-column" => {
                    let n = e.attr_u32("number-columns-repeated").unwrap_or(1).clamp(1, turaexcel_core::MAX_COLS);
                    let width = e.attr("style-name").and_then(|s| self.columns.get(s)).copied();
                    let style = e.attr("default-cell-style-name").filter(|s| *s != "Default").map(str::to_string);
                    if col < turaexcel_core::MAX_COLS && (width.is_some() || style.is_some()) {
                        lines.columns.push((col, n.min(turaexcel_core::MAX_COLS - col), width, style));
                    }
                    col = col.saturating_add(n);
                }
                "table-row" => {
                    let n = e.attr_u32("number-rows-repeated").unwrap_or(1).max(1);
                    if let Some(h) = e.attr("style-name").and_then(|s| self.rows.get(s)).copied()
                        && row < turaexcel_core::MAX_ROWS
                    {
                        lines.rows.push((row, n.min(turaexcel_core::MAX_ROWS - row), h));
                    }
                    row = row.saturating_add(n);
                }
                "table-columns" | "table-header-columns" | "table-column-group" | "table-rows" | "table-header-rows" | "table-row-group" => {
                    stack.extend(e.children.iter().rev());
                }
                _ => {}
            }
        }
        lines
    }
}

fn border(s: &str) -> Option<BorderLine> {
    let s = s.trim();
    if s == "none" || s.is_empty() {
        return None;
    }
    let mut width = 0.75f32;
    let mut kind = "solid";
    let mut col = Color::Auto;
    for part in s.split_whitespace() {
        if let Some(c) = color(part) {
            col = c;
        } else if let Some(w) = points(part) {
            width = w;
        } else {
            kind = part;
        }
    }
    let style = match kind {
        "double" => BorderStyle::Double,
        "dotted" => BorderStyle::Dotted,
        "dashed" if width > 1.0 => BorderStyle::MediumDashed,
        "dashed" => BorderStyle::Dashed,
        "dash-dot" => BorderStyle::DashDot,
        "dash-dot-dot" => BorderStyle::DashDotDot,
        _ if width >= 2.0 => BorderStyle::Thick,
        _ if width > 1.0 => BorderStyle::Medium,
        _ if width < 0.5 => BorderStyle::Hair,
        _ => BorderStyle::Thin,
    };
    Some(BorderLine { style, color: col })
}

/// Applies a style element's cell, paragraph and text properties.
fn apply_properties(st: &mut Style, e: &El) {
    if let Some(p) = e.child("table-cell-properties") {
        cell_properties(st, p);
    }
    if let Some(p) = e.child("paragraph-properties") {
        match p.attr("text-align") {
            Some("start" | "left") => st.align.h = HAlign::Left,
            Some("center") => st.align.h = HAlign::Center,
            Some("end" | "right") => st.align.h = HAlign::Right,
            Some("justify") => st.align.h = HAlign::Justify,
            _ => {}
        }
        if let Some(m) = p.attr("margin-left").and_then(length_px).filter(|m| *m > 0.0) {
            // Excel indents by about three characters' width (9 px) a level.
            st.align.indent = (m / 9.0).round().clamp(0.0, 250.0) as u8;
        }
    }
    if let Some(p) = e.child("text-properties") {
        text_properties(st, p);
    }
}

fn cell_properties(st: &mut Style, p: &El) {
    if let Some(c) = p.attr("background-color").and_then(color) {
        st.fill = Fill::solid(c);
    } else if p.attr("background-color") == Some("transparent") {
        st.fill = Fill::default();
    }
    if let Some(b) = p.attr("border") {
        let line = border(b).unwrap_or_default();
        st.borders.left = line;
        st.borders.right = line;
        st.borders.top = line;
        st.borders.bottom = line;
    }
    for (attr, side) in [("border-left", 0), ("border-right", 1), ("border-top", 2), ("border-bottom", 3)] {
        if let Some(b) = p.attr(attr) {
            let line = border(b).unwrap_or_default();
            match side {
                0 => st.borders.left = line,
                1 => st.borders.right = line,
                2 => st.borders.top = line,
                _ => st.borders.bottom = line,
            }
        }
    }
    if let Some(b) = p.attr("diagonal-tl-br") {
        st.borders.diag_down = border(b).unwrap_or_default();
    }
    if let Some(b) = p.attr("diagonal-bl-tr") {
        st.borders.diag_up = border(b).unwrap_or_default();
    }
    if p.attr("wrap-option") == Some("wrap") {
        st.align.wrap = true;
    }
    if p.attr("shrink-to-fit") == Some("true") {
        st.align.shrink = true;
    }
    match p.attr("vertical-align") {
        Some("top") => st.align.v = VAlign::Top,
        Some("middle") => st.align.v = VAlign::Center,
        Some("bottom") => st.align.v = VAlign::Bottom,
        _ => {}
    }
    if let Some(a) = p.attr("rotation-angle").and_then(|a| a.trim_end_matches("deg").parse::<f32>().ok()) {
        let a = a.rem_euclid(360.0);
        st.align.rotation = if a <= 90.0 {
            a as i16
        } else if a >= 270.0 {
            (a - 360.0) as i16
        } else {
            0
        };
    }
    if p.attr("cell-protect").is_some_and(|c| c.contains("none")) {
        st.protection.locked = false;
    }
}

fn text_properties(st: &mut Style, p: &El) {
    if let Some(name) = p.attr("font-name").or_else(|| p.attr("font-family")) {
        st.font.name = name.trim_matches('\'').to_string();
        st.font.minor = false;
    }
    if let Some(size) = p.attr("font-size").and_then(points).filter(|s| *s >= 1.0 && *s <= 409.0) {
        st.font.size = size;
    }
    match p.attr("font-weight") {
        Some("bold" | "600" | "700" | "800" | "900") => st.font.bold = true,
        Some("normal" | "400") => st.font.bold = false,
        _ => {}
    }
    match p.attr("font-style") {
        Some("italic" | "oblique") => st.font.italic = true,
        Some("normal") => st.font.italic = false,
        _ => {}
    }
    match (p.attr("text-underline-style"), p.attr("text-underline-type")) {
        (Some("none"), _) => st.font.underline = Underline::None,
        (Some(_), Some("double")) => st.font.underline = Underline::Double,
        (Some(_), _) => st.font.underline = Underline::Single,
        _ => {}
    }
    if let Some(s) = p.attr("text-line-through-style") {
        st.font.strike = s != "none";
    }
    if let Some(c) = p.attr("color").and_then(color) {
        st.font.color = c;
    }
}

/// The Excel number format code of a `number:*-style` element.
fn data_style_code(e: &El) -> Option<String> {
    let mut code = String::new();
    for c in &e.children {
        match c.name.as_str() {
            "number" => code.push_str(&number_code(c)),
            "scientific-number" => {
                code.push_str(&number_code(c));
                code.push_str("E+");
                code.push_str(&"0".repeat(c.attr_u32("min-exponent-digits").unwrap_or(2).clamp(1, 5) as usize));
            }
            "fraction" => {
                let n = c.attr_u32("min-numerator-digits").unwrap_or(1).clamp(1, 5) as usize;
                let d = c.attr_u32("min-denominator-digits").unwrap_or(1).clamp(1, 5) as usize;
                let whole = c.attr_u32("min-integer-digits").unwrap_or(0);
                if whole > 0 {
                    code.push_str("# ");
                }
                code.push_str(&format!("{}/{}", "?".repeat(n), "?".repeat(d)));
            }
            "currency-symbol" => {
                let sym = c.text.trim();
                if !sym.is_empty() {
                    code.push_str(&format!("[${sym}]"));
                }
            }
            "text" => code.push_str(&literal(&c.text)),
            "text-content" => code.push('@'),
            "boolean" => code.push_str("\"TRUE\";\"TRUE\";\"FALSE\""),
            "year" => code.push_str(if long(c) { "yyyy" } else { "yy" }),
            "month" if c.attr("textual") == Some("true") => code.push_str(if long(c) { "mmmm" } else { "mmm" }),
            "month" => code.push_str(if long(c) { "mm" } else { "m" }),
            "day" => code.push_str(if long(c) { "dd" } else { "d" }),
            "day-of-week" => code.push_str(if long(c) { "dddd" } else { "ddd" }),
            "hours" if e.name == "time-style" && e.attr("truncate-on-overflow") == Some("false") => code.push_str("[h]"),
            "hours" => code.push_str(if long(c) { "hh" } else { "h" }),
            "minutes" => code.push_str(if long(c) { "mm" } else { "m" }),
            "seconds" => {
                code.push_str(if long(c) { "ss" } else { "s" });
                if let Some(d) = c.attr_u32("decimal-places").filter(|d| *d > 0) {
                    code.push('.');
                    code.push_str(&"0".repeat(d.min(3) as usize));
                }
            }
            "am-pm" => code.push_str("AM/PM"),
            _ => {}
        }
    }
    (!code.is_empty() && code != "General").then_some(code)
}

fn long(e: &El) -> bool {
    e.attr("style") == Some("long")
}

fn literal(t: &str) -> String {
    match t {
        "" => String::new(),
        "%" | " " | "-" | "/" | ":" | "," | "." | "(" | ")" => t.to_string(),
        _ => format!("\"{}\"", t.replace('"', "")),
    }
}

fn number_code(c: &El) -> String {
    let decimals = c.attr_u32("decimal-places").unwrap_or(0).min(30) as usize;
    let min_int = c.attr_u32("min-integer-digits").unwrap_or(1).min(15) as usize;
    let mut s = if c.attr("grouping") == Some("true") {
        match min_int {
            0 => "#,###".to_string(),
            1 => "#,##0".to_string(),
            2 => "#,#00".to_string(),
            _ => "#,000".to_string(),
        }
    } else if min_int == 0 {
        "#".to_string()
    } else {
        "0".repeat(min_int)
    };
    if decimals > 0 {
        s.push('.');
        s.push_str(&"0".repeat(decimals));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::{data_style_code, length_px};
    use crate::xml::parse;

    #[test]
    fn lengths_and_data_styles_follow_odf() {
        assert!((length_px("2.54cm").unwrap() - 96.0).abs() < 1e-3);
        assert_eq!(length_px("12pt"), Some(16.0));
        let code = |xml: &str| data_style_code(&parse(xml.as_bytes()).unwrap());
        assert_eq!(
            code(r#"<number-style><number decimal-places="2" min-integer-digits="1" grouping="true"/></number-style>"#).as_deref(),
            Some("#,##0.00")
        );
        assert_eq!(
            code(r#"<percentage-style><number decimal-places="1" min-integer-digits="1"/><text>%</text></percentage-style>"#).as_deref(),
            Some("0.0%")
        );
        assert_eq!(
            code(r#"<date-style><day style="long"/><text>/</text><month style="long"/><text>/</text><year style="long"/></date-style>"#).as_deref(),
            Some("dd/mm/yyyy")
        );
        assert_eq!(
            code(r#"<currency-style><currency-symbol>₹</currency-symbol><number decimal-places="2" min-integer-digits="1" grouping="true"/></currency-style>"#).as_deref(),
            Some("[$₹]#,##0.00")
        );
        assert_eq!(
            code(r#"<time-style truncate-on-overflow="false"><hours/><text>:</text><minutes style="long"/></time-style>"#).as_deref(),
            Some("[h]:mm")
        );
    }
}
