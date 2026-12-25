//! What-If data tables (adapted from PR #1195).
use super::*;
use turaexcel_core::RangeRef;
use turaexcel_model::{CalcMode, DataTable, TableInput, TableStale};

fn table(range: &str, row_input: Option<&str>, col_input: Option<&str>) -> DataTable {
    let input = |i: Option<&str>| i.map(|i| TableInput::Cell(c(i)));
    DataTable::new(RangeRef::parse(range).unwrap(), input(row_input), input(col_input))
}

impl T {
    fn table(&mut self, range: &str, row_input: Option<&str>, col_input: Option<&str>) {
        self.wb.sheet_mut(0).unwrap().data_tables.push(table(range, row_input, col_input));
    }
    /// Why each table's results are out of date.
    fn stale(&self) -> Vec<Option<TableStale>> {
        self.wb.sheet(0).unwrap().data_tables.iter().map(|t| t.stale).collect()
    }
}

#[test]
fn data_tables_recalculate_with_their_inputs_and_formulas() {
    let mut t = T::new();
    // Rate B1, amount B2; a one-variable table with amounts down D3:D5 and two formulas.
    t.set("B1", "0.1");
    t.set("B2", "1000");
    for (cell, v) in [("D3", "100"), ("D4", "200"), ("D5", "300")] {
        t.set(cell, v);
    }
    t.set("E2", "=B2*(1+B1)");
    t.set("F2", "=B2*2");
    t.table("D2:F5", None, Some("B2"));
    t.set("H1", "=SUM(E3:E5)");
    t.calc.recalc_all(&mut t.wb);
    assert!((t.num("E3") - 110.0).abs() < 1e-9);
    assert_eq!(t.num("F5"), 600.0);
    assert!((t.num("H1") - 660.0).abs() < 1e-9, "formulas over the results recalculate");
    assert_eq!(t.num("B2"), 1000.0, "the input cell keeps its value");
    // A precedent of the formulas changes: the results and their dependents follow.
    t.set("B1", "0.5");
    assert_eq!(t.num("E4"), 300.0);
    assert_eq!(t.num("H1"), 900.0);
    // So does an input value on the edge.
    t.set("D3", "1000");
    assert_eq!(t.num("E3"), 1500.0);
    // And a formula on the edge.
    t.set("F2", "=B2*3");
    assert_eq!(t.num("F4"), 600.0);
    // Two-variable: rates across the top (row input B1), amounts down the side (column input B2).
    t.set("J1", "=B2*B1");
    for (cell, v) in [("K1", "1"), ("L1", "2"), ("J2", "10"), ("J3", "20")] {
        t.set(cell, v);
    }
    t.table("J1:L3", Some("B1"), Some("B2"));
    t.calc.recalc_all(&mut t.wb);
    assert_eq!((t.num("K2"), t.num("L2"), t.num("K3"), t.num("L3")), (10.0, 20.0, 20.0, 40.0));
    t.set("J1", "=B2*B1+1");
    assert_eq!(t.num("L3"), 41.0);
    t.set("L1", "3");
    assert_eq!(t.num("L3"), 61.0);
    // Row-oriented one-variable table: rates across the top, a formula down the left column.
    t.set("N2", "=B2*B1");
    for (cell, v) in [("O1", "1"), ("P1", "3")] {
        t.set(cell, v);
    }
    t.table("N1:P2", Some("B1"), None);
    t.calc.recalc_all(&mut t.wb);
    assert_eq!((t.num("O2"), t.num("P2")), (1000.0, 3000.0));
}

#[test]
fn data_tables_wait_for_f9_in_except_tables_and_manual_modes() {
    for mode in [CalcMode::AutomaticExceptTables, CalcMode::Manual] {
        let mut t = T::new();
        t.set("B1", "2");
        t.set("E1", "=B1*10");
        t.set("D2", "1");
        t.set("D3", "2");
        t.table("D1:E3", None, Some("B1"));
        t.calc.recalc_all(&mut t.wb);
        assert_eq!(t.num("E3"), 20.0);
        t.wb.calc.mode = mode;
        t.set("E1", "=B1*100");
        assert_eq!((t.num("E3"), t.stale()), (20.0, vec![Some(TableStale::Waiting)]), "{mode:?}");
        t.calc.recalc_all(&mut t.wb);
        assert_eq!((t.num("E3"), t.stale()), (200.0, vec![None]), "{mode:?}");
    }
}

