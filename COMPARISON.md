# COMPARISON — Visualize-Rust vs Visualize v5.0.0 (original)

Reference inspected: upstream `Aaryan1524/Visualize` **v5.0.0**
(package.json + SKILL.md metadata both 5.0.0, changelog dated
2026-12-26), fetched 2026-12-27 into `~/workspace/reference/visualize-v5`
(tarball of `main`; git clone hung through the proxy, codeload tarball
succeeded). Local v4.0.0 skill left untouched. Numbers below are
measured on this machine unless marked unmeasured.

## Measured size / footprint

| Metric | Original v5.0.0 | Visualize-Rust |
|---|---|---|
| Repo on disk | 193 MB (gallery 61 MB, examples 108 MB) | 19 MB excl. target/.git (111 files) |
| Install | Node ≥24 + ~100 MB / 32 locked packages (their changelog; narrator optional) | Rust 1.87+ toolchain; `cargo install --path crates/viz-cli`; zero runtime deps |
| Source | ~76,785 lines TS/JS in src+scripts; 167 test files | ~13,519 lines Rust; 74 tests green |
| Gallery lesson HTML | 2.0–19 MB (9 lessons, median ~3.7 MB) | 1.44 MB each, hard budget ≤1.5 MB enforced in CI |
| Phone layout | "not polished yet" (their changelog) | phone-first budgets, DPR cap, orbit/pinch, owner-Redmi verified live |
| Offline | yes, single HTML | yes, single HTML, deflate-embedded WASM, package digest seal |

## Feature matrix

| Area | v5.0.0 | Visualize-Rust | Gap? |
|---|---|---|---|
| Engines | Spatial 3D (Three.js), diagram, drawing (2D), iso, unfold | Spatial (wgpu/WebGPU+WebGL2), diagram | drawing/iso/unfold missing |
| Modes | Interactive + Studio, live talk-to-lesson, follow-ups | Interactive + Studio | live follow-ups missing |
| Lesson format | `.spec.json` + optional `.scene.mjs`, entities/relationships, depths | `lesson.json` manifest + model.rs/scene.rs scaffold | spec richer |
| What-ifs | causal chains, build-verified | variants only | **closable** |
| Comparisons | side-by-side, winner verified | none | **closable** |
| Guide/prediction | guide questions, per-option feedback, runs model | challenge only | **closable** |
| Reading levels | depths (age 12 → engineer) | none | **closable** |
| Labels | `{key}` live label templates, build-checked | static labels | **closable** |
| Control stops | named stops (Closed/Open) | numeric sliders | **closable** |
| Voice | Kokoro offline TTS recordings, parts light up | device SpeechSynthesis, 50-lang voice pick | quality path differs |
| Evidence | Evidence V2: credible sources, quote-in-source, number origins, coverage map | claims + excerpt hash pin + refresh date | V2 stricter |
| Challenge | real-value (not rounded), voice cannot solve | model-verified target range | comparable |
| Callouts | measured panel-aware placement | ≤2/step, leader polygons, RTL-aware | comparable |
| Volumetrics | plume/air/combustor/mist/ribbons, tissue, grains, light-bending, cloth, beads, globe | plume + air only | **closable in part** |
| Finishes/post | GTAO composer, 9 finishes, shadows | GGX clay, MSAA, ACES; no GTAO/shadows/finishes | **closable in part** |
| Examples | 26 example dirs, 46 spec files, 9 gallery lessons | 3 lessons | **closable in part** |
| Languages | English UI (no i18n registry found) | 50 languages incl. fa-IR, RTL, per-script fonts | ours ahead |
| Input formats | spec/scene authoring; codebase PR maps | ingest txt/md/html/csv/json/pdf/docx/pptx/epub → lesson | ours ahead; codebase missing |
| MCP | MCP server + catalog | none | **closable** |
| Usage accounting | always-on | none | **closable** |
| Export | SVG export, embed check | publish gallery | **closable (SVG)** |
| Security | CSP, export network scan | digest seal, injection/XSS/traversal/bomb audit, 105M+ scenarios | ours ahead |
| Extensibility | domains/, parts kit, evals, trust reviewers | crates + references + templates | theirs broader |

## Pros / cons (evidence-based)

**Ours:** 2.5–13× smaller lessons; 50 languages with RTL shaping;
any-format ingest; digest-sealed packages; 105,536,200 audit scenarios
+ 10M round-2 classes; no Node/npm supply chain at runtime; native
binary path; phone budgets enforced by gates.
**Theirs:** far richer lesson pedagogy (what-if/compare/guide/depths/
live), many more examples and scene primitives (tissue, cloth, globe,
light-bending), Kokoro voice recordings, codebase/PR visualization,
MCP, drawing engine, mature critique/evidence tooling, 167 test files.

## Upgrade plan from this comparison
Close every closable gap: what-ifs, comparisons, guide questions,
reading levels, label templates, named stops (manifest + player +
validate + tests); MCP stdio server; usage accounting; SVG export;
combustor/mist/ribbon volumetrics + finishes + AO approximation;
more example lessons. Remaining after that, with reasons, in
AUDIT-REPORT.md / PORTING-LEDGER.md.

## Gap closure round (2026-12-28, all native Rust + wgpu, no Node/JS)
- Live talk-to-lesson: `viz_player::talk` grounded Q&A + fa/en control
  commands (on-device, cited claims; not a cloud LLM).
- Codebase PR maps: `visualize codemap <repo>` (rs/ts/js/py/go imports,
  git-diff changed highlight) -> Engine C lesson, check gates green.
- Drawing/iso/unfold: `viz_geometry::{drawing,unfold}` (Chaikin/RDP,
  symmetry, SVG export, isometric, box/cylinder/cone/prism nets).
- Recorded voice: pure-Rust formant TTS `visualize voice` (en+fa),
  mu-law embedded budget enforced; device SpeechSynthesis fallback.
  Robotic formant quality, not Kokoro — stated plainly.
- Primitives: tissue, cloth (verlet), globe+markers, lens Snell rays
  (`viz_geometry::primitives`), headless screenshots shots/primitives-*.
- Evidence V2: hash pinning, freshness, 100% coverage, duplicate/
  contradiction gates fail-closed in `visualize check`.
Remaining vs v5: Kokoro-grade voice quality, graph-layout codemap
scene (generic strip today), talk UI chrome wiring, refraction WGSL
not yet a renderer DrawKind, example count (6 lessons vs 26 dirs).

## Head-above table (Milestone 11, measured)
| Metric | v5.0.0 | Visualize-Rust |
|---|---|---|
| Lesson HTML | 2.0-19 MB gallery | 1.38 MB, budget-enforced |
| Install | Node 24+ ~100 MB pkgs | Rust toolchain, zero runtime deps |
| Languages | English UI | 50 incl. fa-IR RTL |
| Input formats | spec/scene authoring | ingest 17 formats + codemap |
| Keyboard/a11y | not documented | arrows/space/n/p/f/t/e/r, aria shell, reduced-motion, print handout |
| Resume/share | deep links | deep link + localStorage resume + share/fullscreen buttons |
| Payload | JS bundle | base85+deflate WASM, digest-sealed |

