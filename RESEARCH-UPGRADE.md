# RESEARCH-UPGRADE — Milestone 11 (2026-12-28)

Method: PDF (`Rust-WebGPU-Projects`, wgpu ecosystem: wgpu 31, winit,
glyphon/cosmic-text, lyon, encase, egui — already the stack) and the v5
guide (`~/workspace/reference/visualize-v5`, v5.0.0) mined first; then
global web research in two sweeps: 58 queries total (30 UX/a11y
en/fa/es/de/zh + 28 WASM-size/compression/wgpu en/fa/de/zh/ja). Search-result numbers are marked unverified where they
come from blogs/vendors; every adopted item below was measured locally.

## Measured locally (turbofan lesson, this machine)

| Lever | Before | After | Verdict |
|---|---|---|---|
| Payload encoding base64 → base85 | 1,442,615 B HTML | 1,379,100 B (−63,515, −4.4%) incl. new UI code | **ADOPTED** |
| wasm-opt -Oz (binaryen 134) | wasm 2,688,239 B, deflate 986,414 | raw 2,410,815 B but deflate 1,015,451 (+29k), brotli +22k, 73 s build | **REJECTED** — compressed size grows |
| Brotli embed vs deflate | deflate 987,666 B | brotli-11 784,515 B (−203k) | **REJECTED** — DecompressionStream('brotli') absent in Chrome per 2026 sources; bundled decoder 208KB-1MB eats gain |
| zstd embed | — | 830,875 B | **REJECTED** — no browser DecompressionStream zstd |
| gzip-9 vs deflate-raw | 986,426 | 987,666 | no gain, keep deflate-raw |
| opt-level s vs z | z raw 4,147,847 | s raw 4,481,363, deflate larger | **REJECTED s**, keep z |

Lessons after: turbofan 1,379,100 B; lru-cache 1,376,479 B;
lru-cache-fa 1,376,996 B (budget 1,572,864). Shell decode verified in
Node: base85 → deflate-raw → 2,720,203 B WASM, magic ok.
`visualize check` all gates green incl. package seal.

WASM research sources: rustwasm.github.io/book/reference/code-size,
dev.to/revobill (wasm-opt compressed regression), v8.dev/blog/wasm-code-caching,
wiki.kino.services DecompressionStream table, chensi.moe compression
proposals, deepraster.com load/store actions, webcodingcenter.com
bind-group measurements. Rejected: wee_alloc (unmaintained, ~9KB),
SIMD dual-build, no_std, panic=immediate-abort nightly, streaming
compile/V8 code cache (unavailable for embedded payload).

## UX / accessibility research → adopted

Sources (selection): anatomy guided-learning design
(vahekaramian.com), Rutgers annotate-3D, canvas/WebGL accessibility
(intelligentgraphicandcode.com, nova.kilnwp.com, steo.io), reduced
motion (steo.io, motif.asv-labs.com), RTL design (ottospace.co,
ibea.agency), PWA single-file limits (nos-workspace.com, dev.to),
glTF meshopt/KTX2 comparisons (terryl.in, docs.mint.gg), camera easing
(paprika3d.com), haptics (docs.flarum.org), fa RTL (addons.mozilla.org).

Adopted this round:
- Keyboard control: arrows orbit, +/- zoom, space play, n/p steps,
  f fullscreen, t theme, e evidence, r/0 reset camera.
- Fullscreen + share buttons (44px targets, focus-visible ring),
  Web Share with clipboard fallback.
- Progress bar under top bar, RTL-mirrored fill.
- Resume persistence: localStorage deep-link per slug, restored on
  open when no hash present.
- Visibility pause: hidden tab stops tick/render (battery).
- Reduced motion: `prefers-reduced-motion` freezes scene time;
  shell CSS kills animation/transition.
- Shell a11y: `lang`/`dir` from manifest (fa-IR → rtl), canvas
  role/aria-label with controls, status `aria-live`, noscript note,
  theme-color, description meta.
- Print handout: `@media print` summary (step titles + captions from
  manifest, escaped), canvas/tools hidden.
- Hint/progress/quiz/guided-tour patterns already in player
  (pedagogy layer, Milestone 9-10) — kept.

