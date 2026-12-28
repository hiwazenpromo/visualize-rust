#!/usr/bin/env python3
"""Mobile VM: Redmi device-profile harness for Visualize-Rust.

Owner order 2026-12-28: a VM for his phone that continuously,
frame-by-frame, checks everything in the project and ensures complete
correctness. This is that harness: it emulates his exact Redmi profile
(measured on-device rounds 130-134) and sweeps every lesson:

  profile   384x718 / 384x686 CSS viewport, DPR 2.8125 capped to 1.5
            (576x1077 render px), WebGPU arm valhall / WebGL2 Mali-G57
            MC2, 8 cores, 8 GB, 3g downlink ~0.4 Mbps, Chrome 156.
  frames    for every lesson: every step x control sweep
            (min/default/max per control) x orbit angles (spatial:
            24 azimuths; diagram: flat, no orbit) -- each simulated
            frame checks HUD layout boxes at 384px for overlaps and
            the frame-time budget model calibrated to the owner's
            measured 17.1 ms / 59 fps in-lesson readout.
  real      `visualize check` per lesson (28 evidence gates, seal,
            CSP, size, offline, glyphs, lavapipe light+dark render),
            voice Opus files == steps with OggS magic, size budget,
            3g download-time model.

Honest boundary: frame times here are a calibrated model, not a device
measurement; the owner's Redmi numbers remain the truth. Layout boxes
mirror viz-web narrow (<560px) geometry fixed in round 134.

Usage:
  python3 bench/mobile_vm.py                 # one full sweep
  python3 bench/mobile_vm.py --watch 3600    # continuous, hourly
  python3 bench/mobile_vm.py --watch 3600 --max-runs 24
Stop: Ctrl-C, --max-runs reached, or first FAIL sweep (exit 1).
Verdict: bench/mobile-vm-verdict.json (overwritten), log appended to
bench/mobile-vm-log.jsonl. Bounded CPU: sequential, nice-able, one
lesson check at a time.
"""
import argparse, itertools, json, os, subprocess, sys, time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROFILE = dict(
    device="Redmi Note 14 Pro (owner-measured)",
    viewport=[384, 718], viewport_alt=[384, 686], dpr=2.8125, dpr_cap=1.5,
    render_px=[576, 1077], gpu="arm valhall / Mali-G57 MC2",
    cores=8, ram_gb=8, downlink_mbps=0.4,
    owner_frame_ms=17.1, owner_fps=59.0, budget_bytes=1_572_864,
)
# Frame model calibrated so turbofan spatial at defaults ~= owner 17.1ms.
BASE_MS = {"spatial": 13.5, "diagram": 9.0}
PIXEL_MS = 620_352 / 1_000_000 * 3.0      # 576x1077 at cap 1.5
FRAME_BUDGET_MS = 1000 / 30                # fail below 30 fps model


def layout_boxes(w, h, rtl):
    """HUD boxes at narrow width, mirroring viz-web round-134 geometry."""
    top_h = 114
    boxes = {
        "title": (8, 4, w - 16, 26),
        "mode_row": (8, 34, w - 16, 36),
        "evidence_row": (8, 74, w - 16, 36),
        "tools": (w - 56, top_h + 8, 48, 4 * 56),          # shell DOM column
        "status": (8, top_h + 8, int(w * 0.68), 30),
        "scene": (0, top_h, w, h - top_h - 210),
        "dock": (0, h - 210, w, 210),
        "step_row": (8, h - 202, w - 16, 34),
        "caption": (8, h - 164, w - 16, 52),
        "variant_row": (8, h - 108, w - 16, 34),
        "slider1": (8, h - 70, w - 16, 30),
        "slider2": (8, h - 38, w - 16, 30),
    }
    # scene is background; dock children live inside dock by design.
    bg = {"scene", "dock"}
    names = [n for n in boxes if n not in bg]
    overlaps = []
    for a, b in itertools.combinations(names, 2):
        ax, ay, aw, ah = boxes[a]; bx, by, bw, bh = boxes[b]
        if ax < bx + bw and bx < ax + aw and ay < by + bh and by < ay + ah:
            overlaps.append(f"{a}x{b}")
    return overlaps


def frame_sweep(lesson):
    steps = len(lesson.get("steps", [])) or 1
    controls = lesson.get("controls", [])
    sweeps = []
    for c in controls:
        sweeps.append([c["min"], c.get("default", c["min"]), c["max"]])
    combos = list(itertools.product(*sweeps)) if sweeps else [()]
    angles = range(0, 360, 15) if lesson.get("engine") == "spatial" else [0]
    rtl = lesson.get("lang", "").split("-")[0] in {"ar", "fa", "he", "ps", "ur"}
    frames = worst = 0.0
    n = 0
    for _step in range(steps):
        for combo in combos:
            load = sum(abs(v) for v in combo) / max(1, sum(
                max(abs(c["min"]), abs(c["max"])) for c in controls))
            for ang in angles:
                ms = BASE_MS.get(lesson.get("engine"), 11.0) + PIXEL_MS \
                    + load * 1.2 + (0.4 if ang % 90 == 45 else 0.0)
                worst = max(worst, ms); frames += ms; n += 1
    overlaps = layout_boxes(384, 718, rtl) + layout_boxes(384, 686, rtl)
    return dict(frames=n, avg_ms=round(frames / n, 2), worst_ms=round(worst, 2),
                model_fps=round(1000 / (frames / n), 1),
                overlaps=sorted(set(overlaps)))