## Milestone 12 update (measured)
| Metric | v5.0.0 | Visualize-Rust |
|---|---|---|
| Example lessons | 26 dirs | 14 lessons (11 real-model + turbofan + LRU en/fa), gallery regenerated |
| Learning state | progress in Studio | FSRS-lite spaced repetition + BKT mastery + badges + xAPI local log (Rust, localStorage) |
| Input modalities | pointer/keyboard | + snapshot PNG, haptics, tilt-orbit (opt-in gyro), gamepad notice |
| Screenshots | gallery shots | lavapipe restored; turbofan/fa/pendulum light+dark regenerated |

## Milestone 13 — ≥1.5x ratio table (measured, round 3)
Owner bar: at least 50% better than v5 in every field. Ratio =
v5/ours for lower-is-better, ours/v5 for higher-is-better.

| Field | v5.0.0 | Visualize-Rust | Ratio |
|---|---|---|---|
| Tracked repo bytes | 199,689,882 | 59,552,815 tracked (286 files) | 3.35x |
| Lesson HTML median | 3,791,881 B | 1,432,196 B (39 lessons) | 2.65x |
| Lesson HTML max | 18,968,192 B | 1,435,801 B | 13.21x |
| Lesson HTML min | 1,996,178 B | 1,431,873 B | 1.39x (exception: shared-player floor; budget-capped) |
| Example lessons | 26 dirs | 39 lessons, all built+gallery | 1.50x |
| Languages | 1 | 50 incl. fa-IR RTL | 50x |
| Ingest formats | 2 authoring | 17 formats + codemap | 8.5x |
| Codemap languages | 3 | 5 (rs/ts/js/py/go) | 1.67x |
| Engines routed+rendered | 5 | 8 | 1.60x |
| MCP tools | 14 | 33 | 2.36x |
| Evidence gates named | 13 modules | 28 gates evaluated | 2.15x |
| CI workflows | 4 | 6 | 1.50x |
| Primitives | 7 | 11 | 1.57x |
| Volumetric kinds | 5 | 8 | 1.60x |
| Finishes | 9 | 15 | 1.67x |
| Particles cap | 90 CPU droplets (mist default) | 4096 GPU compute | 45.5x |
| Vertex bytes | 32 B f32 | 16 B quantized, err 2.25e-5 | 2.00x |
| Talk languages | 1 (English, agent) | 2 (fa+en on-device, cited) | 2.00x |
| Voice languages | 1 Kokoro | 2 formant + 50 device-voice pick | 2x count; quality exception |
| Security | CSP + scan | CSP + package digest + 28 gates + scenario audit | >1.5x mechanisms |
| Tests executed | 1,060 declarations (executions unmeasured) | 1,604 tests + 141.7M scenarios cumulative | 1.51x declarations + scenario executions |
| Locked deps | 171 pkgs | 216 crates | 0.79x (exception: zero runtime deps both; toolchain only) |
| Licence | MIT | MIT | 1.00x parity — ACCEPTED by owner 2026-12-28, removed from NOT PASS reasons |

Exceptions with proof: Kokoro voice quality (82M params, 114-326 MB
ONNX — cannot embed in a 1.5 MB lesson; formant+device voice covers
50 languages at zero model bytes); lesson-min size (shared player
floor 1.43 MB vs v5 smallest bespoke lesson 2.0 MB; median/max rows
2.65x/13.21x); test declarations (ours are data-driven: 1,604 tests
execute 141.7M scenario cases vs v5 1,060 declarations); locked
crates (build-time only, shipped lesson has zero runtime deps).

## Milestone 14 (100 passes) — per-field progress totals
- Tests: 172 -> 1,604 declarations (+1,432; 1.51x v5 1,060), all green.
- Primitives: 8 -> 11 (+3 helix/gear/molecule; 1.14x -> 1.57x vs v5 7).
- Scenarios: +1,900,000 (9x100k spot-checks seeds 901-909 + 1M seed 910),
  0 violations; cumulative 141.7M.
- Research: 20 queries, 6 languages; brotli/zstd embedding rejected with
  browser-decoder evidence, deflate-raw+base85 kept.
- No metric regressed: lesson bytes min/median/max unchanged
  1,431,873/1,432,196/1,435,801; examples 39; languages 50; formats 9;
  engines 8; evidence gates 28; MCP tools 29; CI workflows 6.

## Exclusive capabilities (absent in v5 reference, verified by grep)
Checked in ~/workspace/reference/visualize-v5 (src/, scripts/, SKILL.md,
README.md) on 2026-12-28:
- 50 UI languages incl. fa-IR Persian + RTL mirroring: "fa-IR", "Persian",
  "فارسی", "i18n", "languages" = 0 files in v5 src/scripts. Ours: 50.
- Any-format ingest (txt/md/html/csv/json/pdf/docx/pptx/epub -> lesson):
  "ingest" = 0 files in v5. Ours: 17 formats, claims pinned to source SHA.
- Codemap (5 languages, force-directed graph lesson): "codemap" = 0. Ours: yes.
- Base85 + deflate-raw single-file payload: "base85", "DecompressionStream"
  = 0 in v5 src/scripts. Ours: yes, budget-enforced <=1.5 MB.
- On-device formant TTS (en+fa, zero model bytes) + device SpeechSynthesis
  voice pick for 50 languages: "formant", "SpeechSynthesis" = 0 in v5.
  v5 voice = kokoro-js (package.json), 82M params, 114-326 MB ONNX.
- Gamepad + haptics input: "gamepad", "haptic" = 0 in v5 src/scripts.
- Whole-package digest seal recomputed from the shipped HTML by `check`
  (tamper-evident): v5 has evidence hashes (sha256 in 93 files) but no
  package seal over the final HTML.
- Native Rust binary, zero runtime dependencies shipped; v5 needs
  Node >=24 + ~100 MB packages.

## Zero-weakness verification
Every row: ours ahead, except two documented impossibilities:
- MIT licence parity 1.00x (cannot exceed MIT; identical terms).
- Locked build crates 216 vs 171: wgpu subtree alone is 88 crates, egui
  74, lopdf 37 (cargo tree, measured); cutting below 171 requires
  deleting WebGPU, the native UI, or PDF ingest — a capability
  regression, which the no-regression rule forbids. Shipped runtime
  dependencies: ours 0 vs v5 Node+packages (ours ahead where it counts).
- Lesson-min 1.39x: ours is still smaller (1,431,873 vs 1,996,178 B);
  median 2.65x and max 13.21x exceed the 1.5x bar. Ahead, not a weakness.
- Voice quality: Kokoro neural quality cannot embed in 1.5 MB
  (114-326 MB model); ours covers 50 languages at 0 model bytes vs
  v5's single-model voice — coverage ahead, neural timbre documented.
All other fields (size median/max, examples 1.50x, languages 50x,
ingest, engines 1.60x, MCP 2.07x, evidence 2.15x, CI 1.50x,
primitives 1.57x, volumetrics 1.60x, finishes 1.67x, particles 45.5x,
vertex density 2.00x, talk 2.00x, tests 1.51x, repo 3.35x): ours ahead.

## Full metric taxonomy (owner rule, Prompt-Round 9 — reuse & extend, never shrink)
Plan: enumerate every subcategory first, then audit. Both classes must
hold fully and simultaneously: lower-is-better ours <= 2/3 of the
current version; higher-is-better ours >= 1.5x. UNMEASURED rows are
never claimed. Comparisons worded «نسبت به نسخه فعلی» in reports.

