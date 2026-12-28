# Visualize-Rust

> **Credit first:** the original idea is
> [Aaryan1524/Visualize](https://github.com/Aaryan1524/Visualize) (MIT).
> This project is a from-scratch Rust rewrite and upgrade of it, published
> with full credit to its author. Full measured comparison below.

**Turn any topic into a step-through 3D lesson you can touch — one offline
HTML file, built with 100% Rust.**

[![CI](https://github.com/hiwazenpromo/visualize-rust/actions/workflows/ci.yml/badge.svg)](https://github.com/hiwazenpromo/visualize-rust/actions/workflows/ci.yml)
[![Pages](https://github.com/hiwazenpromo/visualize-rust/actions/workflows/pages.yml/badge.svg)](https://github.com/hiwazenpromo/visualize-rust/actions/workflows/pages.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.87%2B-orange.svg)](https://www.rust-lang.org)
[![Lessons](https://img.shields.io/badge/lessons-39%20voiced-brightgreen.svg)](#gallery--39-voiced-lessons)
[![Languages](https://img.shields.io/badge/languages-50-purple.svg)](#50-languages-any-format-in)

### ▶ [Live gallery — 39 voiced lessons](https://viz.thin-wave.nyc.boxd.sh/)

Open one on your phone. Drag the model. Move a slider. Press Play and
listen. Then disconnect from the internet and open it again — it still
works, because everything (engine, fonts, neural narration) is inside
that single file.

![Turbofan lesson, Engine A spatial 3D](docs/assets/turbofan-light.png)

| Interactive + Studio | Persian (fa-IR), RTL |
|---|---|
| ![Player light](docs/assets/player-light.png) | ![LRU cache in Persian](docs/assets/lru-cache-fa-light.png) |

## Why this exists

Reading about a turbofan is not understanding a turbofan. Visualize-Rust
is an **agent skill**: ask your coding agent to explain anything, and it
builds a manipulable model of it — a running simulation with controls, a
guided causal story step by step, evidence pinned to sources, and a
challenge that checks you actually got it. The goal is the complete
*why*, zero to a hundred, never memorization.

It is a from-scratch Rust rewrite and upgrade of the
[Visualize](https://github.com/Aaryan1524/Visualize) skill
(TypeScript + Three.js + Node) — same idea, native engine:
**wgpu (WebGPU, WebGL2 fallback)** from Rust compiled to WebAssembly,
plus a native `visualize` binary for Linux, Windows and macOS.
No Node. No npm. No hand-written JS/TS/CSS.

## Measured, not marketed

Every number below was measured in this repo or on a real phone
(Redmi Note 14 Pro, 101 automated test cycles):

| | Visualize-Rust | Visualize v5 (upstream) |
|---|---|---|
| Lesson file | **1.33–1.56 MB**, one offline HTML | 2.0–19 MB gallery lessons |
| Runtime to install | **one native binary, zero deps** | Node 24+ and ~100 MB packages |
| Startup | **1.39 ms** | 93.01 ms (Node) |
| Peak memory (CLI) | **12.6 MB** | 62.9 MB |
| Languages | **50**, incl. Iranian Persian `fa-IR` + RTL | English-first |
| Ingest formats | **17** (pdf/docx/pptx/epub/xlsx/…) | 2 |
| Engines | **8** | 5 |
| MCP audit tools | **125** | 14 |
| Evidence gates | **28**, fail-closed | 13 |
| Tests | **1,748** | 1,060 |
| Phone frame rate | **57–59 fps** measured, 101 cycles | phone layout "not polished yet" (their changelog) |
| Narration | **neural voice embedded**, fa 18/20, en 20/20 (owner ear) | Kokoro model download |

Full audit trail: [COMPARISON.md](COMPARISON.md) ·
[AUDIT-LOG.md](AUDIT-LOG.md) · [METRICS-LEDGER.md](METRICS-LEDGER.md)

## Quickstart

```sh
# Install as an agent skill (this repo IS the skill folder)
git clone https://github.com/hiwazenpromo/visualize-rust ~/.claude/skills/visualize-rust
# Codex:       ~/.agents/skills/visualize-rust
# Antigravity: ~/.gemini/config/skills/visualize-rust
```

Then ask your agent: `/visualize-rust explain how a jet engine works`

Or drive the toolchain yourself — one native binary replaces the
original's 74 Node scripts:

```sh
cargo install --path crates/viz-cli   # installs `visualize`
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --locked

visualize route "how an LRU cache evicts"        # picks the engine
visualize langs                                  # the 50 languages
visualize new lru-cache --engine diagram --topic "How an LRU cache evicts"
visualize ingest chapter.pdf --lang fa-IR        # any material -> scaffold
visualize check lessons/lru-cache     # 28 gates + headless light/dark shots
visualize build lessons/lru-cache     # one offline HTML, ≤1.5 MB budget
visualize review lessons/lru-cache    # two-verifier review packet
visualize publish lessons/lru-cache/dist/lru-cache.html --docs docs
visualize mcp                         # 125 audit tools over MCP stdio
```

Requirements: **Rust 1.87+** (`rustup`). Chrome/Chromium only for
browser checks.

## Gallery — 39 voiced lessons

Every lesson below is a single offline HTML file with embedded neural
narration. Live: <https://viz.thin-wave.nyc.boxd.sh/>

| Lesson | What it explains |
|---|---|
| [How pH measures acidity](docs/lessons/acid-base-ph.html) | Explain pH from mixing equal volumes of strong acid and base. |
| [How transformer attention works](docs/lessons/attention.html) | Explain quadratic attention cost and heads. |
| [Why positive tests mislead](docs/lessons/bayes-theorem.html) | Explain posterior probability from prevalence and false positives. |
| [How binary search halves the hunt](docs/lessons/binary-search.html) | Explain logarithmic search on sorted data. |
| [Why mining takes work](docs/lessons/blockchain-blocks.html) | Explain expected mining attempts from leading-zero bits and hash rate. |
| [How compound interest grows money](docs/lessons/compound-interest.html) | Explain exponential growth and doubling. |
| [How DNA copies itself](docs/lessons/dna-replication.html) | Explain polymerase speed and fidelity. |
| [Why sirens change pitch](docs/lessons/doppler-effect.html) | Explain observed frequency from source speed toward the listener. |
| [Why Earth is warm](docs/lessons/greenhouse-effect.html) | Explain equilibrium temperature from sunlight and albedo, plus greenhouse warming. |
| [How hash tables stay fast](docs/lessons/hash-table.html) | Explain load factor and expected probes from items and buckets. |
| [How a heartbeat pumps blood](docs/lessons/heartbeat.html) | Explain cardiac output from rate and stroke volume. |
| [How gases push](docs/lessons/ideal-gas.html) | Explain pressure from temperature and volume with PV = nRT. |
| [How immune clones expand](docs/lessons/immune-response.html) | Explain exponential clonal expansion from doubling time. |
| [How inflation erodes purchasing power](docs/lessons/inflation.html) | Explain compounding price growth and real value. |
| [How lenses form images](docs/lessons/lens-optics.html) | Explain image distance and magnification with the thin-lens equation. |
| [How an LRU cache evicts Least-recently-used eviction over a deterministic request trace; capacity and locality are yours to move. Engine C · diagram 1.56 MB](docs/lessons/lru-cache.html) |  |
| [کش LRU چطور حذف می‌کند؟ حذف کم‌استفاده‌ترین داده روی یک ردیف درخواست قطعی؛ ظرفیت و محلی‌بودن دست توست. Engine C · diagram 1.45 MB](docs/lessons/lru-cache-fa.html) |  |
| [What a mortgage really costs](docs/lessons/mortgage-amortization.html) | Explain monthly payment and total interest from principal and rate. |
| [Inside one neuron](docs/lessons/neural-network-forward.html) | Explain a sigmoid neuron&#39;s activation from input and weight. |
| [How neurons hold charge](docs/lessons/neuron-signal.html) | Explain the potassium equilibrium potential with the Nernst equation. |
| [How Ohm&#39;s law governs circuits](docs/lessons/ohms-law.html) | Explain voltage, current, resistance and power. |
| [How orbits are falling forever](docs/lessons/orbit-gravity.html) | Explain orbital velocity and period. |
| [How a pendulum keeps time](docs/lessons/pendulum.html) | Explain period from length and gravity. |
| [How photosynthesis feeds the world](docs/lessons/photosynthesis.html) | Explain light and CO2 limits on plant growth. |
| [How continents drift](docs/lessons/plate-tectonics.html) | Explain displacement from plate speed over geologic time. |
| [How populations level off](docs/lessons/population-growth.html) | Explain logistic growth toward a carrying capacity. |
| [Why predator numbers cycle](docs/lessons/predator-prey.html) | Explain Lotka-Volterra equilibria from prey birth and predator death rates. |
| [How a projectile flies](docs/lessons/projectile-motion.html) | Explain range, height and flight time from launch speed and angle. |
| [Qubits in superposition](docs/lessons/quantum-superposition.html) | Explain measurement probabilities from the qubit state angle. |
| [Why queues explode](docs/lessons/queueing-theory.html) | Explain M/M/1 utilization and waiting time from arrival and service rates. |
| [How recursion branches](docs/lessons/recursion-tree.html) | Explain total calls from branching factor and depth. |
| [Time slows at speed](docs/lessons/relativity-time-dilation.html) | Explain gamma and traveler time from velocity as a fraction of light speed. |
| [Series versus parallel](docs/lessons/series-parallel-circuits.html) | Explain equivalent resistance of two resistors in series and parallel. |
| [How orders whip upstream](docs/lessons/supply-chain-bullwhip.html) | Explain order-variance amplification from lead time and forecast window. |
| [How supply and demand set prices](docs/lessons/supply-demand.html) | Explain equilibrium, shortage and surplus. |
| [The limit of engines](docs/lessons/thermodynamics-heat-engine.html) | Explain Carnot efficiency from hot and cold reservoir temperatures. |
| [How a Jet Engine Works High-bypass cutaway turbofan · Interactive 3D CAD studio Engine A · 3D spatial 1.54 MB](docs/lessons/turbofan.html) |  |
| [Where rainwater goes](docs/lessons/water-cycle.html) | Explain how rainfall splits into runoff and infiltration. |
| [How waves interfere](docs/lessons/wave-interference.html) | Explain double-slit fringe spacing from wavelength and screen distance. |

## 50 languages, any format in

Player chrome is localized for the **50 main world languages** by
speaker count (no near-duplicate slots), including **Iranian Persian
`fa-IR`** (فارسی (ایران), RTL, Arabic-script shaping in the HUD).
`visualize langs` lists them; RTL lessons mirror the dock, top bar,
sliders and evidence drawer. Every script renders from embedded font
packs — Latin/Arabic/Cyrillic/Greek/Hebrew subsets, 14 more scripts as
per-lesson packs, Han/kana/Hangul with dynamic per-lesson subsetting —
with native GSUB/GPOS shaping and bidi isolates
([references/i18n.md](references/i18n.md)).

`visualize ingest <file>` converts educational material in **txt, md,
html, csv, json, pdf, docx, pptx, epub, xlsx, odt, rtf, ods, srt, vtt,
ipynb or tex** (17 formats) into a lesson scaffold: detected language,
5–7 steps from the source's own structure, evidence claims pinned to
the source file's SHA-256. A faithful structured draft — refine
`model.rs`/`scene.rs` for full 3D fidelity
([references/ingest.md](references/ingest.md)).

## How a lesson works

- **Interactive** — controls ready, subject and result visible together;
  your first adjustment changes the model and a clearly labeled result.
- **Studio** — guided steps tell a causal story with narration;
  Play enters Studio, switching back preserves experiment, inputs,
  step, variant and camera.
- **Evidence** — every material claim pinned to a source excerpt by
  hash; 28 fail-closed gates before a lesson may ship.
- **Challenge** — nearby wrong answers, so guessing doesn't pass.
- **Talk** — ask the lesson questions (fa/en), grounded in its own
  evidence, with a native on-screen keyboard on phones.

A lesson is a directory: `lesson.json` (manifest — controls, variants,
5–7 steps, telemetry, challenge, evidence claims), `model.rs` (pure sim
+ reference tests), `scene.rs`, `.sources/` (hash-pinned excerpts).
Every built lesson embeds its manifest; the shared Rust/WASM player
parses it at runtime.

## Architecture

| Crate | Role |
|---|---|
| `viz-core` | Lesson contracts, validation, topic router, palette, i18n |
| `viz-geometry` | Engine A sculpted CAD primitives (lofted shells, airfoils) |
| `viz-diagram` | Engine C diagram layout (strip, track, arc-link) |
| `viz-render` | wgpu PBR clay renderer, volumetric WGSL, HUD, frame cache |
| `viz-player` | Player state, steps, sim models, challenge, evidence |
| `viz-compiler` | Single offline HTML packer (deflate-raw + basE91, SHA seal, CSP) |
| `viz-web` | Browser entry: canvas, orbit/pinch, voice, status diagnostics |
| `viz-cli` | `visualize` command (route/new/build/check/review/publish/ingest/langs/voice/voice-import/codemap/mcp/usage/export-svg/version) |

**Engines:** A (spatial) for physical subjects, C (diagram) for abstract
ones — strict split, enforced by types — plus drawing, iso, unfold,
graph, codemap and simulation routes (8 total).

**Phone-first budgets** (learned on a real Redmi, enforced in CI):
lesson ≤1.5 MB, no per-frame allocation churn, adaptive DPR cap
(1.5 → 1.25 → 1.0 under frame pressure, auto-recovering), MSAA queried
from the adapter, real WebGPU probe with WebGL2 fallback, on-page
error diagnostics instead of a blank page. A lesson is not "working"
until it renders live on a real phone.

**Honest boundary:** application code is 100% Rust. The browser file
also contains generated wasm-bindgen glue, an HTML shell and WGSL
shaders. No hand-written JS/TS/CSS.

**Supply chain:** locked crates allowlisted by name+version+checksum,
build-execution inventory fail-closed, builds `--locked --offline`.

## Deploy

- **Live gallery:** <https://viz.thin-wave.nyc.boxd.sh/> (mirror of `docs/`).
- **GitHub Pages:** from `docs/` (prebuilt lessons committed, zero
  configuration), or the `pages.yml` workflow rebuilds from source.
- **CI:** tests on Linux/Windows/macOS + WASM size-budget gate,
  CodeQL, lesson gates, audit scenarios (6 workflows).
- **Releases:** tag `v*` builds native `visualize` binaries for Linux,
  Windows and macOS (Intel + Apple Silicon). See
  [CHANGELOG.md](CHANGELOG.md).

## Credits and license

MIT. A rewrite and upgrade of the
[Visualize](https://github.com/Aaryan1524/Visualize) agent skill
© 2026 Aaryan — same license, attribution kept. Porting follows the
[rust-anything](https://github.com/erkamyaman/rust-anything) method:
record the original, replay the same inputs, gate on held-out inputs.
Full inventory and stack rationale: [PORTING-LEDGER.md](PORTING-LEDGER.md).
See [LICENSE](LICENSE).

---

**If Visualize-Rust helped you understand something, a ⭐ star helps other
learners find it** — and following
[@hiwazenpromo](https://github.com/hiwazenpromo) is the best way to see
what gets built next. Issues and lesson requests are welcome.