Rejected/deferred with reasons:
- Single-file installable PWA: impossible (service worker must be a
  separate same-origin file); hosted PWA wrapper stays a separate
  optional artifact. Single file already runs offline after load.
- glTF + meshopt/KTX2 pipeline: lessons are procedural Rust geometry
  with no external textures; decoder weight buys nothing. Revisit if
  GLB import lands.
- Heavy gamification (streaks/XP/leaderboards): extrinsic, collapse
  risk; progress + challenge feedback kept instead.
- Auto-rotate/cinematic flights by default: vestibular + battery;
  opt-in only, off under reduced motion.
- Split WebGPU/WebGL2 bundles: breaks single-file simplicity; size
  already under budget with margin.
- DOM-capture screenshot libraries: direct canvas capture is the
  right path; not yet wired (residual).

## Fresh-lens audit (Milestone 11)

Lenses: size, performance, accessibility, UX, docs-vs-v5 parity.
Findings fixed: payload encoding waste (base64), no keyboard path,
no resume, render-while-hidden, motion not gated, shell lang/dir
hardcoded en, no print view, title-tamper test masking (meta
description shadowed `<title>` in seal test — test fixed to tamper
the title element itself).
Scenario round: audit_scenarios2 scale=1 seed=601, 1,000,000
scenarios, 0 violations, 106.0 s.
Gates: 132 tests green, clippy -D warnings 0, fmt clean.
Headless screenshots could not regenerate: lavapipe ICD absent after
VM restart (/tmp/mesa gone, no Vulkan ICD on system) — stated plainly;
existing shots/ remain from Milestone 10.
# RESEARCH-ROUND2-DRAFT — Visualize-Rust (2026-12-28)

Research only, no code changes. Constraints applied to every verdict:
single HTML ≤1.5 MB (1,572,864 B budget; lessons ~1.38 MB after
Milestone 11), phone-first budget (Redmi-class GPU/CPU/battery),
Rust + wgpu/WGSL application logic, no JS runtime/framework (only the
thin generated shell/glue; any browser API must be a few lines of shell
forwarding into Rust, never a JS library), 50 languages incl. fa-IR RTL.
Angles already settled in RESEARCH-UPGRADE.md (Milestone 11) are not
re-litigated; where a Round-2 angle overlaps (KTX2/meshopt, heavy
gamification, single-file PWA) it is marked RE-CHECK with the new
evidence and whether the verdict changes.

## Method / query counts

45 web searches total, by query language:
en 20, fa 5, de 5, zh 5, ja 5, es 5.
Topics: WebGPU compute particles/fluids, GPU-driven rendering,
KTX2/BC/ASTC in wgpu, mesh quantization/meshoptimizer, shader compile
caching, predictive preloading, haptics/gamepad/gyroscope, WebXR,
collaborative state, gamification/streaks/badges, spaced repetition,
adaptive difficulty, xAPI, offline sync PWA, subgroups, mesh shaders.
Search-result numbers are unverified vendor/blog claims unless noted;
support matrices (browser/API availability) are the load-bearing facts.

## Candidates

### 1. WebGPU compute particles (lesson-scoped) — ADOPT (capped)
GPU-resident storage-buffer particles, compute pass updates, render pass
reads same buffer, no per-frame upload/readback; Rust/WGSL examples run
262,144 particles with a 32-byte uniform, and 16M claimed on desktop.
For us: adopt only as a per-lesson opt-in effect (e.g. airflow/exhaust
in turbofan, cache-line traffic in LRU) with a hard phone cap
(suggest ≤16k–32k particles, quality tier by adapter limits), seeded
deterministically in Rust, WGSL embedded via include_str!. Cost is
shader text (few KB) + GPU buffers, ~zero HTML growth. Must degrade to
current rendering where compute/storage is unavailable (WebGL2 fallback
path) and pause when hidden (already done). No JS needed.
Sources:
- https://pooya.ai/webgpu/computeparticles/
- https://www.benjaminschachter.com/blog/rust-wasm-webgpu-particles
- https://galacto.org/engineering
- https://calculator-toolbox.com/apps/learn/wgsl-webgpu/particles/
- https://www.cg.tuwien.ac.at/research/publications/2023/PETER-2023-PSW/PETER-2023-PSW-.pdf
- https://blog.csdn.net/2609_95049439/article/details/166014002

