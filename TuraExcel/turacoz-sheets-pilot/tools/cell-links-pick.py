"""Picks up to 3 sample cells per kind of lost link (named style, theme font, apostrophe) for cell-links.ps1. usage: python -I tools/cell-links-pick.py <out> <original folder> <saved folder> [...]"""
import sys, pathlib
from collections import defaultdict
src = (pathlib.Path(__file__).parent / 'styles-compare.py').read_text(encoding='utf-8').split('A, B = (pathlib')[0]; ns = {}; exec(compile(src, 'sc', 'exec'), ns); load = ns['load']
lines = []; a = sys.argv[2:]
for o, s in zip(a[::2], a[1::2]):
    for f in sorted(pathlib.Path(o).glob('*.xlsx')):
        g = pathlib.Path(s) / f.name
        if not g.exists(): continue
        (xa, ca, _), (xb, cb, _) = load(f), load(g); pick, n = defaultdict(list), defaultdict(int)
        for k, i in ca.items():
            if k not in cb: continue
            for q in xa[i] - xb[cb[k]]:
                if q.startswith(('style ', 'font/scheme', 'quotePrefix', 'pivotButton')):
                    n[q] += 1
                    if len(pick[q]) < 3: pick[q].append(k)
        for q in pick: lines.append('\t'.join([str(f), str(g), q, str(n[q])] + [f'{c[0]}\x1f{c[1]}' for c in pick[q]]))
pathlib.Path(sys.argv[1]).write_text('\n'.join(lines), encoding='utf-8-sig'); print(len(lines), 'kinds to check')
