# Visualize -> Rust: porting ledger

Method: rust-anything (erkamyaman/rust-anything) — record the original's
behaviour first, port one slice at a time, replay the same inputs against
Rust, gate on held-out inputs, never memorise recorded answers.
Upgrade source: Rust-WebGPU-Projects.pdf (wgpu 31.0.1 ecosystem snapshot,
25 Dec 2026).

## Source inventory (Visualize v4.0.0 @ b4811cf, counted 2026-12-27)

| Part | Files | Lines | Rust target |
|---|---|---|---|
| src/**/*.ts | 92 | 26,663 | viz-core, viz-geometry, viz-diagram, viz-render |
| src/**/*.mjs | 39 | 6,936 | viz-core, viz-compiler, viz-review, viz-mcp |
| src/**/*.css | 8 | 2,076 | viz-render UI (egui/glyphon), no CSS |
| scripts/**/*.mjs | 74 | 12,538 | viz-cli (one binary) |
| examples/**/*.mjs | 101 | 30,064 | lessons/ (Rust lesson crates) |
| test files | 83 | — | cargo test + golden replay vs original |

## Stack chosen from the PDF (not from habit)

- **wgpu 31** — pure-Rust WebGPU; WebGPU in browser, WebGL2 fallback,
  Vulkan/Metal/DX12 native. Replaces Three.js + GLSL with WGSL.
- **winit** — native window/input twin of the browser player.
- **glyphon** — 2D text on wgpu (callouts, captions); Persian shaping via cosmic-text.
- **lyon** — 2D tessellation for Engine C instruments.
- **encase** — WGSL-correct uniform buffer layout.
- **egui (egui-wgpu)** — controls/dock/evidence panel, same code native+web.
- Rejected: Bevy (full ECS engine, wrong weight for a lesson player),
  vello (keep as later 2D upgrade), rust-gpu (shader-in-Rust, immature),
  Burn/CubeCL (only if on-device TTS inference is adopted).

## The one honest boundary

"100% Rust" = 100% of application code. A browser file unavoidably contains
generated wasm-bindgen JS glue, an HTML shell, and WGSL shaders. No
hand-written JS/TS/CSS remains. Native builds are pure Rust + WGSL.

## Phases (each gated: cargo test + replay vs original + screenshot check)

- [x] P0 Foundation: workspace, viz-core contracts/validation/router/palette,
      viz-geometry loft+airfoil, viz-diagram strip+arc, viz-cli route. Tests green.
- [~] P1 viz-render (2026-12-27): wgpu 31 device + surface-format pipelines,
      GGX PBR clay (recorded palette/lights/camera replay-gated), MSAA 4x,
      ACES 1.06, volumetric WGSL air+plume, headless PNG proof on llvmpipe
      Vulkan (shots/turbofan-{light,dark}.png). REMAINING: GTAO-equivalent
      post, combustor/mist/ribbons, shadows, 9 procedural finishes, edge lines.
- [~] P2 Player (2026-12-27): viz-player state + egui chrome (native/
      headless, shots/player-{light,dark}.png) AND phone wiring in viz-web.
      egui-wgpu 0.38 pins wgpu 30 (incompatible with wgpu 31) and egui's
      text stack added ~2.4 MB WASM, breaking the phone budget, so the
      phone file uses viz-render::hud (fontdue glyph atlas, 36 KB subset
      font) over the same Player state/model: top bar, Interactive/Studio,
      Play (6 s/step), 7 steps+captions, Airliner/Fighter variants,
      throttle+bypass sliders driving scene width/air/plume via uniforms,
      telemetry, challenge verdict, Evidence drawer, light/dark, orbit
      drag/pinch on open canvas only. Turbofan sim ported verbatim from
      model.mjs (fan push 35/80/83, turbine 55/80/82, squeeze 30 replay-
      gated + held-out cases). REMAINING: narration playback, callouts,
      winit native twin, keyboard.
- [~] P3 viz-compiler proof (2026-12-27): viz-web WASM (release 2,834,925 B
      after wasm-bindgen) + generated glue inlined base64 into one offline
      HTML (3,887,218 B, gzip 1,414,361 B), SHA-256 sealed, zero external
      refs. REMAINING: browser runtime verification, asset/voice embedding,
      wasm-opt size pass.
- [x] P4 viz-cli full (2026-12-27): route/new/build/check/review/publish/
      version, all real, --help + exit codes + integration tests. Lesson =
      lessons/<slug>/{lesson.json,model.rs,scene.rs,.sources/}; manifest
      JSON hand-rolled in viz-core (no serde in phone WASM), embedded in
      the HTML and parsed by viz-web at runtime — one shared player for
      every lesson. check gates: validation, evidence status, model/
      challenge outputs, size ≤1.5 MB, fetchable-external-refs scan,
      status-bar/deflate-raw/init-transform/digest, headless light+dark
      screenshots with non-blank gate. REMAINING: usage accounting, MCP
      server (read-only lesson inspection).
