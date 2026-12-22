"""Shows chosen cells of a workbook resolved through styles.xml: style name, font, fill, number, flags. usage: python -I tools/style-cells.py <xlsx> <sheet> <cells,...>   or --diff <a.xlsx> <b.xlsx> <sheet>: cells whose result differs"""
import sys, re, zipfile, posixpath, xml.etree.ElementTree as ET
sys.stdout.reconfigure(encoding='utf-8'); loc = lambda t: t.rsplit('}', 1)[-1]
def load(p, sheet):
    z = zipfile.ZipFile(p); s = ET.fromstring(z.read('xl/styles.xml')); sec = {loc(c.tag): list(c) for c in s}; nf = {x.get('numFmtId'): x.get('formatCode') for x in sec.get('numFmts', [])}
    def txt(e): return ' '.join(loc(c.tag) + ('=' + ','.join(v for v in c.attrib.values()) if c.attrib else '') + (('(' + txt(c) + ')') if len(c) else '') for c in e)
    nm = {x.get('xfId'): x.get('name') for x in sec.get('cellStyles', [])}; X = []
    for x in sec['cellXfs']:
        g = lambda k: int(x.get(k) or 0); X.append({'style': nm.get(x.get('xfId') or '0', '?'), 'font': txt(sec['fonts'][g('fontId')]), 'fill': txt(sec['fills'][g('fillId')]), 'border': re.sub(r'\b(left|right|top|bottom|diagonal)\b(?![=(])', '', txt(sec['borders'][g('borderId')])).strip(), 'num': nf.get(x.get('numFmtId'), x.get('numFmtId')), 'q': x.get('quotePrefix') or '', 'apply': ' '.join(sorted(k[5:] + v for k, v in x.attrib.items() if k.startswith('apply')))})
    rel = {r.get('Id'): r.get('Target') for r in ET.fromstring(z.read('xl/_rels/workbook.xml.rels'))}; out = {}
    for w in ET.fromstring(z.read('xl/workbook.xml')).iter():
        if loc(w.tag) == 'sheet' and w.get('name') == sheet:
            t = rel[next(v for k, v in w.attrib.items() if loc(k) == 'id')]; t = t[1:] if t.startswith('/') else 'xl/' + t
            for e in ET.fromstring(z.read(t)).iter():
                if loc(e.tag) == 'c': out[e.get('r')] = X[int(e.get('s') or 0)] | {'f': ''.join('=' + (k.text or '') for k in e if loc(k.tag) == 'f')}
                if loc(e.tag) == 'col' and e.get('style'): out[f'col {e.get("min")}-{e.get("max")}'] = X[int(e.get('style'))]
                if loc(e.tag) == 'row' and e.get('customFormat'): out['row ' + e.get('r')] = X[int(e.get('s') or 0)]
    return out, txt(s.find('{*}cellStyleXfs') if s.find('{*}cellStyleXfs') is not None else []), nm
if __name__ == '__main__':
    if sys.argv[1] == '--diff':
        (a, _, na), (b, _, nb) = load(sys.argv[2], sys.argv[4]), load(sys.argv[3], sys.argv[4])
        if set(na.values()) != set(nb.values()): print('   styles gone', set(na.values()) - set(nb.values()), 'new', set(nb.values()) - set(na.values()))
        for k in sorted(set(a) | set(b)):
            x, y = a.get(k), b.get(k)
            if x != y: print('   ', k, 'only in the second: ' + str({p: q for p, q in y.items() if q}) if x is None else 'only in the first' if y is None else {q: (x.get(q), y.get(q)) for q in y if x.get(q) != y.get(q)})
    else:
        o, _, _ = load(sys.argv[1], sys.argv[2])
        for c in sys.argv[3].split(','): print(c, o.get(c))
