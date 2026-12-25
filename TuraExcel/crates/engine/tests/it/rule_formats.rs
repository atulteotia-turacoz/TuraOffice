//! The formats of conditional rules: a part a rule doesn't name leaves the cell's own, and one it
//! names as "none" or "automatic" takes it away, in saved files and in what is printed.

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;
use turaexcel_engine::io::base64_decode;

use crate::drawn_objects::{open, part, saved};
use crate::saved_objects::{consistent, parts, run, zipped};

const SHEET: &str = "xl/worksheets/sheet1.xml";
const STYLES: &str = "xl/styles.xml";

const THICK: &str = r#"style="thick"><color rgb="FF0000FF"/>"#;
const YELLOW: &str = r#"<patternFill patternType="solid"><fgColor rgb="FFFFFF00"/></patternFill>"#;
const RED: &str = r#"<b/><i/><u/><color rgb="FFFF0000"/>"#;

/// A border with `lines` for left, right, top and bottom.
fn border(lines: [&str; 4]) -> String {
    let side = |(name, line): (&str, &str)| if line.is_empty() { format!("<{name}/>") } else { format!("<{name} {line}</{name}>") };
    format!("<border>{}<diagonal/></border>", ["left", "right", "top", "bottom"].into_iter().zip(lines).map(side).collect::<String>())
}

/// A workbook where A1 (a number), B2 (words) and row 4 have a format made of `font`, `fill` and
/// `border`, with `dxfs` and `rules` (what follows the rows).
fn book(font: &str, fill: &str, border: &str, dxfs: &str, rules: &str) -> Vec<u8> {
    let mut s = Session::new();
    s.new_workbook();
    let mut parts = parts(&saved(&mut s).package);
    let name = r#"<sz val="11"/><name val="Calibri"/>"#;
    let styles = format!(
        r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font>{name}</font><font>{font}{name}</font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill>{fill}</fill></fills><borders count="2"><border><left/><right/><top/><bottom/><diagonal/></border>{border}</borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="2"><xf/><xf fontId="1" fillId="2" borderId="1" applyFont="1" applyFill="1" applyBorder="1"/></cellXfs><dxfs count="{}">{dxfs}</dxfs></styleSheet>"#,
        dxfs.matches("<dxf>").count()
    );
    let sheet = format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><sheetData><row r="1"><c r="A1" s="1"><v>12</v></c></row><row r="2"><c r="B2" s="1" t="inlineStr"><is><t>words</t></is></c></row></sheetData>{rules}</worksheet>"#
    );
    assert!(parts.insert(STYLES.into(), styles.into()).is_some() && parts.insert(SHEET.into(), sheet.into()).is_some());
    zipped(parts)
}

