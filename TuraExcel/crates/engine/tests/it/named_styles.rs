//! Cells keep the named style they were made from, which of their parts are their own, and the
//! apostrophe mark; the styles, theme fonts and table entries of a file stay as they were, and
//! commands change only what they are about.

use std::collections::BTreeMap;

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;

use crate::drawn_objects::{open, part, saved};
use crate::saved_objects::{attrs, consistent, parts, run, zipped};

const SHEET: &str = "xl/worksheets/sheet1.xml";
const STYLES: &str = "xl/styles.xml";
const TABLE: &str = "xl/tables/table1.xml";
const ONLY_NUMBER: &str = r#"applyFont="0" applyFill="0" applyBorder="0" applyAlignment="0" applyProtection="0""#;
const NAMES: &str = r#"<cellStyle name="Currency" xfId="1" builtinId="4"/><cellStyle name="Emphasis" xfId="3" builtinId="26" customBuiltin="1"/><cellStyle name="Normal" xfId="0" builtinId="0"/><cellStyle name="Project code" xfId="2"/><cellStyle name="RowLevel_2" xfId="4" builtinId="1" iLevel="1" hidden="1"/>"#;

/// The formats of cells, in the order of the cells of [`sheet`].
const FORMATS: &str = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="164" fontId="2" fillId="2" borderId="0" xfId="1" applyFont="1" applyFill="1"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" quotePrefix="1"/><xf numFmtId="0" fontId="3" fillId="0" borderId="0" xfId="2"/><xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="1" applyNumberFormat="1" applyAlignment="1"/><xf numFmtId="0" fontId="4" fillId="0" borderId="0" xfId="0" applyFont="1"/><xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="1"/>"#;