- [x] P5 Voice (2026-12-27): device SpeechSynthesis via web-sys from
  Rust, 50-language voice selection by lang tag, play/pause/step sync,
  localized mute, captions remain. Zero embedded bytes; quality depends
  on device voices (documented, references/voice.md). Offline embedded
  TTS rejected on phone budget.
- [ ] P6 Lessons: port all examples (turbofan first = golden reference),
      each replay-gated against its original HTML behaviour.
- [~] P7 Skill packaging (2026-12-27): SKILL.md at repo root (repo IS the
      skill folder), references/ (7 docs, 747 lines: engine-a/c, evidence,
      voice, verification, phone-budgets, lesson-format), templates in
      crates/viz-cli/templates, gallery in docs/ regenerated by
      `visualize publish`, CI/Pages/release workflows ready. REMAINING:
      owner creates the public GitHub repo (Muse app cannot), then push
      + enable Pages.

## Upgrades over the original (the "several levels" list)

1. One native binary + WASM player; no Node, no npm, no 130 MB install.
2. WebGPU compute: volumetric flow/fluid on GPU compute shaders, not fragment fakes.
3. Same lesson runs native (winit) and web from one codebase.
4. Guardrails are types/errors, not prose (validate() in viz-core).
5. Deterministic sim: bit-exact native<->WASM, replay-gated ports.
6. Persian/RTL first-class (cosmic-text shaping), not an afterthought.
7. Evidence/review digests sealed in the compiler, tamper-evident.

## Progress log

- 2026-12-27 P1-P3 skeleton: workspace 8 crates, 2,162 lines Rust,
  18 tests green (`VK_ICD_FILENAMES=/tmp/mesa/lvp_icd.json cargo test
  --workspace`; headless GPU test needs a Vulkan ICD — lavapipe .deb
  extracted to /tmp/mesa because apt lists are empty in this VM).
  Recorded-behaviour corrections vs P0 palette: spatial clay is
  #f1f0ea/#d6d4cc/#9b9991, graphite #4b4e54 (diagram tokens differ);
  default camera is ORTHOGRAPHIC frustum 7.5, fov 26 telephoto only;
  rim light light-theme intensity 0.52 (not 0.55 ctor).

## Blank-page fix (2026-12-27, owner's Redmi: white page)
Root cause class: `Instance::default()` locks onto WebGPU when
`navigator.gpu` merely exists, even if no adapter can be created (wgpu's
own documented trap); error propagated with no UI -> blank paper page.
Fixes: `new_instance_with_webgpu_detection` (real adapter probe, WebGL2
fallback), backend-correct limits (webgl2 defaults on GL), MSAA sample
count queried from adapter (was hard-coded 4), canvas sized to screen,
on-page `#viz-status` diagnostics + panic/error display in shell.
Rebuilt: WASM 2,868,943 B, HTML 3,934,606 B, 18 tests green.
Phone re-test pending — status bar shows backend or exact error.

## Phone-crash fix (2026-12-27: image appeared, phone crashed, not live)
Causes: per-frame recreation of MSAA/depth textures + all buffers,
full-DPR resolution, 3.93 MB HTML (raw WASM base64).
Fixes: FrameCache (GPU resources built once; per-frame = uniform writes
+ draws), DPR cap 1.5 + max dimension 1440, opt-level=z wasm profile,
png encoder out of the web build, deflate-compressed WASM embedded
(DecompressionStream). Result: WASM 2,216,721 B, HTML 1,146,825 B
(was 3,934,606). Phone re-test pending.

## Phone-verified live (2026-12-27 17:54 Tehran)
Owner screenshot: turbofan renders live on his Redmi (after init-name,
deflate-raw and per-frame-allocation fixes). Orbit was missing -> added
same turn: one-finger/mouse drag rotate, pinch/wheel zoom, polar clamp
from original camera.ts, touch-action:none. HTML 1,153,094 B.

## Playable lesson gate (2026-12-27 evening)
- WASM 2,410,904 B, single-file HTML 1,266,843 B (budget ~1.5 MB kept;
  egui build was 2.33 MB HTML and was rejected for the phone file).
- 22 tests green, workspace 4,118 lines Rust.
- Headless player shots: shots/player-light.png (94,299 B),
  shots/player-dark.png (105,555 B), llvmpipe, step 4/7, telemetry
  Bypass 8:1 / Fan push 80% / Core jet 20% / Squeeze 26x / To shaft 80%.
- NOT phone-verified yet: owner must open dist-web/turbofan.html and
  confirm lesson chrome + sliders + orbit on his Redmi.

