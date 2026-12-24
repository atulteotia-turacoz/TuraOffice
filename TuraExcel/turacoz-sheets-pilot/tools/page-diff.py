"""Compares two PDFs page by page as pictures. usage: python -I tools/page-diff.py <a.pdf> <b.pdf> [<folder for pictures of pages that differ>]"""
import sys, pathlib, pymupdf
a, b = pymupdf.open(sys.argv[1]), pymupdf.open(sys.argv[2]); out = pathlib.Path(sys.argv[3]) if len(sys.argv) > 3 else None; bad = []
for i in range(min(len(a), len(b))):
    p, q = a[i].get_pixmap(dpi=60, colorspace=pymupdf.csGRAY), b[i].get_pixmap(dpi=60, colorspace=pymupdf.csGRAY)
    if (p.width, p.height) != (q.width, q.height): bad.append((i + 1, 'size')); continue
    n = sum(abs(x - y) > 24 for x, y in zip(p.samples, q.samples)); share = 100 * n / len(p.samples)
    if share > 0.02: bad.append((i + 1, f'{share:.2f}%'))
    if share > 0.02 and out:
        out.mkdir(parents=True, exist_ok=True); r, s = a[i].rect, b[i].rect; d = pymupdf.open(); g = d.new_page(width=r.width + s.width, height=max(r.height, s.height))
        g.show_pdf_page(pymupdf.Rect(0, 0, r.width, r.height), a, i); g.show_pdf_page(pymupdf.Rect(r.width, 0, r.width + s.width, s.height), b, i); g.get_pixmap(dpi=80).save(out / f'{pathlib.Path(sys.argv[2]).stem}-p{i + 1}.png')
print(pathlib.Path(sys.argv[1]).stem, f'pages {len(a)} / {len(b)}', 'the same' if not bad and len(a) == len(b) else f'differ on {bad[:12]}')