### 2. Compute fluids (SPH / PBF / MLS-MPM) — DEFER (lesson-specific only)
Real-time browser fluids are proven: SPH ~30k particles on iGPU,
MLS-MPM ~100k; Rust/wgpu PBF demo defaults 2,048, max 16,384 particles,
48 B/particle, grid neighbour search, 2–6 solver iterations, surface
pass at 65% resolution capped 960×540. That resolution/iteration
budget is exactly the phone warning: a full fluid lesson is feasible,
but as a general player feature it burns battery/GPU for decoration.
Adopt only when a lesson's subject IS fluid/flow, at PBF-lite scale
(≤8k particles phone tier, half-res surface, fixed 1/60 step, max 2
catch-up steps). Reject as ambient background effect.
Sources:
- https://pooya.ai/webgpu/computefluid/
- https://www.mysimulator.uk/blog/devlog-22-webgpu-production.html
- https://tympanus.net/codrops/2025/02/26/webgpu-fluid-simulations-high-performance-real-time-rendering/
- https://deepwiki.com/matsuoka-601/WebGPU-Ocean/6-performance-optimization

### 3. GPU-driven rendering / indirect draw — REJECT for now (revisit at scale)
Compute frustum culling + draw_indexed_indirect renders 100k+ instances
in one draw; indirect args are 16/20 B records, buffer needs
INDIRECT|STORAGE, non-zero firstInstance needs indirect-first-instance
feature. Our lessons are procedural scenes with few meshes/draw calls;
CPU draw submission is not the bottleneck, and GPU-driven adds a cull
shader, mega-buffer packing and feature-gating complexity for no
measured gain. Revisit only if a lesson needs >~10k instances of one
mesh (then pair with candidate 1). Plain instancing remains the tool.
Sources:
- https://gpujs.org/docs/fundamentals/webgpu-wgsl-and-gpu-driven.html
- https://developer.playcanvas.com/user-manual/graphics/advanced-rendering/indirect-drawing/
- https://tigerabrodi.blog/indirect-draws-in-webgpu-and-why-they-re-so-powerful
- https://www.codenow.wiki/gpu-driven-rendering/

### 4. Texture compression KTX2 / BC / ASTC in wgpu — RE-CHECK, verdict unchanged: REJECT pipeline, note feature flags
wgpu natively accepts Bc7/Astc/Etc2 formats when adapter exposes
TEXTURE_COMPRESSION_BC/ASTC/ETC2; BC = desktop, ASTC/ETC2 = phones,
KTX2+Basis transcodes at load to the native family, cutting VRAM 4–8×
vs RGBA8. But Milestone 11 already established lessons have no external
textures (procedural geometry); a Basis transcoder (WASM, worker) would
eat the 1.5 MB budget to compress nothing. New detail worth recording:
if a future lesson embeds a texture atlas, ship ONE pre-compressed
format chosen at build time is impossible (BC≠ASTC devices), so either
procedural/procedural-gradient textures or KTX2 — decide then, with the
transcoder size measured against budget first.
Sources:
- https://gpustats.obox.systems/webgpu-features
- https://docs.mint.gg/guides/wgpu-slang-shaders-and-spirv-cross-platform-webgpu-3d-pbr-guide
- https://deepraster.com/articles/ktx2-and-basis-universal-explained/
- https://docs.rs/crate/wgpu/29.0.1/target-redirect/wasm32-unknown-unknown/wgpu/struct.FeaturesWebGPU.html
- https://jream.com/de/learn/echtzeitgrafik-shader-webgpu/gpu-performance-profiling/speicherbandbreite-texturkompression-und-overdraw
- https://wandres.dev/three/n20-ktx2-y-vram/