/// Rules that always apply to A1 and B2, the one with the first format above the others.
fn rules(dxfs: usize) -> String {
    let rule = |i: usize| format!(r#"<cfRule type="expression" dxfId="{i}" priority="{}"><formula>TRUE</formula></cfRule>"#, i + 1);
    format!(r#"<conditionalFormatting sqref="A1 B2">{}</conditionalFormatting>"#, (0..dxfs).map(rule).collect::<String>())
}

/// The book whose cells have thick lines, a yellow fill and red bold italic underlined text.
fn ruled(dxfs: &str) -> Vec<u8> {
    book(RED, YELLOW, &border([THICK; 4]), dxfs, &rules(dxfs.matches("<dxf>").count()))
}

fn printed(s: &mut Session) -> String {
    let out = run(s, "file.exportPdf", json!({}));
    String::from_utf8_lossy(&base64_decode(out["base64"].as_str().unwrap()).unwrap()).into_owned()
}

/// The formats of rules in a saved package.
fn dxfs(package: &[u8]) -> Vec<String> {
    let styles = part(package, STYLES);
    let list = styles.split_once("<dxfs").unwrap().1.split_once('>').unwrap().1.split("</dxfs>").next().unwrap().to_string();
    list.split("<dxf>").skip(1).map(|d| d.trim_end_matches("</dxf>").to_string()).collect()
}

const THIN: &str = r#"style="thin"><color auto="1"/>"#;

#[test]
fn a_rule_changes_only_the_parts_it_names() {
    let all = [THICK; 4];
    let line = |side: &str| format!("<{side} {THIN}</{side}>");
    let pattern = |inside: &str| format!(r#"<patternFill patternType="lightUp"><fgColor rgb="FFFF0000"/>{inside}</patternFill>"#);
    let none = r#"<patternFill patternType="none"/>"#;
    // A rule's format, and the font, fill and lines the cell then shows.
    let cases: Vec<(String, &str, String, [&str; 4])> = vec![
        (format!("<border>{}{}</border>", line("top"), line("bottom")), RED, YELLOW.into(), [THICK, THICK, THIN, THIN]),
        (format!("<border>{}{}<vertical/><horizontal/></border>", line("top"), line("bottom")), RED, YELLOW.into(), [THICK, THICK, THIN, THIN]),
        ("<border><left/></border>".into(), RED, YELLOW.into(), ["", THICK, THICK, THICK]),
        ("<border><left/><right/><top/><bottom/></border>".into(), RED, YELLOW.into(), [""; 4]),
        (format!("<fill>{none}</fill>"), RED, none.into(), all),
        (r#"<fill><patternFill patternType="none"><bgColor auto="1"/></patternFill></fill>"#.into(), RED, none.into(), all),
        (
            r#"<fill><patternFill><bgColor rgb="FFFFC7CE"/></patternFill></fill>"#.into(),
            RED,
            r#"<patternFill patternType="solid"><fgColor rgb="FFFFC7CE"/></patternFill>"#.into(),
            all,
        ),
        (format!("<fill>{}</fill>", pattern("")), RED, pattern(r#"<bgColor rgb="FFFFFF00"/>"#), all),
        (r#"<font><color auto="1"/></font>"#.into(), "<b/><i/><u/>", YELLOW.into(), all),
        (r#"<font><b val="0"/><i val="0"/></font>"#.into(), r#"<u/><color rgb="FFFF0000"/>"#, YELLOW.into(), all),
        (r#"<font><u val="none"/></font>"#.into(), r#"<b/><i/><color rgb="FFFF0000"/>"#, YELLOW.into(), all),
        (r#"<font><strike/></font>"#.into(), r#"<b/><i/><strike/><u/><color rgb="FFFF0000"/>"#, YELLOW.into(), all),
    ];
    let mut shown = std::collections::HashSet::new();
    for (dxf, font, fill, lines) in cases {
        let want = printed(&mut open(&book(font, &fill, &border(lines), "", "")).0);
        let mut s = open(&ruled(&format!("<dxf>{dxf}</dxf>"))).0;
        assert!(printed(&mut s) == want, "{dxf} prints otherwise");
        let again = saved(&mut s).package;
        consistent(&again);
        assert!(printed(&mut open(&again).0) == want, "{dxf} prints otherwise when saved");
        shown.insert(want);
    }
    assert!(shown.len() > 8, "the cases look different");
}

#[test]
fn the_first_rule_that_names_a_part_decides_it() {
    let four: String = ["left", "right", "top", "bottom"].iter().map(|side| format!("<{side} {THIN}</{side}>")).collect();
    let dxfs = format!(
        r#"<dxf><font><b val="0"/><color auto="1"/></font><border><left/></border></dxf><dxf><font><b/><i val="0"/><color rgb="FF00FF00"/></font><fill><patternFill patternType="none"/></fill><border>{four}</border></dxf><dxf><font><i/></font><fill><patternFill><bgColor rgb="FF00FF00"/></patternFill></fill></dxf>"#
    );
    let want = book("<u/>", r#"<patternFill patternType="none"/>"#, &border(["", THIN, THIN, THIN]), "", "");
    assert!(printed(&mut open(&ruled(&dxfs)).0) == printed(&mut open(&want).0));
}

/// Formats as Excel stores them, in the spelling TuraExcel has too.
fn formats() -> Vec<String> {
    let line = |side: &str| format!("<{side} {THIN}</{side}>");
    [
        format!("<border>{}{}</border>", line("top"), line("bottom")),
        format!("<border>{}{}<vertical/><horizontal/></border>", line("top"), line("bottom")),
        format!("<border>{}{}</border>", line("left"), line("horizontal")),
        "<border><left/></border>".into(),
        "<border><left/><right/><top/><bottom/></border>".into(),
        r#"<fill><patternFill patternType="none"/></fill>"#.into(),
        r#"<fill><patternFill patternType="lightUp"><fgColor rgb="FFFF0000"/></patternFill></fill>"#.into(),
        r#"<fill><patternFill patternType="lightUp"><bgColor rgb="FFFF0000"/></patternFill></fill>"#.into(),
        r#"<fill><patternFill patternType="lightUp"><fgColor auto="1"/><bgColor auto="1"/></patternFill></fill>"#.into(),
        r#"<font><color auto="1"/></font>"#.into(),
        r#"<font><color theme="1"/></font>"#.into(),
        r#"<font><b val="0"/><i val="0"/></font>"#.into(),
        r#"<font><u val="none"/></font>"#.into(),
        r#"<numFmt numFmtId="0" formatCode="General"/>"#.into(),
        r#"<font><b/><vertAlign val="baseline"/><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font>"#
            .into(),
        r#"<alignment horizontal="general" vertical="bottom" textRotation="0" wrapText="0" justifyLastLine="0"/>"#.into(),
    ]
    .into()
}

#[test]
fn formats_nobody_changed_are_stored_as_they_were() {
    let list: String = formats().iter().map(|f| format!("<dxf>{f}</dxf>")).collect();
    let mut s = open(&ruled(&list)).0;
    let first = saved(&mut s).package;
    consistent(&first);
    assert_eq!(dxfs(&first), formats());
    assert_eq!(dxfs(&saved(&mut open(&first).0).package), formats(), "saved twice");
    let json = run(&mut s, "file.saveBytes", json!({"format": "json"}));
    let mut back = Session::new();
    run(&mut back, "file.open", json!({"name": "back.json", "base64": json["base64"]}));
    assert_eq!(dxfs(&saved(&mut back).package), formats(), "by way of TuraExcel's own format");
    for (id, params) in [
        ("home.insertRows", json!({"rows": "2:3"})),
        ("home.deleteRows", json!({"rows": "2:2"})),
        ("edit.copy", json!({"range": "A1"})),
        ("edit.paste", json!({"at": "D9"})),
        ("sheet.move", json!({"sheet": "Sheet1", "to": 1, "copy": true})),
    ] {
        run(&mut s, id, params);
        assert_eq!(dxfs(&saved(&mut s).package), formats(), "{id}");
    }
}

#[test]
fn a_rule_to_another_sheet_keeps_the_parts_it_names() {
    let formats = formats();
    let rules: String = formats
        .iter()
        .enumerate()
        .map(|(i, f)| {
            format!(
                r#"<x14:conditionalFormatting><x14:cfRule type="expression" priority="{}" id="{{0000000{i:X}-0000-0000-0000-000000000001}}"><xm:f>Sheet2!$A$1=0</xm:f><x14:dxf>{f}</x14:dxf></x14:cfRule><xm:sqref>A1</xm:sqref></x14:conditionalFormatting>"#,
                i + 1
            )
        })
        .collect();
    let rules = format!(
        r#"<extLst><ext uri="{{78C0D931-6437-407d-A8EE-F0AAD7539E65}}"><x14:conditionalFormattings>{rules}</x14:conditionalFormattings></ext></extLst>"#
    );
    let mut s = open(&book(RED, YELLOW, &border([THICK; 4]), "", &rules)).0;
    run(&mut s, "home.insertSheet", json!({"name": "Sheet2"}));
    run(&mut s, "cell.set", json!({"sheet": "Sheet2", "cell": "A1", "input": "0"}));
    let package = saved(&mut s).package;
    consistent(&package);
    let sheet = part(&package, SHEET);
    let kept: Vec<_> = sheet.split("<x14:dxf>").skip(1).map(|d| d.split("</x14:dxf>").next().unwrap()).collect();
    assert_eq!(kept, formats);
}

#[test]
fn a_new_rule_has_only_what_it_is_given() {
    let made = |style: Json| {
        let mut s = open(&ruled("")).0;
        run(&mut s, "home.conditionalFormat", json!({"range": "A1:B2", "rule": {"type": "expression", "formula": "TRUE", "style": style}}));
        let package = saved(&mut s).package;
        let before = printed(&mut s);
        assert!(printed(&mut open(&package).0) == before, "{style} prints as it did before it was saved");
        (dxfs(&package), part(&package, SHEET))
    };
    let top = format!("<border><top {THIN}</top></border>");
    for (style, want) in [
        (json!({"borders": {"top": {"style": "Thin"}}}), top.as_str()),
        (json!({"borders": {"left": {"style": "None"}}}), "<border><left/></border>"),
        (json!({"fill": "none"}), r#"<fill><patternFill patternType="none"/></fill>"#),
        (json!({"font": {"color": "auto"}}), r#"<font><color auto="1"/></font>"#),
        (json!({"font": {"bold": false, "italic": true}}), r#"<font><b val="0"/><i/></font>"#),
        (
            json!({"fill": {"pattern": "LightUp", "fg": "#FF0000"}}),
            r#"<fill><patternFill patternType="lightUp"><fgColor rgb="FFFF0000"/></patternFill></fill>"#,
        ),
    ] {
        assert_eq!(made(style.clone()).0, [want], "{style}");
    }
    let (formats, sheet) = made(json!({}));
    assert_eq!(formats, Vec::<String>::new());
    assert!(sheet.contains("<cfRule ") && !sheet.contains("dxfId"), "{sheet}");
}
