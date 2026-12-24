"""Compares the formatting of every cell, straight from the files: original against what GridCraft saved. Also widths, heights, merges, rules, dropdowns, protection,
print settings, links and package parts. usage: python -I tools/public-format.py <roundtrip|edited|structural> [prefix]"""
import collections, json, pathlib, posixpath, re, sys, zipfile
from xml.etree import ElementTree as ET
sys.stdout.reconfigure(encoding="utf-8")
R = pathlib.Path(__file__).resolve().parent.parent; run = sys.argv[1]; pre = sys.argv[2] if len(sys.argv) > 2 else ""; A = R / "workbooks/public/originals"; B = R / "workbooks/public/saved" / (pre + run)
M = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"; RR = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}"
OPS = {k: v["ops"] for k, v in json.loads((R / "tools/edits-public-structural.json").read_text()).items()} if run == "structural" else {}
IDX = {"8": "000000", "64": "000000", "9": "FFFFFF", "10": "FF0000", "11": "00FF00", "44": "99CCFF"}
def flat(e, skip=()):   # an element as comparable text; defaults that mean the same are dropped
    if e is None: return ""
    at = {k: v for k, v in e.attrib.items() if not k.startswith("{") and k not in skip and not (k in ("applyFont",) or v in ("0", "false") and k in ("wrapText", "shrinkToFit", "textRotation", "indent", "relativeIndent", "justifyLastLine", "readingOrder", "diagonalUp", "diagonalDown", "outline"))}
    if "tint" in at: at["tint"] = str(round(float(at["tint"]), 2)); at = {k: v for k, v in at.items() if not (k == "tint" and float(v) == 0)}
    if "rgb" in at: at["rgb"] = at["rgb"][-6:].upper()
    if at.get("indexed") in IDX: at = {"rgb": IDX[at["indexed"]]}
    if at.get("auto") == "1": at = {"rgb": "000000"}
    if e.tag.endswith("}color") and at == {"theme": "1"}: at = {"rgb": "000000"}
    for k in ("horizontalDpi", "verticalDpi", "usePrinterDefaults", "copies", "textRotation" if at.get("textRotation") == "0" else ""): at.pop(k, None)
    for k, v in (("fitToWidth", "1"), ("fitToHeight", "1"), ("scale", "100"), ("orientation", "default"), ("orientation", "portrait"), ("firstPageNumber", "1"), ("paperSize", "1"), ("val", "1") if e.tag.endswith(("}b", "}i", "}strike")) else ("", "")):
        if at.get(k) == v: at.pop(k)
    if e.tag.endswith("}pageMargins"): at = {k: str(round(float(v), 3)) for k, v in at.items()}
    return e.tag.split("}")[1] + json.dumps(at, sort_keys=True) + "".join(sorted(flat(c, skip) for c in e if c.tag.split("}")[1] not in ("scheme", "charset", "family", "extLst")))
def styles(z):
    s = ET.fromstring(z.read("xl/styles.xml")); kids = lambda t: list(s.find(M + t)) if s.find(M + t) is not None else []
    nf = {n.get("numFmtId"): n.get("formatCode") for n in kids("numFmts")}; fo, fi, bo = kids("fonts"), kids("fills"), kids("borders"); out = []
    for x in kids("cellXfs"):
        g = lambda l, k: flat(l[int(x.get(k, 0))]) if int(x.get(k, 0)) < len(l) else ""
        pr = x.find(M + "protection"); al = flat(x.find(M + "alignment")); al = "" if al in ("alignment{}", 'alignment{"horizontal": "general"}') else al
        f = g(fi, "fillId"); f = "" if re.search('"patternType": "none"', f) or f == "fill{}" else re.sub(r'bgColor\{[^}]*\}', "", f) if '"solid"' in f else f
        b = re.sub(r"(left|right|top|bottom|diagonal|vertical|horizontal|start|end)\{\}", "", g(bo, "borderId"))
        out.append((nf.get(x.get("numFmtId", "0"), x.get("numFmtId", "0")), re.sub(r'color\{"rgb": "000000"\}', "", g(fo, "fontId")), f, b, al, (pr.get("locked", "1"), pr.get("hidden", "0")) if pr is not None else ("1", "0")))
    return out or [("0", "", "", "", "", ("1", "0"))]
