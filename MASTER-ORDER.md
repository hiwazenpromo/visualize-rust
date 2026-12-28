# Master Order — consolidated owner mandate (2026-12-28)

One coherent document collecting every owner order given in the
Visualize-Rust chat (2026-12-27 → 2026-12-28), organized and precise.
Every round executes against this document. Wording rule: comparisons
are stated «نسبت به نسخه فعلی».

## 1. Final goal (the product)

A GitHub project where **anyone gives any input for learning** — any
topic, any material, any format — and the **entire input is taught
and made understood fully conceptually and fully in 3D**. Conceptual
means the complete **why**: why it exists, why it is this way, zero
to hundred — never mere memorization. The current version was built
on this basis; ours must be **more complete** in every field.

## 2. The port

- Convert the whole Visualize skill to **100% Rust application code**
  (no hand-written JS/TS/CSS; unavoidable generated wasm-bindgen
  glue + HTML shell + WGSL in the browser file is the documented
  boundary), several levels higher, more precise, higher quality,
  more comprehensive than the current version.
- Method: rust-anything (record behaviour, port slice by slice,
  replay, gate on held-out inputs). Stack from the owner's
  Rust-WebGPU-Projects PDF: **wgpu 31 + winit**, native Rust.
- **The skill/tool is the product, not the jet lesson** — the jet is
  only a reference example; generality must be proven on
  non-example topics.
- Independent of JavaScript / heavy Node.js at runtime: native Rust
  binary, zero runtime dependencies, one offline single-file HTML
  per lesson.

## 3. Reach

- Deploy on **GitHub like the author**, easy on all systems and
  phones (GitHub Pages). Owner gate: he creates the public repo
  `visualize-rust` and grants Muse access (the App cannot create
  repos); everything else is prepared.
- **Any educational material in any format** → interactive 3D
  lesson (ingest; currently 17 formats, claims pinned to source
  SHA-256, faithful structured draft, PDF text-layer only).
- **Exactly 50 main world languages** by speaker count, no similar
  duplicates, **including Iranian Persian (fa-IR)** explicitly;
  RTL languages mirrored; fa-IR is a required proof gate.

## 4. Quality bar — both classes, fully and simultaneously

- Compare against the **current (latest) version**, not the local
  older copy.
- **At least 50% better in every field** — equality is not
  acceptable: lower-is-better ≤ 2/3, higher-is-better ≥ 1.5×.
- **Plan first** before every audit. **First specify ALL
  subcategories** of each category (taxonomy in COMPARISON.md),
  then check **both classes fully and simultaneously** in every
  round, or the round fails. Taxonomy is extended, never shrunk.
- Explicit rows: **maximum speed, minimum lag, maximum precision,
  maximum quality** (sum of all criteria).
- Every positive of the current version must exist in ours, better,
  with native Rust; **no weakness in any field**; at the end, list
  all positives and the capabilities the current version lacks.
- Honest exceptions only with evidence: MIT licence parity
  **accepted by the owner 2026-12-28**; voice timbre was **not**
  accepted without documented proof — investigated with numbers,
  byte-feasible path found and implemented (pre-rendered neural
  Opus inside the lesson file, 39/39 lessons voiced), owner ear
  test remains the gate.

## 5. Audit discipline

- The owner's audit prompt ×100 consecutively, results reported
  each time, **plus** the Gold Standard Audit skill, **plus**
  scenario batteries (1M, then 100M, then 10M newer/more precise,
  then ≥100k fresh-seed scenarios every round, 0 violations).
  Repeat until correct across **all** topics, dynamic for any input.
- Each round: mine the PDF + current guide first, then **fresh
  global web searches in any language** (interactive 3D web,
  attractive features, speed/compression libraries), different
  from all prior rounds, logged; check everything one by one;
  a **new lens** and a real upgrade every round.
- **Precise complete report for every piece of work**, in Persian,
  with real numbers; planned vs executed counts separate; never
  fabricate; never promise what gates do not support.

## 6. Governing law — Pareto monotonic progress

**بهینه‌سازی یکنواخت با دروازه پسرفت و نقطه بازگردانی** (monotonic
optimization with regression gate and checkpoint, to the Pareto
frontier):

- Every stage: **exact numeric progress vs the previous version**,
  recorded even if tiny. **Zero regression in any field or piece**
  — per-piece/per-detail checks every round.
- Continue **beyond 100 rounds** until the target is reached or the
  **physical wall**: if numbers ever show regression, stop that
  line and register the last all-progress version as final.
- **Warnings are taken seriously — they may be the wall.** Examine
  every warning before proceeding; never force through one.
- Each round ends at a checkpoint (single amended commit, pseudonym
  author, secret-scan clean, not pushed until the owner repo
  exists).

## 7. Residuals — nothing may remain open

**No residual may remain unaddressed.** Every round addresses
**all** residuals first (register in COMPARISON.md), closes each
at the demanded quality or documents with evidence why it is
blocked / owner-gated, and reports per-residual status. A new lens
comes only after residuals. Owner-gated items are prepared fully
and named once per report.

## 8. Phone truth

- The owner's Redmi is the verification truth: never claim
  fixed/working from a server-side check; his screenshot/ear
  decides. Lesson HTML ≤ 1.5 MB budget, no per-frame allocation
  churn, DPR cap, on-page diagnostics (never a blank page),
  orbit/pinch, failure is a readable message.
- Never use the owner's real name anywhere; random name on every
  external form/profile/commit. No card/PayPal; free routes only.
