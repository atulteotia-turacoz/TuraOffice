"""Counts of things that point from sheets and tables into styles.xml, original against saved. usage: python -I tools/styles-counts.py <original folder> <saved folder>"""
import zipfile, re, glob, os, sys
from collections import Counter
for s in sorted(glob.glob(sys.argv[2] + '/*.xlsx')):
    n = os.path.basename(s); r = []
    for p in (sys.argv[1] + '/' + n, s):
        z = zipfile.ZipFile(p); st = re.sub(r'(</?)x:', r'\1', z.read('xl/styles.xml').decode('utf-8', 'replace')); c = Counter(); blk = lambda k: (re.findall(rf'<{k}[ >].*?</{k}>', st, re.S) or [''])[0]
        for x in z.namelist():
            t = z.read(x).decode('utf-8', 'replace') if re.search(r'(tables/table|worksheets/sheet)\d+\.xml$', x) else ''
            if 'tables/' in x:
                for k in re.findall(r'\b(\w*DxfId|\w*CellStyle)="', t): c['table ' + k] += 1
            else:
                c['rows with a format'] += len(re.findall(r'<row [^>]*customFormat="1"', t)); c['column entries with a format'] += len(re.findall(r'<col [^>]*style="[1-9]', t)); c['column entries with format 0'] += len(re.findall(r'<col [^>]*style="0"', t)); c['filter or sort by format'] += len(re.findall(r'<(?:colorFilter|sortCondition)[^>]*dxfId', t))
        c['own palette'] = len(re.findall(r'<rgbColor ', st)); c['recent colours'] = '<mruColors' in st; c['named styles'] = len(re.findall(r'<cellStyle ', st)); c['table styles'] = len(re.findall(r'<tableStyle ', st)); c['formats in dxfs'] = len(re.findall(r'<dxf>|<dxf/>', st)); r.append(c)
    d = {k: (int(r[0][k]), int(r[1][k])) for k in {**r[0], **r[1]} if r[0][k] != r[1][k]}; print(n, d)
