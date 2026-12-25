//! What a saved file says about tables and charts, after edits: Excel doesn't open a file whose
//! stored formulas name a table or column that isn't there, or whose stored numbers aren't numbers.

use std::collections::BTreeMap;

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;
use turaexcel_engine::io::{base64_decode, base64_encode};
use turaexcel_formula::Expr;

use crate::saved_objects::{attrs, consistent, parts, run, zipped};

const WEIGHTED: &str = "Deals[[#This Row],[Value]]*Deals[[#This Row],[Probability]]";
const DAYS: &str = "Deals[[#This Row],[Due]]-DATE(2026,12,1)";
const BY_POSITION: &str = "B4*Plan!$A$10";
const TOTAL: &str = "SUBTOTAL(109,Deals[Value])/COUNTA(Deals[Item])";

/// A file from Excel: sheet "Data" with table Deals in A3:G7 (total row 8, three calculated
/// columns and a total of its own), a slicer and a name; and sheet "Plan" with a chart of dates
/// and two series, the second calculated from A10, and a what-if table. Sheet "Report" has a
/// PivotTable of Deals in A4:B9 with a filter above it.
fn opened() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "sheet.rename", json!({"sheet": 0, "name": "Data"}));
    run(&mut s, "home.insertSheet", json!({"name": "Plan"}));
    let months: Vec<Json> = (0..12).map(|i| if i == 0 { json!(46023) } else { json!(format!("={}1+31", char::from(b'A' + i))) }).collect();
    let row = |label: &str, cells: Vec<Json>| [vec![json!(label)], cells].concat();
    let first = row("Sales", (1..=12).map(|i| json!(i * 10)).collect());
    let second = row("Forecast", (0..12).map(|i| json!(format!("={}2*$A$10", char::from(b'B' + i)))).collect());
    run(&mut s, "range.setValues", json!({"sheet": "Plan", "range": "A1", "values": [row("", vec![json!("month"); 12]), first, second]}));
    run(&mut s, "range.setValues", json!({"sheet": "Plan", "range": "A10", "values": [[2]]}));
    run(&mut s, "insert.chart", json!({"range": "A1:M3", "type": "line"}));
    run(&mut s, "range.setValues", json!({"range": "B1", "values": [months]}));
    run(&mut s, "home.numberFormat", json!({"range": "B1:M1", "code": "mmm yy"}));
    run(&mut s, "range.setValues", json!({"range": "A20", "values": [[null, "=A10*3"], [1, null], [2, null]]}));
    run(&mut s, "data.dataTable", json!({"range": "A20:B22", "columnInput": "A10"}));
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    let deal = |i: u32| {
        let formulas = [WEIGHTED, DAYS, &BY_POSITION.replace("B4", &format!("B{}", i + 4))].map(|f| json!(format!("={f}")));
        [vec![json!(format!("Deal {i}")), json!(100 * (i + 1)), json!(0.5), json!(46400 + i)], formulas.to_vec()].concat()
    };
    let heads = ["Item", "Value", "Probability", "Due", "Weighted", "Days", "Scaled"].map(|h| json!(h)).to_vec();
    run(&mut s, "range.setValues", json!({"range": "A3", "values": [heads]}));
    run(&mut s, "insert.table", json!({"range": "A3:G7", "header": true, "name": "Deals"}));
    run(&mut s, "range.setValues", json!({"range": "A4", "values": (0..4).map(deal).collect::<Vec<_>>()}));
    run(&mut s, "table.totalRow", json!({"table": "Deals", "on": true}));
    run(&mut s, "cell.set", json!({"cell": "B8", "input": format!("={TOTAL}")}));
    run(&mut s, "cell.set", json!({"cell": "J1", "input": "=SUM(Deals[Value])"}));
    run(&mut s, "formulas.defineName", json!({"name": "Worth", "refersTo": "=SUM(Deals[Value])"}));
    run(&mut s, "insert.slicer", json!({"table": "Deals", "column": "Item", "at": "J3"}));
    run(&mut s, "home.insertSheet", json!({"name": "Report"}));
    run(&mut s, "sheet.move", json!({"sheet": "Report", "to": 2}));
    let report = json!({"source": "Deals", "destination": "Report!A4", "rows": ["Item"], "values": ["Value"], "filters": ["Probability"]});
    run(&mut s, "insert.pivotTable", report);
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    run(
        &mut s,
        "home.conditionalFormat",
        json!({"range": "B4:B7", "rule": {"type": "expression", "formula": "=$B4>Plan!$A$10", "preset": "lightRedFill"}}),
    );
    run(&mut s, "data.validation", json!({"range": "C4:C7", "type": "decimal", "operator": "between", "formula1": "0", "formula2": "=Plan!$A$10"}));
    let mut parts = parts(&saved(&mut s));
    let mut edit = |part: &str, change: &dyn Fn(String) -> String| {
        let data = parts.get_mut(part).unwrap();
        *data = change(String::from_utf8(std::mem::take(data)).unwrap()).into_bytes();
    };
    edit("xl/tables/table1.xml", &|mut xml| {
        let total = format!("<totalsRowFormula>{TOTAL}</totalsRowFormula>");
        let calculated = |f: &str| format!("<calculatedColumnFormula>{f}</calculatedColumnFormula>");
        for (name, more, inner) in [
            ("Value", " totalsRowFunction=\"custom\"", total),
            ("Weighted", "", calculated(WEIGHTED)),
            ("Days", "", calculated(DAYS)),
            ("Scaled", "", calculated(BY_POSITION)),
        ] {
            let at = xml.find(&format!(" name=\"{name}\"")).unwrap();
            let end = at + xml[at..].find("/>").unwrap();
            xml = format!("{}{more}>{inner}</tableColumn>{}", &xml[..end], &xml[end + 2..]);
        }
        xml
    });
    // Excel keeps dates as numbers.
    edit("xl/charts/chart1.xml", &|xml| {
        let dates = |part: &str| {
            let (head, rest) = part.split_once("</c:cat>").unwrap();
            let head = head.replace("strRef", "numRef").replace("<c:strCache>", "<c:numCache><c:formatCode>mmm yy</c:formatCode>");
            format!("<c:cat>{}</c:cat>{rest}", head.replace("strCache", "numCache"))
        };
        let mut split = xml.split("<c:cat>");
        split.next().unwrap().to_string() + &split.map(dates).collect::<String>()
    });
    open(&mut s, &zipped(parts));
    s
}