#[test]
fn data_tables_that_read_their_own_results_are_circular() {
    let mut t = T::new();
    // A formula on the edge reads the table's own results: a circular reference.
    t.set("B1", "1");
    t.set("E1", "=B1+SUM(E2:E3)");
    t.set("D2", "1");
    t.set("D3", "2");
    t.table("D1:E3", None, Some("B1"));
    t.calc.recalc_all(&mut t.wb);
    assert_eq!(t.get("E2"), Value::Error(CellError::Circ));
    t.set("B1", "5");
    assert_eq!(t.get("E3"), Value::Error(CellError::Circ));
    // So do two tables that read each other's results.
    t.set("E1", "=B1+SUM(H2:H3)");
    t.set("H1", "=B2+SUM(E2:E3)");
    t.set("G2", "1");
    t.set("G3", "2");
    t.table("G1:H3", None, Some("B2"));
    t.calc.recalc_all(&mut t.wb);
    assert_eq!((t.get("E2"), t.get("H3")), (Value::Error(CellError::Circ), Value::Error(CellError::Circ)));
    // Breaking the loop calculates both again.
    t.set("H1", "=B2*2");
    assert_eq!((t.num("H3"), t.num("E2")), (4.0, 7.0));
}

#[test]
fn data_tables_that_read_tables_follow_them() {
    let mut t = T::new();
    t.set("B1", "5");
    // A second table whose formula reads the first table's results follows it.
    t.set("D2", "1");
    t.set("D3", "2");
    t.set("G1", "=E2*B1");
    t.set("H1", "=SUM(E2:E3)");
    t.set("F2", "1");
    t.set("F3", "2");
    t.set("E1", "=B1*10");
    // Listed first, so it waits for the second pass.
    t.table("F1:H3", None, Some("B2"));
    t.table("D1:E3", None, Some("B1"));
    t.calc.recalc_all(&mut t.wb);
    assert_eq!(t.num("H2"), 30.0);
    t.set("E1", "=B1*100");
    assert_eq!((t.num("E3"), t.num("H3")), (200.0, 300.0));
}

#[test]
fn hostile_data_tables_are_not_calculated() {
    let mut t = T::new();
    t.set("A1", "1");
    t.set("B1", "=A1");
    let sh = t.wb.sheet_mut(0).unwrap();
    // Too many result cells, no input cell, an input cell inside the table, a one-cell range.
    sh.data_tables.push(table("A10:XFD1048576", None, Some("A1")));
    sh.data_tables.push(table("A2:B3", None, None));
    sh.data_tables.push(table("C2:D3", None, Some("D3")));
    sh.data_tables.push(table("F2:F2", None, Some("A1")));
    t.calc.recalc_all(&mut t.wb);
    assert_eq!(t.get("B20"), Value::Empty);
    assert_eq!(t.get("D3"), Value::Empty);
    t.set("A1", "2");
    assert_eq!(t.num("B1"), 2.0);
}

#[test]
fn data_tables_over_indirect_references_are_calculated() {
    let mut t = T::new();
    t.set("B1", "2");
    t.set("E1", "=INDIRECT(\"B1\")*10");
    t.set("D2", "1");
    t.set("D3", "3");
    t.table("D1:E3", None, Some("B1"));
    t.calc.recalc_all(&mut t.wb);
    assert_eq!((t.num("E2"), t.num("E3")), (10.0, 30.0));
    t.set("D3", "4");
    assert_eq!(t.num("E3"), 40.0);
}

/// Random edits around data tables (input values along the edges, the formulas, their precedents
/// and the input cells): after each, the incrementally recalculated sheet, where an edited input
/// value recalculates only its own row, column or cells, equals a full recalculation.
#[test]
fn data_tables_recalculated_in_part_agree_with_a_full_recalculation() {
    let mut t = T::new();
    t.set("A1", "3");
    t.set("B1", "0.1");
    t.set("B2", "100");
    t.set("A2", "=B1*A1");
    // One-variable down a column (two formulas), across a row, and two-variable.
    t.set("E2", "=B2*(1+B1)+A2");
    t.set("F2", "=B2-A1");
    t.set("H2", "=B1*B2");
    t.set("K1", "=B1*B2+A1");
    for (i, row) in (3..=6).enumerate() {
        t.set(&format!("D{row}"), &(10 * (i + 1)).to_string());
        t.set(&format!("K{}", row - 1), &(i + 1).to_string());
    }
    for (i, col) in ["I", "J", "K"].iter().enumerate() {
        t.set(&format!("{col}1"), &format!("0.{}", i + 1));
    }
    for (i, col) in ["L", "M"].iter().enumerate() {
        t.set(&format!("{col}1"), &(i + 2).to_string());
    }
    let sh = t.wb.sheet_mut(0).unwrap();
    sh.data_tables.push(table("D2:F6", None, Some("B2")));
    sh.data_tables.push(table("H1:J2", Some("B1"), None));
    sh.data_tables.push(table("K1:M5", Some("B1"), Some("B2")));
    t.set("O1", "=SUM(E3:F6)+SUM(L2:M5)+I2");
    t.calc.recalc_all(&mut t.wb);
    let cells = ["D3", "D4", "D5", "D6", "I1", "J1", "K2", "K3", "L1", "M1", "A1", "B1", "B2", "E2", "F2", "H2", "K1"];
    let inputs = ["7", "0.25", "-3", "=A1*2", "=B2/10", "", "1e3", "=E3"];
    let formulas = ["=B2*(1+B1)", "=B1+B2+A1", "=A2*B2", "=B1"];
    let mut seed: u64 = 0x5EED;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 33) as usize) % n
    };
    for step in 0..80 {
        let at = cells[next(cells.len())];
        let edge_formula = matches!(at, "E2" | "F2" | "H2" | "K1");
        let input = if edge_formula { formulas[next(formulas.len())] } else { inputs[next(inputs.len())] };
        t.set(at, input);
        let mut full = t.wb.clone();
        Calc::new().recalc_all(&mut full);
        for (c, cell) in full.sheet(0).unwrap().cells.iter() {
            let got = t.wb.sheet(0).unwrap().value(c);
            let same = match (&got, &cell.value) {
                (Value::Number(a), Value::Number(b)) => (a - b).abs() <= 1e-9 * a.abs().max(1.0),
                (a, b) => a == b,
            };
            assert!(same, "step {step}: {at} := {input:?}; {} is {got:?}, a full recalculation gives {:?}", c.a1(), cell.value);
        }
    }
}