### 5. Mesh quantization vs meshoptimizer decoder — ADOPT quantization, REJECT decoder (re-check refined)
Quantization alone (positions i16, normals i8/octahedral, UV i16) cuts a
48 B PBR vertex to ~20 B with zero decoder — GPUs read normalized int
attributes directly. Meshopt adds 30–50% over quantization but needs a
~29 KB decoder (8 KB gzipped, three.js figures) and is designed to be
gzip/brotli'd on top; our payload is already deflate-embedded, and
procedural geometry is generated in Rust, not shipped as mesh data, so
there is little mesh payload to compress. Adopt: quantized vertex
formats for any large procedural buffers (bandwidth + VRAM on phone).
Reject: meshoptimizer/Draco decoder in the single file; revisit only
with GLB import (same trigger as KTX2).
Sources:
- https://compress-glb.com/blog/draco-vs-meshopt/
- https://any3d.cc/en-US/blog/vertex-compression-basics
- https://npm.io/package/meshoptimizer
- https://github.com/bkaradzic/meshoptimizer/blob/HEAD/gltf/README.md

### 6. Shader compile caching / pipeline warmup — ADOPT (async + few variants)
Pipeline creation is WebGPU's slowest call; Chrome caches compiled
pipelines on disk (DawnWebGPUCache, ~6 MB, keyed by WGSL+state;
identical descriptor ~100× faster in one measurement), Firefox has no
persistent pipeline cache (every load recompiles; open Bugzilla issue),
macOS Metal cache sits outside the browser profile. We cannot control
the cache, but we can: create pipelines via async creation behind the
loading/status UI, keep pipeline variant count minimal (every override
value = new compile), warm up all lesson pipelines at startup instead
of first-use mid-lesson, and keep WGSL byte-identical across visits
(no timestamps/random seeds in shader text) so Chrome's cache hits.
All Rust-side, zero size cost. Highest value-per-byte item in this round.
Sources:
- https://browsergaming.com/guides/webgpu-shader-compilation-stutter/
- https://docs.wavedash.com/tutorials/shader-stutter
- https://bugzilla.mozilla.org/show_bug.cgi?id=2083378
- https://www.webcodingcenter.com/webgpu/render-pipelines-and-vertex-state--pipeline-caching-and-compilation-hints.html

### 7. Predictive preloading (Speculation Rules) — REJECT for single file, ADOPT only in hosted index if one exists
Speculation Rules prefetch/prerender next pages (eagerness levels,
Chromium-only in practice); Chrome guidance even names "next page in a
stepped process like learning a course" as a good case. But it works on
whole documents/URLs: a single self-contained lesson file has no next
document, and prerendering another 1.38 MB lesson doubles memory/CPU on
a phone for a guess. If a hosted lesson index/catalog page ever ships,
add moderate-eagerness prefetch (not prerender) for the next lesson
link there — outside the lesson file, zero budget impact.
Sources:
- https://developer.chrome.com/docs/modern-web-guidance/guides/performance/improve-next-page-load-performance
- https://speedoptimization.dev/guides/speculation-rules-prerender/
- https://www.frontend-performance.com/network-protocol-optimization/speculative-loading-and-prefetching/

### 8. Haptics (Vibration API) — ADOPT (tiny, feature-detected)
navigator.vibrate works only in Chromium on Android, after user
activation, no intensity control; Firefox removed it (v129), Safari
never shipped it and WebKit formally opposes; iOS switch-tick workaround
was closed in iOS 26.5 for scripted clicks. That still covers the
primary phone target (Android/Redmi Chrome). Adopt as ~3 lines of shell
glue: short tick on quiz correct, double-pulse on wrong, called
synchronously from the tap handler, silent no-op elsewhere, never the
sole feedback channel (visual state remains). Respect reduced-motion /
add settings toggle stored with resume state.
Sources:
- https://w3c.github.io/vibration/reports/implementation.html
- https://dev.to/wingo-ui/web-vibration-api-haptic-feedback-on-android-and-iphone-32bk
- https://docs.flarum.org/extend/haptic-feedback/

### 9. Gamepad input — ADOPT (shell poll → Rust, desktop bonus)
Gamepad API is poll-based (navigator.getGamepads() per frame), broad
desktop support, secure-context + user-gesture gate, mobile support
poor. Adopt cheaply: shell polls once per rAF only after
gamepadconnected, forwards axes/buttons (with dead zone) into the same
Rust orbit/zoom/step input path as keyboard; left stick orbit, triggers
zoom, A = play/pause, bumpers = prev/next step. Zero cost when no pad,
no JS library. Do not advertise on phone UI.
Sources:
- https://devplace.net/news/1451b1a01dae-the-javascript-gamepad-api-a-practical-guide-to-reading-controller-input
- https://games.nerdherald.com/article_gamepad-api-web-games-dev
- https://joycheck.io/how-it-works/

