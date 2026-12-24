"""Conditional format rules in order of priority: type, range, attributes, formulas, icons and scales, original against saved. usage: python -I tools/cf-rules.py <original.xlsx> <saved.xlsx>"""
import sys, zipfile, re, xml.etree.ElementTree as ET
from collections import Counter
sys.stdout.reconfigure(encoding='utf-8'); loc = lambda t: t.rsplit('}', 1)[-1]
def load(p):
    z = zipfile.ZipFile(p); wb = ET.fromstring(z.read('xl/workbook.xml')); rel = {r.get('Id'): r.get('Target') for r in ET.fromstring(z.read('xl/_rels/workbook.xml.rels'))}; out = {}
    for w in wb.iter():
        if loc(w.tag) != 'sheet': continue
        t = rel[next(v for k, v in w.attrib.items() if loc(k) == 'id')]; t = t[1:] if t.startswith('/') else 'xl/' + t
        if 'worksheets/' not in t: continue
        L = []
        for c in ET.fromstring(z.read(t)).iter():
            if loc(c.tag) != 'conditionalFormatting': continue
            sq = c.get('sqref') or next((e.text for e in c if loc(e.tag) == 'sqref'), '')
            for r in c:
                if loc(r.tag) == 'cfRule': L.append((int(r.get('priority') or 0), ' '.join(sorted((sq or '').split())), r.get('type'), tuple(sorted((k, v) for k, v in r.attrib.items() if k not in ('priority', 'dxfId', 'type', 'id'))), tuple((loc(e.tag), tuple(sorted(e.attrib.items())), (e.text or '').strip()) for e in r.iter() if e is not r)))
        out[w.get('name')] = L
    return out
a, b = load(sys.argv[1]), load(sys.argv[2])
for s in a:
    x, y = a[s], b[s]; px, py = Counter(q[0] for q in x), Counter(q[0] for q in y)
    if not x and not y: continue
    X, Y = Counter(q[1:] for q in x), Counter(q[1:] for q in y); ox, oy = [q[1:] for q in sorted(x, key=lambda q: q[0])], [q[1:] for q in sorted(y, key=lambda q: q[0])]
    print(f'{s}: rules {len(x)} -> {len(y)}; icon rules {sum(q[2] == "iconSet" for q in x)} -> {sum(q[2] == "iconSet" for q in y)}; rules sharing a priority {sum(v for v in px.values() if v > 1)} -> {sum(v for v in py.values() if v > 1)}; lost {sum((X - Y).values())} new {sum((Y - X).values())}; same order {ox == oy}')
    for n, D in (('lost', X - Y), ('new', Y - X)):
        for q in list(D)[:3]: print('    ', n, str(q)[:420])
    if X == Y and ox != oy:
        i = next(i for i, (u, v) in enumerate(zip(ox, oy)) if u != v); print('     first other order at', i, str(ox[i])[:200], '||', str(oy[i])[:200])