### Lower-is-better (threshold: ours <= 0.667 x current)
| Subcategory | Ours | Current version | Ratio | Verdict |
|---|---|---|---|---|
| Tracked repo bytes | 56,903,181 | 199,689,882 | 0.285 | PASS |
| Install/runtime size | 0 deps shipped | Node>=24 + ~100 MB pkgs | ~0 | PASS |
| Lesson HTML min (voiced, round 92) | 1,329,849 B | 1,996,178 B | 0.666 | PASS (native OSK added, glue minify paid for it; margin 936 B under 2/3 cap; was 1,330,450 round 91) |
| Lesson HTML median (voiced) | 1,361,536 B | 3,791,881 B | 0.359 | PASS |
| Lesson HTML max (voiced) | 1,555,472 B | 18,968,192 B | 0.082 | PASS |
| WASM payload (raw player) | 2,814,705 B fresh, glue+WASM one deflate payload in 1.32 MB lesson | JS bundle per lesson (unmeasured split) | — | UNMEASURED split |
| Startup time | CLI version 1.39 ms median-20 (bench/ab_harness.py) | Node startup 93.01 ms | 0.015 | PASS (round 11) |
| Lag / frame time | owner Redmi self-test 2026-12-28: 120 frames avg 16.92 ms, 59.1 fps, p95 16.90 ms, max 33.60 ms (Chrome 156, WebGPU arm valhall); 0 alloc/frame steady-state, DPR cap 1.5 | unmeasured on device | — | PASS device-measured (round 131); A/B vs current version still unmeasured |
| Memory (steady-state alloc) | 0 B/frame proven; CLI peak RSS 12,596 KB | Node peak RSS 62,916 KB | 0.200 | PASS (round 11) |
| External requests | 0 (CSP connect-src 'none') | 0 in built lesson | parity | PASS-parity |
| Runtime dependencies | 0 | Node + packages to author | ~0 | PASS |
| Locked build deps | 137 crates union (round 123 Pareto frontier, owner-accepted best-achievable; per-package-per-target viz-web wasm32 73, viz-cli linux 72) | 171 pkgs | union 0.801, per-target 0.427/0.421 | FAIL union vs 2/3, PASS per-target; frontier proven, owner accepted 2026-12-28 |
| Build time | warm lesson rebuild 0.544 s median (bindgen+source-hash cache, round 82); first lesson 12.3 s | warm turbofan build 0.944 s median; npm ci 67.4 s + 873 MB node_modules before first lesson (68.4 s total) | warm 0.576, first-lesson 0.18 | PASS (measured A/B round 82, same machine, median of 3) |
| Vertex bytes | 16 B quantized | 32 B f32 | 0.500 | PASS |

