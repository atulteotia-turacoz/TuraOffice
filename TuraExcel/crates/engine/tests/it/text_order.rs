//! One order of texts, as Excel's, for everything that sorts, compares or searches them.

use serde_json::{Value as Json, json};
use turaexcel_engine::Session;

const ORDER: [&str; 22] = [
    "(x)",
    "[10]",
    "[6]",
    "[66]",
    "_a",
    "10 mg",
    "A 1",
    "a1",
    "Ångström",
    "Coat",
    "coop",
    "co-op",
    "coos",
    "email",
    "e-mail",
    "Emil",
    "emile",
    "émile",
    "its",
    "it's",
    "itt",
    "Zebra",
];

/// The Sort command, `SORT()`, `SORTBY()`, the operators and the lookups in sorted data agree.
#[test]
fn sorting_comparing_and_searching_use_one_order() {
    let n = ORDER.len();
    let mut s = Session::new();
    s.new_workbook();
    let mut run = |command: &str, params: Json| s.execute(command, params).unwrap_or_else(|e| panic!("{command}: {e}"));
    // 5 and 22 share no factor: every text once, far from its place.
    let shuffled: Vec<Json> = (0..n).map(|i| json!([ORDER[i * 5 % n]])).collect();
    run("range.setValues", json!({"range": "A1", "values": shuffled}));
    run("cell.set", json!({"cell": "C1", "input": format!("=SORT(A1:A{n})")}));
    run("cell.set", json!({"cell": "D1", "input": format!("=SORTBY(A1:A{n},A1:A{n},-1)")}));
    let column = |col: &str, run: &mut dyn FnMut(&str, Json) -> Json| -> Vec<Json> {
        let read = run("sheet.read", json!({"range": format!("{col}1:{col}{n}")}));
        read["values"].as_array().unwrap().iter().map(|row| row[0].clone()).collect()
    };
    let sorted: Vec<Json> = ORDER.iter().map(|t| json!(t)).collect();
    assert_eq!(column("C", &mut run), sorted);
    assert_eq!(column("D", &mut run), sorted.iter().rev().cloned().collect::<Vec<_>>());
    run("data.sort", json!({"range": format!("A1:A{n}"), "header": false, "keys": [{"column": "A", "order": "asc"}]}));
    assert_eq!(column("A", &mut run), sorted);
    let formulas = |i: usize| {
        let (row, next) = (i + 1, (i + 2).min(n));
        let compared = if row < n { format!("=AND(A{row}<A{next},A{next}>A{row},A{row}<>A{next})") } else { "=TRUE".into() };
        json!([
            compared,
            format!("=XMATCH(A{row},A$1:A${n},0,2)"),
            format!("=MATCH(A{row},A$1:A${n},1)"),
            format!("=XMATCH(A{row},D$1:D${n},0,-2)"),
            format!("=LOOKUP(A{row},A$1:A${n})=A{row}"),
        ])
    };
    run("range.setValues", json!({"range": "F1", "values": (0..n).map(formulas).collect::<Vec<_>>()}));
    let read = run("sheet.read", json!({"range": format!("F1:J{n}")}));
    for (i, row) in read["values"].as_array().unwrap().iter().enumerate() {
        let at = |k: usize| row[k].as_f64().unwrap_or_default() as usize;
        assert_eq!((&row[0], at(1), at(2), at(3), &row[4]), (&json!(true), i + 1, i + 1, n - i, &json!(true)), "{}", ORDER[i]);
    }
}
