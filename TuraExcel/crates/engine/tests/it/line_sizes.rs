//! What a save writes about the sizes of rows and columns: what the file said where nobody changed
//! it, and where somebody did, the change alone.

use std::collections::BTreeMap;

use serde_json::json;
use turaexcel_engine::Session;

use crate::drawn_objects::{open, part, saved};
use crate::saved_objects::{consistent, parts, run, zipped};

const SHEET: &str = "xl/worksheets/sheet1.xml";

/// Cell formats: 1 wraps its text, 2 has a thick line below, 3 a thick one above, 4 a medium one
/// below, 5 a fill, 6 a thin line below, 7 a double one below.
const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font><sz val="11"/><name val="Aptos Narrow"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFFFC000"/></patternFill></fill></fills><borders count="6"><border><left/><right/><top/><bottom/><diagonal/></border><border><left/><right/><top/><bottom style="thick"/><diagonal/></border><border><left/><right/><top style="thick"/><bottom/><diagonal/></border><border><left/><right/><top/><bottom style="medium"/><diagonal/></border><border><left/><right/><top/><bottom style="thin"/><diagonal/></border><border><left/><right/><top/><bottom style="double"/><diagonal/></border></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="8"><xf/><xf applyAlignment="1"><alignment wrapText="1"/></xf><xf borderId="1" applyBorder="1"/><xf borderId="2" applyBorder="1"/><xf borderId="3" applyBorder="1"/><xf fillId="2" applyFill="1"/><xf borderId="4" applyBorder="1"/><xf borderId="5" applyBorder="1"/></cellXfs></styleSheet>"#;

/// A workbook whose sheet is `body`: everything from `sheetFormatPr` to the end of the rows.
fn file(body: &str) -> Vec<u8> {
    let mut s = Session::new();
    s.new_workbook();
    let mut parts = parts(&saved(&mut s).package);
    let sheet = format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="x14ac" xmlns:x14ac="http://schemas.microsoft.com/office/spreadsheetml/2009/9/ac">{body}</worksheet>"#
    );
    assert!(parts.insert(SHEET.into(), sheet.into()).is_some());
    assert!(parts.insert("xl/styles.xml".into(), STYLES.into()).is_some());
    zipped(parts)
}

fn opened(body: &str) -> Session {
    open(&file(body)).0
}

type Said = BTreeMap<String, String>;

/// The attributes of every `<name …>` in `xml`, without the ones that say nothing about sizes
/// (a format's number may change) or are the marker that may stay away.
fn said(xml: &str, name: &str) -> Vec<Said> {
    let open = format!("<{name}");
    let pieces = xml.split(open.as_str()).skip(1).filter(|rest| rest.starts_with([' ', '/', '>']));
    pieces
        .map(|rest| {
            let mut tag = rest.split('>').next().unwrap().trim_end_matches('/');
            let mut out = Said::new();
            while let Some((key, value)) = tag.split_once("=\"") {
                let (value, more) = value.split_once('"').unwrap();
                tag = more;
                if !matches!(key.trim(), "s" | "style" | "customFormat" | "spans" | "x14ac:dyDescent") {
                    let value = value.parse::<f64>().map_or(value.to_string(), |n| n.to_string());
                    out.insert(key.trim().to_string(), value);
                }
            }
            out
        })
        .collect()
}

/// What a worksheet says about its lines in general, about each column and about each row.
#[derive(Clone, Debug, PartialEq)]
struct Lines {
    format: Vec<Said>,
    cols: BTreeMap<u32, Said>,
    rows: BTreeMap<u32, Said>,
}

impl Lines {
    fn of(xml: &str) -> Lines {
        let mut cols = BTreeMap::new();
        for mut col in said(xml, "col") {
            let [min, max] = ["min", "max"].map(|k| col.remove(k).unwrap().parse::<u32>().unwrap());
            (min..=max).for_each(|c| assert!(cols.insert(c, col.clone()).is_none(), "column {c} is there twice"));
        }
        let mut rows = BTreeMap::new();
        for mut row in said(xml, "row") {
            let r = row.remove("r").unwrap().parse().unwrap();
            assert!(rows.insert(r, row).is_none(), "row {r} is there twice");
        }
        Lines { format: said(xml, "sheetFormatPr"), cols, rows }
    }

