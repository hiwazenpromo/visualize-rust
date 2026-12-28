#!/usr/bin/env python3
"""Round 138 receiver: serves the on-phone VM page over real HTTPS
(boxd subdomain proxy) and accepts its auto-reports same-origin.

Root cause of v2 failure: the page was opened from a downloaded file
(content:// origin on the Redmi); Chrome blocks/opaques network sends
from that origin, so every cycle's fetch failed while server-side
simulation (Origin: null curl) passed. Same-origin HTTPS page+POST
removes CORS, preflight and file-origin problems entirely.

Routes: GET / page, GET /health, POST /report (json or text/plain
beacon, write token header or ?w=), GET /latest (read token).
Tokens from env VIZ_WRITE_TOKEN / VIZ_READ_TOKEN. Cap 32 KiB.
"""
import json, os, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlparse, parse_qs

HERE = Path(__file__).resolve().parent
PAGE = HERE / "viz-vm.html"
LATEST = HERE / "latest.json"
WRITE = os.environ.get("VIZ_WRITE_TOKEN", "")
READ = os.environ.get("VIZ_READ_TOKEN", "")
CORS = {"Access-Control-Allow-Origin": "*",
        "Access-Control-Allow-Methods": "POST,GET,OPTIONS",
        "Access-Control-Allow-Headers": "content-type,x-viz-write,x-viz-read"}


class H(BaseHTTPRequestHandler):
    def _send(self, code, body, ctype="application/json"):
        data = body if isinstance(body, bytes) else body.encode()
        self.send_response(code)
        self.send_header("content-type", ctype)
        self.send_header("content-length", str(len(data)))
        for k, v in CORS.items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(data)

    def do_OPTIONS(self):
        self._send(204, b"")

    def do_GET(self):
        u = urlparse(self.path)
        if u.path in ("/", "/index.html"):
            if PAGE.exists():
                self._send(200, PAGE.read_bytes(), "text/html; charset=utf-8")
            else:
                self._send(404, '{"ok":false,"error":"no page"}')
        elif u.path == "/health":
            self._send(200, json.dumps({"ok": True, "svc": "viz-vm-receiver",
                                         "ts": int(time.time())}))
        elif u.path == "/latest":
            tok = self.headers.get("x-viz-read") or \
                (parse_qs(u.query).get("r") or [""])[0]
            if not READ or tok != READ:
                self._send(403, '{"ok":false,"error":"bad read token"}')
            elif LATEST.exists():
                self._send(200, LATEST.read_bytes())
            else:
                self._send(200, '{"ok":true,"latest":null}')
        else:
            self._send(404, '{"ok":false,"error":"not found"}')

    def do_POST(self):
        u = urlparse(self.path)
        if u.path != "/report":
            self._send(404, '{"ok":false,"error":"not found"}')
            return
        tok = self.headers.get("x-viz-write") or \
            (parse_qs(u.query).get("w") or [""])[0]
        if not WRITE or tok != WRITE:
            self._send(403, '{"ok":false,"error":"bad write token"}')
            return
        n = int(self.headers.get("content-length") or 0)
        if n <= 0 or n > 32768:
            self._send(413, '{"ok":false,"error":"size"}')
            return
        try:
            body = json.loads(self.rfile.read(n))
        except Exception:
            self._send(400, '{"ok":false,"error":"bad json"}')
            return
        if body.get("kind") != "viz-vm-report" or \
                not isinstance(body.get("results"), list) or \
                len(body["results"]) > 40:
            self._send(400, '{"ok":false,"error":"bad shape"}')
            return
        rec = {"id": body.get("id"), "receivedAt": int(time.time()),
               "body": body}
        tmp = LATEST.with_suffix(".tmp")
        tmp.write_text(json.dumps(rec))
        tmp.replace(LATEST)
        self._send(200, json.dumps({"ok": True, "id": body.get("id")}))

    def log_message(self, *a):
        pass


if __name__ == "__main__":
    port = int(os.environ.get("PORT", "8010"))
    ThreadingHTTPServer(("0.0.0.0", port), H).serve_forever()