def book(p):
    z = zipfile.ZipFile(p); rel = {r.get("Id"): r.get("Target") for r in ET.fromstring(z.read("xl/_rels/workbook.xml.rels"))}; st = styles(z); w = ET.fromstring(z.read("xl/workbook.xml")); sh = collections.OrderedDict()
    for s in w.iter(M + "sheet"):
        t = rel[s.get(RR + "id")]; t = t.lstrip("/") if t.startswith("/") else posixpath.normpath("xl/" + t); e = ET.fromstring(z.read(t)); d = {"state": s.get("state", "visible")}; cells = {}; hs = {}
        for r in e.iter(M + "row"):
            n = int(r.get("r", 0)); hs[n] = (r.get("ht") and round(float(r.get("ht")), 1), r.get("hidden", "0"), r.get("outlineLevel", "0"))
            for c in r.iter(M + "c"):
                a = re.match(r"([A-Z]+)(\d+)", c.get("r")); cells[(int(a[2]), a[1])] = st[int(c.get("s", 0))]
        cols = {}
        for c in e.iter(M + "col"):
            for k in range(int(c.get("min")), min(int(c.get("max")), 300) + 1): cols[k] = (round(float(c.get("width", 0)), 1), c.get("hidden", "0"), st[int(c.get("style", 0))])
        d |= {"cells": cells, "heights": hs, "cols": cols, "merges": sorted(m.get("ref") for m in e.iter(M + "mergeCell")), "rules": sorted((f.get("sqref"), len(list(f))) for f in e.iter(M + "conditionalFormatting")),
              "dropdowns": sorted((v.get("sqref"), v.get("type", "")) for v in e.iter(M + "dataValidation")), "protection": flat(e.find(M + "sheetProtection")), "page": [flat(e.find(M + t)) for t in ("pageSetup", "printOptions", "pageMargins")],
              "headerFooter": sorted((x.tag.split("}")[1], x.text) for x in (e.find(M + "headerFooter") if e.find(M + "headerFooter") is not None else [])), "links": sorted({h.get("ref").split(":")[0] for h in e.iter(M + "hyperlink")})}
        sh[s.get("name")] = d
    return z, sh, sorted((n.get("name"), n.text) for n in w.iter(M + "definedName"))
NAMES = ("number format", "font", "fill", "border", "alignment", "protection")
for f in sorted(B.glob("*.xlsx")):
    (za, a, na), (zb, b, nb) = book(A / f.name), book(f); out = []; ops = OPS.get(f.name, []); ren = {o[1]: o[2] for o in ops if o[0] == "rename"}; ins = {o[1]: o[2] for o in ops if o[0] == "insertRow"}; total = 0
    if [ren.get(n, n) for n in a] != list(b): out.append(f"sheets {list(b)}")
    if run != "structural" and na != nb: out.append(f"names {[x for x in na if x not in nb][:4]} -> {[x for x in nb if x not in na][:4]}")
    for n, x in a.items():
        y = b.get(ren.get(n, n)); k = ins.get(n, 10**9)
        if not y: out.append(f"sheet {n} is gone"); continue
        mv = lambda r: r + 1 if r >= k else r
        bad = collections.defaultdict(list); gone = []
        for (r, c), s in x["cells"].items():
            t = y["cells"].get((mv(r), c)); total += 1
            if t is None:
                if s[2] or re.sub(r"border\{\}", "", s[3]): gone.append(f"{c}{r}")
                continue
            for i, q in enumerate(NAMES):
                if s[i] != t[i]: bad[q].append((f"{c}{r}", s[i], t[i]))
        if gone: out.append(f"[{n}] {len(gone)} filled or bordered empty cells are no longer stored: {gone[:5]}")
        for q, l in bad.items(): out.append(f"[{n}] {q}: {len(l)} cells, e.g. {l[0]}")
        if k < 10**9:
            un = [f"{c}{k}" for (r, c), s in x["cells"].items() if r == k - 1 and y["cells"].get((k, c)) != s]
            if un: out.append(f"[{n}] new row {k}: {len(un)} cells not formatted like the row above: {un[:6]}")
        h = [(r, v, y["heights"].get(mv(r))) for r, v in x["heights"].items() if (v[0] or v[1] == "1") and y["heights"].get(mv(r), (None, "0", "0")) != v]
        if h: out.append(f"[{n}] row heights: {len(h)}, e.g. {h[:2]}")
        w = [(c, v[:2], (y["cols"].get(c) or (None,))[:2]) for c, v in x["cols"].items() if v[0] and (y["cols"].get(c) or (None, None))[:2] != v[:2]]
        if w: out.append(f"[{n}] column widths: {len(w)}, e.g. {w[:3]}")
        for q in ("state", "protection", "page", "headerFooter") + (() if k < 10**9 else ("merges", "rules", "dropdowns", "links")):
            if x[q] != y[q]: out.append(f"[{n}] {q}: {str([i for i in x[q] if i not in y[q]] if isinstance(x[q], list) else x[q])[:260]} -> {str([i for i in y[q] if i not in x[q]] if isinstance(y[q], list) else y[q])[:260]}")
        if k < 10**9:
            for q in ("merges", "rules", "dropdowns", "links"):
                if len(x[q]) != len(y[q]): out.append(f"[{n}] {q}: {len(x[q])} -> {len(y[q])}")
    # parts GridCraft keeps as they are get a new name (kept1.xml), so they are counted by folder and kind
    norm = lambda z: collections.Counter(re.sub(r"/[A-Za-z]+\d+(?=\.)", "/#", i).replace(".jpeg", ".jpg") for i in z.namelist() if not i.endswith("/") and not re.search(r"calcChain|printerSettings|charts/(style|colors)\d|docMetadata", i))
    d = {i: (c, norm(zb)[i]) for i, c in norm(za).items() if norm(zb)[i] < c}
    if d: out.append(f"package parts fewer: {d}")
    print(f"\n## {f.name}: {total} cells compared" + ("" if out else ", all the same"))
    for o in out: print("  " + o[:700])