    fn saved(s: &mut Session) -> Lines {
        Lines::of(&sheet(s))
    }

    fn row(&self, r: u32) -> Said {
        self.rows.get(&r).cloned().unwrap_or_default()
    }
}

fn sheet(s: &mut Session) -> String {
    let package = saved(s).package;
    let xml = consistent(&package).remove(SHEET).unwrap();
    // Excel trusts automatic heights only beside this marker, also ones that are out of date.
    assert!(!xml.contains("dyDescent"), "{xml}");
    xml
}

fn say(attrs: &[(&str, &str)]) -> Said {
    attrs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

/// As Excel and other programs write it. Rows 6 and 7 and rows 9 and 10 have a thick line between
/// them, the second time above an empty row; row 12 is empty but for its height.
const BODY: &str = r#"<sheetFormatPr baseColWidth="10" defaultRowHeight="14.4" x14ac:dyDescent="0.55"/><cols><col min="1" max="1" width="9.1796875" customWidth="1"/><col min="2" max="2" width="9.08984375" bestFit="1" customWidth="1"/><col min="3" max="3" width="11.42578125" bestFit="1"/><col min="4" max="4" width="173.26953125" customWidth="1"/><col min="5" max="5" width="11.42578125"/><col min="6" max="7" width="20.5"/><col min="8" max="9" width="9.140625" customWidth="1" hidden="1"/><col min="10" max="10" width="0" hidden="1" customWidth="1"/><col min="11" max="15" width="9.140625" customWidth="1"/><col min="16" max="16384" width="8.83984375" style="5"/></cols><sheetData><row r="1" spans="1:3" x14ac:dyDescent="0.55"><c r="A1"><v>1</v></c></row><row r="2" ht="28.8" x14ac:dyDescent="0.55"><c r="A2" s="1" t="inlineStr"><is><t>A text that is wrapped in here</t></is></c></row><row r="3" ht="14.4" x14ac:dyDescent="0.55"><c r="A3"><v>3</v></c></row><row r="4" ht="33.3" customHeight="1" x14ac:dyDescent="0.55"><c r="A4"><v>4</v></c></row><row r="5" x14ac:dyDescent="0.55"><c r="A5" s="1" t="inlineStr"><is><t>Another text that is wrapped and has no height</t></is></c></row><row r="6" ht="14.7" thickBot="1" x14ac:dyDescent="0.55"><c r="A6" s="2"><v>6</v></c></row><row r="7" ht="14.7" thickTop="1" x14ac:dyDescent="0.55"><c r="A7"><v>7</v></c></row><row r="8" ht="14.4" customHeight="1" x14ac:dyDescent="0.55"><c r="A8"><v>8</v></c></row><row r="9" ht="15" thickBot="1" x14ac:dyDescent="0.55"><c r="A9" s="4"><v>9</v></c></row><row r="10" ht="14.7" thickBot="1" x14ac:dyDescent="0.55"><c r="B10" s="7"/></row><row r="11" ht="14.7" thickTop="1" x14ac:dyDescent="0.55"/><row r="12" ht="40.05" x14ac:dyDescent="0.55"/><row r="13" ht="21" hidden="1" x14ac:dyDescent="0.55"><c r="A13"><v>13</v></c></row><row r="14" x14ac:dyDescent="0.55"><c r="A14" s="6"/></row></sheetData>"#;

#[test]
fn sizes_nobody_changed_are_written_as_they_were() {
    let formats = [
        r#"<sheetFormatPr defaultRowHeight="15"/>"#,
        r#"<sheetFormatPr baseColWidth="12" defaultRowHeight="14.4" x14ac:dyDescent="0.55"/>"#,
        r#"<sheetFormatPr baseColWidth="15" defaultColWidth="20.5" defaultRowHeight="18" customHeight="1" x14ac:dyDescent="0.55"/>"#,
        r#"<sheetFormatPr defaultColWidth="9.140625" defaultRowHeight="12.75"/>"#,
        r#"<sheetFormatPr baseColWidth="10" defaultColWidth="11.42578125" defaultRowHeight="12.75" customHeight="1"/>"#,
        r#"<sheetFormatPr defaultRowHeight="15" thickTop="1" thickBottom="1"/>"#,
        r#"<sheetFormatPr baseColWidth="10" defaultRowHeight="14.4" zeroHeight="1"/>"#,
        "",
    ];
    let own = BODY.split_once("<cols>").unwrap();
    for format in formats.into_iter().chain([own.0]) {
        let body = format!("{format}<cols>{}", own.1);
        let want = Lines::of(&body);
        let mut s = opened(&body);
        let first = saved(&mut s).package;
        assert_eq!(Lines::saved(&mut s), want, "{format}");
        assert_eq!(Lines::saved(&mut open(&first).0), want, "{format}, saved twice");
        // A value typed elsewhere is no change to any size.
        run(&mut s, "cell.set", json!({"cell": "C1", "input": "5"}));
        assert_eq!(Lines::saved(&mut s), want, "{format}, after an edit");
        // Nor is a trip through TuraExcel's own format, which recovery uses.
        let json = run(&mut s, "file.saveBytes", json!({"format": "json"}));
        let mut back = Session::new();
        run(&mut back, "file.open", json!({"name": "back.json", "base64": json["base64"]}));
        assert_eq!(Lines::saved(&mut back), want, "{format}, by way of JSON");
    }
}

#[test]
fn a_column_that_changed_changes_alone() {
    let was = Lines::of(BODY);
    let edited = |id: &str, p: serde_json::Value| {
        let mut s = opened(BODY);
        run(&mut s, id, p);
        let now = Lines::saved(&mut s);
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(Lines::saved(&mut s), was, "{id} undone");
        assert_eq!((&now.format, &now.rows), (&was.format, &was.rows), "{id}");
        now.cols
    };
    let but = |changes: &[(u32, &[(&str, &str)])]| {
        let mut want = was.cols.clone();
        want.extend(changes.iter().map(|(c, attrs)| (*c, say(attrs))));
        want
    };
    let width = |cols: &BTreeMap<u32, Said>, c: u32| cols[&c]["width"].clone();

    // Set by hand, also one that was fitted: a custom width, no best fit.
    for c in [2, 5, 13] {
        let letter = char::from(b'A' + c as u8 - 1);
        let now = edited("home.columnWidth", json!({"cols": format!("{letter}:{letter}"), "chars": 30}));
        let new = width(&now, c);
        assert_ne!(new, was.cols[&c]["width"]);
        assert_eq!(now, but(&[(c, &[("width", &new), ("customWidth", "1")])]));
    }
    // Fitted to its text.
    let now = edited("home.autofitColumnWidth", json!({"cols": "A:A"}));
    let new = width(&now, 1);
    assert_eq!(now, but(&[(1, &[("width", &new), ("bestFit", "1"), ("customWidth", "1")])]));
    // Hidden: the width stays. Shown again.
    let now = edited("home.hideColumns", json!({"cols": "F:F"}));
    assert_eq!(now, but(&[(6, &[("width", "20.5"), ("hidden", "1")])]));
    let now = edited("home.unhideColumns", json!({"cols": "H:I"}));
    let shown: &[(&str, &str)] = &[("width", "9.140625"), ("customWidth", "1")];
    assert_eq!(now, but(&[(8, shown), (9, shown)]));
    // One of no width has the default one when it shows.
    let now = edited("home.unhideColumns", json!({"cols": "J:K"}));
    assert!(width(&now, 10).parse::<f64>().unwrap() > 5.0 && !now[&10].contains_key("hidden"), "{:?}", now[&10]);
}

#[test]
fn inserted_and_deleted_columns_move_the_widths() {
    let was = Lines::of(BODY).cols;
    for (at, letter) in [(3, "C"), (13, "M"), (5, "E")] {
        let mut s = opened(BODY);
        run(&mut s, "home.insertColumns", json!({"cols": format!("{letter}:{letter}")}));
        let now = Lines::saved(&mut s).cols;
        let left = |c: u32| if c < at { c } else { c - 1 };
        assert_eq!(now, (1..=16384).map(|c| (c, was[&left(c)].clone())).collect(), "inserted at {letter}");
        run(&mut s, "home.deleteColumns", json!({"cols": format!("{letter}:{letter}")}));
        let now = Lines::saved(&mut s).cols;
        // The last one went over the edge when the new one came.
        assert_eq!(now, was.iter().filter(|(c, _)| **c < 16384).map(|(c, w)| (*c, w.clone())).collect(), "deleted again");
    }
}

#[test]
fn a_new_standard_width_moves_the_columns_that_have_none_of_their_own() {
    let mut s = opened(BODY);
    let was = Lines::saved(&mut s);
    run(&mut s, "home.defaultWidth", json!({"width": 93}));
    let now = Lines::saved(&mut s);
    let standard = now.format[0]["defaultColWidth"].clone();
    assert_eq!(now.format[0], {
        let mut f = was.format[0].clone();
        f.insert("defaultColWidth".into(), standard.clone());
        f
    });
    assert_eq!(now.rows, was.rows);
    for (c, before) in &was.cols {
        let mut want = before.clone();
        if !before.contains_key("customWidth") {
            want.insert("width".into(), standard.clone());
            want.remove("bestFit");
        }
        assert_eq!(now.cols.get(c), Some(&want), "column {c}");
    }
    // As wide as TuraExcel's own default, it is still the one that was chosen.
    run(&mut s, "home.defaultWidth", json!({"width": 64}));
    assert!(Lines::saved(&mut s).format[0].contains_key("defaultColWidth"));
}

#[test]
fn a_row_that_changed_changes_alone() {
    let was = Lines::of(BODY);
    let edited = |edits: &[(&str, serde_json::Value)], rows: &[u32]| {
        let mut s = opened(BODY);
        edits.iter().for_each(|(id, p)| drop(run(&mut s, id, p.clone())));
        let now = Lines::saved(&mut s);
        assert_eq!((&now.format, &now.cols), (&was.format, &was.cols), "{edits:?}");
        for r in (1..=20).filter(|r| !rows.contains(r)) {
            assert_eq!(now.row(r), was.row(r), "{edits:?}: row {r}");
        }
        edits.iter().for_each(|_| drop(run(&mut s, "edit.undo", json!({}))));
        assert_eq!(Lines::saved(&mut s), was, "{edits:?} undone");
        now
    };
    let long = "A much longer text that needs quite a few lines more than the one that was in this narrow cell before it";
    // More text in an automatic row: its height is no longer the file's, nor one set by hand.
    let now = edited(&[("cell.set", json!({"cell": "A2", "input": long}))], &[2]).row(2);
    assert_ne!(now.get("ht"), was.row(2).get("ht"));
    assert!(!now.contains_key("customHeight"), "{now:?}");
    // A row with a height of its own keeps it.
    edited(&[("cell.set", json!({"cell": "A4", "input": long})), ("home.wrapText", json!({"range": "A4", "on": true}))], &[]);
    // Set by hand; fitted to the text.
    let set = [("home.rowHeight", json!({"rows": "3:3", "points": 20.25}))];
    assert_eq!(edited(&set, &[3]).row(3), say(&[("ht", "20.25"), ("customHeight", "1")]));
    // The same height, but by hand.
    let same = [("home.rowHeight", json!({"rows": "3:3", "points": 14.4}))];
    assert_eq!(edited(&same, &[3]).row(3), say(&[("ht", "14.4"), ("customHeight", "1")]));
    let fitted = [("home.autofitRowHeight", json!({"rows": "4:4"}))];
    assert_eq!(edited(&fitted, &[4]).row(4), say(&[]));
    let hidden = [("home.hideRows", json!({"rows": "2:2"}))];
    assert_eq!(edited(&hidden, &[2]).row(2), say(&[("ht", "28.8"), ("hidden", "1")]));
    let shown = [("home.unhideRows", json!({"rows": "12:14"}))];
    assert_eq!(edited(&shown, &[13]).row(13), say(&[("ht", "21")]));
}

#[test]
fn rows_take_their_heights_and_marks_along() {
    let was = Lines::of(BODY);
    for at in [1, 3, 5, 10, 12] {
        let mut s = opened(BODY);
        run(&mut s, "home.insertRows", json!({"rows": format!("{at}:{at}")}));
        let now = Lines::saved(&mut s);
        for r in 1..=20 {
            let want = match r {
                _ if r < at => was.row(r),
                // The new row is automatic; below row 4 it is as high as that one, which was set.
                _ if r == at && at != 5 => say(&[]),
                _ if r == at => was.row(4),
                _ => was.row(r - 1),
            };
            let mut got = now.row(r);
            let mut want = want;
            // The format of the row above comes with its lines, so those two are at the new row.
            if at == 10 && (9..=11).contains(&r) {
                got.retain(|k, _| !k.starts_with("thick"));
                want.retain(|k, _| !k.starts_with("thick"));
            }
            assert_eq!(got, want, "inserted at {at}: row {r}");
        }
        run(&mut s, "home.deleteRows", json!({"rows": format!("{at}:{at}")}));
        assert_eq!(Lines::saved(&mut s), was, "deleted again at {at}");
    }
    // A copy of the sheet says the same.
    let mut s = opened(BODY);
    run(&mut s, "sheet.move", json!({"sheet": 0, "copy": true, "to": 1}));
    let package = saved(&mut s).package;
    for n in [1, 2] {
        assert_eq!(Lines::of(&part(&package, &format!("xl/worksheets/sheet{n}.xml"))), was, "sheet {n}");
    }
}

#[test]
fn sorted_rows_keep_the_heights_they_had() {
    let mut s = opened(
        r#"<sheetFormatPr defaultRowHeight="15"/><sheetData><row r="1" ht="15.6" customHeight="1"><c r="A1"><v>3</v></c></row><row r="2" ht="44.4" customHeight="1"><c r="A2"><v>1</v></c></row><row r="3"><c r="A3"><v>2</v></c></row></sheetData>"#,
    );
    run(&mut s, "data.sort", json!({"range": "A1:A3", "keys": [{"column": "A"}], "header": false}));
    let now = Lines::saved(&mut s);
    assert_eq!(
        [1, 2, 3].map(|r| now.row(r)),
        [say(&[("ht", "44.4"), ("customHeight", "1")]), say(&[]), say(&[("ht", "15.6"), ("customHeight", "1")])]
    );
}

/// The rows with each of the two marks.
fn marks(lines: &Lines) -> (Vec<u32>, Vec<u32>) {
    let with = |key: &str| lines.rows.iter().filter(|(_, row)| row.get(key).is_some_and(|v| v == "1")).map(|(r, _)| *r).collect();
    (with("thickTop"), with("thickBot"))
}

#[test]
fn the_marks_beside_thick_lines_follow_the_lines() {
    let mut s = opened(BODY);
    let was = (vec![7, 11], vec![6, 9, 10]);
    assert_eq!(marks(&Lines::saved(&mut s)), was);
    let border = |s: &mut Session, range: &str, preset: &str, style: &str| {
        run(s, "home.borders", json!({"range": range, "preset": preset, "style": style}));
        marks(&Lines::saved(s))
    };
    // Below C16, where there is nothing yet: the empty row after it has a mark too.
    let mut want = was.clone();
    want.0.push(17);
    want.1.push(16);
    assert_eq!(border(&mut s, "C16", "bottom", "thick"), want);
    // Above C20 the line is between rows 19 and 20 as well.
    want.1.push(19);
    assert_eq!(border(&mut s, "C20", "top", "medium"), want);
    // Thin lines and lines at the sides mark nothing.
    assert_eq!(border(&mut s, "C23", "bottom", "thin"), want);
    assert_eq!(border(&mut s, "C24", "left", "thick"), want);
    // Without the line no marks, and the rows have nothing left to say.
    run(&mut s, "home.borders", json!({"range": "C16", "preset": "none"}));
    run(&mut s, "home.borders", json!({"range": "C20", "preset": "none"}));
    run(&mut s, "home.borders", json!({"range": "A6", "preset": "none"}));
    assert_eq!(marks(&Lines::saved(&mut s)), (vec![11], vec![9, 10]));
    run(&mut s, "home.insertRows", json!({"rows": "2:3"}));
    assert_eq!(marks(&Lines::saved(&mut s)), (vec![13], vec![11, 12]));
}

#[test]
fn marks_another_program_wrote_or_left_out_stay_so() {
    // A thick line without marks, and marks without a line.
    let body = r#"<sheetFormatPr defaultRowHeight="15"/><sheetData><row r="2"><c r="A2" s="2"><v>1</v></c></row><row r="5" thickTop="1" thickBot="1"><c r="A5"><v>1</v></c></row><row r="8" thickBot="1"/></sheetData>"#;
    let mut s = opened(body);
    assert_eq!(Lines::saved(&mut s), Lines::of(body));
    run(&mut s, "cell.set", json!({"cell": "A2", "input": "7"}));
    run(&mut s, "home.insertRows", json!({"rows": "1:1"}));
    assert_eq!(marks(&Lines::saved(&mut s)), (vec![6], vec![6, 9]));
    // Until the line itself changes: then they are what Excel would write.
    run(&mut s, "home.borders", json!({"range": "B6", "preset": "bottom", "style": "double"}));
    assert_eq!(marks(&Lines::saved(&mut s)), (vec![7], vec![6, 9]));
}

#[test]
fn sizes_that_make_no_sense_do_no_harm() {
    for width in ["-3", "NaN", "inf", "1e300", "9999999999", "", "x"] {
        let body = format!(
            r#"<sheetFormatPr baseColWidth="{width}" defaultColWidth="{width}" defaultRowHeight="{width}"/><cols><col min="1" max="2" width="{width}" customWidth="1"/><col min="4" max="4" width="{width}" bestFit="1"/><col min="5" max="5" width="4"/><col min="6" max="6" style="5"/></cols><sheetData><row r="1" ht="{width}" customHeight="1"><c r="A1"><v>1</v></c></row><row r="2" ht="{width}"><c r="A2" s="1"><v>1</v></c></row><row r="3" customHeight="1"/></sheetData>"#
        );
        for base in [body.clone(), body.replacen(&format!(r#" defaultColWidth="{width}""#), "", 1)] {
            let lines = Lines::saved(&mut opened(&base));
            let number = |v: &String, most: f64| v.parse::<f64>().is_ok_and(|n| (0.0..=most).contains(&n));
            assert!(lines.cols.values().filter_map(|c| c.get("width")).all(|w| number(w, 255.0)), "{width}: {lines:?}");
            assert!(lines.rows.values().filter_map(|r| r.get("ht")).all(|h| number(h, 409.5)), "{width}: {lines:?}");
            for (key, value) in lines.format.iter().flatten() {
                assert!(number(value, if key == "defaultRowHeight" { 409.5 } else { 255.0 }), "{width}: {key}={value}");
            }
            assert_eq!(lines.cols[&5], say(&[("width", "4")]), "{width}");
        }
    }
}

#[test]
fn a_long_sheet_keeps_every_height_in_one_go() {
    let rows: String = (1..=20_000)
        .map(|r| format!(r#"<row r="{r}" ht="{}" x14ac:dyDescent="0.2"><c r="A{r}"><v>{r}</v></c></row>"#, if r % 3 == 0 { "15.75" } else { "15" }))
        .collect();
    let body =
        format!(r#"<sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="16384" width="9.140625"/></cols><sheetData>{rows}</sheetData>"#);
    let mut s = opened(&body);
    let xml = sheet(&mut s);
    assert_eq!(said(&xml, "col"), [say(&[("min", "1"), ("max", "16384"), ("width", "9.140625")])]);
    assert_eq!(Lines::of(&xml), Lines::of(&body));
    run(&mut s, "home.insertRows", json!({"rows": "10:10"}));
    assert_eq!(Lines::saved(&mut s).row(20_001), say(&[("ht", "15")]));
}
