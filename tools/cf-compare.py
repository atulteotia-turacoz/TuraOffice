"""Conditional formats, rule by rule: what the format of each rule says in the original and in the saved file. An empty side (<left/>) in a conditional format takes the cell's own line away in Excel; a side that is not named leaves it.
usage: python -I tools/cf-compare.py <original folder> <saved folder> [-v]"""
import sys, pathlib, re
from collections import Counter
src = (pathlib.Path(__file__).parent / 'styles-compare.py').read_text(encoding='utf-8').split('A, B = (pathlib')[0]; ns = {}; exec(compile(src, 'sc', 'exec'), ns)
import zipfile, xml.etree.ElementTree as ET; loc, flat = ns['loc'], ns['flat']; sides = {'left', 'right', 'top', 'bottom'}
def look(d):
    o = {re.sub(r'tint=(-?[\d.]+)', lambda m: f'tint={float(m[1]):.2f}', q) for q in flat(d, '')}; o = {q for q in o if not q.startswith('/border')}
    for b in d:
        if loc(b.tag) == 'border':
            for e in b:
                if loc(e.tag) in sides: o.add(f'line {loc(e.tag)} {e.get("style") or "TAKEN AWAY"}')
    return o
def load(p):
    z = zipfile.ZipFile(p); dx = [x for s in ET.fromstring(z.read('xl/styles.xml')) if loc(s.tag) == 'dxfs' for x in s]; wb = ET.fromstring(z.read('xl/workbook.xml')); rel = {r.get('Id'): r.get('Target') for r in ET.fromstring(z.read('xl/_rels/workbook.xml.rels'))}; out = {}
    for w in wb.iter():
        if loc(w.tag) != 'sheet': continue
        t = rel[next(v for k, v in w.attrib.items() if loc(k) == 'id')]; t = t[1:] if t.startswith('/') else 'xl/' + t
        if 'worksheets/' not in t: continue
        rules = [(int(r.get('priority') or 0), c.get('sqref'), r) for c in ET.fromstring(z.read(t)) if loc(c.tag) == 'conditionalFormatting' for r in c if loc(r.tag) == 'cfRule']
        out[w.get('name')] = [(q, r.get('type'), look(dx[int(r.get('dxfId'))]) if r.get('dxfId') else set()) for _, q, r in sorted(rules, key=lambda x: x[0])]
    return out
A, B = map(pathlib.Path, sys.argv[1:3]); T = Counter()
for f in sorted(A.glob('*.xlsx')):
    if not (B / f.name).exists(): continue
    a, b = load(f), load(B / f.name); c, ex, n = Counter(), {}, 0
    for s in a:
        x, y = a[s], b.get(s, [])
        if len(x) != len(y): c[f'number of rules differs on {s}: {len(x)} -> {len(y)}'] += 1; continue
        for (q, t, u), (q2, t2, v) in zip(x, y):
            n += 1
            for w, d in (('lost', u - v), ('new', v - u)):
                for k in d: c[w + ' ' + k] += 1; ex.setdefault(w + ' ' + k, f'{s}!{q[:30]}')
    T['files'] += bool(n); T['files where lines are taken away'] += any('TAKEN' in k and k.startswith('new') for k in c)
    if c: print(f.name, n, 'rules;', '; '.join(f'{k} x{v} ({ex.get(k, "")})' for k, v in c.most_common(9 if '-v' in sys.argv else 5)))
print(dict(T))