fn open(s: &mut Session, file: &[u8]) {
    let opened = run(s, "file.open", json!({"name": "book.xlsx", "base64": base64_encode(file)}));
    assert!(opened["warnings"].as_array().is_none_or(|w| w.is_empty()), "{}", opened["warnings"]);
}

fn saved(s: &mut Session) -> Vec<u8> {
    let saved = run(s, "file.saveBytes", json!({"format": "xlsx"}));
    base64_decode(saved["base64"].as_str().unwrap()).unwrap()
}

fn unescaped(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// The texts of the elements called `name`.
fn texts(xml: &str, name: &str) -> Vec<String> {
    let open = format!("<{name}");
    let opens = xml.match_indices(&open).filter(|(at, m)| matches!(xml.as_bytes()[at + m.len()], b'>' | b' '));
    opens
        .filter_map(|(at, _)| {
            let (tag, rest) = xml[at..].split_once('>')?;
            (!tag.ends_with('/')).then(|| unescaped(rest.split(&format!("</{name}>")).next().unwrap()))
        })
        .collect()
}

/// The tables written, each with its columns' names, lower case.
fn written_tables(parts: &BTreeMap<String, String>) -> BTreeMap<String, Vec<String>> {
    let tables = parts.iter().filter(|(name, _)| name.starts_with("xl/tables/table"));
    tables
        .map(|(_, xml)| {
            let columns = xml.split("<tableColumn ").skip(1).map(|c| unescaped(attrs(&format!(" {c}"), "name")[0]).to_lowercase());
            (attrs(xml, "displayName")[0].to_lowercase(), columns.collect())
        })
        .collect()
}

/// What Excel needs to open the file: the package fits together, stored numbers are numbers, and
/// every stored formula names tables and columns that are there.
fn valid(file: &[u8], what: &str) -> BTreeMap<String, String> {
    let parts = consistent(file);
    let tables = written_tables(&parts);
    for (name, xml) in &parts {
        let formulas = ["f", "definedName", "calculatedColumnFormula", "totalsRowFormula", "formula", "formula1", "formula2", "c:f", "xm:f"];
        for f in formulas.iter().flat_map(|tag| texts(xml, tag)) {
            let e = turaexcel_formula::parse_name(&f).unwrap_or_else(|_| panic!("{what}: {name}: {f}"));
            e.walk(&mut |x| {
                let Expr::Struct(st) = x else { return };
                let columns = tables.get(&st.table.to_lowercase()).unwrap_or_else(|| panic!("{what}: {name} names no table: {f}"));
                for c in [&st.col_start, &st.col_end].into_iter().flatten() {
                    assert!(columns.contains(&c.to_lowercase()), "{what}: {name} names no column: {f}");
                }
            });
        }
    }
    for (name, xml) in parts.iter().filter(|(name, _)| name.starts_with("xl/charts/chart")) {
        for (reference, cache) in [("c:numRef", "c:numCache"), ("c:strRef", "c:strCache")] {
            assert_eq!(
                xml.matches(&format!("<{cache}>")).count(),
                texts(xml, reference).iter().map(|r| r.matches(&format!("<{cache}>")).count()).sum::<usize>()
            );
        }
        for (holder, never) in [("c:val", "strRef"), ("c:yVal", "strRef"), ("c:bubbleSize", "strRef"), ("c:tx", "numRef")] {
            assert!(texts(xml, holder).iter().all(|held| !held.contains(never)), "{what}: {name}: {holder} holds {never}");
        }
        for (cache, numbers) in texts(xml, "c:numCache").iter().map(|c| (c, true)).chain(texts(xml, "c:strCache").iter().map(|c| (c, false))) {
            let children: Vec<&str> = cache.split("<c:").skip(1).map(|c| c.split(['>', ' ', '/']).next().unwrap()).filter(|c| *c != "v").collect();
            let order: Vec<u8> = children.iter().map(|c| ["formatCode", "ptCount", "pt"].iter().position(|n| n == c).unwrap() as u8).collect();
            assert!(order.is_sorted() && children.contains(&"formatCode") == numbers, "{what}: {name}: {cache}");
            let at: Vec<usize> = attrs(cache, "idx").iter().map(|i| i.parse().unwrap()).collect();
            let count: usize = attrs(cache, "val")[0].parse().unwrap();
            assert!(at.windows(2).all(|w| w[0] < w[1]) && at.last().is_none_or(|last| *last < count), "{what}: {name}: {cache}");
            for v in texts(cache, "c:v").iter().filter(|_| numbers) {
                assert!(v == "#N/A" || v.parse::<f64>().is_ok_and(f64::is_finite), "{what}: {name} stores {v:?} as a number");
            }
        }
    }
    // A slicer names a column of a table by their ids.
    for xml in parts.iter().filter(|(name, _)| name.starts_with("xl/slicerCaches/")).map(|(_, xml)| xml) {
        let of = xml.split("tableSlicerCache ").nth(1).map(|rest| format!(" {rest}")).unwrap();
        let (table, column) = (attrs(&of, "tableId")[0], attrs(&of, "column")[0]);
        let table = parts.iter().find(|(name, t)| name.starts_with("xl/tables/") && attrs(t, "id")[0] == table).map(|(_, t)| t);
        let columns = table.unwrap_or_else(|| panic!("{what}: a slicer of no table: {xml}")).split("<tableColumn ").skip(1);
        assert!(columns.map(|c| format!(" {c}")).any(|c| attrs(&c, "id")[0] == column), "{what}: a slicer of no column: {xml}");
    }
    // A PivotTable has room for its filters, and its cache reads a table or a sheet that is there.
    crate::pivot_edits::places(&parts);
    for xml in parts.iter().filter(|(name, _)| name.starts_with("xl/pivotCache/pivotCacheDefinition")).map(|(_, xml)| xml) {
        let source = format!(" {}", xml.split("<worksheetSource").nth(1).unwrap().split('>').next().unwrap());
        for table in attrs(&source, "name") {
            assert!(tables.contains_key(&unescaped(table).to_lowercase()), "{what}: a PivotTable of no table: {source}");
        }
        let sheets = attrs(&parts["xl/workbook.xml"], "name");
        assert!(attrs(&source, "sheet").iter().all(|sheet| sheets.contains(sheet)), "{what}: a PivotTable of no sheet: {source}");
    }
    // A what-if table reads a cell, or says that it is gone.
    for f in parts.values().flat_map(|xml| xml.split("<f t=\"dataTable\"").skip(1)) {
        let f = f.split('>').next().unwrap();
        let reads = attrs(f, "r1").first().is_some_and(|cell| turaexcel_core::CellRef::parse(cell).is_some());
        assert!(reads || attrs(f, "del1") == ["1"], "{what}: {f}");
    }
    // It opens here as well, and is valid again when saved from there.
    open(&mut Session::new(), file);
    parts
}

/// The formulas the table keeps: of its columns, and of its total.
fn kept(s: &mut Session, what: &str) -> (Vec<String>, Vec<String>) {
    let file = saved(s);
    let parts = valid(&file, what);
    let table = &parts["xl/tables/table1.xml"];
    let found = (texts(table, "calculatedColumnFormula"), texts(table, "totalsRowFormula"));
    let mut back = Session::new();
    open(&mut back, &file);
    let again = &valid(&saved(&mut back), what)["xl/tables/table1.xml"];
    assert_eq!((texts(again, "calculatedColumnFormula"), texts(again, "totalsRowFormula")), found, "{what}, opened again");
    found
}

#[test]
fn the_formulas_a_table_keeps_follow_every_rename() {
    let names = |from: &[(&str, &str)]| {
        let renamed = |f: &str| from.iter().fold(f.to_string(), |f, (a, b)| f.replace(a, b));
        ([WEIGHTED, DAYS, BY_POSITION].map(renamed).to_vec(), vec![renamed(TOTAL)])
    };
    assert_eq!(kept(&mut opened(), "as opened"), names(&[]));
    let mut s = opened();
    run(&mut s, "table.rename", json!({"table": "Deals", "name": "Pipeline"}));
    let table = ("Deals[", "Pipeline[");
    assert_eq!(kept(&mut s, "table renamed"), names(&[table]));
    run(&mut s, "cell.set", json!({"cell": "B3", "input": "Amount"}));
    run(&mut s, "cell.set", json!({"cell": "D3", "input": "Closes"}));
    run(&mut s, "sheet.rename", json!({"sheet": 1, "name": "Next year"}));
    let all = [table, ("[Value]", "[Amount]"), ("[Due]", "[Closes]"), ("Plan!", "'Next year'!")];
    assert_eq!(kept(&mut s, "headers and a sheet renamed"), names(&all));
    run(&mut s, "edit.undo", json!({"steps": 4}));
    assert_eq!(kept(&mut s, "undone"), names(&[]));
    run(&mut s, "edit.redo", json!({"steps": 4}));
    assert_eq!(kept(&mut s, "done again"), names(&all));

    // However a header changes.
    type Change<'a> = (&'a str, &'a [(&'a str, Json)], &'a str);
    let changes: [Change<'_>; 4] = [
        ("pasted", &[("edit.paste", json!({"at": "B3", "text": "Pasted"}))], "Pasted"),
        ("copied", &[("edit.copy", json!({"range": "K1"})), ("edit.paste", json!({"at": "B3"}))], "Other"),
        ("filled", &[("edit.fillRight", json!({"range": "A3:B3"}))], "Item2"),
        ("replaced", &[("edit.replace", json!({"what": "Value", "with": "Worth", "wholeCell": true}))], "Worth"),
    ];
    for (what, commands, header) in changes {
        let mut s = opened();
        run(&mut s, "cell.set", json!({"cell": "K1", "input": "Other"}));
        for (command, params) in commands {
            run(&mut s, command, params.clone());
        }
        assert_eq!(kept(&mut s, what), names(&[("[Value]", &format!("[{header}]"))]), "{what}");
    }
}

