"""Stacking order, names and descriptions of every drawing object (charts and groups too). usage: python -I tools/order-compare.py <expected> <saved> [-v]
Objects are recognised by kind and upper left corner, so use it on files saved without moving anything."""
import sys, zipfile, pathlib, importlib.util, xml.etree.ElementTree as ET
from collections import Counter
s = importlib.util.spec_from_file_location('lc', pathlib.Path(__file__).with_name('look-compare.py')); lc = importlib.util.module_from_spec(s); s.loader.exec_module(lc)
def listed(p):
    out = {}
    with zipfile.ZipFile(p) as z:
        for sheet, part in lc.sheets(z):
            for an in ET.fromstring(z.read(part)):
                if 'Anchor' not in an.tag: continue
                cn = next((e for e in an.iter() if lc.loc(e.tag) == 'cNvPr'), None); kind = next((lc.KIND[lc.loc(c.tag)] for c in an.iter() if lc.loc(c.tag) in lc.KIND), '?')
                fr = next((tuple(int(v.text) for v in q) for q in an if lc.loc(q.tag) == 'from'), ()); cn = {} if cn is None else dict(cn.attrib)
                cd = next((c for c in an if lc.loc(c.tag) == 'clientData'), None); cn['editAs'] = an.get('editAs') or ''; cn['flags'] = '' if cd is None else ' '.join(f'{k}={v}' for k, v in sorted(cd.attrib.items()) if v not in ('1', 'true'))
                out.setdefault(sheet, []).append(((kind, fr), {k: cn.get(k, '') for k in ('name', 'descr', 'title', 'hidden', 'editAs', 'flags')}))
    return out
sys.stdout.reconfigure(encoding='utf-8'); A, B = lc.files(sys.argv[1]), lc.files(sys.argv[2]); v = '-v' in sys.argv; T = Counter()
for f in A:
    if f not in B: continue
    a, b = listed(A[f]), listed(B[f])
    for sh in a:
        x, y = a[sh], list(b.get(sh, [])); T['sheets'] += 1; kx, ky = [k for k, _ in x], [k for k, _ in y]; common = [k for k in kx if k in ky]
        if common != [k for k in ky if k in kx]: T['sheets in another order'] += 1; print(f'{f} | {sh}: order changed: ' + (', '.join(f'{k[0]} {d["name"]}' for k, d in x)[:300] + '\n     -> ' + ', '.join(f'{k[0]} {d["name"]}' for k, d in y)[:300] if v else ''))
        for k, d in x:
            T['objects'] += 1; m = next((q for q in y if q[0] == k), None)
            if not m: T['not found'] += 1; print(f'{f} | {sh}: not found {k} {d["name"]}'); continue
            y.remove(m); e = m[1]
            for q in d:
                if d[q] != e[q]: T[f'{k[0]} {q} changed'] += 1; (v and print(f'{f} | {sh}: {k[0]} {q} "{d[q][:60]}" -> "{e[q][:60]}"'))
print(dict(T))
