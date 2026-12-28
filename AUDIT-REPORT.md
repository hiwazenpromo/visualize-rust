# AUDIT-REPORT — Gold Standard Audit of Visualize-Rust (2026-12-27)

Protocol: owner's audit prompt (100 passes) + gold-standard-audit skill
logic (threat inventory, white/grey/black hats on our own code only,
line-by-line reading, fix by severity, final proof, golden hat) +
>=1,000,000 real distinct scenarios + topic-family matrix loop.
Running ledger: `AUDIT-LOG.md`. 100 passes: `AUDIT-PASSES.md`.
Harness: `crates/viz-cli/examples/audit_scenarios.rs`.

## 1. Project overview
8 crates, ~8,800 lines Rust pre-audit (viz-cli, viz-core, viz-render,
viz-web, viz-player, viz-compiler, viz-geometry, viz-diagram), 50-language
i18n (fa-IR), 9-format ingest, single offline HTML lessons <=1.5 MB,
gallery + CI/Pages/release workflows. Baseline: 57 tests green,
`unsafe` = 0, git checkpoint 743b3e1.

## 2. Defect register (severity, root cause)
### Critical/High
- H1 Script injection via case-variant `</SCRIPT>` in embedded manifest
  (viz-compiler): case-sensitive replace; JSON escaper left `<` raw.
- H2 Stored XSS in publish gallery (viz-cli gallery_index): topic/about/
  slug interpolated unescaped into web-served index.html.
- H3 Path traversal via unvalidated slug in lesson.json: `validate()`
  never checked slug; slug used as path component in build/check.
- H4 Decompression/allocation bombs in ingest: no size caps on input,
  zip entries, extracted text, PDF pages.
- H5 Stack-overflow abort on nested JSON (ingest + manifest parsers):
  unbounded recursion.
- Routing failure across topic families: ~40-keyword any-match router
  failed 675/1,300 routing scenarios at smoke scale (most real subjects
  routed None/wrong). Skill must work for every teaching topic.
- Control::clamp panicked on inverted/NaN bounds (400/2,000 smoke) and
  passed NaN through; resolve() leaked unknown keys + non-finite values.
- validate() accepted hostile lessons: unknown step keys, NaN defaults,
  min>max, challenge inverted, bad lang/slug, duplicates (871/1,500 smoke).

### Medium
- M1 check gates bypassable: substring denylist (case/spacing variants),
  needle-presence gates, digest never recomputed, decoy manifest.
- M2 publish silent no-op on missing input; copied arbitrary files.
- M3 Symlink following on outputs (dangling-symlink overwrite).
- M4 Argument parser silently misparsed (--flag=value, unknown flags,
  missing values, extra positionals).
- M5 Unbounded reads before size gates (check/publish/read_lesson).
- M6 build executes cargo in discovered workspace (design risk, documented).
- M7 Ingest error swallowing (partial XML as success etc.) — partially
  addressed via caps/depth/trailing-data; residual documented below.
- Models emitted non-finite outputs on NaN params (LRU locality, turbofan).
- Geometry/diagram produced non-finite vertices on inf/NaN inputs;
  lofted_shell accepted mismatched rings.

### Low
- 22 clippy warnings; codebase not rustfmt-formatted (274 diffs);
  unused dependencies (viz-core in 3 crates, viz-web native deps);
  HELP omitted ingest/langs; glue transform unverified (blank-lesson risk);
  scaffold/review symlink + review validation gaps.

## 3. Corrective actions (all root-cause, with regression tests)
- Compiler: manifest embedding escapes `<>&` U+2028/29 as \uXXXX;
  glue sanity assert. Test: audit_manifest_script_injection_escaped.
- Gallery: HTML-escape topic/about/slug/alt; href from actual filename;
  publish requires existing .html + parseable valid manifest, capped
  reads, symlink refusal. Hats battery proves XSS escaped, symlink blocked.
