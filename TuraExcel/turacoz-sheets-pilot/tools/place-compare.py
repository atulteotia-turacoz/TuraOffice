"""Compares the place (anchor cells and offsets) of every drawing object, charts and groups too. usage: python -I tools/place-compare.py <expected folder> <saved folder> [-v]"""
import sys, zipfile, pathlib, importlib.util, xml.etree.ElementTree as ET
s = importlib.util.spec_from_file_location('lc', pathlib.Path(__file__).with_name('look-compare.py')); lc = importlib.util.module_from_spec(s); s.loader.exec_module(lc)
def places(p):
    out = []
    with zipfile.ZipFile(p) as z:
        for sheet, part in lc.sheets(z):
            for an in ET.fromstring(z.read(part)):
                if 'Anchor' not in an.tag: continue
                cn = next((e for e in an.iter() if lc.loc(e.tag) == 'cNvPr'), None); kind = next((lc.KIND[lc.loc(c.tag)] for c in an.iter() if lc.loc(c.tag) in lc.KIND), '?')
                out.append((sheet, kind, cn.get('name') if cn is not None else '', [lc.loc(an.tag)] + [tuple(int(v.text) for v in q) if lc.loc(q.tag) != 'ext' else (int(q.get('cx')), int(q.get('cy'))) for q in an if lc.loc(q.tag) in ('from', 'to', 'ext')]))
    return out
if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8'); A, B = lc.files(sys.argv[1]), lc.files(sys.argv[2]); n = ok = 0
    for f in A:
        if f not in B: continue
        a, b = places(A[f]), places(B[f]); left = list(b); bad = []
        for o in a:
            m = next((x for x in left if x[0] == o[0] and x[1] == o[1] and x[3] == o[3]), None); n += 1
            if m: left.remove(m); ok += 1
            else: bad.append(o)
        if bad:
            print(f, f'{len(a) - len(bad)} of {len(a)} in place')
            for o in bad[:30 if '-v' in sys.argv else 3]:
                m = min((x for x in left if x[0] == o[0] and x[1] == o[1]), key=lambda x: sum(abs(p - q) for p, q in zip(o[3][1], x[3][1])), default=None); print('   ', o[1], o[2], o[3], '->', m and m[3])
    print(f'total: {ok} of {n} in place')
