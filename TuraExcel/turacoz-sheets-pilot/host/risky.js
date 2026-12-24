// Unusual edits whose saved files Excel must still open. pilot.riskyAll(prefix) stores them under <prefix>risky-<name>/.
(() => {
  const p = window.pilot, slp = ms => new Promise(r => setTimeout(r, ms));
  const un = async (f, ms, w) => { const t = performance.now(); for (;;) { const v = await f(); if (v) return v; if (performance.now() - t > ms) throw new Error("timed out: " + w); await slp(40); } };
  const B = "02-bd-tracker", F = "12-annual-forecast", E = "13-edge-cases", T = "Tracker";
  p.riskyCases = [
    ["table-to-range", B, [[T, "table.convertToRange", { table: "Deals" }]]],
    ["slicer-renames", B, [[T, "table.rename", { table: "Deals", name: "Pipeline" }], [T, "cell.set", { cell: "C1", input: "Territory" }], [T, "cell.set", { cell: "D1", input: "Phase" }], [T, "sheet.rename", { sheet: T, name: "Deals list" }]]],
    ["slicer-rows", B, [[T, "home.insertRows", { rows: "1:1" }], [T, "home.deleteRows", { rows: "10:12" }], [T, "home.insertColumns", { cols: "B:B" }]]],
    ["slicer-column-gone", B, [[T, "home.deleteColumns", { cols: "C:D" }]]],
    ["table-name", B, [[T, "table.rename", { table: "Deals", name: "Pipeline" }]]],
    ["column-name", B, [[T, "cell.set", { cell: "E1", input: "Amount" }]]],
    ["rename-undo", B, [[T, "table.rename", { table: "Deals", name: "Pipeline" }], [T, "cell.set", { cell: "E1", input: "Amount" }], [T, "edit.undo", {}], [T, "edit.undo", {}]]],
    ["input-column-gone", B, [[T, "home.deleteColumns", { cols: "E:E" }]]],
    ["odd-header", B, [[T, "cell.set", { cell: "E1", input: "Value [INR] #1's & <x>" }]]],
    ["sheet-copy", B, [[T, "sheet.move", { sheet: T, to: 1, copy: true }]]],
    ["refs-renames", "11-literature-list", [["References", "table.rename", { table: "Refs", name: "Library" }], ["References", "cell.set", { cell: "D1", input: "Article title" }], ["References", "cell.set", { cell: "G1", input: "Link" }]]],
    ["small-table", E, [["Resize", "cell.set", { cell: "A1", input: "Qty" }], ["Dup", "table.rename", { table: "DupT", name: "Keys" }], ["Insert", "home.insertRows", { rows: "1:2" }]]],
    ["whatif-moved", F, [["Assumptions", "home.insertRows", { rows: "3:3" }], ["Assumptions", "home.insertColumns", { cols: "A:A" }], ["Forecast", "cell.set", { cell: "B1", input: "Start" }]]],
    ["whatif-input-gone", F, [["Assumptions", "home.deleteRows", { rows: "6:6" }]]],
    ["whatif-undo", F, [["Assumptions", "home.deleteRows", { rows: "6:6" }], ["Assumptions", "edit.undo", {}]]],
    ["chart-type", F, [["Forecast", "chart.changeType", { chart: 1, type: "column" }]]],
    ["chart-mixed", F, [["Forecast", "cell.set", { cell: "C2", input: "none" }], ["Forecast", "cell.set", { cell: "D2", input: "TRUE" }], ["Forecast", "cell.set", { cell: "E2", input: "" }], ["Forecast", "cell.set", { cell: "A2", input: "=1/0" }]]],
    ["budget-columns", "01-project-budget", [["Budget", "home.insertColumns", { cols: "B:B" }], ["Budget", "home.insertRows", { rows: "2:3" }]]],
    ["budget-rates-gone", "01-project-budget", [["Rates", "home.deleteColumns", { cols: "A:A" }]]],
    // deleting through a pivot table must be refused and change nothing; deleting around it or all of it is allowed
    ["pivot-cut", "03-pivot-report", [["Pivot", "home.deleteRows", { rows: "2:3" }], ["Pivot", "home.deleteRows", { rows: "5:5" }], ["Pivot", "home.deleteColumns", { cols: "A:A" }], ["Pivot2", "home.deleteRows", { rows: "4:4" }], ["Pivot", "home.insertRows", { rows: "5:5" }]]],
    ["pivot-around", "03-pivot-report", [["Pivot", "home.deleteRows", { rows: "1:1" }], ["Pivot2", "home.deleteRows", { rows: "1:2" }], ["Pivot", "home.insertRows", { rows: "1:1" }]]],
    ["pivot-all", "03-pivot-report", [["Pivot2", "home.deleteColumns", { cols: "A:F" }]]],
    ["table-over-pivot", "03-pivot-report", [["Pivot", "insert.table", { range: "C6:H12", header: true }]]],
    ["searched-column-gone", "11-literature-list", [["References", "home.deleteColumns", { cols: "G:H" }]]],
    ["rich-text", "04-timesheet", [["Timesheet", "review.unprotectSheet", { password: "pilot" }], ["Timesheet", "home.insertRows", { rows: "1:1" }], ["Timesheet", "home.insertColumns", { cols: "A:A" }]]],
  ];
  p.riskyAll = async (prefix = "", only) => {
    const g = p.api(), out = [];
    for (const [run, wb, ops] of p.riskyCases.filter(c => !only || c[0] === only)) {
      const r = { run, wb, steps: [] }; out.push(r);
      const ok = async () => { if ((await g.uiInspect({})).message) { await g.request("ui.key", { key: "Enter" }); await un(async () => !(await g.uiInspect({})).message, 5000, "closing a message"); } };
      try {
        const bef = (await g.request("window.list", {})).map(w => w.doc); await p.open(wb + ".xlsx");
        await un(async () => (await g.request("window.list", {})).find(w => w.active && !bef.includes(w.doc)), 30000, "open"); await ok();
        for (const [sh, id, q] of ops) {
          await g.execute("sheet.activate", { sheet: sh }); const x = await g.execute(id, q).catch(e => ({ error: e.message })), u = await g.uiInspect({});
          r.steps.push([id, x?.error ?? "done", u.message ? (u.message.text || JSON.stringify(u.message)) : null]); await ok();
        }
        const b = await g.execute("file.saveBytes", { format: "xlsx" }); r.warnings = b.warnings;
        r.saved = (await (await fetch(`/saved/${prefix}risky-${run}/${wb}.xlsx`, { method: "POST", body: Uint8Array.from(atob(b.base64), c => c.charCodeAt(0)) })).json()).bytes;
        await g.execute("file.close", { force: true });
      } catch (e) { r.error = e.message; }
    }
    await fetch(`/saved/logs/${prefix}risky.json`, { method: "POST", body: JSON.stringify(out, null, 1) }); return out;
  };
})();