/// A table whose calculation would take more formula evaluations than a refresh may spend keeps
/// its values (a hostile file can't hang the application); a table within it is calculated.
#[test]
fn data_tables_past_the_work_budget_keep_their_values() {
    let mut t = T::new();
    // 400 formulas depend on ZY1: a 300 × 300 table would evaluate them 90,000 times.
    let sh = t.wb.sheet_mut(0).unwrap();
    sh.cells.set(c("ZY1"), Cell::value(Value::Number(1.0)));
    sh.cells.set(c("ZZ1"), Cell::formula(Formula::new("=ZY1+1")));
    for row in 2..=400 {
        sh.cells.set(CellRef::new(row - 1, 701), Cell::formula(Formula::new(&format!("=ZZ{}+ZY1", row - 1))));
    }
    sh.cells.set(c("A1"), Cell::formula(Formula::new("=ZZ400")));
    sh.data_tables.push(table("A1:KO301", Some("ZY1"), Some("ZY2")));
    // A small one-variable table on the same sheet.
    sh.cells.set(c("QA1"), Cell::formula(Formula::new("=B3*2")));
    sh.cells.set(c("PZ2"), Cell::value(Value::Number(4.0)));
    sh.cells.set(c("QA2"), Cell::value(Value::text("stale")));
    sh.data_tables.push(table("PZ1:QA2", None, Some("B3")));
    t.calc.recalc_all(&mut t.wb);
    assert_eq!(t.get("B2"), Value::Empty);
    assert_eq!(t.get("KO301"), Value::Empty, "too much work: not calculated");
    assert_eq!(t.num("QA2"), 8.0, "a table within the budget is calculated");
    assert_eq!(t.stale(), [Some(TableStale::TooLarge), None], "and the other is marked out of date");
}

/// The substitutions of a table leave the calculation as they found it: circular references
/// found before are still listed, an input cell holding a formula keeps it (and its place in the
/// dependency graph), and formulas over it recalculate as before.
#[test]
fn data_tables_leave_the_calculation_as_they_found_it() {
    let mut t = T::new();
    t.set("Z1", "=Z1+1");
    assert_eq!(t.calc.circular, vec![(0, c("Z1"))]);
    t.set("A1", "5");
    t.set("B2", "=A1*2");
    t.set("E2", "=B2+1");
    t.set("D3", "100");
    t.set("D4", "200");
    t.table("D2:E4", None, Some("B2"));
    t.calc.recalc_all(&mut t.wb);
    assert_eq!(t.calc.circular, vec![(0, c("Z1"))]);
    assert_eq!((t.num("E3"), t.num("E4"), t.num("B2"), t.num("E2")), (101.0, 201.0, 10.0, 11.0));
    assert!(t.wb.sheet(0).unwrap().cell(c("B2")).unwrap().formula.is_some(), "the input cell keeps its formula");
    t.set("A1", "6");
    assert_eq!((t.num("B2"), t.num("E2"), t.num("E4")), (12.0, 13.0, 201.0));
    // With constant input cells, the table runs on this calculation's own graph.
    t.set("B3", "1");
    t.set("H2", "=B3*10");
    t.set("G3", "2");
    t.table("G2:H3", None, Some("B3"));
    t.calc.recalc_all(&mut t.wb);
    assert_eq!(t.calc.circular, vec![(0, c("Z1"))]);
    assert_eq!(t.num("H3"), 20.0);
    t.set("B3", "4");
    assert_eq!((t.num("H2"), t.num("H3")), (40.0, 20.0));
}