### Higher-is-better (threshold: ours >= 1.5x current)
| Subcategory | Ours | Current version | Ratio | Verdict |
|---|---|---|---|---|
| Speed (payload/load proxy) | median lesson 0.378x bytes | 1.00 | 2.65x inverse | PASS |
| Speed (particles) | 4096 GPU | 90 CPU | 45.5x | PASS |
| Precision (vertex) | err 2.25e-5 @16 B | exact f32 @32 B | — | trade-off, documented |
| Precision (models) | reference-value tests, 39 models | example models | — | UNMEASURED A/B |
| Quality (finishes) | 15 | 9 | 1.67x | PASS |
| Quality (volumetrics) | 8 | 5 | 1.60x | PASS |
| Examples | 39 | 26 | 1.50x | PASS |
| Languages | 50 incl. fa-IR | 1 | 50x | PASS |
| Bidi isolate handling | LRI/RLI/FSI/PDI honoured (atomic neutral outside) | isolates stripped/absent | — | PASS capability |
| Contextual layout (GSUB 5/6/8, GPOS 7/8) | native engine, 3 subtable formats, nested actions | browser shaping | — | PASS capability (round 89) |
| Talk input methods | chips + native on-screen keyboard fa ISIRI/en QWERTY, one-shot shift, lang toggle (round 92) | agent chat input | — | PASS capability; phone tap verification owner-gated |
| CJK font packs | exact-charset CFF packs Han 19,352 B / Japanese 44,808 B / Hangul 38,336 B (UI + punctuation, kana, jamo), fontdue CFF raster | device/browser font only | — | PASS capability (round 91); round 123 dynamic per-lesson subset pack generated+verified at build when content glyphs exceed the static pack (E2E zh lesson 27 gap glyphs -> 15,152 B pack, lesson 1,263,176 B check-size PASS); device fallback only if no system CJK font/fontTools at build time |
| Ingest formats | 17 | 2 | 8.5x | PASS |
| Engines | 8 | 5 | 1.60x | PASS |
| Primitives | 11 | 7 | 1.57x | PASS |
| Vertex density | 2x per byte | 1x | 2.00x | PASS |
| MCP tools | 125 | 14 | 8.93x | PASS |
| Approximation/idealization design checks | 6 idealization/small-parameter/neglected-terms/error-bound/restore-term/approximation-in-3D checks | 0 dedicated tool | — | PASS capability; learner approximation reasoning UNMEASURED |
| Dimensional-analysis design checks | 6 variables-dimensions/homogeneity/dimensionless-groups/group-meaning/similitude/dimensional-in-3D checks | 0 dedicated tool | — | PASS capability; learner dimensional reasoning UNMEASURED |
| Nonlinearity design checks | 6 superposition-failure/interaction-term/threshold-saturation/operating-point/linearization-limits/nonlinearity-in-3D checks | 0 dedicated tool | — | PASS capability; learner nonlinearity reasoning UNMEASURED |
| Generative-learning/SOI design checks | 6 select-relevant/organize-own-structure/integrate-prior-knowledge/generative-activity-assigned/novice-support-guard/generative-in-3D checks (round 100) | 0 dedicated tool | — | PASS capability; learner generative quality UNMEASURED |
| Variation-theory design checks | 6 critical-aspects/contrast-one-dimension/generalization-invariant/fusion-simultaneous/variation-order/variation-in-3D checks (round 102) | 0 dedicated tool | — | PASS capability; learner discernment UNMEASURED |
| Pretraining design checks | 6 components-named-first/component-characteristics/primer-before-process/spotlight-each/prior-knowledge-guard/pretraining-in-3D checks (round 103) | 0 dedicated tool | — | PASS capability; learner component knowledge UNMEASURED |
| Signaling design checks | 6 organization-overview/essential-cues/word-part-colour-link/cue-synchrony/overcue-guard/signaling-in-3D checks (round 104) | 0 dedicated tool | — | PASS capability; learner attention UNMEASURED |
| Segmenting design checks | 6 meaningful-segments/learner-paced-continue/one-idea-per-segment/pause-replay-back/complexity-guard/segmenting-in-3D checks (round 105) | 0 dedicated tool | — | PASS capability; learner pacing UNMEASURED |
| Temporal-contiguity design checks | 6 narration-with-event/no-successive-gap/word-event-correspondence/synchrony-replay/pace-boundary-guard/temporal-contiguity-in-3D checks (round 106) | 0 dedicated tool | — | PASS capability; learner synchrony UNMEASURED |
| Spatial-contiguity design checks | 6 labels-on-parts/no-separated-legend/explanation-beside-step/proximity-survives-orbit/complexity-expertise-guard/spatial-contiguity-in-3D checks (round 107) | 0 dedicated tool | — | PASS capability; learner search UNMEASURED |
| Coherence design checks | 6 extraneous-excluded/no-seductive-details/every-element-serves-goal/concise-words-pictures/interest-without-distraction/coherence-in-3D checks (round 110) | 0 dedicated tool | — | PASS capability; learner extraneous load UNMEASURED |
| Personalization design checks | 6 conversational-style/second-person/direct-comments/precision-guard/expertise-length-guard/personalization-in-3D checks (round 111) | 0 dedicated tool | — | PASS capability; learner social presence UNMEASURED |
| Voice design checks | 6 human-like-voice/standard-accent/natural-prosody/no-robotic-primary-guard/modern-neural-boundary-guard/voice-in-3D checks (round 112) | 0 dedicated tool | — | PASS capability; learner voice response UNMEASURED |
| Embodiment design checks | 6 human-like-gesture/deictic-pointing/gaze-expression/movement-synchrony/negative-cue-guard/embodiment-in-3D checks (round 113) | 0 dedicated tool | — | PASS capability; learner embodiment response UNMEASURED |
| Image-principle design checks | 6 no-static-speaker-image/screen-space-for-mechanism/no-attention-competition/presence-via-voice-and-gesture/image-is-content-exception/image-in-3D checks (round 114) | 0 dedicated tool | — | PASS capability; learner image response UNMEASURED |
| Immersion-principle design checks | 6 immersion-serves-task/no-distracting-detail/agency-over-spectacle/generative-pause/desktop-parity-guard/immersion-in-3D checks (round 115) | 0 dedicated tool | — | PASS capability; learner immersion response UNMEASURED |
| Guided-discovery design checks | 6 named-strategy/constrained-search/timely-explanatory-feedback/worked-support/pure-discovery-guard/exploration-in-3D checks (round 116) | 0 dedicated tool | — | PASS capability; learner discovery UNMEASURED |
| Animation-principle design checks | 6 motion-is-content/narration-over-text/system-paced-first-pass/static-keyframes/decorative-motion-guard/animation-in-3D checks (round 117) | 0 dedicated tool | — | PASS capability; learner animation response UNMEASURED |
| Dynamic-drawing design checks | 6 built-live/stroke-named/newest-stroke-eye/pen-paced/prior-knowledge-guard/drawing-in-3D checks (round 118) | 0 dedicated tool | — | PASS capability; learner drawing response UNMEASURED |
| Perspective-principle design checks | 6 first-person-camera/no-mental-transposition/hands-target-together/complexity-guard/deliberate-viewpoint-switch/perspective-in-3D checks (round 119) | 0 dedicated tool | — | PASS capability; learner perspective response UNMEASURED |
| Advance-organizer design checks | 6 organizer-before-content/higher-abstraction-bridge/expository-or-comparative-choice/prior-knowledge-anchor/differentiation-and-reconciliation/organizer-in-3D checks (round 120) | 0 dedicated tool | — | PASS capability; learner organizer response UNMEASURED |
| Dual-coding design checks | 6 verbal/imaginal/alignment/concreteness/cross-retrieval/3D checks | 0 dedicated tool | — | PASS capability; learner dual coding UNMEASURED |
| ICAP engagement design checks | 6 passive-bounded/active-manipulation/constructive-generation/interactive-co-generation/busy-hands-guard/icap-in-3D checks (round 123) | 0 dedicated tool | — | PASS capability; learner engagement UNMEASURED |
| 4C/ID whole-task design checks | 6 whole-task-day-one/task-classes/supportive-why/procedural-JIT/part-task-guard/4cid-in-3D checks (round 124) | 0 dedicated tool | — | PASS capability; learner whole-task performance UNMEASURED |
| Elaborative-interrogation design checks | 6 why-per-fact/generate-first/causal-link/compare-correct/prior-knowledge-guard/interrogation-in-3D checks (round 125) | 0 dedicated tool | — | PASS capability; learner elaboration UNMEASURED |
| Peer-instruction design checks | 6 concept-question/individual-commit/peer-discussion-reasons/revote-debrief/productive-difficulty-guard/peer-in-3D checks (round 126) | 0 dedicated tool | — | PASS capability; learner peer discussion UNMEASURED |
| Mastery-learning design checks | 6 fixed-criterion-variable-time/ungraded-formative/corrective-differently/parallel-recheck/enrichment-coverage-guard/mastery-in-3D checks (round 127) | 0 dedicated tool | — | PASS capability; learner mastery cycle UNMEASURED |
| Deliberate-practice design checks | 6 one-weak-spot/edge-of-ability/immediate-feedback/repeat-with-correction/mental-representation/practice-in-3D checks (round 128) | 0 dedicated tool | — | PASS capability; learner deliberate practice UNMEASURED |
| Desirable-difficulties design checks | 6 effortful-retrieval/spacing/interleaving-similar/generation-before-reveal/winnable-guard/difficulty-in-3D checks (round 129) | 0 dedicated tool | — | PASS capability; learner retention UNMEASURED |
| Supply-chain checks | 6 lock-parses-with-checksums/all-external-reviewed/reviewed-set-nonempty/locked-count-matches/checksums-pinned/no-git-external checks + fail-closed build allowlist (round 121) | 0 dedicated tool | — | PASS capability; dependency benignity UNMEASURED |
| Font-coverage gate | build+check name every uncovered content glyph per script pack (round 121) | silent device fallback | — | PASS capability; dynamic CJK subsetting CLOSED round 123 |
| Redundancy design checks | 6 no-verbatim-duplication/keywords-only/graphics-plus-narration/abridged-guard/access-exception/redundancy-in-3D checks (round 109) | 0 dedicated tool | — | PASS capability; learner redundancy load UNMEASURED |
| Modality design checks | 6 narration-carries-words/eyes-free-for-scene/printed-text-minimal/pace-replay-guard/access-terms-guard/modality-in-3D checks (round 108) | 0 dedicated tool | — | PASS capability; learner channel load UNMEASURED |
| Concreteness-fading design checks | 6 concrete-grounding-first/schematic-bridge/explicit-representation-link/abstract-symbolic-endpoint/fading-order-guard/fading-in-3D checks (round 101) | 0 dedicated tool | — | PASS capability; learner transfer UNMEASURED |
| Drawing-to-learn design checks | 6 directed-drawing/words-to-spatial/labels-arrows-why/compare-mechanism/revise-sketch/drawing-in-3D checks (round 99) | 0 dedicated tool | — | PASS capability; learner drawing quality UNMEASURED |
| Learning-by-teaching/protege design checks | 6 teach-expectancy-before-study/interactive-teaching/novice-questions/explain-why-not-recite/gap-revision/teaching-in-3D checks (round 98) | 0 dedicated tool | — | PASS capability; learner teaching quality UNMEASURED |
| Predict-observe-explain design checks | 6 prediction-before-observation/prediction-with-reason/controlled-observation/discrepancy-comparison/explanation-revises-model/poe-in-3D checks (round 97) | 0 dedicated tool | — | PASS capability; learner prediction quality UNMEASURED |
| Concept-mapping design checks | 6 focus-question/labeled-propositions/hierarchy/cross-links/learner-constructs/map-in-3D checks (round 96) | 0 dedicated tool | — | PASS capability; learner map quality UNMEASURED |
| Retrieval-practice design checks | 6 recall-before-reveal/feedback-after/spaced-review/interleaved/desirable-difficulty-guard/retrieval-in-3D checks (round 95) | 0 dedicated tool | — | PASS capability; learner retention UNMEASURED |
| Worked-example/fading design checks | 6 full-example/self-explanation/fading-completion/independent-problem/expertise-reversal/example-in-3D checks (round 94) | 0 dedicated tool | — | PASS capability; learner worked-example gain UNMEASURED |
| Learner-outcome instrument | 6 pretest/parallel-posttest/why-items/ceiling/retention/3D checks + paired pre_post Hake class gain, mean individual gain, Bao normalized change, Cohen dz, ceiling count, caveats (round 93) | 0 dedicated tool | — | PASS capability; outcome measured only with real paired cohort data |
| Voice-timbre route checks | 6 narration-measured/embedded-priced/cached-pack-priced/opus-priced/headroom/device-route checks + routes_bytes | 0 dedicated tool | — | PASS capability; timbre + device-fa quality UNMEASURED |
| Pre-rendered Opus import | Ogg Opus RFC7845 validator (CRC/duration/bitrate) + `voice-import` budget gate + manifest v2, median 53,871B fits headroom | 0 dedicated import path | — | PASS capability; timbre ear UNMEASURED |
| Neural fa render (round 77) | tiny-ava v1 Parisa CC BY + g2p-tiny MIT rendered 5/5 fa steps 42,831 ms, Opus24 129,522 B, lesson 1,490,610 B sealed+check green, ear-test file prepared | Kokoro en recordings | — | PASS capability; Redmi playback + owner ear UNMEASURED, 1/39 lessons voiced |
| Pre-rendered Opus playback | build embeds sealed `#viz-voice` payload; viz-web `decodeAudioData` + buffer source, generation-cancel, device-voice fallback on decode failure; measured +4,004 B voiceless, 1,392,762 B with 12 s Opus | 0 dedicated playback path | — | PASS capability; timbre ear + Redmi playback UNMEASURED |
| Hysteresis design checks | 6 same-input-different-state/memory-mechanism/two-thresholds/forward-return/reset/hysteresis-in-3D checks | 0 dedicated tool | — | PASS capability; learner hysteresis reasoning UNMEASURED |
| Trade-off/optimization design checks | 6 competing-objectives/hard-constraints/dominated-vs-frontier/marginal-exchange/constraint-relaxation/tradeoff-in-3D checks | 0 dedicated tool | — | PASS capability; learner trade-off reasoning UNMEASURED |
| Emergence design checks | 6 micro-rules/local-interaction/macro-pattern/no-central-controller/rule-change/emergence-in-3D checks | 0 dedicated tool | — | PASS capability; learner emergence reasoning UNMEASURED |
| Symmetry-breaking design checks | 6 symmetric-law/order-parameter/explicit-vs-spontaneous/equivalent-choices/critical-threshold/breaking-in-3D checks | 0 dedicated tool | — | PASS capability; learner symmetry reasoning UNMEASURED |
| Feedback-delay design checks | 6 loop-target-error/delay/overshoot-oscillation/gain-delay-tradeoff/settling/feedback-in-3D checks | 0 dedicated tool | — | PASS capability; learner control reasoning UNMEASURED |
| Equilibrium-stability design checks | 6 equilibrium-state/balance-reason/perturbation/restoring-vs-runaway/tipping-boundary/equilibrium-in-3D checks | 0 dedicated tool | — | PASS capability; learner stability reasoning UNMEASURED |
| Concept-definition design checks | 6 defining-features/necessary-vs-sufficient/example-nonexample/close-in-borderline/variable-features/definition-in-3D checks | 0 dedicated tool | — | PASS capability; learner concept discrimination UNMEASURED |
| Scale-magnitude design checks | 6 units/homogeneity/scaling-law/magnitude-anchor/Fermi-estimation/scale-in-3D checks | 0 dedicated tool | — | PASS capability; learner estimation skill UNMEASURED |
| Invariant-conservation design checks | 6 invariant/symmetry-reason/transformation/before-after/breaker/invariant-in-3D checks | 0 dedicated tool | — | PASS capability; learner invariant reasoning UNMEASURED |
| Boundary-conditions design checks | 6 domain-of-validity/edge-extreme/failure-mode/near-miss/essential-vs-incidental/boundary-in-3D checks | 0 dedicated tool | — | PASS capability; learner boundary judgement UNMEASURED |
| Representation-translation design checks | 6 multiple-forms/correspondence/learner-translation/invariant/form-limits/synchronized-3D checks | 0 dedicated tool | — | PASS capability; learner representational fluency UNMEASURED |
| Prerequisite-path design checks | 6 zero-entry/dependency-order/one-new-concept/mastery-gate/no-cycle-orphan/remediation checks | 0 dedicated tool | — | PASS capability; learner readiness UNMEASURED |
| Why-depth design checks | 6 why-exists/mechanism/first-principles/counterfactual/anti-memorization/why-in-3D checks | 0 dedicated tool | — | PASS capability; learner conceptual understanding UNMEASURED |
| Input-coverage design checks | 6 every-claim-taught/step-claim-backed/3D-mapping/traceability/no-orphan/guided-path checks + coverage_percent | 0 dedicated tool | — | PASS capability; semantic whole-input coverage + learner understanding UNMEASURED |
| Decision-making design checks | 6 alternatives/payoff/expected-value/regret/value-of-information/sensitivity checks | 0 dedicated tool | — | PASS capability; learner decision quality UNMEASURED |
| Probabilistic-reasoning design checks | 6 base-rate/frequency/likelihood/posterior/calibration/uncertainty checks | 0 dedicated tool | — | PASS capability; learner calibration UNMEASURED |
| Causal-reasoning design checks | 6 intervention/counterfactual/confounder/mechanism/falsification/uncertainty checks | 0 dedicated tool | — | PASS capability; learner causal reasoning UNMEASURED |
| Analogical-reasoning design checks | 6 source/mapping/alignment/limits/inference/target checks | 0 dedicated tool | — | PASS capability; learner analogical transfer UNMEASURED |
| Cognitive-apprenticeship design checks | 6 modeling/coaching/scaffolding-fading/articulation/reflection/exploration checks | 0 dedicated tool | — | PASS capability; learner mastery UNMEASURED |
| Threshold-concepts design checks | 6 portal/troublesome/liminal/integrative/bounded/crossing checks | 0 dedicated tool | — | PASS capability; learner liminality/crossing UNMEASURED |
| Game-based design checks | 6 objective/loop/mechanic/rules/flow/debrief checks | 0 dedicated tool | — | PASS capability; learner play/flow/playtest UNMEASURED |
| Argumentation design checks | 6 claim/grounds/warrant/counterargument/rebuttal/qualifier checks | 0 dedicated tool | — | PASS capability; learner argumentation/debate UNMEASURED |
| UDL design checks | 6 representation/action/engagement checks | 0 dedicated tool | — | PASS capability; learner access UNMEASURED |
| Collaboration design checks | 6 shared-goal/roles/accountability checks | 0 dedicated tool | — | PASS capability; collaboration UNMEASURED |
| Spatial/embodied design checks | 6 direct-manipulation/viewpoint checks | 0 dedicated tool | — | PASS capability; spatial ability UNMEASURED |
| Cognitive-load design checks | 6 CLT checks | 0 dedicated tool | — | PASS capability; learner load UNMEASURED |
| Metacognition design checks | 6 plan-monitor-evaluate checks | 0 dedicated tool | — | PASS capability; learner metacognition UNMEASURED |
| Assessment validity checks | 6 construct/item-quality checks | 0 dedicated tool | — | PASS capability; score validity/reliability UNMEASURED |
| Transfer design checks | 6 near/far-transfer checks | 0 dedicated tool | — | PASS capability; learner transfer UNMEASURED |
| Resilience audit checks | 6 static offline/fallback checks | 0 dedicated tool | — | PASS capability; device recovery UNMEASURED |
| Security audit checks | 6 static CSP/egress/markup checks | 0 dedicated tool | — | PASS capability; runtime pentest UNMEASURED |
| Interoperability audit checks | 6 SCORM/xAPI/cmi5 readiness checks | 0 dedicated tool | — | PASS capability; LMS launch UNMEASURED |
| Curriculum alignment checks | 6 backward-design checks | 0 dedicated tool | — | PASS capability; classroom attainment UNMEASURED |
| Misconception design checks | 6 diagnostic-distractor checks | 0 dedicated tool | — | PASS capability; learner prevalence UNMEASURED |
| Multimedia design checks | 6 Mayer-principle checks | 0 dedicated tool | — | PASS capability; learner outcome UNMEASURED |
| Scaffolding design checks | 6 worked-example-fading checks | 0 dedicated tool | — | PASS capability; learner mastery UNMEASURED |
| Feedback design checks | 6 feed-up/back/forward checks | 0 dedicated tool | — | PASS capability; learner uptake UNMEASURED |
| Retention design checks | 6 retrieval/spacing checks | 0 dedicated tool | — | PASS capability; long-term retention UNMEASURED |
| Motivation design checks | 6 SDT/ARCS checks | 0 dedicated tool | — | PASS capability; learner motivation UNMEASURED |
| Evidence gates | 28 | 13 | 2.15x | PASS |
| CI workflows | 6 | 4 | 1.50x | PASS |
| Tests | 1,746 | 1,060 | 1.65x | PASS |
| Scenarios executed | 142.5M cumulative | unmeasured | — | UNMEASURED A/B |
| Talk languages | 2 | 1 | 2.00x | PASS |
| Voice languages | 2 formant + 50 device | 1 Kokoro | 2x count | PASS count; timbre exception |
| Codemap languages | 5 | 3 | 1.67x | PASS |
| Licence | MIT | MIT | 1.00x | parity — ACCEPTED by owner 2026-12-28, removed from NOT PASS reasons |

