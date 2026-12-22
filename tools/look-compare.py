"""Compares the look of every drawing object outside charts, straight from the files: name, description, form, fill, line, effects, style, text formats, crop, flags.
usage: python -I tools/look-compare.py <expected folder or file> <saved folder or file> [-v]
Object numbers and creation ids are ignored; pictures are compared by content; small differences in size and place (2 px) are ignored."""
import sys, zipfile, posixpath, pathlib, hashlib, re, xml.etree.ElementTree as ET
from collections import Counter, defaultdict
R = '{http://schemas.openxmlformats.org/officeDocument/2006/relationships}'
loc = lambda t: t.rsplit('}', 1)[-1]
KIND = {'sp': 'shape', 'pic': 'picture', 'cxnSp': 'line', 'grpSp': 'group', 'graphicFrame': 'chart'}

def rels(z, part):
    d, b = posixpath.split(part); n = f'{d}/_rels/{b}.rels'
    return {r.get('Id'): r for r in ET.fromstring(z.read(n))} if n in z.namelist() else {}
def full(part, t): return t[1:] if t.startswith('/') else posixpath.normpath(posixpath.join(posixpath.dirname(part), t))
def sheets(z):
    wr = rels(z, 'xl/workbook.xml')
    for s in ET.fromstring(z.read('xl/workbook.xml')).iter():
        if loc(s.tag) == 'sheet' and s.get(R + 'id') in wr:
            p = full('xl/workbook.xml', wr[s.get(R + 'id')].get('Target'))
            for r in rels(z, p).values():
                if r.get('Type').endswith('/drawing'): yield s.get('name'), full(p, r.get('Target'))

def canon(e, z, part, rr, ids):
    """the element as a nested tuple; relations by what they lead to, object numbers by the name of the object"""
    t = loc(e.tag); a = {}
    if t in ('creationId',): return None
    for k, v in e.attrib.items():
        n = loc(k)
        if k.startswith(R):
            r = rr.get(v); g = r.get('Target') if r is not None else '?'
            if r is not None and r.get('TargetMode') != 'External' and not g.startswith('#'):
                p = full(part, g); g = hashlib.sha1(z.read(p)).hexdigest()[:10] if p in z.namelist() else 'MISSING ' + p
            v = g
        elif t == 'cNvPr' and n == 'id': continue
        elif t in ('stCxn', 'endCxn') and n == 'id': v = ids.get(v, '?' + v)
        a[n] = v
    if t in ('off', 'ext', 'chOff', 'chExt') and a.keys() & {'x', 'cx'}: return None     # place and size are compared through the anchor
    kids = [c for c in (canon(c, z, part, rr, ids) for c in e) if c]
    if t in ('extLst', 'ext') and not kids: return None
    if t == 'ext' and len(a) == 1 and 'uri' in a and not kids: return None
    txt = (e.text or '') if t in ('t', 'f') else ''
    return (t, tuple(sorted(a.items())), txt, tuple(kids))

def show(c, d=0):
    t, a, x, k = c
    return ' ' * d + t + ''.join(f' {n}={v}' for n, v in a) + (f' "{x}"' if x else '') + '\n' + ''.join(show(q, d + 1) for q in k)

def objects(path):
    """[(sheet, name, kind, {section: text}, place)]"""
    out = []
    with zipfile.ZipFile(path) as z:
        for sheet, part in sheets(z):
            root, rr = ET.fromstring(z.read(part)), rels(z, part)
            ids = {e.get('id'): e.get('name') for e in root.iter() if loc(e.tag) == 'cNvPr'}
            for an in root:
                if 'Anchor' not in an.tag: continue
                ob = next((c for c in an if loc(c.tag) in KIND), None)
                if ob is None or loc(ob.tag) == 'graphicFrame': continue
                cn = next(e for e in ob.iter() if loc(e.tag) == 'cNvPr'); sec = {}
                place = tuple((loc(q.tag), tuple(int(v.text) for v in q)) for q in an if loc(q.tag) in ('from', 'to'))
                sec['anchor'] = loc(an.tag) + ' ' + (an.get('editAs') or '')
                sec['object'] = ' '.join(f'{k}={v}' for k, v in sorted(ob.attrib.items()) if v and k != 'fLocksText' and (k, v) != ('fPublished', '0'))
                cd = next((c for c in an if loc(c.tag) == 'clientData'), None)
                sec['flags'] = '' if cd is None else ' '.join(f'{k}={v}' for k, v in sorted(cd.attrib.items()) if v not in ('1', 'true'))
                for c in ob:
                    if loc(c.tag) == 'grpSp': continue
                    if loc(c.tag).startswith('nv'):
                        for q in c:
                            k = canon(q, z, part, rr, ids); sec[loc(q.tag)] = show(k) if k and (k[1] or k[3]) else ''
                    else:
                        k = canon(c, z, part, rr, ids); sec[loc(c.tag)] = show(k) if k else ''
                out.append((sheet, cn.get('name'), KIND[loc(ob.tag)], sec, place))
    return out

def files(p):
    p = pathlib.Path(p); return {p.name: p} if p.is_file() else {f.name: f for f in sorted(p.glob('*.xls[xm]')) if not f.name.startswith('~')}

if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8'); v = '-v' in sys.argv; A, B = files(sys.argv[1]), files(sys.argv[2]); total = Counter()
    for n, f in A.items():
        if n not in B: continue
        a, b = objects(f), objects(B[n])
        if not a and not b: continue
        bad = defaultdict(list); same = 0; left = list(b)
        for s, name, kind, sec, place in a:
            m = next((o for o in left if o[0] == s and o[1] == name and o[2] == kind), None) or next((o for o in left if o[0] == s and o[4][:1] == place[:1]), None)
            if m is None: bad['object gone'].append(f'{s}: {name}'); continue
            left.remove(m); d = []
            if m[1] != name: d.append(('name', name, m[1]))
            if m[2] != kind: d.append(('kind', kind, m[2]))
            if [p[0] for p in place] == [p[0] for p in m[4]]:
                if any(abs(x - y) > (0 if i % 2 == 0 else 19050) for p, q in zip(place, m[4]) for i, (x, y) in enumerate(zip(p[1], q[1]))): d.append(('place', str(place), str(m[4])))
            for k in sorted(sec.keys() | m[3].keys()):
                if sec.get(k, '') != m[3].get(k, ''): d.append((k, sec.get(k, ''), m[3].get(k, '')))
            if not d: same += 1
            for k, x, y in d: bad[k].append((s, name, x, y))
        for o in left: bad['extra object'].append(f'{o[0]}: {o[1]}')
        print(f'{n}: {same} of {len(a)} objects the same' + ('' if not bad else '; differ: ' + ', '.join(f'{k} {len(q)}' for k, q in bad.items()))); total['same'] += same; total['objects'] += len(a)
        if v:
            for k, q in bad.items():
                for e in q[:40]:
                    if isinstance(e, str): print('   ', k, e); continue
                    x, y = e[2].splitlines(), e[3].splitlines(); cx, cy = Counter(x), Counter(y)
                    print(f'    {k} | {e[0]} | {e[1]}\n        lost: {" / ".join(i.strip() for i in (cx - cy))[:500]}\n        new:  {" / ".join(i.strip() for i in (cy - cx))[:300]}')
    print('total:', total['same'], 'of', total['objects'], 'the same')
