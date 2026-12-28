//! New Office files from what Claude writes: a `.docx` from Markdown-like text (headings, paragraphs
//! with **bold**, *italic* and `code`, bullet and numbered lists, simple tables, quotes) and an
//! `.xlsx` from rows of values. Minimal, standard OOXML that TuraWord, TuraExcel and Microsoft Office
//! open.

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use serde_json::Value;
use zip::write::SimpleFileOptions;

use super::extract::column_name;

/// The most rows an `.xlsx` may be made with.
pub const MAX_ROWS: usize = 20_000;
/// The most columns.
pub const MAX_COLS: usize = 200;

/// `s` safe in XML text and attributes; characters XML 1.0 doesn't allow are dropped.
pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

fn package(parts: &[(&str, String)]) -> Result<Vec<u8>, String> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in parts {
        w.start_file(*name, opts).map_err(|e| e.to_string())?;
        w.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(w.finish().map_err(|e| e.to_string())?.into_inner())
}

const XML_HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

fn core_props(title: &str) -> String {
    format!(
        "{XML_HEAD}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:title>{}</dc:title><dc:creator>TuraOffice</dc:creator></cp:coreProperties>",
        xml_escape(title)
    )
}

const ROOT_RELS_DOCX: &str = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>\
</Relationships>";

const DOCX_TYPES: &str = "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
<Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/>\
<Override PartName=\"/word/numbering.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\"/>\
<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
</Types>";

const DOCX_RELS: &str = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering\" Target=\"numbering.xml\"/>\
</Relationships>";

const W_NS: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";

fn styles() -> String {
    let mut s = format!(
        "{XML_HEAD}<w:styles {W_NS}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:eastAsia=\"Calibri\" w:cs=\"Calibri\"/>\
         <w:sz w:val=\"22\"/><w:szCs w:val=\"22\"/><w:lang w:val=\"en-GB\"/></w:rPr></w:rPrDefault>\
         <w:pPrDefault><w:pPr><w:spacing w:after=\"160\" w:line=\"259\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>\
         <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Title\"><w:name w:val=\"Title\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/>\
         <w:pPr><w:spacing w:after=\"240\"/><w:outlineLvl w:val=\"0\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"48\"/><w:szCs w:val=\"48\"/></w:rPr></w:style>"
    );
    for (level, size) in [(1, 32), (2, 28), (3, 26), (4, 24), (5, 22), (6, 22)] {
        let _ = write!(
            s,
            "<w:style w:type=\"paragraph\" w:styleId=\"Heading{level}\"><w:name w:val=\"heading {level}\"/><w:basedOn w:val=\"Normal\"/>\
             <w:next w:val=\"Normal\"/><w:uiPriority w:val=\"9\"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before=\"240\" w:after=\"120\"/>\
             <w:outlineLvl w:val=\"{}\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"{size}\"/><w:szCs w:val=\"{size}\"/></w:rPr></w:style>",
            level - 1
        );
    }
    s.push_str(
        "<w:style w:type=\"paragraph\" w:styleId=\"ListParagraph\"><w:name w:val=\"List Paragraph\"/><w:basedOn w:val=\"Normal\"/>\
         <w:qFormat/><w:pPr><w:spacing w:after=\"60\"/><w:ind w:left=\"720\"/><w:contextualSpacing/></w:pPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Quote\"><w:name w:val=\"Quote\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/>\
         <w:pPr><w:ind w:left=\"720\" w:right=\"720\"/></w:pPr><w:rPr><w:i/></w:rPr></w:style>\
         <w:style w:type=\"character\" w:styleId=\"Code\"><w:name w:val=\"Code\"/><w:rPr><w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\"/></w:rPr></w:style>\
         <w:style w:type=\"table\" w:default=\"1\" w:styleId=\"TableNormal\"><w:name w:val=\"Normal Table\"/><w:tblPr><w:tblInd w:w=\"0\" w:type=\"dxa\"/>\
         <w:tblCellMar><w:top w:w=\"0\" w:type=\"dxa\"/><w:left w:w=\"108\" w:type=\"dxa\"/><w:bottom w:w=\"0\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style>\
         <w:style w:type=\"table\" w:styleId=\"TableGrid\"><w:name w:val=\"Table Grid\"/><w:basedOn w:val=\"TableNormal\"/><w:pPr><w:spacing w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr>\
         <w:tblPr><w:tblBorders><w:top w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/><w:left w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>\
         <w:bottom w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/><w:right w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>\
         <w:insideH w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/><w:insideV w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/></w:tblBorders></w:tblPr></w:style>\
         </w:styles>",
    );
    s
}

