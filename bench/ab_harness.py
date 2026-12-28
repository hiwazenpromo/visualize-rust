#!/usr/bin/env python3
"""A/B startup+memory harness: ours (native CLI) vs current version (Node).
Median of 20 runs, peak RSS via resource.getrusage(RUSAGE_CHILDREN) delta max.
Honest scope: authoring-tool startup only; browser frame time needs a device."""
import resource, statistics, subprocess, sys, time

def measure(cmd, n=20):
    times = []
    for _ in range(n):
        t0 = time.perf_counter()
        subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
        times.append((time.perf_counter() - t0) * 1000)
    rss_kb = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
    return statistics.median(times), rss_kb

ours = sys.argv[1] if len(sys.argv) > 1 else "target/release/visualize"
for label, cmd in [("ours visualize version", [ours, "version"]),
                   ("current node -e ''", ["node", "-e", ""])]:
    med, rss = measure(cmd)
    print(f"{label}: median {med:.2f} ms, child peak RSS {rss} KB")

# Round 12: authoring-lag proxy (full lesson check vs Node startup floor).
# Frame/input-to-photon lag still needs a browser+device: UNMEASURED.
if len(sys.argv) > 2 and sys.argv[2] == "--lag":
    for label, cmd in [("ours visualize check binary-search",
                        [ours, "check", "lessons/binary-search"]),
                       ("current node -e '' (startup floor)",
                        ["node", "-e", ""])]:
        med, rss = measure(cmd, n=10)
        print(f"{label}: median {med:.2f} ms, child peak RSS {rss} KB")
