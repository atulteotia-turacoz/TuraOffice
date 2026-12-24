// Random edits, then save; Excel must be able to open every result. Same seed, same edits.
// pilot.fuzz(workbook, seed, steps, runName) -> {steps:[...], saved, ask, error}
(() => {
  const p = window.pilot, slp = ms => new Promise(r => setTimeout(r, ms));
  const un = async (f, ms, w) => { const t = performance.now(); for (;;) { const v = await f(); if (v) return v; if (performance.now() - t > ms) throw new Error("timed out: " + w); await slp(30); } };
  const L = n => { let s = ""; n++; while (n) { n--; s = String.fromCharCode(65 + n % 26) + s; n = Math.floor(n / 26); } return s; };
  const N = s => [...s].reduce((a, c) => a * 26 + c.charCodeAt(0) - 64, 0) - 1;
  p.fuzz = async (name, seed, steps, run) => {
    let x = seed >>> 0 || 1; const R = n => { x ^= x << 13; x >>>= 0; x ^= x >>> 17; x ^= x << 5; x >>>= 0; return x % n; }, pick = a => a[R(a.length)];
    const g = p.api(), out = { name, seed, steps: [] };
    try {
      const bef = (await g.request("window.list", {})).map(w => w.doc); p.run = run; await p.open(name);
      const doc = (await un(async () => (await g.request("window.list", {})).find(w => w.active && !bef.includes(w.doc)), 30000, "open")).doc;
      const clear = async () => { for (let i = 0; i < 4; i++) { const u = await g.uiInspect({}); if (u.message) await g.request("ui.key", { key: "Enter" }); else if (u.dialog) await g.request("ui.key", { key: "Escape" }); else return; await slp(120); } };
      await slp(300); await clear();
      for (let i = 0; i < steps; i++) {
        const sh = pick((await g.docInspect({})).sheets), m = /^([A-Z]+)(\d+)(?::([A-Z]+)(\d+))?$/.exec(sh.used || "A1") || [0, "A", "1"];
        const c1 = N(m[3] || m[1]) + 2, r1 = Math.min(+(m[4] || m[2]) + 2, 60), cell = () => L(R(c1)) + (1 + R(r1)), row = 1 + R(r1), col = L(R(c1));
        const ops = [["cell.set", { cell: cell(), input: pick(["word", "", "0", "-12.5", "=1/0", "#N/A", "TRUE", "15-Jan-27", "=A1", "a & b <c>", "'007", "\u20b9 5"]) }], ["cell.set", { cell: cell(), input: "=SUM(" + cell() + ":" + cell() + ")" }],
          ["home.insertRows", { rows: `${row}:${row + R(3)}` }], ["home.deleteRows", { rows: `${row}:${row + R(3)}` }], ["home.insertColumns", { cols: `${col}:${col}` }], ["home.deleteColumns", { cols: `${col}:${col}` }],
          ["edit.fillDown", { range: `${col}${row}:${col}${row + 3}` }], ["data.sort", { range: sh.used, header: true, keys: [{ column: col, order: pick(["asc", "desc"]) }] }], ["edit.undo", {}], ["sheet.rename", { sheet: sh.name, name: pick(["New name", "Data 2", "It's new", "R1C1", "\u0939\u093f\u0928\u094d\u0926\u0940"]) + i }]];
        if (sh.tables?.length) { const t = pick(sh.tables); ops.push(["table.rename", { table: t.name, name: "Table_x" + i }], ["data.removeDuplicates", { range: t.range, header: true }], ["cell.set", { cell: /^[A-Z]+\d+/.exec(t.range)[0], input: "Head" + i }], ["table.resize", { table: t.name, range: t.range.replace(/\d+$/, n => +n + 2) }], ["table.convertToRange", { table: t.name }]); }
        if (sh.charts?.length) { const c = pick(sh.charts); ops.push(["chart.set", { chart: c.id, title: "Title & " + i }], ["chart.changeType", { chart: c.id, type: pick(["column", "bar", "line", "area"]) }], ["chart.set", { chart: c.id, dataLabels: true }]); }
        const paste = R(8) === 0, [id, params] = pick(ops);
        await g.execute("sheet.activate", { sheet: sh.name });
        if (paste) { const a = cell(), b = cell(); await g.execute("edit.copy", { range: a + ":" + L(Math.min(c1, N(/[A-Z]+/.exec(a)[0]) + 2)) + (+/\d+/.exec(a)[0] + 2) }).catch(() => {}); const res = await g.execute("edit.paste", { at: b }).catch(e => ({ error: e.message })); out.steps.push([sh.name, "copy+paste", a, b, res?.error]); }
        else { const res = await g.execute(id, params).catch(e => ({ error: e.message })); out.steps.push([sh.name, id, params, res?.error]); }
        await clear();
      }
      const b = await g.execute("file.saveBytes", { format: "xlsx" }); out.warnings = b.warnings; // the same writer as Save, without the on-screen question
      const body = Uint8Array.from(atob(b.base64), c => c.charCodeAt(0)), r = await fetch(`/saved/${run}/${name}`, { method: "POST", body }); out.saved = (await r.json()).bytes;
      await g.execute("file.close", { force: true }).catch(e => { out.close = e.message; }); void doc;
    } catch (e) { out.error = e.message; }
    return out;
  };
  // all twelve workbooks for each seed, one after the other; the marker file tells the Excel check to start
  p.fuzzAll = async (seeds, steps, tag) => {
    const W = ["01-project-budget", "02-bd-tracker", "03-pivot-report", "04-timesheet", "05-dose-statistics", "07-calibri-budget", "08-publication-plan", "09-invoice", "10-resource-plan", "11-literature-list", "12-annual-forecast", "13-edge-cases"];
    window.__fz = [];
    for (const s of seeds) for (const [k, w] of W.entries()) __fz.push(await Promise.race([p.fuzz(w + ".xlsx", s * 1000 + k * 37 + 1, steps, `${tag}-${w.slice(0, 2)}-${s}`), slp(90000).then(() => ({ name: w, seed: s, error: "stuck" }))]));
    await fetch(`/saved/logs/${tag}.json`, { method: "POST", body: JSON.stringify(__fz) }); return __fz.length;
  };
})();