/// A workbook with the cells B1 to B6 in those formats, a row and a column in the last, and the
/// styles `names`; a table at D1:E4 with formats and styles.
fn book_with(names: &str) -> Vec<u8> {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "range.setValues", json!({"range": "D1", "values": [["Name", "Amount"], ["a", 1], ["b", 2], ["Total", 3]]}));
    run(&mut s, "insert.table", json!({"range": "D1:E4", "header": true}));
    let mut parts = parts(&saved(&mut s).package);
    let font = |inside: &str| format!(r#"<font>{inside}<family val="2"/></font>"#);
    let styles = format!(
        r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="0.00[$EUR]"/></numFmts><fonts count="5">{}{}{}{}{}</fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFFFFF00"/><bgColor indexed="64"/></patternFill></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="5"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="164" fontId="1" fillId="0" borderId="0" {ONLY_NUMBER}/><xf numFmtId="0" fontId="3" fillId="0" borderId="0"/><xf numFmtId="0" fontId="2" fillId="2" borderId="0" applyNumberFormat="0" applyBorder="0" applyAlignment="0" applyProtection="0"/><xf numFmtId="0" fontId="3" fillId="0" borderId="0" applyNumberFormat="0"/></cellStyleXfs><cellXfs count="7">{FORMATS}</cellXfs><cellStyles count="5">{names}</cellStyles><dxfs count="3"><dxf><numFmt numFmtId="2" formatCode="0.00"/></dxf><dxf><font><b/></font></dxf><dxf><fill><patternFill patternType="solid"><fgColor rgb="FF00FF00"/><bgColor rgb="FF00FF00"/></patternFill></fill></dxf></dxfs></styleSheet>"#,
        font(r#"<sz val="11"/><color theme="1"/><name val="Calibri"/>"#).replace("</font>", r#"<scheme val="minor"/></font>"#),
        font(r#"<sz val="11"/><color theme="1"/><name val="Calibri"/>"#),
        font(r#"<i/><sz val="11"/><color rgb="FF006100"/><name val="Arial"/>"#),
        font(r#"<b/><sz val="11"/><color theme="1"/><name val="Arial"/>"#),
        font(r#"<sz val="18"/><color theme="3"/><name val="Cambria"/>"#).replace("</font>", r#"<scheme val="major"/></font>"#),
    );
    let currency = attrs(names, "name")[0];
    let mut edit = |name: &str, f: &dyn Fn(String) -> String| {
        let text = String::from_utf8(parts[name].clone()).unwrap();
        let new = f(text.clone());
        assert_ne!(new, text, "{name}");
        parts.insert(name.into(), new.into_bytes());
    };
    edit(STYLES, &|_| styles.clone());
    edit("xl/theme/theme1.xml", &|t| {
        let (before, rest) = t.split_once("<a:majorFont><a:latin typeface=\"").unwrap();
        format!("{before}<a:majorFont><a:latin typeface=\"Cambria\"{}", rest.split_once('"').unwrap().1)
    });
    edit(SHEET, &|t| {
        let (before, rest) = t.split_once("<sheetData>").unwrap();
        let (cells, after) = rest.split_once("</sheetData>").unwrap();
        let mut cells = cells.to_string();
        for (row, value) in (1..).zip(["12", "", "7", "8", "9", "10"]) {
            let cell = if value.is_empty() {
                format!(r#"<c r="B{row}" s="{row}" t="inlineStr"><is><t>0012</t></is></c>"#)
            } else {
                format!(r#"<c r="B{row}" s="{row}"><v>{value}</v></c>"#)
            };
            let start = format!("<row r=\"{row}\"");
            match cells.split_once(&start) {
                Some((above, rest)) => {
                    let (attrs, rest) = rest.split_once('>').unwrap();
                    cells = format!("{above}{start}{attrs}>{cell}{rest}");
                }
                None => cells += &format!("{start}>{cell}</row>"),
            }
        }
        cells += r#"<row r="9" s="6" customFormat="1"/>"#;
        let before = before.split("<cols>").next().unwrap();
        format!(r#"{before}<cols><col min="8" max="8" width="12" style="6" customWidth="1"/></cols><sheetData>{cells}</sheetData>{after}"#)
    });
    edit(TABLE, &|t| {
        let t = t.replacen("<table ", r#"<table headerRowDxfId="1" headerRowCellStyle="Project code" "#, 1);
        let t = t.replace(r#" name="Name""#, r#" name="Name" dataDxfId="2" totalsRowDxfId="1""#);
        t.replace(r#" name="Amount""#, r#" name="Amount" totalsRowDxfId="0" dataCellStyle="Currency""#.replace("Currency", currency).as_str())
    });
    zipped(parts)
}

fn book() -> Vec<u8> {
    book_with(NAMES)
}

/// The elements `name` in `xml`, each with what is in it.
fn elements(xml: &str, name: &str) -> Vec<String> {
    let mut found = vec![];
    for rest in xml.split(&format!("<{name}")).skip(1).filter(|r| r.starts_with([' ', '>', '/'])) {
        let tag = rest.split_once('>').unwrap().0;
        let whole = if tag.ends_with('/') { tag.to_string() } else { rest.split(&format!("</{name}>")).next().unwrap().to_string() };
        found.push(whole);
    }
    found
}

fn inside(xml: &str, name: &str) -> String {
    elements(xml, name).first().map(|e| e.split_once('>').map_or("", |(_, e)| e).to_string()).unwrap_or_default()
}

/// What a saved format says: its style, the parts that are its own (`Number`, `Font`…, with the
/// value of the flag), the mark, the format code's id, the fill and the font.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    style: String,
    own: BTreeMap<String, String>,
    quoted: bool,
    number: String,
    fill: String,
    font: String,
}

impl Look {
    fn own(&self) -> Vec<&str> {
        self.own.iter().filter(|(_, v)| *v == "1").map(|(k, _)| k.as_str()).collect()
    }
}

fn attr(tag: &str, name: &str) -> String {
    attrs(&format!(" {tag}"), name).first().map(|v| v.to_string()).unwrap_or_default()
}

/// The looks of the cell formats of a package, by index.
fn looks(package: &[u8]) -> Vec<Look> {
    let styles = part(package, STYLES);
    let names: BTreeMap<String, String> =
        elements(&inside(&styles, "cellStyles"), "cellStyle").iter().map(|e| (attr(e, "xfId"), attr(e, "name"))).collect();
    let (fonts, fills) = (elements(&inside(&styles, "fonts"), "font"), elements(&inside(&styles, "fills"), "fill"));
    let codes: BTreeMap<String, String> = elements(&styles, "numFmt").iter().map(|e| (attr(e, "numFmtId"), attr(e, "formatCode"))).collect();
    let look = |xf: &String| {
        let head = xf.split('>').next().unwrap();
        let own = head.split(" apply").skip(1).map(|a| {
            let (name, value) = a.split_once('=').unwrap();
            (name.to_string(), value[1..2].to_string())
        });
        let at = |list: &[String], id: &str| list[attr(head, id).parse::<usize>().unwrap()].clone();
        let id = attr(head, "numFmtId");
        Look {
            style: names.get(&attr(head, "xfId")).unwrap_or_else(|| panic!("no style for {xf}")).clone(),
            own: own.collect(),
            quoted: attr(head, "quotePrefix") == "1",
            number: codes.get(&id).cloned().unwrap_or(id),
            fill: at(&fills, "fillId"),
            font: at(&fonts, "fontId"),
        }
    };
    elements(&inside(&styles, "cellXfs"), "xf").iter().map(look).collect()
}

/// The look of `cell`, a `row` or a `col` of the sheet with part `sheet`.
fn look_in(package: &[u8], sheet: &str, at: &str) -> Look {
    let xml = part(package, sheet);
    let index = if let Some(row) = at.strip_prefix("row ") {
        attr(&elements(&xml, "row").into_iter().find(|r| attr(r.split('>').next().unwrap(), "r") == row).unwrap(), "s")
    } else if let Some(col) = at.strip_prefix("col ") {
        let col: u32 = col.parse().unwrap();
        let on = |c: &String| attr(c, "min").parse::<u32>().unwrap() <= col && col <= attr(c, "max").parse().unwrap();
        attr(&elements(&xml, "col").into_iter().find(on).unwrap(), "style")
    } else {
        elements(&xml, "c").iter().find(|c| attr(c, "r") == at).map(|c| attr(c, "s")).unwrap_or_else(|| panic!("no {at}"))
    };
    looks(package)[index.parse::<usize>().unwrap_or(0)].clone()
}

fn look(s: &mut Session, at: &str) -> Look {
    look_in(&saved(s).package, SHEET, at)
}

const PLACES: [&str; 8] = ["B1", "B2", "B3", "B4", "B5", "B6", "row 9", "col 8"];

/// The formats of the cells, the styles and the table of a package.
fn all(package: &[u8]) -> (Vec<Look>, Vec<String>, Vec<String>) {
    consistent(package);
    let styles = part(package, STYLES);
    let ids = elements(&inside(&styles, "cellStyles"), "cellStyle");
    let xfs = elements(&inside(&styles, "cellStyleXfs"), "xf");
    // The style without its index, and the flags it has.
    let named = ids.iter().map(|e| {
        let id = attr(e, "xfId");
        let xf = &xfs[id.parse::<usize>().unwrap()];
        let flags: Vec<_> = xf.split('>').next().unwrap().trim_end_matches('/').split(' ').filter(|a| a.starts_with("apply")).collect();
        format!("{} {}", e.trim_end_matches('/').replace(&format!(r#" xfId="{id}""#), ""), flags.join(" "))
    });
    (PLACES.map(|at| look_in(package, SHEET, at)).into(), named.collect(), table(package))
}

/// The table and its columns, with the formats they point to in place of the ids.
fn table(package: &[u8]) -> Vec<String> {
    let (xml, styles) = (part(package, TABLE), part(package, STYLES));
    let formats = elements(&inside(&styles, "dxfs"), "dxf");
    let tags = [elements(&xml, "table"), elements(&xml, "tableColumn")].concat();
    let keep = |tag: &String| {
        let tag = tag.split('>').next().unwrap();
        let said = ["name", "headerRowDxfId", "dataDxfId", "totalsRowDxfId", "headerRowCellStyle", "dataCellStyle", "totalsRowCellStyle"];
        let value = |name: &str| {
            let value = attr(tag, name);
            if name.ends_with("DxfId") && !value.is_empty() { formats[value.parse::<usize>().unwrap()].clone() } else { value }
        };
        said.map(|name| format!("{name}={}", value(name))).join(" ")
    };
    tags.iter().map(keep).collect()
}

#[test]
fn what_nobody_changed_is_stored_as_it_was() {
    let file = book();
    let was = all(&file);
    assert_eq!(was.0[0].style, "Currency");
    assert!(was.2[1].contains("dataDxfId=><fill>"), "{:?}", was.2);
    let mut s = open(&file).0;
    let first = saved(&mut s).package;
    assert_eq!(all(&first), was);
    assert_eq!(all(&saved(&mut open(&first).0).package), was, "saved twice");
    let json = run(&mut s, "file.saveBytes", json!({"format": "json"}));
    let mut back = Session::new();
    run(&mut back, "file.open", json!({"name": "back.json", "base64": json["base64"]}));
    assert_eq!(all(&saved(&mut back).package), was, "by way of TuraExcel's own format");
}

#[test]
fn the_first_style_keeps_its_own_name() {
    let names = NAMES.replace(r#"name="Normal""#, r#"name="Обычный""#).replace(r#"name="Currency""#, r#"name="Денежный""#);
    let file = book_with(&names);
    let was = all(&file);
    let mut s = open(&file).0;
    assert_eq!(all(&saved(&mut s).package), was);
    // The style is found by what it is built in as, not added a second time.
    run(&mut s, "home.cellStyle", json!({"range": "B6", "name": "Currency"}));
    run(&mut s, "home.cellStyle", json!({"range": "B1", "name": "Normal"}));
    let package = saved(&mut s).package;
    assert_eq!(look_in(&package, SHEET, "B6").style, "Денежный");
    assert_eq!(look_in(&package, SHEET, "B1").style, "Обычный");
    assert_eq!(all(&package).1, was.1);
}

#[test]
fn a_style_of_ones_own_stays_that_whatever_its_name() {
    let file = book_with(&NAMES.replace("Project code", "Good"));
    let (was, now) = (all(&file), all(&saved(&mut open(&file).0).package));
    assert_eq!((now.0, now.1), (was.0, was.1));
}

#[test]
fn styles_that_fit_nothing_do_no_harm() {
    // Entries without a format, twice the same name, and a cell that refers to no style.
    let names = format!(r#"{NAMES}<cellStyle name="Lost" xfId="99"/><cellStyle xfId="1"/><cellStyle name="Currency" xfId="2"/>"#);
    let names = names.replace(r#"<cellStyle name="Project code" xfId="2"/>"#, "");
    let mut s = open(&book_with(&names)).0;
    let package = saved(&mut s).package;
    consistent(&package);
    assert_eq!(look_in(&package, SHEET, "B1").style, "Currency");
    assert!(!part(&package, STYLES).contains("Lost"));
    assert!(look_in(&package, SHEET, "B3").font.contains("<b/>"), "a cell looks the same whatever its style");
}

#[test]
fn typing_and_clearing_contents_leave_the_format() {
    let mut s = open(&book()).0;
    let was = all(&saved(&mut s).package).0;
    for input in ["text", "5", "=1+1", "'007", ""] {
        for cell in &PLACES[..6] {
            run(&mut s, "cell.set", json!({"cell": cell, "input": input}));
        }
        let now = all(&saved(&mut s).package).0;
        for ((now, was), cell) in now.iter().zip(&was).zip(PLACES) {
            // An apostrophe marks a cell that has no mark yet, and that stays.
            let marked = now.quoted && !was.quoted;
            assert_eq!(Look { quoted: was.quoted, ..now.clone() }, *was, "{cell} {input}");
            assert!(!marked || matches!(input, "'007" | ""), "{cell} {input}");
        }
    }
    run(&mut s, "edit.clearContents", json!({"range": "B1:B6"}));
    assert!(look(&mut s, "B2").quoted);

    run(&mut s, "home.numberFormat", json!({"range": "A2", "code": "@"}));
    for cell in ["A1", "A2"] {
        run(&mut s, "cell.set", json!({"cell": cell, "input": "'0042"}));
        assert!(look(&mut s, cell).quoted, "{cell}");
        assert_eq!(run(&mut s, "cell.get", json!({"cell": cell}))["value"], json!("0042"), "{cell}");
    }
}

#[test]
fn a_changed_part_is_the_cells_own_and_the_style_stays() {
    let change = |id: &str, mut params: Json| {
        let mut s = open(&book()).0;
        let was = look(&mut s, "B6");
        assert!(was.own().is_empty());
        params["range"] = json!("B6");
        run(&mut s, id, params);
        let now = look(&mut s, "B6");
        assert_eq!(now.style, "Currency", "{id}");
        assert_ne!(now, was, "{id}");
        now.own().iter().map(|o| o.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(change("home.bold", json!({"on": true})), ["Font"]);
    assert_eq!(change("home.fillColor", json!({"color": "#00FF00"})), ["Fill"]);
    assert_eq!(change("home.borders", json!({"preset": "all"})), ["Border"]);
    assert_eq!(change("home.numberFormat", json!({"code": "0.000"})), ["NumberFormat"]);
    assert_eq!(change("home.formatCells", json!({"style": {"align": {"wrap": true}}})), ["Alignment"]);
    // The dialog sends the whole format of one cell: the style of another is not a part of it.
    let mut s = open(&book()).0;
    let style = run(&mut s, "cell.get", json!({"cell": "B2"}))["style"].clone();
    run(&mut s, "home.formatCells", json!({"range": "B4", "style": style}));
    let now = look(&mut s, "B4");
    assert_eq!((now.style.as_str(), now.quoted), ("Currency", false));
}

#[test]
fn a_chosen_style_gives_the_parts_it_covers() {
    let mut s = open(&book()).0;
    let was = look(&mut s, "B1");
    run(&mut s, "home.cellStyle", json!({"range": "B1", "name": "Bad"}));
    let bad = look(&mut s, "B1");
    assert_eq!((bad.style.as_str(), &bad.number), ("Bad", &was.number));
    assert!(bad.fill != was.fill && bad.font != was.font && !bad.font.contains("<i/>"), "{bad:?}");
    assert_eq!(bad.own(), ["NumberFormat"], "the format it had is its own now");

    run(&mut s, "home.cellStyle", json!({"range": "B1", "name": "Percent"}));
    let percent = look(&mut s, "B1");
    assert_eq!((percent.style.as_str(), &percent.fill, &percent.font), ("Percent", &bad.fill, &bad.font));
    assert_ne!(percent.number, bad.number);
    let plain = look(&mut s, "B5");
    run(&mut s, "home.cellStyle", json!({"range": "B5", "name": "Percent"}));
    let now = look(&mut s, "B5");
    assert_eq!((&now.fill, &now.font), (&plain.fill, &plain.font));

    // The styles are written as Excel's own, with the parts they cover, beside those of the file.
    let styles = all(&saved(&mut s).package).1;
    let percent = styles.iter().find(|s| s.contains(r#"name="Percent""#)).unwrap();
    assert!(percent.contains(r#"builtinId="5""#) && !percent.contains("customBuiltin") && percent.contains(r#"applyFont="0""#), "{percent}");
    assert_eq!(styles.len(), 7);
}

#[test]
fn normal_and_cleared_formats_take_everything_away() {
    for (id, params) in [("home.cellStyle", json!({"range": "B1:B6", "name": "Normal"})), ("edit.clearFormats", json!({"range": "B1:B6"}))] {
        let mut s = open(&book()).0;
        run(&mut s, id, params);
        let package = saved(&mut s).package;
        let plain = looks(&package)[0].clone();
        for cell in &PLACES[..6] {
            assert_eq!(look_in(&package, SHEET, cell), plain, "{id} {cell}");
        }
        assert_eq!((plain.style.as_str(), plain.quoted, plain.number.as_str()), ("Normal", false, "0"));
    }
}

#[test]
fn style_and_mark_go_along_with_the_cells() {
    let mut s = open(&book()).0;
    let was = all(&saved(&mut s).package);
    run(&mut s, "edit.copy", json!({"range": "B1:B6"}));
    run(&mut s, "edit.paste", json!({"at": "J1"}));
    run(&mut s, "selection.set", json!({"range": "B2"}));
    run(&mut s, "edit.formatPainter", json!({}));
    run(&mut s, "edit.formatPainter", json!({"apply": "L2"}));
    let package = saved(&mut s).package;
    for row in 1..=6 {
        assert_eq!(look_in(&package, SHEET, &format!("J{row}")), was.0[row - 1]);
    }
    assert_eq!(look_in(&package, SHEET, "L2"), was.0[1]);

    run(&mut s, "sheet.move", json!({"sheet": 0, "to": 1, "copy": true}));
    let package = saved(&mut s).package;
    for (at, was) in PLACES.iter().zip(&was.0) {
        assert_eq!(look_in(&package, "xl/worksheets/sheet2.xml", at), *was, "{at} of the copied sheet");
    }

    // A new row takes the formats of the one above, a new column those of the one beside it.
    let mut s = open(&book()).0;
    run(&mut s, "home.insertRows", json!({"rows": "10:10"}));
    run(&mut s, "home.insertColumns", json!({"cols": "C:C"}));
    let package = saved(&mut s).package;
    assert_eq!(look_in(&package, SHEET, "row 10"), was.0[6]);
    assert_eq!(look_in(&package, SHEET, "C1"), was.0[0]);
    assert_eq!(look_in(&package, SHEET, "col 9"), was.0[7]);
    run(&mut s, "edit.undo", json!({"steps": 2}));
    assert_eq!(all(&saved(&mut s).package), was);
}

#[test]
fn a_style_goes_along_to_another_workbook() {
    let mut s = open(&book()).0;
    let was = all(&saved(&mut s).package);
    run(&mut s, "edit.copy", json!({"range": "B1:B6"}));
    s.new_workbook();
    run(&mut s, "edit.paste", json!({"at": "B1"}));
    let package = saved(&mut s).package;
    consistent(&package);
    for (at, was) in PLACES[..6].iter().zip(&was.0) {
        assert_eq!(look_in(&package, SHEET, at).style, was.style, "{at}");
        assert_eq!(look_in(&package, SHEET, at).quoted, was.quoted, "{at}");
    }
    let styles = all_styles(&package);
    let currency = styles.iter().find(|s| s.contains(r#"name="Currency""#)).unwrap();
    assert!(was.1.contains(currency), "{currency}");
}

fn all_styles(package: &[u8]) -> Vec<String> {
    let styles = part(package, STYLES);
    let xfs = elements(&inside(&styles, "cellStyleXfs"), "xf");
    let flags = |id: &str| -> Vec<String> {
        let head = xfs[id.parse::<usize>().unwrap()].split('>').next().unwrap().trim_end_matches('/').to_string();
        head.split(' ').filter(|a| a.starts_with("apply")).map(str::to_string).collect()
    };
    elements(&inside(&styles, "cellStyles"), "cellStyle")
        .iter()
        .map(|e| {
            let id = attr(e, "xfId");
            format!("{} {}", e.trim_end_matches('/').replace(&format!(r#" xfId="{id}""#), ""), flags(&id).join(" "))
        })
        .collect()
}

#[test]
fn cells_follow_their_style_in_the_parts_that_are_not_their_own() {
    let mut s = open(&book()).0;
    // B6 and the row have "Currency" with nothing of their own, B1 its own font and fill.
    let was = look(&mut s, "B1");
    run(&mut s, "cell.set", json!({"cell": "A8", "input": "1"}));
    run(&mut s, "home.numberFormat", json!({"range": "A8", "code": "0.0000"}));
    run(&mut s, "home.newCellStyle", json!({"name": "Currency", "fromCell": "A8"}));
    let package = saved(&mut s).package;
    let (b1, b4, b6) = (look_in(&package, SHEET, "B1"), look_in(&package, SHEET, "B4"), look_in(&package, SHEET, "B6"));
    assert_eq!([&b6.number, &b1.number], ["0.0000"; 2]);
    assert_eq!((&b1.font, &b1.fill), (&was.font, &was.fill));
    assert_ne!(b4.number, "0.0000", "B4 has its own number format");
    assert_eq!(look_in(&package, SHEET, "row 9").number, "0.0000");
    let styles = all_styles(&package);
    let currency = styles.iter().find(|s| s.contains(r#"name="Currency""#)).unwrap();
    assert!(currency.contains(r#"builtinId="4""#) && currency.contains(r#"customBuiltin="1""#), "{currency}");
    // A new style of the user's own isn't a built-in one.
    run(&mut s, "home.newCellStyle", json!({"name": "Mine", "fromCell": "A8"}));
    let mine = all_styles(&saved(&mut s).package).into_iter().find(|s| s.contains(r#"name="Mine""#)).unwrap();
    assert!(!mine.contains("uiltin"), "{mine}");
}

#[test]
fn fonts_follow_the_theme_until_a_face_is_chosen() {
    let fonts = |s: &mut Session| [look(s, "B5").font, looks(&saved(s).package)[0].font.clone()];
    for (id, [major, minor]) in [("pageLayout.themeFonts", ["major", "minor"]), ("pageLayout.theme", ["majorFont", "minorFont"])] {
        let mut s = open(&book()).0;
        run(&mut s, "home.bold", json!({"range": "B5", "on": true}));
        run(&mut s, "home.fontSize", json!({"range": "B5", "size": 20}));
        let was = fonts(&mut s);
        assert!(was[0].contains(r#"<name val="Cambria"/>"#) && was[0].contains(r#"<scheme val="major"/>"#), "{was:?}");
        let own = look(&mut s, "B1").font;
        run(&mut s, id, json!({major: "Georgia", minor: "Verdana"}));
        assert_eq!(fonts(&mut s), [was[0].replace("Cambria", "Georgia"), was[1].replace("Calibri", "Verdana")], "{id}");
        assert_eq!(look(&mut s, "B1").font, own);
        run(&mut s, "home.fontName", json!({"range": "B5", "name": "Tahoma"}));
        let chosen = look(&mut s, "B5").font;
        assert!(chosen.contains("Tahoma") && !chosen.contains("scheme"), "{chosen}");
        // A face chosen by hand stays, also when the theme comes to have it and leaves it again.
        run(&mut s, id, json!({major: "Tahoma", minor: "Arial"}));
        run(&mut s, id, json!({major: "Georgia", minor: "Verdana"}));
        assert_eq!(look(&mut s, "B5").font, chosen);
        assert_eq!(look(&mut s, "B1").font, own);
    }
}

#[test]
fn a_table_keeps_its_formats_when_it_changes() {
    let mut s = open(&book()).0;
    let was = table(&saved(&mut s).package);
    run(&mut s, "home.insertRows", json!({"rows": "3:3"}));
    assert_eq!(table(&saved(&mut s).package), was);
    run(&mut s, "home.insertColumns", json!({"cols": "E:E"}));
    let now = table(&saved(&mut s).package);
    assert_eq!([&now[0], &now[1], &now[3]], [&was[0], &was[1], &was[2]]);
    assert!(!now[2].contains("<"), "the new column has none: {}", now[2]);

    // A style chosen for the data of a column is the column's, one for a part of it isn't.
    let mut s = open(&book()).0;
    run(&mut s, "home.cellStyle", json!({"range": "D2:D3", "name": "Percent"}));
    assert_eq!(table(&saved(&mut s).package), was);
    run(&mut s, "home.cellStyle", json!({"range": "D2:D4", "name": "Percent"}));
    let now = table(&saved(&mut s).package);
    assert_eq!(now[1], was[1].replace("dataCellStyle=", "dataCellStyle=Percent"));
    assert_eq!(now[2], was[2]);
    run(&mut s, "home.cellStyle", json!({"range": "E2:E4", "name": "Normal"}));
    let now = table(&saved(&mut s).package);
    assert_eq!(now[2], was[2].replace("dataCellStyle=Currency", "dataCellStyle="));
}