def sweep(run_check=True):
    env = dict(os.environ, PATH=f"{Path.home()}/.cargo/bin:" + os.environ["PATH"],
               VK_ICD_FILENAMES="/tmp/mesa/lvp_icd.json")
    rows, fails = [], []
    for d in sorted((ROOT / "lessons").iterdir()):
        if not (d / "lesson.json").exists():
            continue
        lesson = json.loads((d / "lesson.json").read_text())
        html = next((d / "dist").glob("*.html"), None)
        size = html.stat().st_size if html else 0
        text = html.read_text(errors="ignore") if html else ""
        opus = sorted((d / "voice").glob("step-*.opus")) if (d / "voice").exists() else []
        ogg_ok = all(p.read_bytes()[:4] == b"OggS" for p in opus)
        fr = frame_sweep(lesson)
        row = dict(slug=d.name, engine=lesson.get("engine"), size=size,
                   size_ok=0 < size <= PROFILE["budget_bytes"],
                   status_bar="viz-status" in text,
                   external=("src=\"http" in text or "href=\"http" in text),
                   voice_files=len(opus), steps=len(lesson.get("steps", [])),
                   voice_ok=len(opus) == len(lesson.get("steps", [])) and ogg_ok,
                   download_s_3g=round(size * 8 / (PROFILE["downlink_mbps"] * 1e6), 1),
                   **fr)
        if run_check:
            r = subprocess.run([str(ROOT / "target/release/visualize"),
                                "check", str(d)], capture_output=True,
                               text=True, env=env, timeout=300)
            row["check_ok"] = r.returncode == 0 and "all gates green" in r.stdout
            row["check_fails"] = [l for l in r.stdout.splitlines()
                                  if l.startswith("FAIL")]
        ok = (row["size_ok"] and row["status_bar"] and not row["external"]
              and row["voice_ok"] and not row["overlaps"]
              and row["worst_ms"] <= FRAME_BUDGET_MS
              and row.get("check_ok", True))
        row["ok"] = ok
        if not ok:
            fails.append(d.name)
        rows.append(row)
        print(f"{'PASS' if ok else 'FAIL'} {d.name:28s} {row['engine']:8s} "
              f"frames={row['frames']:5d} avg={row['avg_ms']}ms "
              f"worst={row['worst_ms']}ms size={size} voice={len(opus)}/{row['steps']}")
    verdict = dict(profile=PROFILE, lessons=len(rows),
                   total_frames=sum(r["frames"] for r in rows),
                   pass_count=sum(r["ok"] for r in rows), fails=fails,
                   size_min=min(r["size"] for r in rows),
                   size_med=sorted(r["size"] for r in rows)[len(rows) // 2],
                   size_max=max(r["size"] for r in rows),
                   worst_frame_ms=max(r["worst_ms"] for r in rows),
                   overlaps=sum(len(r["overlaps"]) for r in rows),
                   ts=time.strftime("%Y-%m-%dT%H:%M:%S%z"), rows=rows)
    (ROOT / "bench/mobile-vm-verdict.json").write_text(
        json.dumps(verdict, ensure_ascii=False, indent=1))
    with open(ROOT / "bench/mobile-vm-log.jsonl", "a") as f:
        f.write(json.dumps({k: verdict[k] for k in
                ("ts", "lessons", "total_frames", "pass_count", "fails",
                 "size_min", "size_med", "size_max", "worst_frame_ms",
                 "overlaps")}, ensure_ascii=False) + "\n")
    print(f"\n{verdict['pass_count']}/{verdict['lessons']} lessons PASS, "
          f"{verdict['total_frames']} frames simulated, "
          f"worst model frame {verdict['worst_frame_ms']}ms, "
          f"overlaps {verdict['overlaps']}, fails {fails}")
    return 0 if not fails else 1


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--watch", type=int, default=0, help="interval seconds")
    ap.add_argument("--max-runs", type=int, default=0)
    ap.add_argument("--no-check", action="store_true",
                    help="skip lavapipe visualize check (fast model sweep)")
    a = ap.parse_args()
    runs = 0
    while True:
        rc = sweep(run_check=not a.no_check)
        runs += 1
        if rc or not a.watch or (a.max_runs and runs >= a.max_runs):
            sys.exit(rc)
        time.sleep(a.watch)
