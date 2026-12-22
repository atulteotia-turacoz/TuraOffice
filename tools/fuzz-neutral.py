"""Copies refused files with the known faults taken out, so a second fault cannot hide behind them.
usage: python -I tools/fuzz-neutral.py <out folder name under workbooks/saved> <paths under workbooks/saved>"""
import pathlib, re, sys, zipfile
S = pathlib.Path(__file__).resolve().parent.parent / "workbooks/saved"; out = S / sys.argv[1]; out.mkdir(parents=True, exist_ok=True)
for f in out.glob("*.xlsx"): f.unlink()
for a in sys.argv[2:]:
    z = zipfile.ZipFile(S / a); o = zipfile.ZipFile(out / (a.replace("/", "__")), "w", zipfile.ZIP_DEFLATED)
    for n in z.namelist():
        d = z.read(n)
        if n.startswith("xl/charts/chart"):
            t = d.decode("utf-8")
            t = re.sub(r"<c:numCache>.*?</c:numCache>", lambda m: re.sub(r"<c:v>(?!-?[\d.]+(?:[eE][-+]?\d+)?</c:v>|#N/A</c:v>)[^<]*</c:v>", "<c:v>0</c:v>", m[0]), t, flags=re.S); d = t.encode("utf-8")
        if n.startswith("xl/tables/"):
            t = re.sub(r"<(calculatedColumnFormula|totalsRowFormula)[^>]*>[^<]*</\1>", "", d.decode("utf-8")); d = t.encode("utf-8")
        o.writestr(n, d)
    o.close()