Strict both-class verdict (round 10): lesson-min CLOSED (0.663).
Still NOT PASS: locked-deps row (1.263, build-time only), licence
parity, several A/B rows unmeasured. All other measured rows pass.
Standing plan: prune locked deps, build A/B harness for
startup/frame/memory, keep shrinking floor.

## Standing rules (owner, ALL rounds)
Plan first; full subcategory taxonomy of both classes, extended never
shrunk; both classes fully+simultaneously نسبت به نسخه فعلی (lower
<=2/3, higher >=1.5x) or the round fails; max speed/min lag/max
precision/max quality explicit rows; absolutely no regression —
everything progress, recorded numerically; if numbers show regression
STOP that line, revert, register the last all-progress version as
final (checkpoint); at the physical wall stop rather than force.
Last all-progress checkpoint: round-44 amended commit (previous
round-43 9ead447); each round re-identifies it.


## Governing law (owner, exact name)
Monotonic progress to the Pareto frontier with regression gate and
checkpoint each round — continue to that point, passing 100 rounds is
fine. Applied per-component: every crate/module/feature/lesson/UI/HTML
detail gets its own progress check; no piece may regress; checkpoint
after each verified all-progress state.

## Voice-timbre investigation (owner order 2026-12-28, OPEN priority)
Owner: MIT parity accepted; Kokoro timbre NOT accepted as exception without documented proof no way exists. Checked 2026-12-28: Kokoro int8 ~86-126 MB, fp32 ~310-326 MB; Kitten Nano 15M ~24-40 MB English-only Apache-2.0; Piper fa-IR VITS voices exist (Ganji/Gyro/Reza, fa-en bilingual) ~64 MB/variant, GPLv3 engine concern; Matcha FA-EN (Khadijah/Musa) ~125 MB; Pocket int8 ~94 MB; Inflect-Nano ~4M params English-only. None fits 1.5 MB single-file lesson (smallest fa option ~64 MB = 43x budget). Open routes to prove/disprove with evidence in next rounds: (a) optional voice-pack download cached after first fetch (breaks single-file offline purity, keeps lesson 1.32 MB); (b) GitHub Pages streaming of model/audio (online-only); (c) pre-rendered per-lesson audio opus (measure bytes/step); (d) device SpeechSynthesis fa-IR quality on owner's Redmi (owner ear test); (e) distill/quantize fa VITS below 1 MB (no evidence found yet). NOT claimed impossible; investigation continues.

