"""Original and saved page one above the other, cut to the part that differs. usage: python -I tools/page-pair.py <a.pdf> <b.pdf> <page> <out.png>"""
import sys, pymupdf
a, b, n, o = sys.argv[1], sys.argv[2], int(sys.argv[3]) - 1, sys.argv[4]; D = 110
p, q = (pymupdf.open(f)[n].get_pixmap(dpi=D, colorspace=pymupdf.csRGB) for f in (a, b)); w, h, s = p.width, p.height, p.stride
P, Q = p.samples, q.samples; rows = [y for y in range(h) if P[y*s:(y+1)*s] != Q[y*s:(y+1)*s]]; xs = set()
for y in rows: xs |= {i // 3 for i in range(s) if abs(P[y*s+i] - Q[y*s+i]) > 24}
xs = xs or {0, w - 1}; r = pymupdf.IRect(max(0, min(xs) - 25), max(0, rows[0] - 25), min(w, max(xs) + 25), min(h, rows[-1] + 25)); print('differs in x', min(xs), max(xs), 'y', rows[0], rows[-1], 'of', w, h)
d = pymupdf.open(); g = d.new_page(width=r.width, height=2 * r.height + 12)
for k, x in enumerate((p, q)):
    t = pymupdf.Pixmap(pymupdf.csRGB, r, False); t.copy(x, r); g.insert_image(pymupdf.Rect(0, k * (r.height + 12), r.width, k * (r.height + 12) + r.height), pixmap=t)
g.get_pixmap().save(o)
