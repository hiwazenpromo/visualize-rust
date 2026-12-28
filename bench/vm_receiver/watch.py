#!/usr/bin/env python3
"""Watcher: poll receiver /latest; print Persian summary ONLY for a new
report id (state in ~/.config/viz-vm/watch-state.json). Exit 0 always
unless receiver unreachable (exit 2)."""
import json, sys, urllib.request
from pathlib import Path

CFG = Path.home() / ".config/viz-vm/endpoint.json"
STATE = Path.home() / ".config/viz-vm/watch-state.json"

def main():
    cfg = json.loads(CFG.read_text())
    if cfg.get("primary"):
        url = cfg["primary"].rsplit("/report", 1)[0] + "/latest"
        req = urllib.request.Request(url, headers={
            "User-Agent": "Mozilla/5.0", "x-viz-read": cfg.get("vm_read", "")})
    else:
        req = urllib.request.Request(cfg["endpoint"],
                                     headers={"User-Agent": "Mozilla/5.0"})
    rec = None
    for attempt in range(3):
        try:
            with urllib.request.urlopen(req, timeout=30) as r:
                raw = json.loads(r.read()) or {}
                rec = raw.get("body") or raw.get("data") or {}
            break
        except Exception as e:
            if attempt == 2:
                print(f"receiver unreachable: {e}", file=sys.stderr); return 2
    if not rec or "id" not in rec or rec.get("id") == "init":
        print("NO_REPORT"); return 0
    state = json.loads(STATE.read_text()) if STATE.exists() else {}
    if state.get("last_id") == rec["id"]:
        print("NO_NEW"); return 0
    STATE.write_text(json.dumps({"last_id": rec["id"]}))
    b = rec; res = b.get("results", [])
    p = sum(1 for r in res if r.get("status") == "pass")
    w = sum(1 for r in res if r.get("status") == "warn")
    f = sum(1 for r in res if r.get("status") == "fail")
    print(f"NEW_REPORT id={rec['id']} ts={rec.get('ts')} "
          f"cycle={b.get('cycle')} pass={p} warn={w} fail={f}")
    for r in res:
        mark = {"pass": "قبول", "warn": "هشدار", "fail": "رد"}.get(r.get("status"), "?")
        print(f"- {mark} | {r.get('name')} | {str(r.get('detail',''))[:300]}")
    return 0

if __name__ == "__main__":
    sys.exit(main())
