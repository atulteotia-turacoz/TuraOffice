"""Local host page for the pilot. Binds to 127.0.0.1 only.
/            the host page        /gridcraft/  the web editor, plain build; /gridcraft-fonts/  built with the release font pack (the default)
/workbooks/  read-only originals  POST /saved/<run>/<name>.xlsx  stores what the editor hands back
"""
import http.server, json, pathlib, re, sys, urllib.parse
ROOT = pathlib.Path(__file__).resolve().parent.parent
MOUNTS = {"gridcraft": ROOT / "gridcraft/dist/web", "gridcraft-fonts": ROOT / "gridcraft/dist/web-fonts", "gridcraft-fixed": ROOT / "work" / next((a[7:] for a in sys.argv if a.startswith("--tree=")), "combined") / "dist/web-fonts", "gridcraft-before": ROOT / "results/round8/web-fonts-before", "workbooks": ROOT / "workbooks/originals", "saved": ROOT / "workbooks/saved"}
MIME = {".wasm": "application/wasm", ".js": "text/javascript", ".html": "text/html; charset=utf-8", ".ico": "image/x-icon"}
EDITS = {"cells": "edits.json", "structural": "edits-structural.json", "everyday": "edits-everyday.json", "everyday-structural": "edits-everyday-structural.json", "edge": "edits-edge.json"}
EXTRA = "--extra" in sys.argv    # three self-made workbooks for linked controls, grouped charts, page breaks and lines, on port 8767
PUBLIC = "--public" in sys.argv    # the downloaded workbooks, on their own port, with their own edits and saved files
if PUBLIC:
    MOUNTS |= {"workbooks": ROOT / "workbooks/public/originals", "saved": ROOT / "workbooks/public/saved"}
    EDITS = {"cells": "edits-public.json", "structural": "edits-public-structural.json"}
if EXTRA:
    MOUNTS |= {"workbooks": ROOT / "workbooks/extra/originals", "saved": ROOT / "workbooks/extra/saved"}
    EDITS = {"cells": "edits-extra.json", "structural": "edits-extra-structural.json", "edges": "edits-extra-edges.json", "values": "edits-extra-values.json", "values2": "edits-extra-values2.json", "unhide": "edits-extra-unhide.json", "values3": "edits-extra-values3.json", "links": "edits-extra-links.json", "links2": "edits-extra-links2.json", "links3": "edits-extra-links3.json"}
NAME = re.compile(r"^[\w][\w .\-]*$")
FRAMES = b"<script>window.requestAnimationFrame = f => setTimeout(() => f(performance.now()), 16); window.cancelAnimationFrame = clearTimeout;</script>"

class H(http.server.BaseHTTPRequestHandler):
    def send(self, code, body=b"", mime="application/octet-stream"):
        self.send_response(code); self.send_header("Content-Type", mime); self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store"); self.end_headers(); self.wfile.write(body)
    def do_GET(self):
        parts = [p for p in urllib.parse.unquote(urllib.parse.urlsplit(self.path).path).split("/") if p]
        if not parts: return self.send(200, (ROOT / "host/index.html").read_bytes(), MIME[".html"])
        if len(parts) == 1 and parts[0] in ("driver.js", "fuzz.js", "risky.js", "sizes.js", "styles.js"): return self.send(200, (ROOT / "host" / parts[0]).read_bytes(), MIME[".js"])
        if len(parts) == 2 and parts[0] == "edits" and parts[1] in EDITS: return self.send(200, (ROOT / "tools" / EDITS[parts[1]]).read_bytes(), "application/json")
        if parts == ["list"]:
            return self.send(200, json.dumps(sorted(p.name for p in MOUNTS["workbooks"].glob("*.xlsx"))).encode(), "application/json")
        base = MOUNTS.get(parts[0])
        if not base: return self.send(404)
        f = (base.joinpath(*(parts[1:] or ["index.html"]))).resolve()
        if base.resolve() not in f.parents or not f.is_file(): return self.send(404)
        body = f.read_bytes()
        # ?frames=timer: draw on a timer, so test runs go on while the browser pane is hidden
        if f.name == "index.html" and "frames=timer" in self.path: body = body.replace(b"<head>", b"<head>" + FRAMES, 1)
        self.send(200, body, MIME.get(f.suffix, "application/octet-stream"))
    def do_POST(self):
        parts = [p for p in urllib.parse.unquote(self.path).split("/") if p]
        if len(parts) != 3 or parts[0] != "saved" or not all(NAME.match(p) for p in parts[1:]): return self.send(400)
        if self.headers.get("Origin") not in (None, f"http://localhost:{PORT}", f"http://127.0.0.1:{PORT}"): return self.send(403)
        data = self.rfile.read(int(self.headers["Content-Length"]))
        d = MOUNTS["saved"] / parts[1]; d.mkdir(parents=True, exist_ok=True); (d / parts[2]).write_bytes(data)
        self.send(200, json.dumps({"stored": parts[2], "bytes": len(data)}).encode(), "application/json")
    def log_message(self, *a): pass

PORT = 8766 if PUBLIC else 8767 if EXTRA else 8765
if __name__ == "__main__":
    print(f"http://localhost:{PORT}/", flush=True)
    http.server.ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
