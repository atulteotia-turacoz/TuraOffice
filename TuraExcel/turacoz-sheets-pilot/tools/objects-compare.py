"""Compares two folders written by objects-dump.ps1. A sheet's objects are compared as blocks, whatever their stacking order. usage: python -I tools/objects-compare.py <expected> <actual> [only]"""
import collections, pathlib, sys
def blocks(p):
    out, sheet, cur = collections.Counter(), "", []
    def end():
        if cur: out[(sheet, "\n".join(cur))] += 1; cur.clear()
    for l in p.read_text(encoding="utf-8").splitlines():
        if l.startswith("# "): end(); sheet = l[2:]; out[("sheets", l)] += 1
        elif l.startswith(" ") and cur: cur.append(l)
        else: end(); cur.append(l)
    end(); return out
E, A, only = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]), sys.argv[3] if len(sys.argv) > 3 else ""
for e in sorted(E.glob("*.txt")):
    if only not in e.name: continue
    a = A / e.name
    if not a.is_file(): print(f"{e.stem}: NO RESULT"); continue
    x, y = blocks(e), blocks(a); m, n = x - y, y - x
    print(f"{e.stem}: " + (f"objects identical ({sum(x.values())} blocks)" if not m and not n else "objects differ"))
    for t, c in (("only in Excel's own result", m), ("only in GridCraft's file", n)):
        for (s, b), k in c.items(): print(f"  {t}, sheet {s}:\n    " + b.replace("\n", "\n    ")[:900])