### 10. Gyroscope / DeviceOrientation — ADOPT opt-in only, default off
Android Chrome: no prompt on HTTPS; iOS 13+: requestPermission() from a
user gesture, absent in WKWebView; desktop fires nulls; Generic Sensor
API is Chromium-only. Adopt as an explicit "tilt to orbit" toggle
(off by default, off under reduced-motion): shell forwards
alpha/beta/gamma to Rust, Rust applies damped relative rotation with a
recenter button. Permission prompt only on toggle tap. Vestibular +
battery reasons keep it opt-in (same logic as auto-rotate rejection in
Milestone 11).
Sources:
- https://crossminiapp.com/en/blog/webview-device-sensors-runtime
- https://browserinsight.net/blog/sensor-fingerprinting
- https://wutools.com/hardware/sensors/gyroscope-tester

### 11. WebXR readiness — REJECT now, design-for-later note
Nov–Dec 2026 state: WebXR works on Quest Browser (WebGPU in WebXR from
v156), Android XR Chrome, Vision Pro Safari (VR only, WebGPU from
Safari 26.2); no WebXR on iPhone/iPad Safari or Firefox; Chrome
WebGPU-in-WebXR still behind a flag; spec is Candidate Recommendation
Draft, not a finished standard; HTTPS required. Our audience is
phone-first and the file must work from a single HTML (often file:// /
messenger-shared, not HTTPS), so XR cannot be a load-bearing path.
Reject implementation now. Cheap readiness: keep camera as a
pose-driven abstraction in Rust (already orbit-based) so a future
hosted XR shell could drive two eye poses; revisit when Chrome ships
WebGPU WebXR unflagged.
Sources:
- https://dev-turbl.pavlin.dev/blog/state-of-webxr-2026
- https://turbl.dev/blog/webxr-browser-support
- https://developer.playcanvas.com/user-manual/xr/platforms/
- https://threejsresources.com/webxr/browsers
- https://lum360.com/blog/futuro-recorridos-virtuales/

