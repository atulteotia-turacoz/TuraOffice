"""Opens the risky-* scenario files in Excel (three at a time): do they open without a repair, and do the saved values match Excel's own recalculation?
usage: python -I tools/risky.py [--prefix <p>] [scenario ...]"""
import json, pathlib, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
R = pathlib.Path(__file__).resolve().parent.parent
args = sys.argv[1:]; P = ""
if args[:1] == ["--prefix"]: P = args[1]; args = args[2:]
want = args or [d.name[len(P) + 6:] for d in sorted((R / "workbooks/saved").glob(P + "risky-*"))]
def job(n):
    src, out = R / "workbooks/saved" / f"{P}risky-{n}", R / f"results/{P}risky" / n
    for old in out.glob("*.json"): old.unlink()
    p = subprocess.run(["powershell", "-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File", str(R / "tools/excel-dump.ps1"), "-In", str(src), "-Out", str(out)], capture_output=True, text=True, errors="replace", timeout=900)
    js = [f for f in out.glob("*.json") if f.name != "self.json"]
    if not js: return f"{n}: NO RESULT {p.stdout[-200:]}{p.stderr[-300:]}"
    d = json.loads(js[0].read_text(encoding="utf-8-sig"))
    c = subprocess.run([sys.executable, "-I", str(R / "tools/compare.py"), str(out), str(out), str(src), str(R / f"results/{P}risky" / f"{n}.cmp.json")], capture_output=True, text=True, encoding="utf-8")
    return f"{n}: opens={d.get('opens')} {d.get('error') or ''}\n" + "\n".join("   " + l[:500] for l in (c.stdout + c.stderr).splitlines() if "[" in l or "Error" in l)
with ThreadPoolExecutor(3) as ex:
    for r in ex.map(job, want): print(r, flush=True)
