// Drives every workbook through the host page: open, (edit), save. Used by the pilot's test run.
(() => {
  const p = window.pilot, sleep = ms => new Promise(r => setTimeout(r, ms));
  const until = async (f, ms, what) => { const t = performance.now(); for (;;) { const v = await f(); if (v) return v; if (performance.now() - t > ms) throw new Error("timed out: " + what); await sleep(50); } };
  const read = async (sheet, range) => p.api().request("sheet.read", { sheet, range });
  async function one(name, spec, run) {
    const api = p.api(), r = { name, run, steps: [] }, stem = name.replace(/\.xlsx$/, "");
    p.run = (p.prefix || "") + run;
    try {
      const before = (await api.request("window.list", {})).map(w => w.doc), t0 = performance.now();
      await p.open(name);
      await until(async () => (await api.request("window.list", {})).find(w => w.active && !before.includes(w.doc) && w.title.includes(stem)), 120000, "open " + name);
      r.openMs = Math.round(performance.now() - t0);
      let ui = await api.uiInspect({}); r.openMessage = ui.message ?? null; r.openNotice = ui.notice ?? null; r.openDialog = ui.dialog ?? null;
      if (ui.message) { await api.request("ui.key", { key: "Enter" }); await until(async () => !(await api.uiInspect({})).message, 5000, "closing the notice").catch(e => { r.noticeStuck = true; }); }
      const doc = await api.docInspect({}); r.sheets = doc.sheets?.map(s => s.name);
      if (spec) {
        for (const [op, sheet, a, b] of spec.ops || []) {
          await api.execute("sheet.activate", { sheet });
          if (op === "insertRow") r.steps.push({ op, res: await api.execute("home.insertRows", { sheet, rows: `${a}:${a}` }) });
          if (op === "deleteRow") r.steps.push({ op, res: await api.execute("home.deleteRows", { sheet, rows: `${a}:${a}` }).catch(e => ({ error: e.message })) });
          if (op === "rename") r.steps.push({ op, res: await api.execute("sheet.rename", { sheet, name: a }) });
          if (op === "chartTitle") { const c = (await api.docInspect({})).sheets.find(s => s.name === sheet).charts; r.steps.push({ op, charts: c, res: await api.execute("chart.set", { chart: c[a - 1].id, title: b }) }); }
        }
        // everyday tasks: [sheet or null, command, params]; a refused command is recorded and the run goes on
        for (const [sheet, id, params] of spec.gc || []) {
          if (sheet) await api.execute("sheet.activate", { sheet });
          r.steps.push({ sheet, id, res: await api.execute(id, params).catch(e => ({ error: e.message })) });
        }
        for (const [sheet, cell, input] of spec.cells || []) {
          await api.execute("sheet.activate", { sheet }); const t = performance.now();
          const res = await api.execute("cell.set", { cell, input }); r.steps.push({ sheet, cell, input, value: res?.value, ms: Math.round(performance.now() - t) });
        }
        if (spec.refresh) r.refresh = await api.execute("data.refreshAll", {});
        if (spec.read) { r.read = {}; for (const [sheet, range] of spec.read) r.read[`${sheet}!${range}`] = await read(sheet, range); }
      }
      const saved = p.nextSave(60000); saved.catch(() => {});
      const t1 = performance.now(); r.saveReply = await api.execute("file.save", {}).catch(e => ({ error: e.message }));
      let got = null; saved.then(v => { got = v; }, () => {});
      const what = await until(async () => got ? "saved" : ((ui = await api.uiInspect({})).dialog || ui.message) ? "asked" : null, 60000, "save or a question");
      if (what === "asked") {
        r.saveDialog = { dialog: ui.dialog, message: ui.message };
        if (ui.dialog?.name === "saveLoss") { // the question has no OK command: take the same bytes "Save Anyway" would write
          const b = await api.execute("file.saveBytes", { format: "xlsx" }); r.lossWarnings = b.warnings;
          r.saved = await (await fetch(`/saved/${p.run}/${encodeURIComponent(name)}`, { method: "POST", body: Uint8Array.from(atob(b.base64), c => c.charCodeAt(0)) })).json();
          await api.request("ui.key", { key: "Escape" }).catch(() => {});
        } else if (ui.dialog) r.confirm = await api.request("ui.dialog.confirm", {}).catch(e => ({ error: e.message }));
      }
      r.saved ??= await saved;
      r.saveMs = Math.round(performance.now() - t1); r.dirtyAfter = p.dirty;
      ui = await api.uiInspect({}); r.saveNotice = ui.notice ?? null;
      if (p.closeAfter) await api.execute("file.close", { force: true });
    } catch (e) { r.error = e.message; }
    return r;
  }
  // run: "roundtrip" (open and save, no edits), "edited" or "structural"
  // opens a workbook and exports its active sheet as PDF through the host
  p.pdf = async (name, run) => {
    const g = p.api(), before = (await g.request("window.list", {})).map(w => w.doc);
    await p.open(name); await until(async () => (await g.request("window.list", {})).find(w => w.active && !before.includes(w.doc)), 30000, "open " + name);
    if ((await g.uiInspect({})).message) { await g.request("ui.key", { key: "Enter" }); await until(async () => !(await g.uiInspect({})).message, 5000, "closing the notice"); }
    p.run = run; const saved = p.nextSave(30000); saved.catch(() => {});
    const r = await g.execute("file.exportPdf", {}); return { name, pages: r.pages, warnings: r.warnings, saved: await saved };
  };
  p.testAll = async (run, only, set) => {
    const edits = await (await fetch("/edits/" + (set || (run === "structural" ? "structural" : "cells")))).json(), out = [];
    for (const name of Object.keys(edits).filter(n => !only || n.includes(only))) out.push(await one(name, run.includes("roundtrip") ? null : edits[name], run));
    await fetch("/saved/logs/driver-" + (p.prefix || "") + run + (only ? "-" + only : "") + ".json", { method: "POST", body: JSON.stringify(out, null, 1) });
    return out;
  };
  // every check of a build, one after the other; each part leaves a marker file that the Excel checks wait for
  p.everything = async prefix => {
    p.prefix = prefix; p.closeAfter = true; const S = window.__all = { part: "", done: [] }, sleep = ms => new Promise(r => setTimeout(r, ms)), mark = (n, d) => fetch(`/saved/logs/${prefix}${n}.json`, { method: "POST", body: JSON.stringify(d) });
    for (const [run, set] of [["roundtrip"], ["edited"], ["structural"], ["everyday-roundtrip", "everyday"], ["everyday", "everyday"], ["everyday-structural", "everyday-structural"], ["edge", "edge"]]) {
      S.part = run; const o = await p.testAll(run, undefined, set); S.done.push([run, o.length, o.filter(r => r.error || !r.saved).map(r => r.name + ": " + r.error), o.filter(r => r.lossWarnings).map(r => [r.name, r.lossWarnings])]);
    }
    await mark("main-done", S.done); S.part = "risky"; const k = await p.riskyAll(prefix); S.done.push(["risky", k.length, k.filter(r => r.error || r.steps.some(s => s[1] !== "done"))]);
    S.part = "pdf"; const pdf = []; for (const n of (await (await fetch("/list")).json()).filter(n => !/^(06|13)/.test(n))) pdf.push(await p.pdf(n, prefix + "pdf").catch(e => ({ name: n, error: e.message })));
    S.pdf = pdf; await mark("pdf-done", pdf); await sleep(200); S.part = "fuzz"; S.done.push(["fuzz", await p.fuzzAll([1, 2, 3, 4, 5, 6, 7, 8], 12, prefix + "fz")]); S.part = "finished";
  };
})();