### 12. Collaborative lesson state (CRDT Yjs/Automerge) — REJECT
CRDTs give offline convergence + presence, but every production stack
needs a sync transport (WebSocket/WebRTC relay server), persistence
provider and a JS library (Yjs) or WASM blob (Automerge) — all three
break single-file/no-server/no-JS-runtime constraints, and lessons are
single-learner. The 90% use case (teacher shares "look at step 3, this
camera") is already covered by deep-link hash + share button from
Milestone 11. If multi-device progress sync is ever wanted, export/
import of the local progress JSON (candidate 17) beats a CRDT.
Sources:
- https://alivedise.github.io/frontend-engineering-essentials/yjs-and-automerge-crdts
- https://lucioduran.com/blog/crdts-local-first-software-architecture
- https://blog.hashhackers.com/blog/crdt-conflict-free/

### 13. Gamification: streaks/badges — RE-CHECK, verdict refined: REJECT streaks/XP/leaderboards, ADOPT skill badges tied to mastery
Evidence is consistent across en/de/es/fa sources: meta-analysis
(Sailer & Homner 2020) g=0.49 learning, 0.36 motivation, 0.25 behavior,
but only learning survives rigor filtering; expected tangible rewards
reduce later free-choice interest (Deci et al. 1999, 128 experiments,
d≈−0.44/−0.40, praise +0.33); badges+leaderboard lowered motivation and
exam scores over a semester (Hanus & Fox 2015); broken streaks reduce
continuation, repairable streaks soften it (Silverman & Barasch 2023);
no peer-reviewed streak-vs-no-streak trial in language apps. Milestone
11 rejected heavy gamification; Round 2 refines, not reverses: adopt
only per-skill mastery badges ("holds up on a later day" — earned via
candidate 14/15 evidence, shown in-lesson, no currency, no leaderboard,
no streak counter, no loss framing). All state local, Rust-computed,
strings in the 50-language tables.
Sources:
- https://lingofly.ai/english/blog/striki-i-nagrady/
- https://fluentcards.org/blog/gamification-language-learning-science/
- https://lessonspec.com/specs/gamification
- https://lenguami.org/wissenschaft/spielen
- https://rasht.gosafir.com/eyeopeners/gamification-in-education/
- https://studyrpg.com/es/blog/study-games

### 14. Spaced repetition (FSRS) — ADOPT FSRS-lite in Rust
FSRS (DSR model: difficulty/stability/retrievability, power-law
forgetting curve, ~19–21 weights, Anki's scheduler) has Rust
implementations (rs-fsrs / fsrs-rs) and a ~20-line core; per-card state
is two floats. For us: each quiz concept/step becomes a card; grade
from quiz outcome (Again/Hard/Good/Easy mapped from correctness+hints),
state in localStorage beside resume data, "review due" prompt on
reopen listing concepts whose retrievability fell below target (0.9).
Use default weights (no per-user optimizer — needs ~400 reviews and
adds code); no server, no JS, negligible size. This is the strongest
learning-science adopt in the round and it feeds candidate 13 badges.
Sources:
- https://dev.to/zulily_jewelry_vintage_92/building-a-15-language-fsrs-vocabulary-app-in-vanilla-js-and-exporting-real-anki-apkg-files-in-3fl7
- https://github.com/open-spaced-repetition/awesome-fsrs
- https://www.pedagogypath.com/fsrs-spaced-repetition-for-educators
- https://latorin.ir/blog/fsrs-method-explained
- https://estelledc.github.io/study/papers/fsrs-spaced-repetition/
- https://cuadernote.com/es/blog/algoritmo-fsrs-explicado/

### 15. Adaptive difficulty (BKT-lite) — ADOPT lite, REJECT IRT/DKT
Real adaptivity = skill graph + mastery model; BKT tracks P(mastery)
per skill with 4 parameters (prior/learn/guess/slip), gates at
0.90–0.95, unstable under ~10–15 observations; IRT needs calibrated
item parameters from a large test-taker pool (we have none); DKT needs
training data + ML runtime. Adopt BKT-lite in Rust: per-concept mastery
probability updated from quiz/challenge outcomes, used to (a) order
hint depth, (b) pick challenge difficulty targeting ~85% success,
(c) gate skill badges (candidate 13). Cold start = current fixed
sequence until enough observations. Pure arithmetic, local state,
50-language neutral.
Sources:
- https://www.pmsynapse.in/blog/adaptive-learning-personalization-pm-tradeoffs
- https://www.agenticbricks.com/work/adaptive-learning-algorithm
- https://deepaksood619.github.io/education/pedagogy/adaptive-learning-algorithms/
- https://media.tcdigital.jp/ai-knowledge-flow/articles/personalized-ai-education-framework/?utm_source=rss&utm_medium=feed

### 16. xAPI learning analytics — REJECT hosted LRS, ADOPT local statement log + export
xAPI 2.0 (IEEE 9274.1.1-2023) statements are actor-verb-object JSON
posted to an LRS with auth, identity (IFI) strategy and conformance
burden — a server product, incompatible with single-file/no-account.
Adopt the shape, not the stack: keep a local append-only event log in
the same actor-verb-object form (completed step, answered quiz, earned
badge) in localStorage/IndexedDB, with one-tap export (download JSON)
for a teacher/LMS to ingest. No network calls, no tracking, privacy by
construction; if a hosted deployment ever adds an LRS endpoint, the
export format is already xAPI-shaped.
Sources:
- https://staging.lmspedia.org/lrs-lms-configuration-guide/
- https://tsquare.com.tr/designing-lrs-from-scratch-statement-schemas-queries/
- https://peopleopsclub.com/glossary/learning-record-store

### 17. Offline sync PWA — RE-CHECK, verdict unchanged for PWA; ADOPT local-first progress + export/import
Background Sync is Chromium-only, needs a service worker (separate
same-origin file — impossible in single-file, Milestone 11), Safari/
Firefox need online-event fallback; IndexedDB outbox + idempotency keys
is the standard pattern where a server exists. We have no server and
the file already runs offline after load. Adopt instead: progress/
FSRS/BKT/badge state persisted locally (localStorage now, IndexedDB if
event log grows), navigator.storage.persist() request in shell, and
export/import JSON (also the multi-device "sync" and the xAPI export
vehicle). Hosted PWA wrapper remains a separate optional artifact.
Sources:
- https://vuminhhoa.com/en/blog/local-first-pwa-offline-sync
- https://www.openpwa.net/guides/offline-data-sync/
- https://himald.com.np/2026/11/offline-first-web-apps-caching-storage.html
- https://docs.pwa.web.id/en/guides/pwa-background-sync
- https://ariacoder.ir/react-pwa-field-teams-offline-guide/

### 18. Subgroups (WGSL) — DEFER
Subgroups shipped in Chrome 134 (SIMD collective ops, 2.3–2.9× in
Google Meet ML benchmarks), subgroup-size-control in Chrome 151–152;
but wgpu still treats subgroups as native-only (standard/impl
differences), so browser wgpu cannot rely on it. Only matters inside
compute kernels (candidates 1–2); design kernels workgroup-based now,
add subgroup reductions later if/when wgpu exposes it on web.
Sources:
- https://developer.chrome.com/blog/new-in-webgpu-134
- https://developer.chrome.com/blog/new-in-webgpu-151-152
- https://docs.rs/wgpu/28.0.0/wgpu/struct.Features.html

### 19. Mesh shaders — REJECT (not on web)
wgpu mesh/task shaders are experimental, full on Vulkan, passthrough on
Metal/DX12; WebGPU support is a proposal, not exposed in browsers.
Nothing to adopt for a browser single-file; procedural vertex pulling
(candidate 1 pattern) covers the same ground on web.
Sources:
- https://wgpu.rs/doc/wgpu/struct.Features.html
- https://factory.com/open-source-wikis/wgpu?page=features%2Fmesh-shading.md
- https://sparkles-docs.pages.dev/research/rhi/wgpu

## Summary table

| # | Candidate | Verdict |
|---|---|---|
| 1 | Compute particles (capped, lesson-scoped) | ADOPT |
| 2 | Compute fluids SPH/PBF | DEFER (fluid-subject lessons only) |
| 3 | GPU-driven / indirect draw | REJECT now |
| 4 | KTX2/BC/ASTC pipeline | REJECT (re-check, unchanged) |
| 5 | Vertex quantization / meshopt decoder | ADOPT quantization / REJECT decoder |
| 6 | Async pipeline warmup, few variants, stable WGSL | ADOPT |
| 7 | Speculation Rules preloading | REJECT in file (hosted index only) |
| 8 | Haptics vibrate | ADOPT |
| 9 | Gamepad | ADOPT |
| 10 | Gyroscope tilt | ADOPT opt-in |
| 11 | WebXR | REJECT now |
| 12 | CRDT collaboration | REJECT |
| 13 | Streaks/XP/leaderboards vs skill badges | REJECT former / ADOPT badges |
| 14 | FSRS spaced repetition (lite, Rust) | ADOPT |
| 15 | Adaptive difficulty BKT-lite / IRT | ADOPT lite / REJECT IRT |
| 16 | xAPI LRS / local statement log+export | REJECT LRS / ADOPT local |
| 17 | PWA offline sync / local-first+export | REJECT PWA / ADOPT local |
| 18 | Subgroups | DEFER |
| 19 | Mesh shaders | REJECT |

Top adopt candidates (value per byte / phone cost):
1. Async pipeline warmup + minimal variants + byte-stable WGSL (#6) —
   zero size, fixes first-frame stutter, helps Firefox most.
2. FSRS-lite review scheduling in Rust (#14) + BKT-lite mastery (#15)
   + skill badges (#13) as one local learning-state layer — small code,
   no server/JS, directly improves retention across all 50 languages.
3. Capped compute particles (#1) for flow/traffic lessons — shader-text
   cost only, big visual payoff, phone-capped.
4. Haptics (#8) + gamepad (#9) + opt-in gyroscope (#10) shell inputs —
   a few lines each, feature-detected, no budget impact.
5. Quantized vertex formats (#5) for large procedural buffers.
