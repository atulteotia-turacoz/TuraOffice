"""Compares the theme of a workbook, original against saved: every element and attribute. usage: python -I tools/theme-compare.py <original folder> <saved folder> [-v]"""
import sys, zipfile, pathlib, posixpath, hashlib, xml.etree.ElementTree as ET
from collections import Counter
sys.stdout.reconfigure(encoding='utf-8'); loc = lambda t: t.rsplit('}', 1)[-1]
def theme(p):
    with zipfile.ZipFile(p) as z:
        n = next((n for n in z.namelist() if n.startswith('xl/theme/theme') and n.endswith('.xml')), None)
        if not n: return None
        rel = f'xl/theme/_rels/{posixpath.basename(n)}.rels'; out = Counter(); raw = z.read(n)
        def walk(e, path):
            path = path + '/' + loc(e.tag); out[path + ' ' + ' '.join(f'{loc(k)}={v}' for k, v in sorted(e.attrib.items())) + ' ' + (e.text or '').strip()] += 1
            for c in e: walk(c, path)
        walk(ET.fromstring(raw), '')
        if rel in z.namelist():
            for r in ET.fromstring(z.read(rel)):
                t = r.get('Target'); q = t[1:] if t.startswith('/') else posixpath.normpath(posixpath.join('xl/theme', t)); out['picture ' + r.get('Id') + ' ' + (hashlib.sha1(z.read(q)).hexdigest()[:8] if q in z.namelist() else 'MISSING')] += 1
        return out, raw
A, B = (pathlib.Path(p) for p in sys.argv[1:3]); same = n = 0
for f in sorted(A.glob('*.xls[xm]')):
    if not (B / f.name).exists(): continue
    a, b = theme(f), theme(B / f.name); n += 1
    if a is None or b is None: print(f.name, 'theme:', 'none' if a is None else 'yes', '->', 'none' if b is None else 'yes'); same += a is b; continue
    lost, new = a[0] - b[0], b[0] - a[0]; same += not lost and not new
    print(f.name, 'the same' + (' byte for byte' if a[1] == b[1] else '') if not lost and not new else f'lost {sum(lost.values())}, new {sum(new.values())}')
    if '-v' in sys.argv:
        for w, c in (('lost', lost), ('new', new)):
            g = Counter('/'.join(k.split(' ')[0].split('/')[2:5]) for k in c.elements()); print('    ', w, dict(g)); [print('        ', k[:170]) for k in list(c)[:4]]
print(f'{same} of {n} themes the same')