/// After the column of a table that a conditional sum or count searches is deleted, its value is
/// an error and not 0, also in the saved file.
#[test]
fn conditional_sums_of_a_deleted_table_column_are_errors() {
    let mut s = Session::new();
    s.new_workbook();
    run(&mut s, "range.setValues", json!({"range": "A1", "values": [["Fee", "Region"], [1, "x"], [2, "y"], [3, "x"]]}));
    run(&mut s, "insert.table", json!({"range": "A1:B4", "header": true}));
    run(&mut s, "table.rename", json!({"table": "Table1", "name": "Deals"}));
    let formulas = [
        (r#"=COUNTIF(Deals[Region],"x")"#, 2.0),
        (r#"=COUNTIFS(Deals[Region],"x")"#, 2.0),
        (r#"=SUMIF(Deals[Region],"x",Deals[Fee])"#, 4.0),
        (r#"=SUMIFS(Deals[Fee],Deals[Region],"x")"#, 4.0),
        (r#"=AVERAGEIF(Deals[Region],"x",Deals[Fee])"#, 2.0),
    ];
    run(&mut s, "home.insertSheet", json!({"name": "Totals"}));
    let values = |s: &Session| {
        let wb = &s.doc().unwrap().wb;
        let sh = wb.sheet(wb.sheet_index("Totals").unwrap()).unwrap();
        (0..formulas.len() as u32).map(|row| sh.value(turaexcel_core::CellRef::new(row, 0))).collect::<Vec<_>>()
    };
    let input: Vec<Json> = formulas.iter().map(|(f, _)| json!([f])).collect();
    run(&mut s, "range.setValues", json!({"range": "Totals!A1", "values": input}));
    let before: Vec<_> = formulas.iter().map(|(_, n)| turaexcel_core::Value::Number(*n)).collect();
    assert_eq!(values(&s), before);
    run(&mut s, "sheet.activate", json!({"sheet": 0}));
    run(&mut s, "home.deleteColumns", json!({"cols": "B:B"}));
    let deleted = vec![turaexcel_core::Value::Error(turaexcel_core::CellError::Ref); formulas.len()];
    assert_eq!(values(&s), deleted);
    let parts = consistent(&saved(&mut s));
    assert_eq!(parts["xl/worksheets/sheet2.xml"].matches("<v>#REF!</v>").count(), formulas.len());
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(values(&s), before);
}

#[test]
fn the_formulas_a_table_keeps_follow_moved_and_deleted_cells() {
    let after = |commands: &[(&str, Json)]| {
        let mut s = opened();
        commands.iter().for_each(|(command, params)| drop(run(&mut s, command, params.clone())));
        kept(&mut s, &format!("{commands:?}"))
    };
    let same = [WEIGHTED, DAYS];
    let calculated = |f: &str| same.iter().copied().chain([f]).map(String::from).collect::<Vec<_>>();
    let total = [TOTAL];
    // Rows above the table, within it, and its first one.
    for (command, rows, f) in [
        ("home.insertRows", "1:2", "B6*Plan!$A$10"),
        ("home.deleteRows", "1:1", "B3*Plan!$A$10"),
        ("home.insertRows", "6:6", BY_POSITION),
        ("home.deleteRows", "4:4", BY_POSITION),
        ("home.deleteRows", "4:5", BY_POSITION),
    ] {
        assert_eq!(after(&[(command, json!({"rows": rows}))]), (calculated(f), vec![TOTAL.into()]), "{command} {rows}");
    }
    // A new first row has no formula that another row's could be told from by position.
    assert_eq!(after(&[("home.insertRows", json!({"rows": "4:4"}))]).0, same);
    assert_eq!(after(&[("home.insertColumns", json!({"cols": "A:A"}))]).0, calculated("C4*Plan!$A$10"));
    assert_eq!(after(&[("home.insertColumns", json!({"cols": "C:C"}))]), after(&[]));
    // What is deleted is an error in the stored formula as in the cells.
    let (columns, totals) = after(&[("home.deleteColumns", json!({"cols": "B:B"}))]);
    assert_eq!(columns, ["#REF!*Deals[[#This Row],[Probability]]", DAYS, "#REF!*Plan!$A$10"]);
    assert_eq!(totals, [""; 0]);
    let (columns, totals) = after(&[("home.deleteColumns", json!({"cols": "D:E"}))]);
    assert_eq!((columns, totals), (vec!["#REF!-DATE(2026,12,1)".into(), BY_POSITION.into()], total.map(String::from).to_vec()));
    assert_eq!(after(&[("home.deleteSheet", json!({"sheet": 1}))]).0, calculated("B4*#REF!"));
    assert_eq!(after(&[("table.resize", json!({"table": "Deals", "range": "B3:G8"}))]).1, ["SUBTOTAL(109,Deals[Value])/COUNTA(#REF!)"]);
    // A moved column keeps its formula and its total, and stays the one the others read.
    let (columns, totals) = after(&[("sheet.moveColumns", json!({"cols": "E:E", "before": 1}))]);
    assert_eq!((columns, totals), (vec![WEIGHTED.into(), DAYS.into(), "C4*Plan!$A$10".into()], total.map(String::from).to_vec()));
    let (columns, totals) = after(&[("sheet.moveColumns", json!({"cols": "B:B", "before": 4}))]);
    assert_eq!((columns, totals), (vec![WEIGHTED.into(), DAYS.into(), "D4*Plan!$A$10".into()], total.map(String::from).to_vec()));
}

/// The cells, names and rules that name a table lose the reference with it, as cells do.
#[test]
fn references_to_a_lost_table_or_column_are_errors() {
    let formula = |s: &mut Session, cell: &str| run(s, "sheet.read", json!({"range": cell, "formulas": true}))["values"][0][0].clone();
    let name = |s: &Session| s.doc().unwrap().wb.names.iter().find(|n| n.name == "Worth").unwrap().formula.clone();
    let mut s = opened();
    run(&mut s, "cell.set", json!({"cell": "B3", "input": "Amount"}));
    assert_eq!((formula(&mut s, "J1"), name(&s)), (json!("=SUM(Deals[Amount])"), "SUM(Deals[Amount])".into()));
    run(&mut s, "home.deleteColumns", json!({"cols": "B:B"}));
    assert_eq!((formula(&mut s, "I1"), name(&s)), (json!("=SUM(#REF!)"), "SUM(#REF!)".into()));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "table.convertToRange", json!({"table": "Deals"}));
    assert_eq!((formula(&mut s, "J1"), name(&s)), (json!("=SUM($B$4:$B$7)"), "SUM(Data!$B$4:$B$7)".into()));
    run(&mut s, "edit.undo", json!({}));
    run(&mut s, "sheet.activate", json!({"sheet": 1}));
    run(&mut s, "cell.set", json!({"cell": "A30", "input": "=SUM(Deals[Amount])"}));
    run(&mut s, "home.deleteSheet", json!({"sheet": 0}));
    assert_eq!((formula(&mut s, "A30"), name(&s)), (json!("=SUM(#REF!)"), "SUM(#REF!)".into()));
    valid(&saved(&mut s), "the table's sheet deleted");
}

/// A copied sheet has the cells of the table without the table; its formulas read its own cells.
#[test]
fn a_copied_sheet_calculates_from_its_own_cells() {
    let mut s = opened();
    run(&mut s, "sheet.move", json!({"sheet": 0, "copy": true, "to": 2}));
    run(&mut s, "cell.set", json!({"sheet": "Data (2)", "cell": "B4", "input": "1000"}));
    let read = |s: &mut Session, sheet: &str, cell: &str| run(s, "sheet.read", json!({"sheet": sheet, "range": cell}))["values"][0][0].as_f64();
    assert_eq!([read(&mut s, "Data (2)", "E4"), read(&mut s, "Data", "E4")], [Some(500.0), Some(50.0)]);
    assert_eq!([read(&mut s, "Data (2)", "J1"), read(&mut s, "Data", "J1")], [Some(1900.0), Some(1000.0)]);
    valid(&saved(&mut s), "a copied sheet");
}

/// Whatever the cells of a chart hold, its stored values stay ones Excel accepts.
#[test]
fn the_values_stored_in_a_chart_stay_valid_whatever_its_cells_hold() {
    let set = |s: &mut Session, cells: &[(&str, &str)]| {
        for (cell, input) in cells {
            run(s, "cell.set", json!({"sheet": "Plan", "cell": cell, "input": input}));
        }
    };
    let mut s = opened();
    let chart = |s: &mut Session, what: &str| valid(&saved(s), what)["xl/charts/chart1.xml"].clone();
    let points = |xml: &str, tag: &str, series: usize| texts(&texts(xml, tag)[series], "c:v");
    let before = chart(&mut s, "as opened");
    assert!(texts(&before, "c:cat")[0].starts_with("<c:numRef>"), "{before}");
    // A word among the dates: the dates after it can't be calculated, and all are texts.
    set(&mut s, &[("B1", "soon")]);
    let written = chart(&mut s, "a word among the dates");
    assert!(texts(&written, "c:cat").iter().all(|c| c.starts_with("<c:strRef>")), "{written}");
    assert_eq!(points(&written, "c:cat", 1)[..3], ["soon", "#VALUE!", "#VALUE!"]);
    // The saved file goes back to dates too.
    let file = saved(&mut s);
    let mut back = Session::new();
    open(&mut back, &file);
    for s in [&mut s, &mut back] {
        set(s, &[("B1", "46023")]);
        let written = chart(s, "dates again");
        assert_eq!(texts(&written, "c:cat"), texts(&before, "c:cat"), "{written}");
    }
    // A whole series of errors is zeros, as Excel stores them; `#N/A` is a gap.
    set(&mut s, &[("A10", "=#REF!"), ("B2", "=NA()"), ("C2", "a word"), ("D2", "TRUE"), ("E2", "")]);
    let written = chart(&mut s, "errors, text and gaps among the values");
    assert_eq!(points(&written, "c:val", 0)[..2], ["#N/A", "50"]);
    assert!(points(&written, "c:val", 1)[2..].iter().all(|v| v == "0"), "{written}");
    set(&mut s, &[("A2", "=1/0"), ("A3", "TRUE")]);
    let written = chart(&mut s, "an error and TRUE as names");
    assert_eq!([points(&written, "c:tx", 1), points(&written, "c:tx", 2)], [["#DIV/0!"], ["TRUE"]]);
    run(&mut s, "edit.clearContents", json!({"range": "Plan!A1:M3"}));
    assert_eq!(points(&chart(&mut s, "nothing left"), "c:val", 0), [""; 0]);
}

/// The same for charts of every shape that TuraExcel writes itself, scatter and bubble too.
#[test]
fn new_charts_store_valid_values_whatever_their_cells_hold() {
    let mixed = json!([["x", "y", "size"], [1, 2, 3], ["word", "=1/0", "=NA()"], [true, "word", null], ["=1/0", null, true], [null, 5, "word"]]);
    let errors = json!([["=1/0", "=1/0", "=1/0"], ["=1/0", "=1/0", "=1/0"], ["=1/0", "=1/0", "=1/0"]]);
    for (values, range) in [(mixed, "A1:C6"), (errors, "A1:C3")] {
        for kind in ["column", "line", "pie", "area", "scatter", "bubble", "radar", "combo"] {
            let mut s = Session::new();
            s.new_workbook();
            run(&mut s, "range.setValues", json!({"range": "A1", "values": values}));
            run(&mut s, "insert.chart", json!({"range": range, "type": kind}));
            let parts = valid(&saved(&mut s), kind);
            assert!(parts.contains_key("xl/charts/chart1.xml"), "{kind}");
        }
    }
}

/// The same for charts that were in the file, whose own XML is kept: from numbers to anything else
/// and back, for categories, values, bubble sizes and names.
#[test]
fn charts_of_a_file_store_valid_values_whatever_their_cells_hold() {
    let numbers = json!([["x", "y", "size"], [1, 2, 3], [2, 4, 5], [3, 6, 7], [4, 8, 9]]);
    let others = [
        json!([["=1/0", true, null], ["word", "word", "word"], [2, "=1/0", "=NA()"], [true, true, true], ["=1/0", null, 5]]),
        json!(vec![vec!["=1/0"; 3]; 5]),
        json!(vec![vec!["word"; 3]; 5]),
        json!(vec![vec![Json::Null; 3]; 5]),
    ];
    let set = |s: &mut Session, values: &Json| drop(run(s, "range.setValues", json!({"range": "A1", "values": values})));
    for kind in ["column", "line", "pie", "area", "scatter", "bubble", "radar", "combo"] {
        let mut s = Session::new();
        s.new_workbook();
        set(&mut s, &numbers);
        run(&mut s, "insert.chart", json!({"range": "A1:C5", "type": kind}));
        let file = saved(&mut s);
        open(&mut s, &file);
        let chart = |s: &mut Session, what: &str| valid(&saved(s), &format!("{kind}, {what}"))["xl/charts/chart1.xml"].clone();
        let before = chart(&mut s, "as opened");
        for (i, values) in others.iter().enumerate() {
            set(&mut s, values);
            let written = chart(&mut s, &format!("{i}"));
            assert_eq!(texts(&written, "c:f"), texts(&before, "c:f"), "{kind}, {i}");
            // Back to numbers, and from the file with those values too.
            let file = saved(&mut s);
            set(&mut s, &numbers);
            assert_eq!(chart(&mut s, "numbers again"), before, "{kind}, {i}");
            open(&mut s, &file);
            set(&mut s, &numbers);
            assert_eq!(chart(&mut s, "opened, numbers again"), before, "{kind}, {i}, opened");
        }
    }
}

/// Every edit leaves a file that Excel can open: alone, after the ones before it, and undone.
#[test]
fn any_edit_leaves_a_valid_file() {
    let edits = [
        ("sheet.activate", json!({"sheet": 0})),
        ("table.rename", json!({"table": "Deals", "name": "Pipeline"})),
        ("cell.set", json!({"cell": "B3", "input": "Amount, net [1]"})),
        ("sheet.rename", json!({"sheet": 1, "name": "Next year's plan"})),
        ("sheet.rename", json!({"sheet": 0, "name": "All"})),
        ("range.setValues", json!({"range": "B4", "values": [["text"], ["=1/0"], [true], [null]]})),
        ("data.sort", json!({"range": "A4:G7", "keys": [{"column": "A", "order": "desc"}]})),
        ("home.insertRows", json!({"rows": "4:5"})),
        ("home.deleteRows", json!({"rows": "4:4"})),
        ("home.insertColumns", json!({"cols": "C:C"})),
        ("sheet.moveColumns", json!({"cols": "A:A", "before": 3})),
        ("home.deleteColumns", json!({"cols": "B:B"})),
        ("table.totalRow", json!({"on": false})),
        ("table.totalRow", json!({"on": true})),
        ("sheet.move", json!({"sheet": 0, "copy": true, "to": 1})),
        ("cell.set", json!({"cell": "B1", "input": "copied"})),
        ("sheet.activate", json!({"sheet": 2})),
        ("cell.set", json!({"cell": "B1", "input": "a word"})),
        ("home.deleteRows", json!({"rows": "10:10"})),
        ("home.deleteColumns", json!({"cols": "D:E"})),
        ("home.insertRows", json!({"rows": "2:2"})),
        ("edit.clearContents", json!({"range": "B2:C3"})),
        ("home.deleteRows", json!({"rows": "4:4"})),
        ("home.deleteRows", json!({"sheet": "Report", "rows": "2:3"})),
        ("home.deleteRows", json!({"sheet": "Report", "rows": "1:1"})),
        ("home.insertRows", json!({"sheet": "Report", "rows": "1:2"})),
        ("home.insertColumns", json!({"sheet": "Report", "cols": "A:A"})),
        ("home.deleteColumns", json!({"sheet": "Report", "cols": "C:C"})),
        ("data.refreshAll", json!({})),
        ("home.deleteRows", json!({"sheet": "Report", "rows": "2:30"})),
        ("sheet.activate", json!({"sheet": 0})),
        ("table.convertToRange", json!({})),
        ("home.deleteSheet", json!({"sheet": 0})),
    ];
    let mut all = opened();
    let mut ran = 0;
    let mut refused = 0;
    for (i, (command, params)) in edits.iter().enumerate() {
        let what = format!("{i}: {command} {params}");
        let select = |s: &mut Session| drop(s.execute("selection.set", json!({"range": "B4"})));
        select(&mut all);
        if params.get("sheet").is_some() && *command == "sheet.activate" {
            run(&mut all, command, params.clone());
            continue;
        }
        let before = all.doc().unwrap().wb.clone();
        if let Err(error) = all.execute(command, params.clone()) {
            assert!(error.to_string().contains("belong to a PivotTable"), "{what}: {error}");
            assert!(std::sync::Arc::ptr_eq(&before, &all.doc().unwrap().wb), "{what}");
            refused += 1;
            continue;
        }
        valid(&saved(&mut all), &what);
        run(&mut all, "edit.undo", json!({}));
        assert_eq!(all.doc().unwrap().wb.sheets, before.sheets, "{what}, undone");
        valid(&saved(&mut all), &format!("{what}, undone"));
        run(&mut all, "edit.redo", json!({}));
        valid(&saved(&mut all), &format!("{what}, done again"));
        let mut alone = opened();
        select(&mut alone);
        if alone.execute(command, params.clone()).is_ok() {
            ran += 1;
            valid(&saved(&mut alone), &format!("{what}, alone"));
        }
    }
    assert!(ran >= 20 && refused == 2, "{ran}, {refused}");
}
