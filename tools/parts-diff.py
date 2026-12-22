"""Compares the saved files of two builds part by part: which parts inside the xlsx files differ. Dates in docProps are ignored.
usage: python -I tools/parts-diff.py <saved folder> <old prefix> <new prefix>"""
import sys, zipfile, pathlib, re
from collections import Counter
root, old, new = pathlib.Path(sys.argv[1]), sys.argv[2], sys.argv[3]
def parts(p):
    with zipfile.ZipFile(p) as z: return {n: re.sub(rb'<dcterms:\w+[^>]*>[^<]*<', b'<', z.read(n)) if n.startswith('docProps') else z.read(n) for n in z.namelist()}
same = diff = missing = 0; kinds = Counter()
for d in sorted(root.glob(new + '*')):
    o = root / (old + d.name[len(new):])
    for f in sorted(d.glob('*.xlsx')):
        g = o / f.name
        if not g.is_file(): missing += 1; print('no earlier file:', d.name, f.name); continue
        a, b = parts(g), parts(f); c = sorted(n for n in a.keys() | b.keys() if a.get(n) != b.get(n))
        if not c: same += 1; continue
        diff += 1; kinds.update(re.sub(r'\d+', '#', n) for n in c); print(f'{d.name}/{f.name}:', ', '.join(c[:12]) + (f' and {len(c) - 12} more' if len(c) > 12 else ''))
print(f'{same} files identical, {diff} differ, {missing} without an earlier file', dict(kinds))