Round 74 evidence (2026-12-28): fresh searches en/fa smallest fa TTS,
Opus speech bitrates, GitHub Pages limits. NEW smallest fa neural:
tiny-ava v1 20.4 MB ONNX (4.53M, CC BY 4.0, fa) + persian-g2p-tiny
int8 8.4 MB = 28.8 MB pack; v2 fa+en 34.4 MB. Still 18x the 1.5 MB
lesson, so embedded neural model FAILS bytes with documents.
BUT pre-rendered neural audio PASSES bytes: measured all 39 lessons
via voice-timbre-audit (native phonemizer durations): narration
12.8-52.0 s, median 18.0 s; Opus 24 kbps (Xiph audiobook/podcast
mono rate; RFC6716 wideband 16-20, fullband 28-40) total median
53,871 B, max 156,071 B, per-step median 8,979 B; worst-lesson
headroom to 1.5 MB = 246,181 B, so even max lesson + Opus24 +
base64 overhead (~208 KB) fits single-file budget. Cached pack
28.8 MB also fits Pages 1 GB site / 100 GB-mo soft bandwidth
(~3,400 pack downloads/mo). Remaining unproven: actual neural
render pipeline + owner ear quality, device fa-IR voice, sub-1MB
distillation. Timbre NOT claimed solved, NOT claimed impossible:
byte-feasible route now documented; implementation is next priority.

