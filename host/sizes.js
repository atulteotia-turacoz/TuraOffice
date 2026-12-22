// One saved file per edit, for workbooks 51 (sizes) and 52 (theme). usage in the page: await import('/sizes.js'); await pilot.oneEdits('s2-')
(() => {
  const p = window.pilot, L = "Now a much longer text that needs many more lines than before, so the row has to grow when its height was never set by hand, and only then does it grow";
  const S = { open: [], insertCol: [["home.insertColumns", { cols: "D:D" }]], insertColFirst: [["home.insertColumns", { cols: "M:M" }]], deleteCol: [["home.deleteColumns", { cols: "D:D" }]],
    width: [["home.columnWidth", { cols: "D:D", chars: 10 }]], standard: [["home.defaultWidth", { width: 88 }]], unhideCol: [["home.unhideColumns", { cols: "F:F" }]], hideCol: [["home.hideColumns", { cols: "M:M" }]],
    autofitCol: [["home.autofitColumnWidth", { cols: "A:A" }]], text: [["cell.set", { cell: "A2", input: L }], ["cell.set", { cell: "A13", input: L }]], shortText: [["cell.set", { cell: "A2", input: "Short" }]],
    insertRow: [["home.insertRows", { rows: "2:2" }]], height: [["home.rowHeight", { rows: "1:1", points: 30 }]], autofitRow: [["home.autofitRowHeight", { rows: "3:3" }]], noLine: [["home.borders", { range: "A6:C7", preset: "none" }]],
    font: [["home.fontSize", { range: "A1", size: 20 }]], narrower: [["home.columnWidth", { cols: "A:A", chars: 10 }]], copySheet: [["sheet.move", { sheet: "Sizes", to: 1, copy: true }]], unhideRow: [["home.unhideRows", { rows: "12:12" }]],
    undo: [["home.insertColumns", { cols: "D:D" }], ["home.rowHeight", { rows: "1:13", points: 30 }], ["home.columnWidth", { cols: "A:P", chars: 10 }], ["edit.undo", {}], ["edit.undo", {}], ["edit.undo", {}]],
    addLine: [["home.borders", { range: "A20:C20", preset: "thickBottom" }], ["home.borders", { range: "A24:C24", preset: "bottom", style: "medium" }]] };
  const T = { open: [], cell: [["cell.set", { cell: "A3", input: "Edited" }]], newShape: [["insert.shape", { kind: "rectangle", at: "F8" }]], colours: [["pageLayout.themeColors", { name: "Ocean" }]], fonts: [["pageLayout.themeFonts", { major: "Georgia", minor: "Arial" }]],
    theme: [["pageLayout.theme", { name: "Ocean" }]], undo: [["pageLayout.theme", { name: "Ocean" }], ["edit.undo", {}]] };
  p.oneEdits = async prefix => {
    const g = p.api(), out = [];
    for (const [file, sheet, sets] of [["51-sizes.xlsx", "Sizes", S], ["52-theme.xlsx", "Theme", T]]) for (const [k, ops] of Object.entries(sets)) {
      const before = (await g.request("window.list", {})).map(w => w.doc), o = [file, k]; await p.open(file);
      for (let i = 0; i < 300; i++) { if ((await g.request("window.list", {})).some(w => w.active && !before.includes(w.doc))) break; await new Promise(r => setTimeout(r, 30)); }
      const ui = await g.uiInspect({}); if (ui.message) { o.push("on opening: " + ui.message.text); await g.request("ui.key", { key: "Enter" }); }
      await g.execute("sheet.activate", { sheet });
      for (const [c, a] of ops) await g.execute(c, a).catch(e => o.push(c + ": " + e.message));
      const b = await g.execute("file.saveBytes", { format: "xlsx" }); if (b.warnings?.length) o.push("on saving: " + b.warnings.join(" / "));
      const r = await fetch(`/saved/${prefix}one-${k}/${file}`, { method: "POST", body: Uint8Array.from(atob(b.base64), c => c.charCodeAt(0)) }); if (!r.ok) o.push("not stored " + r.status);
      await g.execute("file.close", { force: true }); out.push(o);
    }
    return out;
  };
})();