## Skill-first correction + P4 gate (2026-12-27 evening)
Owner: the jet lesson is not the product, the SKILL is. Turbofan demoted
to golden-reference example. Generality proof: LRU cache (Engine C)
scaffolded/built/checked/reviewed/published end to end through the CLI —
1,282,793 B HTML, all check gates green (evidence draft WARN: 1 unpinned
claim), headless light/dark strip screenshots. Turbofan rebuilt through
the same pipeline: 1,284,671 B (same player WASM sha as LRU; manifest
differs). Gallery now 2 lessons. 32 tests green (was 22), 6,881 lines
Rust+references. viz-web is lesson-generic: parses embedded manifest,
AnyModel dispatch (turbofan/lru/generic), diagram strip via HUD items.
Phone constraints unchanged; LRU file NOT phone-verified yet.

## 50 languages + any-format ingest (2026-12-27, owner order)
- i18n core (viz-core::i18n): exactly 50 main world languages by speaker
  count, no near-duplicate slots (no ms/hr/da/nb); Persian = Iranian
  Persian fa-IR / فارسی (ایران), Iranian-Persian UI strings, RTL.
  13 UI strings x 50, all non-empty (tested); RTL set exactly
  {ar, fa-IR, he, ps, ur}. `visualize langs`; manifest `lang`;
  `new/build/ingest --lang` (fa normalizes to fa-IR); player chrome
  localized, dock/top-bar/sliders/evidence mirror in RTL.
- Fonts: per-script Noto subsets embedded in HUD — Latin 78K, Arabic
  78K, Cyrillic/Greek 45K, Hebrew 9K (assets/FONTS.md). Arabic shaping
  implemented in hud.rs (joining forms, lam-alef, ZWNJ, RTL visual
  order, digit clusters) — glyphon/cosmic-text rejected for phone file:
  egui text stack precedent was +2.4 MB WASM; subset+shaper costs
  ~+140 KB HTML and keeps every lesson ≤1.5 MB. Other scripts (Han,
  Devanagari, Bengali, Telugu, Tamil, Hangul, Gujarati, Kannada,
  Malayalam, Odia, Gurmukhi, Thai, Ethiopic, Myanmar, Khmer, Sinhala,
  Japanese) registered + UI strings ready; subset hook = one subset
  file + hud::FONTS row, gated by check's glyph-coverage test.
  lyon rejected: Engine C strip/arc tessellation already in
  viz-diagram + HUD polygons (callout leaders) at zero dep cost.
  encase rejected: uniform layouts hand-checked bytemuck structs,
  replay-tested; dep would only add WASM. Callouts implemented via
  Camera::project + hud::callout_items (step accents, ≤2, RTL-aware).
- Persian proof gate: lessons/lru-cache-fa (Iranian Persian content,
  RTL chrome) built 1,423,367 B, check all gates green incl. glyph
  coverage; headless screenshot shots/lru-cache-fa-light.png shows
  shaped Persian, mirrored strip/dock. NOT phone-verified yet.
- Ingest: `visualize ingest` txt/md/html/csv/json/pdf(lopdf)/
  docx/pptx/epub(zip+quick-xml), CLI-only deps (phone WASM untouched).
  Extract -> detect language (script+letters+stopwords, 24 cases
  tested) -> route engine -> 5-7 steps from source structure ->
  generic control/telemetry/challenge -> claims pinned to source
  SHA-256. 9 format fixtures proven in tests (183 B-1,888 B).
  Honest boundary: faithful structured draft; refine model/scene for
  full 3D fidelity. PDF text-layer only, no OCR.
- All lessons rebuilt through shared player: turbofan 1,424,923 B,
  lru-cache 1,423,045 B, lru-cache-fa 1,423,367 B (budget 1,572,864).
  Gallery regenerated with 3 lessons. 57 tests green (was 32).

## Residual completion + 100M scenarios (2026-12-27)
All AUDIT-REPORT residuals completed: whole-package digest seal,
ingest fidelity, UI allocation caching (counter-proven 0 steady-state),
UAX#9 core bidi + ur/ps joining + Indic/Thai shaping, strict manifest
types, deep-link percent-encoding, atlas-overflow gate, 14 per-lesson
Noto font packs + Han/Japanese/Hangul device-font rasterization,
P5 voice, build sandbox, egui atlas-growth fix. All-50-language
scaffold+check sweep 50/50 green. Lessons fa 1,441,059 B / en
1,440,737 B / turbofan 1,442,615 B, check green, gallery regenerated.
Scenario round 301: 100,320,000 executed, 0 violations, 2,898.3 s.
74 tests green, clippy 0, fmt clean. Phone verification + GitHub repo
creation remain the owner's steps; neither claimed here.
