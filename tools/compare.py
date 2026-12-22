"""Compares what Excel reports for GridCraft's saved files with the Excel-made reference.
usage: compare.py <expected dir> <actual dir> <saved xlsx dir> <report.json>
Also reads the saved package itself: cached cell values and chart caches against what Excel recalculates,
and package parts that disappeared."""
import json, sys; sys.stdout.reconfigure(encoding="utf-8")
import sys, pathlib, zipfile, re, xml.etree.ElementTree as ET
exp, act, saved, out = map(pathlib.Path, sys.argv[1:5])
orig = pathlib.Path(sys.argv[5]) if len(sys.argv) > 5 else pathlib.Path(__file__).resolve().parent.parent / "workbooks/originals"
M = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"; C = "{http://schemas.openxmlformats.org/drawingml/2006/chart}"
R = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}"
ERR = {-2146826281: "#DIV/0!", -2146826246: "#N/A", -2146826259: "#NAME?", -2146826288: "#NULL!", -2146826252: "#NUM!", -2146826265: "#REF!", -2146826273: "#VALUE!"}
def same(a, b):
    if a in ("", None) and b in ("", None): return True
    if isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool): return abs(a - b) <= 1e-9 * max(1, abs(a), abs(b))
    return a == b
def lst(v): return v if isinstance(v, list) else ([] if v is None else [v])
def addr(i, cols):
    r, c = divmod(i, cols); s = ""; c += 1
    while c: c, k = divmod(c - 1, 26); s = chr(65 + k) + s
    return f"{s}{r+1}"
def load(d, f): return json.loads((d / f).read_text(encoding="utf-8-sig"))
def cached(path, names):
    """{sheet: {cell: value}} straight from the XML, before Excel recalculates."""
    z = zipfile.ZipFile(path); res = {}
    rels = {r.get("Id"): r.get("Target") for r in ET.fromstring(z.read("xl/_rels/workbook.xml.rels"))}
    ss = []
    if "xl/sharedStrings.xml" in z.namelist(): ss = ["".join(t.text or "" for t in si.iter(M + "t")) for si in ET.fromstring(z.read("xl/sharedStrings.xml"))]
    for sh in ET.fromstring(z.read("xl/workbook.xml")).iter(M + "sheet"):
        t = rels[sh.get(R + "id")].lstrip("/"); t = t if t.startswith("xl/") else "xl/" + t
        d = {}
        for c in ET.fromstring(z.read(t)).iter(M + "c"):
            v = c.find(M + "v"); k = c.get("t", "n")
            if v is None or v.text is None: continue
            d[c.get("r")] = ss[int(v.text)] if k == "s" else (float(v.text) if k == "n" else (v.text == "1" if k == "b" else v.text))
        res[sh.get("name")] = d
    return res
def chart_caches(path):
    z = zipfile.ZipFile(path); r = []
    for n in sorted(n for n in z.namelist() if re.match(r"xl/charts/chart\d+\.xml$", n)):
        for s in ET.fromstring(z.read(n)).iter(C + "ser"):
            for tag in ("val", "yVal"):
                for v in s.findall(C + tag):
                    f = next(v.iter(C + "f"), None); r.append([f.text if f is not None else None, [float(p.find(C + "v").text) for p in v.iter(C + "pt")]])
    return r