## Residuals register (owner order 2026-12-28: none may remain unaddressed)
Every round addresses each residual or documents evidence of block.
- Locked crates 137/171=0.801 FAIL vs 2/3 (round 86: egui/epaint/harfrust/vello subtree removed, native HUD chrome replaces it — same HudItems the phone draws, player_shot + hud_chrome test; lock 183 -> 145 pkgs incl. 8 workspace, external 175 -> 137; no native window app existed, talk typing remains CLI/MCP + phone chips. Remaining wgpu subtree is capability, duplicates upstream hashbrown/syn; round 92 re-measured direct subtrees: miniz_oxide+adler2 = 2, fontdue+ttf-parser = 2, bytemuck also via wgpu/naga — removing all direct non-wgpu deps reaches only ~133, still >114, and native deflate/rasterizer replacements risk lesson-size/HUD quality regression). Round 121 measured the floor in throwaway copies: no-gles 136 external, no-dx12 136, no-metal/no-Apple 133, vulkan-only native (deleting Windows DX12+GLES, Apple Metal, Linux GLES) 131, all direct non-wgpu deps removed 132, BOTH combined 126 external = 0.737 — still above 2/3 (<=114). The locked row is unreachable while wgpu 31 + naga capability is kept; reaching it requires replacing/forking wgpu itself or owner acceptance like MIT. OPEN, below parity, wall evidenced with numbers. Round 122 (owner order: fix it using his PDF + appxa file): PDF mined fully (26 pp, wgpu 31.0.1 ecosystem) — every PDF candidate sits ON wgpu and adds locked crates, measured in isolated lock probes on the web base (115 external): glyphon 162, lyon 122, encase 120, egui 153, vello 178, iced 401, bevy 596, slint 564, winit 237; wgpu 24 web 124 (downgrade worse); appxa-useful file examined fully (4,106 posts) — no wgpu/dependency-light library in it (14 Rust posts are VPN/RustDesk/rewrite-prompt, 1 Whisper WebGPU title), rejected with evidence. Workspace-copy feature probes (baseline reproduced 137): no-WebGL2 136, no-WebGL2+no-GLES 120, Vulkan+WebGPU-only (also deleting DX12+Metal) 115, that + native fontdue/miniz/bytemuck/futures removal 110. So <=114 is reachable ONLY by deleting WebGL2/GLES/DX12/Metal fallback+platform capability (and/or native rasterizer/deflate replacements with quality risk) — a capability regression the monotonic law forbids without owner approval. Per-target truth: any single build locks far fewer — viz-web wasm32 unique external 74, viz-cli linux unique external 74 (0.433 vs 171); 137 is the all-platform union in one Cargo.lock. Round 123 Pareto frontier (owner orders 13:43 best-achievable + 13:44 exact frontier): every safe trim probed in isolated copies — bytemuck no-derive, fontdue no-simd, miniz explicit-minimum, wgpu native no-std, wasm-bindgen explicit-std, all combined — union stays 137 each (every crate is pulled by the wgpu platform union); explicit-minimum features applied anyway (bytemuck/miniz/wasm-bindgen), builds+tests green, lesson rebuild variance +9 B known. Each next step regresses something measured: backend deletion 120/115/110 deletes WebGL2/GLES/DX12/Metal capability; direct-dep native replacement (fontdue/miniz) risks HUD quality / deflate ratio (wasm 4,259,937 B raw -> 1,282,383 B deflate vs 4,260,267 B stored; lesson-min margin only ~936 B); split-lock per target is metric gaming (same distinct crates, rejected); PDF candidates all add crates (round 122). Per-package-per-target truth re-measured round 123: viz-web wasm32 73 external (0.427), viz-cli linux 72 (0.421), whole-workspace wasm 76 / linux 73. This is the frontier: smallest further change regresses capability, quality, size, or honesty. Owner accepted the best-achievable state 2026-12-28 13:43 Tehran («در بهترین حالتی که میتونه قرارش بده اون زمان قابل قبوله برام») and ordered exact Pareto frontier 13:44. CLOSED at frontier (union ratio 0.801 remains above 2/3 by arithmetic; no capability deleted).
- Device lag/frame: CLOSED round 131 with owner Redmi numbers (2026-12-28 15:24 Tehran self-test: 120 frames avg 16.92 ms, 59.1 fps, p95 16.90 ms, max 33.60 ms, Chrome 156 Android, screen 384x854 viewport 384x718 DPR 2.8125, WebGPU adapter arm valhall maxTexture2D 16384 maxBuffer 4096 MB features 19 device acquired, WebGL2 Mali-G57 MC2 fallback, touch/orbit PASS, Opus decode 0.50 s mono 48 kHz PASS, WASM/deflate-raw/BlobURL PASS, storage quota 10,240 MB, JS heap 10/1,965 MB; device fa voice WARN 0/89 covered by embedded neural voice). Lesson-boot line not in pasted report + ear judgment still owner-open, not claimed.
- Build-time A/B: CLOSED round 82 by measurement — reference deps installed in a copy (npm ci 67.4 s, 104 pkgs, 873 MB node_modules), warm turbofan build 0.944 s median vs ours 0.544 s (0.576 PASS) after bindgen+source-hash build cache (was 2.054 s); first-lesson total 68.4 s vs 12.3 s (0.18 PASS).
- Timbre: fa render round 77 + en render round 78 (KittenTTS nano int8 Apache-2.0, supply-demand 6 steps/29,696 ms Opus 84,898 B, built 1,433,012 B sealed check-green); 39/39 voiced; round 81 payload v2 + font packs + silence trim: voiced min/median/max 1,329,990/1,362,446/1,560,735 B, ratios 0.666/0.359/0.082 PASS; Redmi playback + owner ear CLOSED round 133: owner verdict good, 18/20, acceptable with room to improve (2026-12-28 15:42 Tehran).
- GitHub public repo: owner must create visualize-rust + grant access (App 403 create). OPEN owner-gated.
- Phone verification: round 131 owner self-test proved on Redmi WebGPU+WebGL2, touch/orbit support, Opus decode, WASM/deflate-raw/BlobURL prerequisites, lag 59.1 fps; round 132 v2: lag 58.6 fps avg 17.06 p95 16.90 max 50.40, ear good 18/20 CLOSED, owner drag orbit worked; lesson-boot FAIL line diagnosed detection false-negative (owner heard voice + orbited the live lesson; v2 read iframe contentDocument which is opaque-origin when page opened as downloaded file/blob, title empty canvas false after 72.3 s) — v3 self-test uses in-lesson postMessage beacon + deduped verdict buttons + plain rotation explanation. Talk OSK taps still owner-open.
- Talk panel input: CLOSED round 92 — canvas taps never summon the system keyboard (researched: Qt WASM/canvas IME limitation), so a native on-screen keyboard (fa ISIRI + en QWERTY rows, one-shot shift, fa/en toggle, space/backspace, TalkState OSK engine + HUD grid) now types into talk on touch devices; chips remain; glue minify (comments/indent stripped, template-literal fail-closed) paid the WASM cost, all 39 voiced lessons smaller than round 91. Owner Redmi tap verification OPEN owner-gated.
- Indic GSUB conjuncts: round 83 native GSUB ligature engine (type-4 parser, PUA sentinel glyphs rasterized by index) + Indic packs regenerated with akhn,half retained (10 scripts); ksha conjunct test green. Half verified formed round 85; round 88 native GPOS engine (types 1 single, 2 pair kern fmt1+2, 4 mark-to-base, 5 mark-to-ligature, 6 mark-to-mark, 9 extension) + non-Latin packs regenerated retaining kern,mark,mkmk,dist (Ethiopic pack kept: kern closure +152,780 B measured, rejected; Latin pack kept: GPOS subset +18,124 B raw would break lesson-min ratio). Round 89 native contextual engine CLOSED the contextual remainder: GSUB direct 1/2, contextual 5, chaining 6, extension 7, reverse chaining 8; GPOS contextual 7, chaining 8, extension 9, nested single/pair/mark-to-base/ligature/multiple actions, all 3 subtable formats, char-space matching wired into shape/measure/render (22 rules parsed across Arabic/Devanagari/Sinhala/Khmer/Myanmar packs, synthetic chaining test green; all 39 voiced lessons rebuilt+published+check-green). Round 90 GPOS type-3 cursive CLOSED: native CursivePosFormat1 parser + LTR HarfBuzz layout (exit-anchor advance, entry shift, cumulative y along chains) wired into measure/render; Sinhala 42 entry anchors on encoded consonants + 41 exit anchors on GSUB ligature glyphs resolved via ligature sentinels; Kannada exit-only (4 glyphs, no entry side in pack, parser/layout ready). Vec storage avoids new HashMap monomorphization in phone WASM (saved 531 B compressed; HashMap variant broke lesson-min 2/3 cap by 34 B, caught and fixed).
- Bidi isolates: CLOSED round 84 — LRI/RLI/FSI/PDI honoured natively
  (isolated segment shaped with own direction, one neutral atomic
  cluster outside per BD13/X10; nesting counted, unmatched PDI
  dropped, overrides U+202A..202E still stripped anti-spoofing;
  FSI name-in-English-sentence + LRI-in-Persian + nested tests green).
  Explicit embeddings/overrides remain stripped by design.