/// numbering.xml: abstract list 0 is bullets, 1 is decimal; `nums` are the lists made (numbered
/// ones each start again at 1).
fn numbering(nums: &[bool]) -> String {
    let mut s = format!("{XML_HEAD}<w:numbering {W_NS}>");
    for (id, numbered) in [(0, false), (1, true)] {
        let _ = write!(s, "<w:abstractNum w:abstractNumId=\"{id}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>");
        for lvl in 0..3 {
            let (fmt, text) =
                if numbered { ("decimal", format!("%{}.", lvl + 1)) } else { ("bullet", ["\u{2022}", "\u{25e6}", "\u{25aa}"][lvl].to_string()) };
            let _ = write!(
                s,
                "<w:lvl w:ilvl=\"{lvl}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{fmt}\"/><w:lvlText w:val=\"{text}\"/><w:lvlJc w:val=\"left\"/>\
                 <w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr></w:lvl>",
                720 * (lvl + 1)
            );
        }
        s.push_str("</w:abstractNum>");
    }
    for (i, numbered) in nums.iter().enumerate() {
        let _ = write!(
            s,
            "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{}\"/>{}</w:num>",
            i + 1,
            u8::from(*numbered),
            if *numbered { "<w:lvlOverride w:ilvl=\"0\"><w:startOverride w:val=\"1\"/></w:lvlOverride>" } else { "" }
        );
    }
    s.push_str("</w:numbering>");
    s
}

/// Runs for a line of Markdown-like text: `**bold**`, `*italic*` or `_italic_`, `` `code` ``.
fn runs(text: &str, bold_all: bool) -> String {
    let mut out = String::new();
    let (mut bold, mut italic, mut code) = (false, false, false);
    let mut buf = String::new();
    let flush = |out: &mut String, buf: &mut String, bold: bool, italic: bool, code: bool| {
        if buf.is_empty() {
            return;
        }
        let mut props = String::new();
        if code {
            props.push_str("<w:rStyle w:val=\"Code\"/>");
        }
        if bold || bold_all {
            props.push_str("<w:b/>");
        }
        if italic {
            props.push_str("<w:i/>");
        }
        let props = if props.is_empty() { String::new() } else { format!("<w:rPr>{props}</w:rPr>") };
        let _ = write!(out, "<w:r>{props}<w:t xml:space=\"preserve\">{}</w:t></w:r>", xml_escape(buf));
        buf.clear();
    };
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '`' {
            flush(&mut out, &mut buf, bold, italic, code);
            code = !code;
        } else if !code && c == '*' && next == Some('*') {
            flush(&mut out, &mut buf, bold, italic, code);
            bold = !bold;
            i += 1;
        } else if !code && (c == '*' || c == '_') && is_emphasis(&chars, i, italic) {
            flush(&mut out, &mut buf, bold, italic, code);
            italic = !italic;
        } else if c == '\\' && next.is_some_and(|n| "*_`\\|#".contains(n)) {
            buf.push(next.unwrap_or(c));
            i += 1;
        } else {
            buf.push(c);
        }
        i += 1;
    }
    flush(&mut out, &mut buf, bold, italic, code);
    out
}

/// Whether the `*` or `_` at `i` opens (or, when `open`, closes) emphasis, rather than being a
/// character in a word such as `snake_case` or `2*3`.
fn is_emphasis(chars: &[char], i: usize, open: bool) -> bool {
    let before = if i == 0 { None } else { chars.get(i - 1).copied() };
    let after = chars.get(i + 1).copied();
    if open {
        before.is_some_and(|b| !b.is_whitespace()) && after.is_none_or(|a| !a.is_alphanumeric())
    } else {
        before.is_none_or(|b| !b.is_alphanumeric()) && after.is_some_and(|a| !a.is_whitespace())
    }
}

