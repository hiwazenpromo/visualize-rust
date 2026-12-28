#!/usr/bin/env python3
"""Round 137 receiver setup. Chosen route verified end-to-end:
api.restful-api.dev object (CORS * incl. null origin, PUT update,
GET readback). Rejected with evidence: Cloudflare API token not
stored locally (live VLESS untouched), kvdb.io write blocked pending
email verification that never arrived, ntfy/webhook.site unreachable
from this VM. Object id is a 32-hex obscure capability embedded in
the phone page; payload is device/test metrics only, capped client
side. Config in ~/.config/viz-vm/endpoint.json mode 600.
"""
import json, os, secrets, string, urllib.parse, urllib.request
from pathlib import Path

CFG = Path.home() / ".config/viz-vm/endpoint.json"

def req(method, url, data=None):
    r = urllib.request.Request(url, data=data, method=method)
    with urllib.request.urlopen(r, timeout=30) as resp:
        return resp.status, resp.read().decode()

def main():
    if CFG.exists():
        cfg = json.loads(CFG.read_text())
        print("existing endpoint", cfg["endpoint"]); return
    body = json.dumps({"name": "viz-vm-report",
                       "data": {"kind": "viz-vm-report", "id": "init",
                                "results": []}}).encode()
    r = urllib.request.Request("https://api.restful-api.dev/objects",
                               data=body, method="POST",
                               headers={"content-type": "application/json", "User-Agent": "Mozilla/5.0 (Linux; Android 10) Chrome/156 Mobile"})
    with urllib.request.urlopen(r, timeout=30) as resp:
        obj = json.loads(resp.read())
    cfg = {"endpoint": "https://api.restful-api.dev/objects/" + obj["id"],
           "write_token": obj["id"], "read_token": obj["id"]}
    CFG.parent.mkdir(parents=True, exist_ok=True)
    CFG.write_text(json.dumps(cfg)); os.chmod(CFG, 0o600)
    print("created receiver endpoint", cfg["endpoint"])

if __name__ == "__main__":
    main()