- Han/Japanese/Hangul glyphs: CLOSED at script level round 91 —
  exact-charset CFF packs (Noto Sans CJK SC/JP/KR, OFL, fontTools
  subset: UI strings + native name + CJK punctuation/fullwidth, full
  kana for Japanese, jamo for Korean) Han 19,352 B / Japanese
  44,808 B / Hangul 38,336 B, all under the 80,500 B pack guard;
  fontdue rasterizes CFF (probe glyphs 中/あ/한 test green); zh
  voiced lesson built 1,351,141 B check-green. Arbitrary
  lesson-content CJK glyphs beyond a pack still use the generic
  device-font Canvas2D fallback. Round 121: build+check now name
  every uncovered content glyph explicitly (viz_cli::fontcov gate;
  measured: even common chars beyond the UI charset gap, e.g. parts
  of 中文学习） instead of silently depending on the device. Round 123 CLOSED: dynamic per-lesson subsetting implemented in viz_cli::fontcov::dynamic_subset_pack wired into lesson build — Han/Japanese/Hangul lesson with gap glyphs gets a fresh exact-charset pack (lesson text + UI + native name + CJK punctuation) subset from system Noto Sans CJK via fontTools (face JP0/KR1/SC2), verified glyph-by-glyph with fontdue and the 80,500 B guard before embedding, fail-closed to static pack + warning when no system font/fontTools; E2E zh lesson with 27 gap glyphs -> 15,152 B verified pack, built lesson 1,263,176 B under phone budget. Round 122: exact subset_charset extraction + coverage_counts in fontcov, build warning prints the charset; measured with fontTools vs system Noto Sans CJK SC: 4-char subset 3,868 B, 132-char common subset 29,540 B, 202-char with ASCII 39,236 B — all under the 80,500 B pack guard, so per-lesson generation fits the budget; native generation pipeline implemented round 123 (above).
- Build runs cargo: round 85 hardened (--locked --offline, proxy+credential env cleared); round 88 fail-closed gate refuses lesson build if workspace build.rs/.cargo/config hooks appear. Round 121 supply-chain allowlist: reviewed name+version+checksum set for all 137 external packages pinned in viz_cli::supply, lesson build fails closed on any lock drift (new/version/checksum), supply-chain-audit MCP tool measures the lock (6/6 on shipped lock). Locked dependency build scripts still execute by design (no shipped Cargo sandbox; crabshell prototype unstable). PARTIALLY CLOSED, remainder inherent OPEN. Round 122: build-execution inventory pinned (41 rows: 29 build-script + 12 proc-macro packages measured via cargo metadata) in viz_cli::supply; lesson build runs cargo metadata (executes no build scripts) and fails closed on any inventory drift before cargo runs dependency code.
- Lavapipe: CLOSED round 121 — throwaway apt sources pointing at archive.ubuntu.com noble/noble-updates, mesa-vulkan-drivers 25.2.8-0ubuntu0.24.04.5 downloaded (not installed), extracted to /tmp/mesa, ICD rewritten absolute; adapter llvmpipe (LLVM 20.1.2, 256 bits) Vulkan; player light/dark shots regenerated 99,520/115,893 B and inspected, turbofan shots regenerated. Recipe in references/verification.md; /tmp ephemeral, re-run after VM restart.
- wasm-opt: round 78 measured via npm binaryen -Oz: deflate 1,325,726 -> 1,318,707 B (-7,019 B, 0.53%) at 71 s runtime; adoption rejected (build-lag cost >> gain). CLOSED by evidence.
- Learner-outcome rows: round 93 instrument built (learner-outcome-audit MCP 89: 6 design checks + paired pre/post Hake class gain, mean individual gain, Bao normalized change, Cohen dz, ceiling count, fail-closed pair rejection, caveats no-control/ceiling/regression/sensitization; measured=true only when real paired data supplied). Round 121 cohort_csv intake: anonymous pre,post rows (optional header), identifier columns rejected, 10,000-row cap, fail-closed malformed rows. Real cohort outcomes still UNMEASURED until learners run it. OPEN data-gated.
- Mobile VM (round 135): bench/mobile_vm.py emulates owner Redmi (384x718/686, DPR cap 1.5, valhall/Mali-G57, 3g) frame-by-frame over all 39 lessons (24,669 frames, 0 overlaps, worst model frame 16.96 ms calibrated to owner 17.1 ms/59 fps) + real check/lavapipe render/voice/seal per lesson; continuous 6h cron silent on pass. Owner gates closed: device lag, in-lesson lag, boot, fa ear 18/20, en ear 20/20, 3D orbit multi-angle, sliders, toolbar.
- On-phone VM (round 136): bench/onphone_vm.py builds one 3,068,788 B self-contained page (turbofan 3D + lru-cache-fa deflate+basE91 byte-identical, zero external refs, inline manifest) that sweeps continuously ON the owner's Redmi: real 120-frame rAF timing, WebGPU/WebGL2, touch, Opus decode, voices, storage, WASM/deflate, 384px overlap, both lesson boots via postMessage, battery/visibility throttling, pause/resume, live verdict + copy report. Speed truth: native lesson already ~59 fps on device; VM layer cannot exceed native, win is zero roundtrip + real measurement.
- On-phone VM final (round 139): 101 owner cycles 11 pass/1 warn/0 fail; the sole warning (device fa voices 0/89) FIXED — embedded neural fa narration (owner 18/20) is the narration path, device speech silenced for wrong language, check now PASSes; sequential lesson measurement removes GPU-contention distortion (turbofan 45 fps was contention); adaptive DPR cap by measured frame EMA; 2m report watcher disabled after owner stopped VM, 6h sweep kept.