fn paragraph(style: Option<&str>, num: Option<(usize, usize)>, text: &str, bold_all: bool) -> String {
    let mut ppr = String::new();
    if let Some(s) = style {
        let _ = write!(ppr, "<w:pStyle w:val=\"{s}\"/>");
    }
    if let Some((id, lvl)) = num {
        let _ = write!(ppr, "<w:numPr><w:ilvl w:val=\"{lvl}\"/><w:numId w:val=\"{id}\"/></w:numPr>");
    }
    let ppr = if ppr.is_empty() { String::new() } else { format!("<w:pPr>{ppr}</w:pPr>") };
    format!("<w:p>{ppr}{}</w:p>", runs(text, bold_all))
}

/// A table row's cells: `| a | b |` → `["a", "b"]`.
fn table_cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    t.split('|').map(|c| c.trim().to_string()).collect()
}

/// Whether a table line is the separator under the header (`|---|:---:|`).
fn separator(line: &str) -> bool {
    let cells = table_cells(line);
    !cells.is_empty() && cells.iter().all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')) && c.contains('-'))
}

fn table(lines: &[&str]) -> String {
    let header = lines.len() > 1 && separator(lines[1]);
    let rows: Vec<Vec<String>> = lines.iter().filter(|l| !separator(l)).map(|l| table_cells(l)).collect();
    let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let width = 9026 / cols;
    let mut s = String::from(
        "<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"0\" w:type=\"auto\"/><w:tblLook w:val=\"04A0\" w:firstRow=\"1\"/></w:tblPr><w:tblGrid>",
    );
    for _ in 0..cols {
        let _ = write!(s, "<w:gridCol w:w=\"{width}\"/>");
    }
    s.push_str("</w:tblGrid>");
    for (i, r) in rows.iter().enumerate() {
        s.push_str("<w:tr>");
        if i == 0 && header {
            s.push_str("<w:trPr><w:tblHeader/></w:trPr>");
        }
        for c in 0..cols {
            let text = r.get(c).map_or("", String::as_str);
            let _ =
                write!(s, "<w:tc><w:tcPr><w:tcW w:w=\"{width}\" w:type=\"dxa\"/></w:tcPr>{}</w:tc>", paragraph(None, None, text, i == 0 && header));
        }
        s.push_str("</w:tr>");
    }
    s.push_str("</w:tbl><w:p/>");
    s
}

/// A list item: (level, numbered, text), from `- x`, `* x`, `+ x` or `1. x`, indented two spaces a
/// level.
fn list_item(line: &str) -> Option<(usize, bool, &str)> {
    let indent = line.len() - line.trim_start().len();
    let t = line.trim_start();
    let level = (indent / 2).min(2);
    for b in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(b) {
            return Some((level, false, rest.trim()));
        }
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && digits <= 3 {
        let rest = &t[digits..];
        if let Some(rest) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return Some((level, true, rest.trim()));
        }
    }
    None
}

/// The body of document.xml from Markdown-like text, and the lists it made.
fn body(text: &str) -> (String, Vec<bool>) {
    let mut out = String::new();
    let mut nums: Vec<bool> = Vec::new();
    // The list being written: its numId and whether it is numbered.
    let mut list: Option<(usize, bool)> = None;
    let mut para: Vec<&str> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let flush = |out: &mut String, para: &mut Vec<&str>| {
        if !para.is_empty() {
            out.push_str(&paragraph(None, None, &para.join(" "), false));
            para.clear();
        }
    };
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim_end();
        let t = line.trim();
        if t.is_empty() {
            flush(&mut out, &mut para);
            list = None;
            i += 1;
            continue;
        }
        if t.starts_with('|') {
            flush(&mut out, &mut para);
            list = None;
            let start = i;
            while i < lines.len() && lines[i].trim().starts_with('|') {
                i += 1;
            }
            out.push_str(&table(&lines[start..i]));
            continue;
        }
        let hashes = t.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            flush(&mut out, &mut para);
            list = None;
            let style = format!("Heading{hashes}");
            out.push_str(&paragraph(Some(&style), None, t[hashes..].trim(), false));
            i += 1;
            continue;
        }
        if t.chars().all(|c| c == '-' || c == '*' || c == '_') && t.len() >= 3 {
            flush(&mut out, &mut para);
            list = None;
            i += 1;
            continue;
        }
        if let Some((level, numbered, item)) = list_item(line) {
            flush(&mut out, &mut para);
            let id = match list {
                Some((id, n)) if n == numbered || level > 0 => id,
                _ => {
                    nums.push(numbered);
                    let id = nums.len();
                    list = Some((id, numbered));
                    id
                }
            };
            out.push_str(&paragraph(Some("ListParagraph"), Some((id, level)), item, false));
            i += 1;
            continue;
        }
        if let Some(q) = t.strip_prefix('>') {
            flush(&mut out, &mut para);
            list = None;
            out.push_str(&paragraph(Some("Quote"), None, q.trim(), false));
            i += 1;
            continue;
        }
        list = None;
        para.push(t);
        i += 1;
    }
    flush(&mut out, &mut para);
    (out, nums)
}

