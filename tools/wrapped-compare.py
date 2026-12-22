"""Compares the objects look-compare.py skips: those inside an mc:AlternateContent block (form controls and the like), original against saved.
usage: python -I tools/wrapped-compare.py <original folder> <saved folder> [-v]"""
import sys, zipfile, pathlib, importlib.util, xml.etree.ElementTree as ET
from collections import Counter
sp = importlib.util.spec_from_file_location('lc', pathlib.Path(__file__).with_name('look-compare.py')); lc = importlib.util.module_from_spec(sp); sp.loader.exec_module(lc)
def blocks(p):
    out, other = [], Counter()
    with zipfile.ZipFile(p) as z:
        for sheet, part in lc.sheets(z):
            root, rr = ET.fromstring(z.read(part)), lc.rels(z, part); ids = {e.get('id'): e.get('name') for e in root.iter() if lc.loc(e.tag) == 'cNvPr'}
            for c in root:
                t = lc.loc(c.tag)
                if t == 'AlternateContent':
                    ch = next((q for q in c if lc.loc(q.tag) == 'Choice'), None)
                    names = [e.get('name') for e in c.iter() if lc.loc(e.tag) == 'cNvPr']
                    for br in c: out.append((sheet, lc.loc(br.tag) + ' ' + (br.get('Requires') or ''), names[0] if names else '', lc.show(lc.canon(br, z, part, rr, ids)) if len(br) else ''))
                elif 'Anchor' in t:
                    inner = [lc.loc(q.tag) for q in c if lc.loc(q.tag) not in ('from', 'to', 'ext', 'pos', 'clientData')]; other[inner[0] if inner else 'none'] += 1
    return out, other
if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8'); A, B = lc.files(sys.argv[1]), lc.files(sys.argv[2])
    for n, f in A.items():
        if n not in B: continue
        (a, oa), (b, ob) = blocks(f), blocks(B[n])
        if not a and not b and 'AlternateContent' not in oa and 'AlternateContent' not in ob: continue
        left = list(b); same = 0; bad = []
        for x in a:
            if x in left: left.remove(x); same += 1
            else: bad.append(x)
        print(f'{n}: {same} of {len(a)} wrapped branches the same; extra in saved {len(left)}; plain anchors {dict(oa)} -> {dict(ob)}')
        if '-v' in sys.argv:
            for x in bad[:4]:
                m = next((y for y in left if y[:3] == x[:3]), None) or next((y for y in left if y[0] == x[0]), None); print('  ', x[:3], '->', m and m[:3])
                p, q = Counter(i.strip() for i in x[3].splitlines()), Counter(i.strip() for i in (m[3] if m else '').splitlines()); print('     lost:', ' / '.join(p - q)[:700]); print('     new: ', ' / '.join(q - p)[:500])
