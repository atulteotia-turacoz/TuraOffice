"""Lists every link stored on a drawing object (shape, picture, group, chart frame, text in a shape), straight from the files.
usage: python -I tools/links-list.py <folder or file> [<folder to compare with>]
One folder: prints the links. Two: the first holds the expected files, the second the saved ones (same names); prints what differs."""
import sys, zipfile, posixpath, pathlib, re, xml.etree.ElementTree as ET
from collections import Counter

R = '{http://schemas.openxmlformats.org/officeDocument/2006/relationships}'
local = lambda e: e.tag.rsplit('}', 1)[-1]

def rels(z, part):
    d, b = posixpath.split(part)
    n = f'{d}/_rels/{b}.rels'
    if n not in z.namelist(): return {}
    return {r.get('Id'): r for r in ET.fromstring(z.read(n))}

def sheets(z):
    """drawing part -> sheet name"""
    wr, out = rels(z, 'xl/workbook.xml'), {}
    for s in ET.fromstring(z.read('xl/workbook.xml')).iter():
        if local(s) != 'sheet' or s.get(R + 'id') not in wr: continue
        p = posixpath.normpath(posixpath.join('xl', wr[s.get(R + 'id')].get('Target'))) if not wr[s.get(R + 'id')].get('Target').startswith('/') else wr[s.get(R + 'id')].get('Target')[1:]
        for r in rels(z, p).values():
            if r.get('Type').endswith('/drawing'):
                t = r.get('Target'); out[t[1:] if t.startswith('/') else posixpath.normpath(posixpath.join(posixpath.dirname(p), t))] = s.get('name')
    return out

def links(path):
    out = []
    with zipfile.ZipFile(path) as z:
        for part, sheet in sheets(z).items():
            rr = rels(z, part)
            def walk(e, name):
                for c in e:
                    if local(c) == 'cNvPr': name = c.get('name')
                for c in e:
                    if local(c) in ('nvSpPr', 'nvPicPr', 'nvGrpSpPr', 'nvCxnSpPr', 'nvGraphicFramePr'):
                        for q in c:
                            if local(q) == 'cNvPr': name = q.get('name')
                for c in e:
                    if local(c) in ('hlinkClick', 'hlinkHover', 'hlinkMouseOver'):
                        rid = c.get(R + 'id'); t = rr.get(rid)
                        where = 'text' if local(e) == 'rPr' else 'object'
                        out.append((sheet, name, local(c), where, t.get('Target') if t is not None else ('' if not rid else 'MISSING RELATION ' + rid),
                                    (t.get('TargetMode') or 'Internal') if t is not None else '', c.get('tooltip') or '', c.get('action') or ''))
                    walk(c, name)
            walk(ET.fromstring(z.read(part)), None)
    return out

def files(p):
    p = pathlib.Path(p)
    return {p.name: p} if p.is_file() else {f.name: f for f in sorted(p.glob('*.xls[xm]')) if not f.name.startswith('~')}

if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8')
    a = files(sys.argv[1]); b = files(sys.argv[2]) if len(sys.argv) > 2 else None
    bad = 0
    for n, f in a.items():
        l = links(f)
        if b is None:
            if l: print(f'{n}: {len(l)}'); [print('   ', *x, sep=' | ') for x in l]
            continue
        if n not in b:
            if l: print(f'{n}: NOT SAVED'); bad += 1
            continue
        m = links(b[n]); x, y = Counter(l), Counter(m)
        if l or m: print(f'{n}: expected {len(l)}, saved {len(m)}' + ('' if x == y else '  DIFFERENT'))
        for t, c in (x - y).items(): bad += 1; print('    missing', c, *t, sep=' | ')
        for t, c in (y - x).items(): bad += 1; print('    extra  ', c, *t, sep=' | ')
    if b is not None: print('differences:', bad)