/// A data table's results are formula cells in Excel, so a dynamic array can't spill over them,
/// even while they're blank; it can spill along the table's edges, and the table follows the
/// spilled input values (both found by the command-sequence fuzz).
#[test]
fn dynamic_arrays_and_data_tables() {
    let full = |t: &T| {
        let mut wb = t.wb.clone();
        Calc::new().recalc_all(&mut wb);
        wb
    };
    let mut t = T::new();
    t.set("B1", "2");
    t.table("K20:M22", None, Some("B1"));
    t.calc.recalc_all(&mut t.wb);
    t.set("K19", "=SEQUENCE(5,2)");
    assert_eq!(t.get("K19"), Value::Error(CellError::Spill));
    assert_eq!(full(&t).sheet(0).unwrap().value(c("K19")), Value::Error(CellError::Spill));
    // Down the left edge: the spilled values are the table's input values.
    t.set("L20", "=B1*10");
    t.set("K19", "=SEQUENCE(4)");
    assert_eq!((t.num("K22"), t.num("L21"), t.num("L22")), (4.0, 30.0, 40.0));
    t.set("K19", "=SEQUENCE(4,1,5)");
    assert_eq!((t.num("L21"), t.num("L22")), (70.0, 80.0));
    let fresh = full(&t);
    assert_eq!((fresh.sheet(0).unwrap().value(c("L21")), fresh.sheet(0).unwrap().value(c("L22"))), (Value::Number(70.0), Value::Number(80.0)));
    // The spill shrinks off the edge: the input values are blank again.
    t.set("K19", "=SEQUENCE(2)");
    assert_eq!((t.num("L21"), t.num("L22")), (0.0, 0.0));
}

/// The formulas a table reads may depend on the input cell across sheets, through a name and in
/// an arm of CHOOSE.
#[test]
fn data_tables_follow_inputs_through_names_choose_and_other_sheets() {
    let mut t = T::new();
    t.wb.sheets.push(turaexcel_model::Sheet::new("Model").into());
    t.name("Case", "Sheet1!$B$1");
    t.set("B1", "1");
    t.set("B2", "10");
    let model = t.wb.sheet_mut(1).unwrap();
    model.cells.set(c("A1"), Cell::formula(Formula::new("=CHOOSE(Case,Sheet1!B2,Sheet1!B2*2,Sheet1!B3)")));
    t.set("E1", "=Model!A1+1");
    for (cell, v) in [("B3", "7"), ("D2", "1"), ("D3", "2"), ("D4", "3")] {
        t.set(cell, v);
    }
    t.table("D1:E4", None, Some("B1"));
    t.calc.recalc_all(&mut t.wb);
    assert_eq!([t.num("E2"), t.num("E3"), t.num("E4")], [11.0, 21.0, 8.0]);
    // Only the arm the sheet itself doesn't take changes.
    t.set("B3", "9");
    assert_eq!([t.num("E1"), t.num("E4")], [11.0, 10.0]);
    t.set("B2", "20");
    assert_eq!([t.num("E2"), t.num("E3"), t.num("E4")], [21.0, 41.0, 10.0]);
}

/// A formula that reads another table's results sees them as they are for the substituted value
/// when that table depends on the same input cell.
#[test]
fn a_table_over_another_tables_results_recalculates_it_in_each_substitution() {
    let mut t = T::new();
    t.set("B1", "5");
    t.set("E1", "=B1*B2");
    t.set("D2", "10");
    t.set("H1", "=E2+B1");
    t.set("G2", "1");
    t.set("G3", "2");
    t.table("D1:E2", None, Some("B2"));
    t.table("G1:H3", None, Some("B1"));
    t.calc.recalc_all(&mut t.wb);
    assert_eq!([t.num("E2"), t.num("H2"), t.num("H3")], [50.0, 11.0, 22.0]);
    t.set("D2", "20");
    assert_eq!([t.num("E2"), t.num("H2"), t.num("H3")], [100.0, 21.0, 42.0]);
    assert_eq!(t.stale(), [None, None]);
}

#[test]
fn a_table_whose_input_cell_was_deleted_shows_ref_errors() {
    let mut t = T::new();
    t.set("E1", "=B1*10");
    t.set("D2", "1");
    t.set("E2", "99");
    t.wb.sheet_mut(0).unwrap().data_tables.push(DataTable::new(RangeRef::parse("D1:E2").unwrap(), None, Some(TableInput::Deleted)));
    t.calc.recalc_all(&mut t.wb);
    assert_eq!(t.get("E2"), Value::Error(CellError::Ref));
}
