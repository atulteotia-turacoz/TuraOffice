"""Every XML part of the saved files must be valid XML with declared prefixes, and every relation must lead to a part. usage: python -I tools/xml-check.py <folder pattern> ..."""
import sys, glob, zipfile, posixpath, xml.etree.ElementTree as ET
sys.stdout.reconfigure(encoding='utf-8'); n = bad = 0
for pat in sys.argv[1:]:
    for f in sorted(glob.glob(pat + '/*.xls[xm]')):
        n += 1; problems = []
        try:
            with zipfile.ZipFile(f) as z:
                names = set(z.namelist())
                if len(names) != len(z.namelist()): problems.append('a part is stored twice')
                for p in names:
                    if not p.endswith(('.xml', '.rels', '.vml')): continue
                    try: root = ET.fromstring(z.read(p))
                    except ET.ParseError as e: problems.append(f'{p}: {e}'); continue
                    if p.endswith('.rels'):
                        base = posixpath.dirname(posixpath.dirname(p)); ids = [r.get('Id') for r in root]
                        if len(ids) != len(set(ids)): problems.append(f'{p}: an id twice')
                        for r in root:
                            t = r.get('Target') or ''
                            if r.get('TargetMode') == 'External' or t.startswith('#'): continue
                            q = t[1:] if t.startswith('/') else posixpath.normpath(posixpath.join(base, t))
                            if q not in names: problems.append(f'{p}: {r.get("Id")} leads to {q}, which is missing')
                    if '/drawings/drawing' in p and p.endswith('.xml'):
                        ids = [e.get('id') for e in root.iter() if e.tag.endswith('}cNvPr')]; d = sorted({i for i in ids if ids.count(i) > 1})
                        if d: problems.append(f'{p}: object ids twice {d[:6]}')
        except Exception as e: problems.append(repr(e))
        bad += bool(problems)
        for q in problems[:6]: print(f, '|', q)
print(f'{n} files, {bad} with a problem')
