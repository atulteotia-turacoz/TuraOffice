// One saved file per edit, for workbooks 53 (named styles) and 54 (lines in rules); names as in tools/style-edits.ps1. usage in the page: await import('/styles.js'); await pilot.styleEdits('t2-')
(() => {
  const p = window.pilot;
  const A = { open: [], applyStyle: [["home.cellStyle", { range: "C1", name: "Good" }], ["home.cellStyle", { range: "A27", name: "Percent" }]], toNormal: [["home.cellStyle", { range: "B4", name: "Normal" }]], clear: [["edit.clearFormats", { range: "B4" }], ["edit.clearFormats", { range: "A21" }]],
    numberFormat: [["home.numberFormat", { range: "B1", code: "0.0" }]], bold: [["home.bold", { range: "B4", on: true }], ["home.bold", { range: "A20", on: true }]], typeText: [["cell.set", { cell: "A20", input: "New text" }]], typeFormula: [["cell.set", { cell: "A20", input: "=1+2" }]], typeNumber: [["cell.set", { cell: "A21", input: "5" }]],
    typeApostrophe: [["cell.set", { cell: "A27", input: "'007" }]], deleteContents: [["edit.clearContents", { range: "A21" }]], copyCell: [["edit.copy", { range: "B4" }], ["edit.paste", { at: "D10" }], ["edit.copy", { range: "A21" }], ["edit.paste", { at: "D11" }]],
    insertRow: [["home.insertRows", { rows: "5:5" }]], insertCol: [["home.insertColumns", { cols: "C:C" }]], headingFont: [["pageLayout.themeFonts", { major: "Georgia", minor: "Aptos Narrow" }]], bodyFont: [["pageLayout.themeFonts", { major: "Aptos Display", minor: "Georgia" }]],
    fontName: [["home.fontName", { range: "A15", name: "Arial" }], ["home.fontName", { range: "A16", name: "Arial" }]], fontSize: [["home.fontSize", { range: "A15", size: 20 }]], tableStyle: [["sheet.activate", { sheet: "Table" }], ["home.cellStyle", { range: "B2:B5", name: "Comma" }]],
    copySheet: [["sheet.move", { sheet: "Styles", to: 1, copy: true }]], undo: [["home.cellStyle", { range: "A1:H30", name: "Good" }], ["edit.clearFormats", { range: "A1:H30" }], ["home.insertRows", { rows: "5:5" }], ["edit.undo", {}], ["edit.undo", {}], ["edit.undo", {}]] };
  const B = { open: [], insertRow: [["home.insertRows", { rows: "3:3" }]], deleteRow: [["home.deleteRows", { rows: "4:4" }]], copyCells: [["edit.copy", { range: "C2:E2" }], ["edit.paste", { at: "C40" }], ["edit.copy", { range: "C12:E12" }], ["edit.paste", { at: "C42" }]], copySheet: [["sheet.move", { sheet: "Rules", to: 1, copy: true }]],
    undo: [["home.clearRules", { sheet: true }], ["edit.undo", {}]] };
  p.styleEdits = async (prefix, only) => {
    const g = p.api(), out = [];
    for (const [file, sheet, sets] of [["53-cell-styles.xlsx", "Styles", A], ["54-rule-lines.xlsx", "Rules", B]]) for (const [k, ops] of Object.entries(sets)) {
      if (only && !only.includes(file.slice(0, 3) + k)) continue;
      const before = (await g.request("window.list", {})).map(w => w.doc), o = [file, k]; await p.open(file);
      for (let i = 0; i < 300; i++) { if ((await g.request("window.list", {})).some(w => w.active && !before.includes(w.doc))) break; await new Promise(r => setTimeout(r, 30)); }
      const ui = await g.uiInspect({}); if (ui.message) { o.push("on opening: " + ui.message.text); await g.request("ui.key", { key: "Enter" }); }
      await g.execute("sheet.activate", { sheet });
      for (const [c, a] of ops) await g.execute(c, a).catch(e => o.push(c + ": " + e.message));
      const b = await g.execute("file.saveBytes", { format: "xlsx" }); if (b.warnings?.length) o.push("on saving: " + b.warnings.join(" / "));
      const r = await fetch(`/saved/${prefix}one-${k}/${file}`, { method: "POST", body: Uint8Array.from(atob(b.base64), c => c.charCodeAt(0)) }); if (!r.ok) o.push("not stored " + r.status);
      await g.execute("file.close", { force: true }); out.push(o); (p.styleLog = out);
    }
    return out;
  };
})();