report = {}
for ef in sorted(exp.glob("*.json")):
    e = load(exp, ef.name)
    if "sheets" not in e: print(f"\n## {e['file']}: Excel cannot open the original, so there is nothing to compare with"); continue
    d = report.setdefault(e["file"], {})
    def diff(area, msg): d.setdefault(area, []).append(msg)
    if not (act / ef.name).exists(): diff("open", "no saved file"); continue
    a = load(act, ef.name); sx = saved / e["file"]
    if not a["opens"]: diff("open", a.get("error")); continue
    if sorted(lst(e["names"])) != sorted(lst(a["names"])): diff("names", [e["names"], a["names"]])
    if lst(e["slicers"]) != lst(a["slicers"]): diff("slicers", [e["slicers"], a["slicers"]])
    aset = {s["name"]: s for s in a["sheets"]}
    if [s["name"] for s in e["sheets"]] != [s["name"] for s in a["sheets"]]: diff("sheets", [s["name"] for s in a["sheets"]])
    cv = cached(sx, aset)
    for s in e["sheets"]:
        t = aset.get(s["name"])
        if not t: continue
        n = s["name"]
        for key, area in (("values", "values"), ("formulas", "formulas")):
            ev = {addr(i, s["cols"]): v for i, v in enumerate(lst(s[key]))}; av = {addr(i, t["cols"]): v for i, v in enumerate(lst(t[key]))}
            bad = [c for c in sorted(set(ev) | set(av), key=lambda c: (len(c), c)) if not same(ev.get(c), av.get(c))]
            if bad: diff(area, {"sheet": n, "count": len(bad), "first": [[c, ev.get(c), av.get(c)] for c in bad[:6]]})
            if key == "values":
                form = {addr(i, t["cols"]): v for i, v in enumerate(lst(t["formulas"]))}
                stale = [c for c, v in av.items() if str(form.get(c, "")).startswith("=") and v not in (None, "") and not same(ERR.get(v, v) if isinstance(v, int) else v, cv[n].get(c))]
                if stale: diff("cached cell values", {"sheet": n, "count": len(stale), "first": [[c, av[c], cv[n].get(c)] for c in stale[:6]]})
        ef_, af_ = ({x.split("|")[0]: x.split("|") for x in lst(q["format"])} for q in (s, t))
        F = ["cell", "number format", "font", "size", "bold", "italic", "font color", "fill", "align", "wrap", "rotation", "border", "locked", "merge", "text"]
        for i, fn in enumerate(F[1:], 1):
            bad = [c for c in ef_ if len(af_.get(c, [])) > i and len(ef_[c]) > i and ef_[c][i] != af_[c][i]]
            if bad: diff("formatting", {"sheet": n, "what": fn, "count": len(bad), "first": [[c, ef_[c][i], af_[c][i]] for c in bad[:3]]})
        for k in ("freeze", "gridlines", "protected", "visible", "colWidths", "rowHeights", "outline", "cf", "validation", "comments", "links", "tables", "hiddenRows", "hiddenCols", "shapes", "sparklines", "cfdetail", "autofilter", "validationDetail", "tab"):
            if k not in s or k not in t: continue
            if k in ("cf", "comments", "links", "tables", "shapes", "sparklines", "cfdetail", "validationDetail"): x, y = sorted(map(str, lst(s[k]))), sorted(map(str, lst(t[k])))
            else: x, y = s[k], t[k]
            if x != y:
                if isinstance(x, list) and isinstance(y, list) and len(x) == len(y): x, y = zip(*[(p, q) for p, q in zip(x, y) if p != q]); x, y = x[:5], y[:5]
                diff("sheet settings", {"sheet": n, "what": k, "expected": x, "actual": y})
        for k in s["page"]:
            if s["page"][k] != t["page"][k]: diff("print", {"sheet": n, "what": k, "expected": s["page"][k], "actual": t["page"][k]})
        ec, ac = lst(s["charts"]), lst(t["charts"])
        if len(ec) != len(ac): diff("charts", {"sheet": n, "what": "count", "expected": len(ec), "actual": len(ac)})
        for i, (p, q) in enumerate(zip(ec, ac)):
            for k in p:
                if k != "series" and p[k] != q[k]: diff("charts", {"sheet": n, "chart": i, "what": k, "expected": p[k], "actual": q[k]})
            ps, qs = lst(p["series"]), lst(q["series"])
            if len(ps) != len(qs): diff("charts", {"sheet": n, "chart": i, "what": "series count", "expected": len(ps), "actual": len(qs)})
            for j, (u, v) in enumerate(zip(ps, qs)):
                for k in u:
                    if k == "values": ok = len(lst(u[k])) == len(lst(v[k])) and all(map(same, lst(u[k]), lst(v[k])))
                    else: ok = u[k] == v[k]
                    if not ok: diff("charts", {"sheet": n, "chart": i, "series": j, "what": k, "expected": lst(u[k])[:8] if k == "values" else u[k], "actual": lst(v[k])[:8] if k == "values" else v[k]})
        ep, ap = {p["name"]: p for p in lst(s["pivots"])}, {p["name"]: p for p in lst(t["pivots"])}
        for nme, p in ep.items():
            q = ap.get(nme)
            if not q: diff("pivots", {"sheet": n, "pivot": nme, "what": "missing"}); continue
            for k in p:
                x, y = lst(p[k]), lst(q[k])
                if k == "hidden": x, y = sorted(x), sorted(y)
                if not (len(x) == len(y) and all(map(same, x, y))): diff("pivots", {"sheet": n, "pivot": nme, "what": k, "expected": x[:30], "actual": y[:30]})
    # chart caches against the live cells Excel calculated
    for ref, pts in chart_caches(sx):
        m = re.match(r"'?([^'!]+)'?!\$?([A-Z]+)\$?(\d+)(?::\$?([A-Z]+)\$?(\d+))?$", ref or "")
        if not m or m[1] not in aset: diff("chart cache", {"ref": ref, "note": "not checked"}); continue
        t = aset[m[1]]; vals = {addr(i, t["cols"]): v for i, v in enumerate(lst(t["values"]))}
        num = lambda s: sum((ord(ch) - 64) * 26 ** i for i, ch in enumerate(reversed(s)))
        live = [vals.get(addr((r - 1) * t["cols"] + c - 1, t["cols"])) for r in range(int(m[3]), int(m[5] or m[3]) + 1) for c in range(num(m[2]), num(m[4] or m[2]) + 1)]; live = [v for v in live if isinstance(v, (int, float))]
        if lst(t["pivots"]) and len(live) == len(pts) + 1: live = live[:-1]  # a pivot chart leaves out the grand total
        if not (len(live) == len(pts) and all(map(same, live, pts))): diff("chart cache", {"ref": ref, "live": live[:6], "cached": pts[:6]})
    norm = lambda ns: sorted({re.sub(r"\d+", "#", x) for x in ns if not x.endswith("/")})
    lost = set(norm(zipfile.ZipFile(orig / e["file"]).namelist())) - set(norm(zipfile.ZipFile(sx).namelist()))
    if lost: diff("package parts gone", sorted(lost))
out.write_text(json.dumps(report, indent=1, ensure_ascii=False, default=str), encoding="utf-8")
for f, d in report.items():
    print(f"\n## {f}: " + ("identical in every check" if not d else ""))
    for k, v in d.items():
        for i in (v if isinstance(v, list) else [v]): print(f"  [{k}] {json.dumps(i, ensure_ascii=False, default=str)[:420]}")
