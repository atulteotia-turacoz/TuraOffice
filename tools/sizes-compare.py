"""Compares everything a sheet stores about column widths and row heights, original against saved, straight from the files.
usage: python -I tools/sizes-compare.py <original folder> <saved folder> [-v]"""
import sys, re, zipfile, pathlib
from collections import Counter
att = lambda s: dict(re.findall(r'([\w:]+)="([^"]*)"', s))
T = {'1': '1', 'true': '1', '0': '0', 'false': '0'}
def names(z):
    rel = {att(r).get('Id'): att(r).get('Target') for r in re.findall(r'<Relationship [^>]*>', z.read('xl/_rels/workbook.xml.rels').decode())}
    for s in re.findall(r'<(?:\w+:)?sheet [^>]*>', z.read('xl/workbook.xml').decode()):
        a = att(s); t = rel.get(a.get('r:id') or next((v for k, v in a.items() if k.endswith(':id')), ''), ''); t = t[1:] if t.startswith('/') else 'xl/' + t
        if 'worksheets/' in t: yield a['name'], t
def num(v): return round(float(v), 9)
def sheet(x):
    fmt = att((re.findall(r'<(?:\w+:)?sheetFormatPr[^>]*>', x) or [''])[0]); cols, rows = {}, {}
    for c in re.findall(r'<(?:\w+:)?col [^>]*>', x):
        a = att(c); v = {k: (num(a[k]) if k == 'width' else T.get(a[k], a[k])) for k in ('width', 'customWidth', 'hidden', 'bestFit', 'outlineLevel', 'collapsed') if k in a and a[k] not in ('0', 'false')}
        for i in range(int(a['min']), int(a['max']) + 1): cols[i] = v
    for r in re.findall(r'<(?:\w+:)?row [^>]*>', x):
        a = att(r)
        if 'r' in a: rows[int(a['r'])] = {k: (num(v) if k == 'ht' else T.get(v, v)) for k, v in a.items() if k in ('ht', 'customHeight', 'hidden', 'outlineLevel', 'collapsed', 'thickTop', 'thickBot') or k.endswith('dyDescent') if v not in ('0', 'false')}
    return fmt, cols, rows
def load(p):
    with zipfile.ZipFile(p) as z: return {n: sheet(z.read(t).decode('utf-8', 'replace')) for n, t in names(z)}
if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8'); A, B = (pathlib.Path(p) for p in sys.argv[1:3]); tot = Counter()
    for f in sorted(A.glob('*.xls[xm]')):
        if not (B / f.name).exists(): continue
        a, b = load(f), load(B / f.name); c, ex = Counter(), {}
        for n in a:
            if n not in b: c['sheet gone'] += 1; continue
            (fa, ca, ra), (fb, cb, rb) = a[n], b[n]
            for k in sorted(set(fa) | set(fb)):
                if fa.get(k) != fb.get(k): q = f'format {k}'; c[q] += 1; ex.setdefault(q, (n, fa.get(k), fb.get(k)))
            for what, x, y in (('col', ca, cb), ('row', ra, rb)):
                for i in sorted(set(x) | set(y)):
                    if i not in y: c[what + ' entry gone'] += 1; ex.setdefault(what + ' entry gone', (n, i, x[i])); continue
                    if i not in x: c[what + ' entry new'] += 1; ex.setdefault(what + ' entry new', (n, i, y[i])); continue
                    for k in set(x[i]) | set(y[i]):
                        if x[i].get(k) != y[i].get(k): q = f'{what} {k}'; c[q] += 1; ex.setdefault(q, (n, i, x[i].get(k), y[i].get(k)))
        tot.update(c); tot['files'] += 1; tot['files the same'] += not c
        print(f.name, dict(c) or 'the same')
        if '-v' in sys.argv:
            for k, v in ex.items(): print('    ', k, v)
    print('total', dict(tot))
