"""Runs every Excel check of the downloaded workbooks in one queue, then compares. Formatting: public-format.py. usage: python -I tools/public-check.py [workers] [only] [prefix] [--rest]   --rest: only checks without a result
baseline = the originals; expected-* = the same edits made in Excel; actual-* = what GridCraft saved. A file Excel refuses is tried once more, alone.
prefix: that of the saved files, for a later GridCraft build; the Excel side is reused when it is already there."""
import json, pathlib, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor
R = pathlib.Path(__file__).resolve().parent.parent; P = R / "workbooks/public"; OUT = R / "results/public"; n = int(sys.argv[1]) if len(sys.argv) > 1 else 10; only = sys.argv[2] if len(sys.argv) > 2 else ""; pre = sys.argv[3] if len(sys.argv) > 3 and sys.argv[3] != "--rest" else ""
SETS = {"baseline": (P / "originals", None), "expected-edited": (P / "originals", "edits-public.json"), "expected-structural": (P / "originals", "edits-public-structural.json"),
        **{f"actual-{pre}{r}": (P / "saved" / (pre + r), None) for r in ("roundtrip", "edited", "structural")}}
def run(job):
    s, f = job; src, ed = SETS[s]; out = OUT / s; res = out / f"{f.stem}.json"; res.unlink(missing_ok=True); t = time.time()
    cmd = ["powershell", "-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File", str(R / "tools/excel-dump.ps1"), "-In", str(src), "-Out", str(out), "-Only", f.name, "-Trim", "-NoFormat"] + (["-Edits", str(R / "tools" / ed)] if ed else [])
    try: text = (lambda p: p.stdout + p.stderr)(subprocess.run(cmd, capture_output=True, text=True, errors="replace", timeout=1700))
    except subprocess.TimeoutExpired: text = "timed out"
    d = json.loads(res.read_text(encoding="utf-8-sig")) if res.is_file() else {}
    ok = bool(d.get("opens")) and not d.get("error"); print(f"{s:22}{f.stem:24}{'ok' if ok else 'PROBLEM'} {time.time()-t:5.0f}s {'' if ok else (d.get('error') or text[-200:])} {d.get('at') or ''}", flush=True); return ok
jobs = []
for s, (src, ed) in SETS.items():
    names = set(json.loads((R / "tools" / ed).read_text())) if ed else None
    for f in src.glob("*.xlsx"):
        if only in f.name and (names is None or f.name in names) and not ((OUT / s / f"{f.stem}.json").is_file() and ("--rest" in sys.argv or pre and not s.startswith("actual"))): jobs.append((s, f))
slow = ("32-", "24-", "37-", "25-", "30-", "33-", "31-"); jobs.sort(key=lambda j: next((i for i, q in enumerate(slow) if j[1].name.startswith(q)), 9))
with ThreadPoolExecutor(n) as ex: res = list(ex.map(run, jobs))
again = [j for j, ok in zip(jobs, res) if not ok]; left = [j for j in again if not run(j)]
print(f"{len(jobs) - len(left)} of {len(jobs)} checks finished; left: {[(s, f.name) for s, f in left]}")
for r, e in (("roundtrip", "baseline"), ("edited", "expected-edited"), ("structural", "expected-structural")):
    p = subprocess.run([sys.executable, "-I", str(R / "tools/compare.py"), str(OUT / e), str(OUT / f"actual-{pre}{r}"), str(P / "saved" / (pre + r)), str(OUT / f"diff-{pre}{r}.json"), str(P / "originals")], capture_output=True, text=True, encoding="utf-8")
    (OUT / f"diff-{pre}{r}.txt").write_text(p.stdout + p.stderr, encoding="utf-8"); print(r, len(p.stdout.splitlines()), "lines", p.stderr[-300:])