/// A `.docx` titled `title` with `text` (Markdown-like) as its content.
pub fn docx(title: &str, text: &str) -> Result<Vec<u8>, String> {
    let (body, nums) = body(text);
    let document = format!(
        "{XML_HEAD}<w:document {W_NS} xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><w:body>{body}\
         <w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" \
         w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>"
    );
    package(&[
        ("[Content_Types].xml", format!("{XML_HEAD}{DOCX_TYPES}")),
        ("_rels/.rels", format!("{XML_HEAD}{ROOT_RELS_DOCX}")),
        ("word/document.xml", document),
        ("word/_rels/document.xml.rels", format!("{XML_HEAD}{DOCX_RELS}")),
        ("word/styles.xml", styles()),
        ("word/numbering.xml", numbering(&nums)),
        ("docProps/core.xml", core_props(title)),
    ])
}

/// Whether `name` can name a sheet: 1 to 31 characters, none of `[]:*?/\`.
pub fn valid_sheet_name(name: &str) -> bool {
    let n = name.chars().count();
    (1..=31).contains(&n) && !name.chars().any(|c| "[]:*?/\\".contains(c) || c.is_control()) && !name.starts_with('\'')
}

/// An `.xlsx` with one sheet `sheet` of `rows` (strings, numbers, booleans or null; a string
/// starting with `=` is a formula). With `header`, the first row is bold.
pub fn xlsx(title: &str, sheet: &str, rows: &[Vec<Value>], header: bool) -> Result<Vec<u8>, String> {
    if rows.len() > MAX_ROWS {
        return Err(format!("at most {MAX_ROWS} rows"));
    }
    let mut data = String::new();
    for (r, row) in rows.iter().enumerate() {
        if row.len() > MAX_COLS {
            return Err(format!("at most {MAX_COLS} columns"));
        }
        let n = r + 1;
        let _ = write!(data, "<row r=\"{n}\">");
        let style = if header && r == 0 { " s=\"1\"" } else { "" };
        for (c, v) in row.iter().enumerate() {
            let at = format!("{}{n}", column_name(c));
            match v {
                Value::Null => {}
                Value::Bool(b) => {
                    let _ = write!(data, "<c r=\"{at}\" t=\"b\"{style}><v>{}</v></c>", u8::from(*b));
                }
                Value::Number(num) => {
                    let _ = write!(data, "<c r=\"{at}\"{style}><v>{num}</v></c>");
                }
                Value::String(s) if s.len() > 1 && s.starts_with('=') => {
                    let _ = write!(data, "<c r=\"{at}\"{style}><f>{}</f></c>", xml_escape(&s[1..]));
                }
                Value::String(s) => {
                    let _ = write!(data, "<c r=\"{at}\" t=\"inlineStr\"{style}><is><t xml:space=\"preserve\">{}</t></is></c>", xml_escape(s));
                }
                other => {
                    let _ = write!(data, "<c r=\"{at}\" t=\"inlineStr\"{style}><is><t>{}</t></is></c>", xml_escape(&other.to_string()));
                }
            }
        }
        data.push_str("</row>");
    }
    let main = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
    let rel = "xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";
    let freeze = if header && !rows.is_empty() {
        "<sheetViews><sheetView workbookViewId=\"0\"><pane ySplit=\"1\" topLeftCell=\"A2\" activePane=\"bottomLeft\" state=\"frozen\"/></sheetView></sheetViews>"
    } else {
        ""
    };
    let sheet_xml = format!("{XML_HEAD}<worksheet {main} {rel}>{freeze}<sheetData>{data}</sheetData></worksheet>");
    let book = format!(
        "{XML_HEAD}<workbook {main} {rel}><sheets><sheet name=\"{}\" sheetId=\"1\" r:id=\"rId1\"/></sheets><calcPr calcId=\"191029\" fullCalcOnLoad=\"1\"/></workbook>",
        xml_escape(sheet)
    );
    let styles = format!(
        "{XML_HEAD}<styleSheet {main}><fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts>\
         <fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills>\
         <borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\
         <cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
         <cellXfs count=\"2\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/><xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/></cellXfs>\
         <cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>"
    );
    let types = "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
         <Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
         <Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>\
         <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/></Types>";
    let root_rels = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
         <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/></Relationships>";
    let book_rels = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
         <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>";
    package(&[
        ("[Content_Types].xml", format!("{XML_HEAD}{types}")),
        ("_rels/.rels", format!("{XML_HEAD}{root_rels}")),
        ("xl/workbook.xml", book),
        ("xl/_rels/workbook.xml.rels", format!("{XML_HEAD}{book_rels}")),
        ("xl/worksheets/sheet1.xml", sheet_xml),
        ("xl/styles.xml", styles),
        ("docProps/core.xml", core_props(title)),
    ])
}

