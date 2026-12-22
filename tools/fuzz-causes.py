"""Sorts files Excel refused into known and unknown causes. usage: python -I tools/fuzz-causes.py <list of paths under workbooks/saved>"""
import pathlib, re, sys, zipfile
sys.stdout.reconfigure(encoding="utf-8"); S = pathlib.Path(__file__).resolve().parent.parent / "workbooks/saved"
for a in sys.argv[1:]:
    z = zipfile.ZipFile(S / a); t = {n: z.read(n).decode("utf-8", "replace") for n in z.namelist() if n.endswith((".xml", ".rels"))}; why = []
    tabs = {}
    for n, x in t.items():
        if n.startswith("xl/tables/"): tabs[re.search(r'displayName="([^"]*)"', x)[1]] = (set(re.findall(r'<tableColumn [^>]*?name="([^"]*)"', x)), x)
    for k, (cols, x) in tabs.items():
        for f in re.findall(r"<(?:calculatedColumn|totalsRow)Formula[^>]*>([^<]*)<", x):
            for tn, c in re.findall(r"([A-Za-z_][\w.]*)\[\[#This Row\],\[([^\]]*)\]\]", f):
                if tn not in tabs: why.append(f"stored formula names missing table {tn}")
                elif c not in tabs[tn][0]: why.append(f"stored formula names missing column {c}")
            if "#REF!" in f: why.append("stored formula has #REF!")
    for n, x in t.items():
        if n.startswith("xl/charts/chart"):
            for c in re.findall(r"<c:numCache>.*?</c:numCache>", x, re.S):
                b = [v for v in re.findall(r"<c:v>([^<]*)</c:v>", c) if not re.fullmatch(r"-?[\d.]+(?:[eE][-+]?\d+)?|#N/A", v)]
                if b: why.append(f"chart number store holds {b[0]}")
    print(a, "|", "; ".join(sorted(set(why))) or "UNKNOWN CAUSE")
