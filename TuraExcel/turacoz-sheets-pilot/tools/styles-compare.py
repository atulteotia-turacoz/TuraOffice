"""Every format of every stored cell, resolved from styles.xml, plus named styles, conditional formats (dxfs), table styles, palettes and text formats inside cells: original against saved.
usage: python -I tools/styles-compare.py <original folder> <saved folder> [-v]"""
import sys, re, zipfile, pathlib, posixpath, xml.etree.ElementTree as ET
from collections import Counter
sys.stdout.reconfigure(encoding='utf-8'); loc = lambda t: t.rsplit('}', 1)[-1]
TF = {'true': '1', 'false': '0'}
def flat(e, path=''):
    """leaf values of an element as a set of 'path attr=value'"""
    out = set()
    for c in e:
        p = path + '/' + loc(c.tag); at = {loc(k): TF.get(v, v) for k, v in c.attrib.items()}
        for k, v in at.items():
            try: v = str(round(float(v), 9)) if k not in ('rgb', 'val', 'name') or re.fullmatch(r'-?\d+(\.\d+)?', v) else v
            except ValueError: pass
            out.add(f'{p} {k}={v}')
        if not at and not len(c): out.add(p)
        out |= flat(c, p)
    return out
def load(p):
    z = zipfile.ZipFile(p); s = ET.fromstring(z.read('xl/styles.xml')); sec = {loc(c.tag): c for c in s}
    kids = lambda n: list(sec[n]) if n in sec else []
    fonts, fills, borders = ([flat(x, n) for x in kids(k)] for k, n in (('fonts', 'font'), ('fills', 'fill'), ('borders', 'border'))); nf = {x.get('numFmtId'): x.get('formatCode') for x in kids('numFmts')}
    def xf(x):
        g = lambda k: int(x.get(k) or 0); out = set(fonts[g('fontId')]) if fonts else set()
        if g('fillId') < len(fills): out |= fills[g('fillId')]
        if g('borderId') < len(borders): out |= {q for q in borders[g('borderId')] if 'style=none' not in q}
        i = x.get('numFmtId') or '0'; out.add('number ' + nf.get(i, i)); out |= flat(x, 'xf')
        for k in ('quotePrefix', 'pivotButton'):
            if TF.get(x.get(k), x.get(k)) == '1': out.add(k)
        return out
    base = [xf(x) for x in kids('cellStyleXfs')]; nm = {x.get('xfId'): x.get('name') for x in kids('cellStyles')}
    xfs = [xf(x) | {'style ' + str(nm.get(x.get('xfId') or '0'))} for x in kids('cellXfs')]
    rel = {r.get('Id'): r.get('Target') for r in ET.fromstring(z.read('xl/_rels/workbook.xml.rels'))}; cells, names = {}, []
    for w in ET.fromstring(z.read('xl/workbook.xml')).iter():
        if loc(w.tag) != 'sheet': continue
        t = rel[next(v for k, v in w.attrib.items() if loc(k) == 'id')]; t = t[1:] if t.startswith('/') else posixpath.normpath('xl/' + t)
        if 'worksheets/' not in t: continue
        x = z.read(t).decode('utf-8', 'replace')
        for c in re.findall(r'<(?:\w+:)?c ([^>]*)>', x):
            r = re.search(r'\br="([A-Z]+\d+)"', c); q = re.search(r'\bs="(\d+)"', c)
            if r: cells[w.get('name'), r.group(1)] = int(q.group(1)) if q else 0
    rich = Counter()
    if 'xl/sharedStrings.xml' in z.namelist():
        for si in ET.fromstring(z.read('xl/sharedStrings.xml')):
            for r in si:
                if loc(r.tag) == 'r':
                    for pr in r:
                        if loc(pr.tag) == 'rPr': rich[' ; '.join(sorted(flat(pr, 'text')))] += 1
    misc = {'dxfs': Counter(' ; '.join(sorted(flat(x, 'dxf'))) for x in kids('dxfs')), 'named styles': Counter(nm.get(x.get('xfId') or '0', '') + ': ' + ' ; '.join(sorted(base[int(x.get('xfId') or 0)])) for x in kids('cellStyles')),
            'table styles': Counter(x.get('name') + ' ' + ' '.join(sorted(q.get('type') for q in x)) for x in kids('tableStyles')), 'palette': Counter(flat(sec['colors'], 'colors')) if 'colors' in sec else Counter(), 'text in cells': rich,
            'other': Counter(flat(sec['extLst'], 'ext')) if 'extLst' in sec else Counter()}
    return xfs, cells, misc
A, B = (pathlib.Path(p) for p in sys.argv[1:3]); same = n = 0; total = Counter()
for f in sorted(A.glob('*.xls[xm]')):
    if not (B / f.name).exists(): continue
    (xa, ca, ma), (xb, cb, mb) = load(f), load(B / f.name); n += 1; lost, new, ex, cache = Counter(), Counter(), {}, {}
    for k, i in ca.items():
        j = cb.get(k)
        if j is None: lost['cell entry without content gone'] += 1; continue
        if (i, j) not in cache: cache[i, j] = (xa[i] - xb[j], xb[j] - xa[i])
        for q in cache[i, j][0]: lost[q] += 1; ex.setdefault(q, k)
        for q in cache[i, j][1]: new[q] += 1; ex.setdefault(q, k)
    out = {k: (sum((ma[k] - mb[k]).values()), sum((mb[k] - ma[k]).values()), sum(ma[k].values())) for k in ma if ma[k] != mb[k]}
    ok = not new and not out and not [q for q in lost if not q.startswith('cell entry')]; same += ok
    print(f.name, 'the same' if ok else f'cells: lost {sum(v for q, v in lost.items() if not q.startswith("cell"))}, new {sum(new.values())}; other (lost, new, all): {out}', f'({lost["cell entry without content gone"]} empty cell entries left out)' if lost['cell entry without content gone'] else '')
    if '-v' in sys.argv:
        for t, c in (('lost', lost), ('new', new)):
            for q, v in c.most_common(7): print(f'      {t} {v} x {q[:110]}  {ex.get(q, "")}')
        for k in out:
            for t, c in (('lost', ma[k] - mb[k]), ('new', mb[k] - ma[k])):
                for q in list(c)[:2]: print(f'      {k} {t}: {q[:260]}')
print(f'{same} of {n} the same')