#[cfg(test)]
mod tests {
    use super::super::extract::text_of;
    use super::*;
    use serde_json::json;

    #[test]
    fn markdown_becomes_a_docx_that_reads_back() {
        let md = "# Study report\n\nThe **primary** endpoint was met in *most* sites.\nSecond line.\n\n## Results\n\n- First finding\n- Second finding\n  - Detail\n\n1. Step one\n2. Step two\n\n| Arm | N |\n|---|---|\n| A | 12 |\n| B | 15 |\n\n> A quote & <tag>\n";
        let bytes = docx("Report", md).unwrap();
        let text = text_of("turaword", bytes).unwrap();
        for want in [
            "# Study report",
            "The primary endpoint was met in most sites. Second line.",
            "## Results",
            "- First finding",
            "- Detail",
            "- Step one",
            "| Arm | N |",
            "| A | 12 |",
            "A quote & <tag>",
        ] {
            assert!(text.contains(want), "{want:?} in {text}");
        }
    }

    #[test]
    fn inline_marks_and_plain_underscores() {
        let r = runs("a **b** *c* `d` snake_case 2*3", false);
        assert!(r.contains("<w:b/></w:rPr><w:t xml:space=\"preserve\">b</w:t>"), "{r}");
        assert!(r.contains("<w:i/></w:rPr><w:t xml:space=\"preserve\">c</w:t>"), "{r}");
        assert!(r.contains("<w:rStyle w:val=\"Code\"/></w:rPr><w:t xml:space=\"preserve\">d</w:t>"), "{r}");
        assert!(r.contains("snake_case 2*3"), "{r}");
        assert_eq!(xml_escape("a\u{1}b<"), "ab&lt;");
    }

    #[test]
    fn rows_become_an_xlsx_that_reads_back() {
        let rows = vec![
            vec![json!("Visit"), json!("Patients"), json!("Done")],
            vec![json!("Week 1"), json!(12), json!(true)],
            vec![json!("Week 2"), json!(10.5), Value::Null],
            vec![json!("Total"), json!("=SUM(B2:B3)")],
        ];
        let bytes = xlsx("Visits", "Visits", &rows, true).unwrap();
        let text = text_of("turaexcel", bytes).unwrap();
        assert!(text.contains("## Sheet: Visits (4 rows with data, columns A–C"), "{text}");
        assert!(text.contains("Visit\tPatients\tDone\nWeek 1\t12\tTRUE\nWeek 2\t10.5\nTotal\t=SUM(B2:B3)"), "{text}");
        assert!(valid_sheet_name("Visits") && !valid_sheet_name("a/b") && !valid_sheet_name(&"x".repeat(32)));
    }
}