- validate(): slug ^[a-z0-9][a-z0-9-]{0,63}$, language in registry,
  non-empty topic, control finite/min<=max/step>=0/default in range,
  duplicate variant/telemetry/claim, unknown step keys, non-finite
  values, challenge range. Test: audit_validate_rejects_hostile_lessons.
- Control::clamp total (sanitized bounds, NaN->default); resolve() known
  keys only. Test: audit_clamp_is_total.
- route(): scored keyword routing, ~180 keywords en+fa across families.
  Test: audit_route_topic_families.
- Ingest caps: input 64 MB, text 16 MB, zip entry 32 MB (declared +
  capped read), 4096 entries, PDF 2000 pages, JSON depth 128 +
  trailing-data error. Manifest JSON: depth 128, surrogate validation,
  non-finite number + control-char rejection, 8 MB cap, serializer never
  emits NaN/inf. Test: audit_manifest_hostile_json.
- check: capped reads, normalized (case/whitespace) external-ref scan
  incl. srcset/refresh/javascript:/data: patterns; extract_manifest
  case-insensitive end tag. read_lesson 4 MB cap.
- Strict arg parser: unknown flags / missing values error, --flag=value.
- Models/geometry/diagram sanitize non-finite inputs, cap counts,
  lofted_shell rejects mismatched rings.
- clippy 22 -> 0; cargo fmt applied, --check clean; unused deps removed,
  viz-web deps cfg-gated to wasm32; scaffold/review symlink refusal,
  review validates.

## 4. Testing and verification (exact numbers)
- Scenario harness rounds:
  - Round 1 smoke 11,000 scenarios: 2,452 violations (validate 871,
    route 675, clamp-panic 400, resolve-unknown-key 126, geometry 71,
    resolve-panic 63, resolve-nonfinite 62, model 44, shape 42 harness
    invariant corrected, clamp-nonfinite/range 27+27, player 24,
    script-injection 20).
  - Round 2 smoke 11,000: 59 violations (all routing) -> keyword fix.
  - Round 3 55,000: 0 violations.
  - Round 4 full 1,100,000: 0 violations (31.4 s).
  - Round 5 full 1,100,000 fresh seed (round offset 7): 0 violations.
  - Total executed: 2,497,000 scenarios (incl. round 6 fresh-seed 220,000, 0 violations). Classes: controls 200k/round,
    manifest 170k, validate 150k, models 140k, i18n+shaping 110k,
    geometry 80k, compiler 60k, player 60k, routing 130k across
    26 topic families x 5,000/round.
- Topic-family matrix: 26 families (physics, chemistry, biology,
  medicine, math, CS, engineering, earth-science, astronomy, history,
  geography, economics, business, law, philosophy, religion, languages,
  arts, music-instrument, trades, sports, cooking, everyday, psychology,
  environment, persian-topics), 8 real subjects each, 16 phrasing
  templates (en/fa/fr/es/de/ru/zh/ja/hi). Final rounds: every family
  5,000 scenarios, 0 violations.
- Ingest family round: 26/26 families ingested clean across
  md/txt/html/csv/json/docx/pptx/epub rotation, steps 5-7, check rc=0.
- Three hats battery (own code, temp dirs): 21/21 PASS — publish
  missing/non-html, arg parsing x3, deep-JSON, zip bomb, empty/binary,
  Persian ingest fa-IR, slug traversal (no write), gallery XSS escaped,
  symlink refusal, route x6, external-script check.
- 100 audit passes: 20 lenses x 5 slices, 3,080 hits reviewed;
  unsafe=0, hardcoded-secrets=0 every pass.
- cargo test --workspace: 57 -> 62 tests, all green.
- clippy --workspace --all-targets: 0 warnings. cargo fmt --check: clean.
- Lessons lru-cache / lru-cache-fa / turbofan: check all gates green,
  ~1.4 MB each (<=1.5 MB phone budget), fa-IR rendering intact.

