//! Conditional formats and validation go along with the cells a paste, a fill or the Format
//! Painter copies.

use serde_json::{Value as Json, json};
use turaexcel_core::RangeRef;
use turaexcel_engine::Session;
use turaexcel_engine::model::{CfRule, Sheet};

fn sheet(s: &Session) -> &Sheet {
    s.doc().unwrap().wb.active().unwrap()
}

/// Every rule as its ranges and formula, in the order the rules apply.
fn rules(s: &Session) -> Vec<(String, String)> {
    let mut all: Vec<_> = sheet(s).cond_formats.iter().collect();
    all.sort_by_key(|cf| cf.priority);
    let formula = |r: &CfRule| r.formulas().first().map(|f| f.trim_start_matches('=').to_string()).unwrap_or_default();
    all.iter().map(|cf| (cf.ranges.iter().map(RangeRef::a1).collect::<Vec<_>>().join(" "), formula(&cf.rule))).collect()
}

fn rule(range: &str, formula: &str) -> (String, String) {
    (range.to_string(), formula.to_string())
}

fn lists(s: &Session) -> Vec<String> {
    sheet(s).validations.iter().flat_map(|v| v.ranges.iter().map(RangeRef::a1)).collect()
}

type Steps = [(&'static str, Json)];

fn run(s: &mut Session, steps: &Steps) {
    for (command, params) in steps {
        s.execute(command, params.clone()).unwrap();
    }
}

/// A2:B5 holds numbers under `=$A2>10`, with a list on B2:B5.
fn book() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    let fill = json!({"type": "expression", "formula": "=$A2>10", "style": {"fill": "#FF0000"}});
    run(
        &mut s,
        &[
            ("range.setValues", json!({"range": "A2", "values": [[20, "w"], [5, "x"], [5, "y"], [5, "z"]]})),
            ("home.conditionalFormat", json!({"range": "A2:B5", "rule": fill})),
            ("data.validation", json!({"range": "B2:B5", "type": "list", "formula1": "w,x,y,z"})),
        ],
    );
    s
}

#[test]
fn each_way_to_copy_a_row_below_makes_one_longer_rule() {
    let row = |a: &str| json!({"range": a});
    let ways: [&[(&str, Json)]; 6] = [
        &[("edit.copy", row("A5:B5")), ("edit.paste", json!({"at": "A6"}))],
        &[("edit.copy", row("A5:B5")), ("edit.pasteSpecial", json!({"at": "A6", "what": "formats"}))],
        &[("edit.copy", row("A5:B5")), ("edit.pasteSpecial", json!({"at": "A6", "what": "allExceptBorders"}))],
        &[("edit.autoFill", json!({"source": "A5:B5", "target": "A5:B6"}))],
        &[("edit.fillDown", row("A5:B6"))],
        &[("selection.set", row("A5:B5")), ("edit.formatPainter", json!({})), ("edit.formatPainter", json!({"apply": "A6"}))],
    ];
    for steps in ways {
        let mut s = book();
        let before = sheet(&s).cond_formats.clone();
        run(&mut s, steps);
        assert_eq!(rules(&s), [rule("A2:B6", "$A2>10")], "{steps:?}");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(sheet(&s).cond_formats, before, "{steps:?}");
    }
    // The fills that copy contents take the dropdown along too; values alone take neither.
    let mut s = book();
    run(&mut s, &[("edit.autoFill", json!({"source": "A5:B5", "target": "A5:B8"}))]);
    assert_eq!(lists(&s), ["B2:B8"]);
    let mut s = book();
    run(&mut s, &[("edit.autoFill", json!({"source": "A5:B5", "target": "A5:B8", "mode": "values"}))]);
    assert_eq!((rules(&s), lists(&s)), (vec![rule("A2:B5", "$A2>10")], vec!["B2:B5".to_string()]));
    let mut s = book();
    run(&mut s, &[("edit.copy", row("A5:B5")), ("edit.pasteSpecial", json!({"at": "A6", "what": "values"}))]);
    assert_eq!(rules(&s), [rule("A2:B5", "$A2>10")]);
}

#[test]
fn pasted_cells_lose_their_own_rules_and_keep_the_order_of_the_copied_ones() {
    let mut s = book();
    let cell_is = |op: &str, v: i32| json!({"type": "cellIs", "operator": op, "value": v, "style": {"fill": "#FFFF00"}});
    run(
        &mut s,
        &[
            ("home.conditionalFormat", json!({"range": "A2:A5", "rule": cell_is("greater", 15)})),
            ("home.conditionalFormat", json!({"range": "D1:E9", "rule": cell_is("less", 3)})),
            ("edit.copy", json!({"range": "A5:B5"})),
            ("edit.paste", json!({"at": "D5"})),
        ],
    );
    // The formula's `$A` stays, its row follows, and D1:E9 makes room for the pasted cells.
    assert_eq!(rules(&s), [rule("D1:E4 D6:E9", "3"), rule("A2:A5 D5", "15"), rule("A2:B5 D5:E5", "$A2>10")]);
    // Plain cells pasted over formatted ones leave no rule there.
    run(&mut s, &[("edit.copy", json!({"range": "G1:H1"})), ("edit.paste", json!({"at": "A2"}))]);
    assert_eq!(rules(&s).last(), Some(&rule("A3:B5 D5:E5", "$A3>10")));
}

#[test]
fn a_rule_is_turned_tiled_and_left_out_of_blanks_like_its_cells() {
    let mut s = book();
    run(&mut s, &[("edit.copy", json!({"range": "A2:B5"})), ("edit.pasteSpecial", json!({"at": "D10", "transpose": true}))]);
    assert_eq!(rules(&s), [rule("A2:B5", "$A2>10"), rule("D10:G11", "$A2>10")].into_iter().rev().collect::<Vec<_>>());

    // Two rows over six: the rule covers the first of each pair.
    let mut s = Session::new();
    s.new_workbook();
    let odd = json!({"type": "expression", "formula": "=A1>1", "style": {"fill": "#FFFF00"}});
    run(
        &mut s,
        &[
            ("range.setValues", json!({"range": "A1", "values": [[1, 2]]})),
            ("home.conditionalFormat", json!({"range": "A1", "rule": odd})),
            ("edit.copy", json!({"range": "A1:A2"})),
            ("selection.set", json!({"range": "C1:C6"})),
            ("edit.pasteSpecial", json!({})),
        ],
    );
    assert_eq!(rules(&s), [rule("A1 C1 C3 C5", "A1>1")]);
    // Skip Blanks leaves the rule under a blank cell alone.
    run(&mut s, &[("edit.copy", json!({"range": "A1:A2"})), ("edit.pasteSpecial", json!({"at": "C4", "skipBlanks": true}))]);
    assert_eq!(rules(&s), [rule("A1 C1 C3:C5", "A1>1")]);
}

#[test]
fn a_colour_scale_is_joined_where_it_continues_and_copied_whole_elsewhere() {
    let scale = json!({"type": "colorScale", "colors": ["#FFFFFF", "#FF0000"]});
    let make = || {
        let mut s = Session::new();
        s.new_workbook();
        run(
            &mut s,
            &[
                ("range.setValues", json!({"range": "A1", "values": [[1], [2], [3]]})),
                ("home.conditionalFormat", json!({"range": "A1:A3", "rule": scale})),
            ],
        );
        s
    };
    let mut s = make();
    run(&mut s, &[("edit.autoFill", json!({"source": "A1:A3", "target": "A1:A6"}))]);
    assert_eq!(rules(&s), [rule("A1:A6", "")]);
    let mut s = make();
    run(&mut s, &[("edit.copy", json!({"range": "A1:A3"})), ("edit.paste", json!({"at": "C1"}))]);
    assert_eq!(rules(&s).len(), 2);
}

#[test]
fn a_filtered_copy_packs_the_rules_of_the_rows_it_shows() {
    let mut s = book();
    run(&mut s, &[("edit.copy", json!({"range": "A2:B2,A4:B5"})), ("sheet.activate", json!({"sheet": 0})), ("edit.paste", json!({"at": "E10"}))]);
    assert_eq!(rules(&s), [rule("A2:B5 E10:F12", "$A2>10")]);
}

#[test]
fn a_data_bar_takes_all_its_settings_along_and_stays_one_rule() {
    use turaexcel_engine::model::{BarBound, CfValueKind, Color, CondFormat, DataBarExt};
    let settings = DataBarExt {
        max: BarBound::Own(CfValueKind::Formula("$C$1".into())),
        border: true,
        border_color: Some(Color::Rgb(0x112233)),
        ..Default::default()
    };
    let bar = CondFormat {
        ranges: vec![RangeRef::parse("A2:A5").unwrap()],
        rule: CfRule::DataBar {
            min: CfValueKind::Min,
            max: CfValueKind::Max,
            color: Color::Rgb(0x638EC6),
            gradient: true,
            show_value: true,
            ext: Some(Box::new(settings)),
        },
        priority: 1,
        stop_if_true: false,
    };
    let ways: [(&Steps, &[&str]); 4] = [
        (&[("edit.autoFill", json!({"source": "A5", "target": "A5:A6"}))], &["A2:A6"]),
        (&[("edit.copy", json!({"range": "A5"})), ("edit.paste", json!({"at": "A6"}))], &["A2:A6"]),
        (&[("selection.set", json!({"range": "A5"})), ("edit.formatPainter", json!({})), ("edit.formatPainter", json!({"apply": "A6"}))], &["A2:A6"]),
        (&[("edit.copy", json!({"range": "A2:A5"})), ("edit.paste", json!({"at": "D2"}))], &["A2:A5", "D2:D5"]),
    ];
    for (steps, ranges) in ways {
        let mut s = book();
        std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb).sheet_mut(0).unwrap().cond_formats = vec![bar.clone()];
        run(&mut s, steps);
        let saved = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
        s.execute("file.open", json!({"name": "bars.xlsx", "base64": saved["base64"]})).unwrap();
        let rules = &sheet(&s).cond_formats;
        assert_eq!(
            rules.iter().flat_map(|cf| cf.ranges.iter().map(RangeRef::a1)).collect::<std::collections::BTreeSet<_>>(),
            ranges.iter().map(|r| r.to_string()).collect(),
            "{steps:?}"
        );
        assert!(rules.iter().all(|cf| cf.rule == bar.rule), "{steps:?}: {rules:?}");
    }
}
