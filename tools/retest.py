"""Opens every file a GridCraft build saved in desktop Excel (a few at a time) and compares it with Excel's own result.
usage: python -I tools/retest.py <prefix> [workers] [only]     e.g. fixed- 5
Each job writes its own files, so the order does not matter; comparisons start after the last job."""
import json, pathlib, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor
R = pathlib.Path(__file__).resolve().parent.parent
prefix = sys.argv[1]; workers = int(sys.argv[2]) if len(sys.argv) > 2 else 5; only = sys.argv[3] if len(sys.argv) > 3 else ""
RUNS = {"roundtrip": "baseline", "edited": "expected-edited", "structural": "expected-structural", "everyday-roundtrip": "expected-everyday-roundtrip",
        "everyday": "expected-everyday", "everyday-structural": "expected-everyday-structural", "edge": "expected-edge"}
logs = R / "results" / f"logs-{prefix.strip('-')}"; logs.mkdir(parents=True, exist_ok=True)
def job(a):
    run, f = a; t = time.time(); out = R / "results" / f"actual-{prefix}{run}"
    (out / f"{f.stem}.json").unlink(missing_ok=True)          # never compare an old result by mistake
    try:
        p = subprocess.run(["powershell", "-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File", str(R / "tools/excel-dump.ps1"), "-In", str(f.parent), "-Out", str(out), "-Only", f.name],
                           capture_output=True, text=True, errors="replace", timeout=1500)
        text, code = p.stdout + p.stderr, p.returncode
    except subprocess.TimeoutExpired: text, code = "timed out", 1
    (logs / f"{run}-{f.stem}.log").write_text(text, encoding="utf-8")
    ok = code == 0 and (out / f"{f.stem}.json").is_file()
    d = json.loads((out / f"{f.stem}.json").read_text(encoding="utf-8-sig")) if ok else {}
    print(f"{run:22}{f.stem:24}{'opens' if d.get('opens') else 'PROBLEM'} {time.time()-t:5.0f}s {d.get('error') or ''}", flush=True)
    return ok and d.get("opens")
jobs = [(r, f) for r in RUNS for f in (R / "workbooks/saved" / (prefix + r)).glob("*.xlsx") if only in f.name]
jobs.sort(key=lambda j: -j[1].stat().st_size)
with ThreadPoolExecutor(workers) as ex: res = list(ex.map(job, jobs))
print(f"{sum(map(bool, res))} of {len(jobs)} saved files opened in Excel without a repair")
for r, exp in RUNS.items():
    act = R / "results" / f"actual-{prefix}{r}"
    if not act.is_dir(): continue
    out = R / "results" / f"diff-{prefix}{r}"
    p = subprocess.run([sys.executable, "-I", str(R / "tools/compare.py"), str(R / "results" / exp), str(act), str(R / "workbooks/saved" / (prefix + r)), f"{out}.json"], capture_output=True, text=True, encoding="utf-8")
    pathlib.Path(f"{out}.txt").write_text(p.stdout + p.stderr, encoding="utf-8")
    print(f"{r}: {len(p.stdout.splitlines())} lines" + (f", compare failed: {p.stderr[-200:]}" if p.returncode else ""))