## 5. Residual completion round (2026-12-27, owner order) + remaining
Completed (evidence in AUDIT-LOG.md Milestone 9): whole-package digest
seal (title/slug/manifest/glue/WASM/font) verified by check gate;
ingest fidelity (tables/lists/headings/footnotes/notes/spine order/
delimiter sniffing/PDF pages+title); per-frame UI allocation caching
with allocation-counter proof (10,000 frames, 0 allocations); UAX#9
core bidi + Urdu/Pashto joining + Indic pre-base matra/Thai marks;
strict manifest wrong-type errors; deep-link percent-encoding;
atlas-overflow hard gate; 14 real per-lesson Noto font packs +
Han/Japanese/Hangul device-font rasterization (measured CFF subset
sizes made embedding the wrong trade; numbers in AUDIT-LOG); P5 voice
via device SpeechSynthesis (50-lang voice selection, mute, captions);
build sandbox (600 s timeout, offline env, proxy stripped); egui
atlas-growth texture recreate. All-50-language scaffold+check sweep:
50/50 gates green. Lessons: lru-cache-fa 1,441,059 B, lru-cache
1,440,737 B, turbofan 1,442,615 B, hi pack sample 1,468,254 B,
zh device-font sample 1,439,057 B — all <=1.5 MB, check green.
Scenario round 301: 100,320,000 scenarios, 0 violations, 2,898.3 s
(scale 76, 4 threads, fresh seeds; classes incl. bidi/fonts/digest/
deeplink/strict-manifest/voice/ingest + 26 topic families x 380,000).
Cumulative executed across both audits: 105,536,200 scenarios.
100-pass lenses re-run: 3,892 hits reviewed, secrets=0, production
unsafe=0 (only cfg(test) allocation counter). Three hats: 27/27 PASS.
cargo test --workspace: 74 passed, 0 failed. clippy -D warnings: 0.
fmt --check: clean.

Remaining, stated plainly:
- Phone verification is the owner's Redmi: fa/en lessons, voice,
  device-font glyphs and pack-script rendering are NOT phone-verified
  until he confirms by screenshot. Final files prepared in
  lessons/lru-cache-fa/dist/ and lessons/lru-cache/dist/ (+ docs/).
- Voice quality/availability depends on device voices (a phone
  without a fa-IR voice falls back or stays silent; captions carry).
- Han/Japanese/Hangul glyphs come from device fonts, not embedded
  subsets; Indic conjunct ligatures (GSUB) are not formed — clusters
  render with visible virama, never tofu. Bidi is UAX#9 core, not
  full explicit-embedding/isolate handling (controls stripped).
- Build still executes workspace build scripts (inherent to cargo);
  sandboxed by timeout/offline env, documented. Build only trusted
  workspaces.
- Remaining original examples unported (P6); usage accounting/MCP
  (P4 leftovers) not done. GitHub deploy waits on owner creating the
  public visualize-rust repo.
- Not bug-free: PASS means the gates above passed with evidence, per
  protocol; unknown defects may remain.

## 7. Round-2 audit + v5 comparison (2026-12-27)
Another 10M newer/deeper scenarios: rounds 405/406 each found real
ingest bugs (markdown `](` panic; bogus-`<` script leak), fixed with
regression tests; round 407: 10,000,000 scenarios, 0 violations,
920.5 s. E2E ingest->scaffold->check sampled 104/104 separately.
Comparison against upstream Visualize v5.0.0 in COMPARISON.md;
closable gaps closed (pedagogy layer, MCP, usage, SVG export,
volumetrics/finishes/AO, 3 example lessons). 79 tests green.

## 6. Final verdict
PASS — with residuals above explicitly documented. All identified
critical/high defects fixed and regression-tested; 105,536,200
scenarios executed across both audits with the full 100,320,000 round
at zero violations across the whole topic-family matrix and every new
surface; three hats 27/27; 100-pass lenses re-run; golden-hat finds
fixed and retested. No known critical/high defect remains open.
Phone verification remains the owner's Redmi, not claimed.
