"""No two sheets of a workbook may use the same block of VML shape numbers or the same shape number. usage: python -I tools/vml-ids.py <folder pattern> ..."""
import sys, glob, re, zipfile
from collections import defaultdict
n = bad = 0
for pat in sys.argv[1:]:
    for f in sorted(glob.glob(pat + '/*.xls[xm]')):
        blocks, nums, out = defaultdict(set), defaultdict(set), []
        with zipfile.ZipFile(f) as z:
            for p in z.namelist():
                if not p.endswith('.vml'): continue
                n += 1; t = z.read(p).decode('utf-8', 'replace')
                for m in re.findall(r'<o:idmap[^>]*data="([^"]*)"', t):
                    for b in m.split(','): blocks[b].add(p)
                own = {b for m in re.findall(r'<o:idmap[^>]*data="([^"]*)"', t) for b in m.split(',')}
                for s in set(re.findall(r'_x0000_s(\d+)"', t)):
                    nums[s].add(p)
                    if str(int(s) // 1024) not in own: out.append(f'{p}: s{s} is outside its blocks {sorted(own)}')
        out += [f'block {b} in {sorted(v)}' for b, v in blocks.items() if len(v) > 1] + [f'number {s} in {sorted(v)}' for s, v in nums.items() if len(v) > 1]
        bad += bool(out)
        for o in out[:4]: print(f, '|', o)
print(f'{n} VML parts, {bad} workbooks with a problem')
