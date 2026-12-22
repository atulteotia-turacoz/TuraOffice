"""Counts what went wrong in PDFs: Excel's own export, GridCraft before the fixes, GridCraft after.
usage: python -I tools/compare-pdf.py <new pdf folder under workbooks/saved> [folder for page pictures]"""
import pathlib, re, sys, warnings
warnings.simplefilter("ignore"); sys.stdout.reconfigure(encoding="utf-8")
import pymupdf
R = pathlib.Path(__file__).resolve().parent.parent
new = R / "workbooks/saved" / sys.argv[1]; pics = pathlib.Path(sys.argv[2]) if len(sys.argv) > 2 else None
def look(p):
    if not p.is_file(): return None
    d = pymupdf.open(p); t = "".join(q.get_text() for q in d)
    return {"pages": len(d), "####": len(re.findall(r"#{2,}", t)), "rupee": t.count("\u20b9"), "hindi": len(re.findall("[\u0900-\u097f]", t)), "no glyph": t.count("\ufffd")}
for n in sorted({p.stem for p in new.glob("*.pdf")} | {p.stem for p in (R / "results/expected-everyday-roundtrip").glob("*.pdf")}):
    print(n)
    for who, p in (("Excel", R / "results/baseline" / f"{n}.pdf"), ("Excel", R / "results/expected-everyday-roundtrip" / f"{n}.pdf"),
                   ("before", R / "workbooks/saved/fonts-pdf" / f"{n}.pdf"), ("before", R / "workbooks/saved/everyday-pdf" / f"{n}.pdf"), ("after", new / f"{n}.pdf")):
        r = look(p)
        if r: print(f"  {who:7}", r)
    if pics and (new / f"{n}.pdf").is_file():
        pics.mkdir(parents=True, exist_ok=True)
        pymupdf.open(new / f"{n}.pdf")[0].get_pixmap(dpi=110).save(pics / f"{n}.png")
