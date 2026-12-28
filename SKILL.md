---
name: visualize-rust
description: Use Visualize-Rust when someone wants to see how something works, explore a what-if, compare changing inputs, or follow a process visually. Create an interactive offline model or a guided visual lesson for mechanisms, spatial relationships, algorithms, data flow and math, rendered with wgpu/WebGPU from 100% Rust. Examples include cutaways, simulations and step-by-step explanations. Respect requests for plain text, Mermaid, raw SVG or another specific format. Skip simple fact lookups, image generation and UI styling.
license: MIT
metadata:
  version: "1.0.0"
---

# Visualize-Rust

A 100%-Rust rewrite and upgrade of the Visualize agent skill
(Aaryan1524/Visualize, MIT). For Claude Code, Codex and Antigravity.
Requires Rust 1.87+ (`rustup`), and Chrome/Chromium for browser checks.
No Node, no npm.

## Choose the opening view

- **Interactive** for exploration and "what happens if": controls ready,
  subject and result visible together, first adjustment changes the model
  and a clearly labeled result.
- **Studio** for guided lessons and narration: first explanation visible,
  steps tell a causal story, voice when requested.

Both views share one scene, one pure `SimModel`, one Evidence panel and
one offline HTML file. Play enters Studio; switching back pauses playback
and preserves the experiment, inputs, step, variant and camera.

## Engines (strict split)

- **Engine A (spatial)** — every physical object, machine, instrument,
  vehicle, organ or astronomical system. wgpu PBR clay CAD, sculpted
  lofted shells / airfoil wings (never stacked-box proxies), volumetric
  WGSL air/plume, orthographic camera by default.
- **Engine C (diagram)** — every abstract, conceptual, CS or math topic.
  Braun/Rams tactile instruments: strip, track, arc-link, stage-node,
  flow-pipe.

`visualize route "<topic>"` picks the engine; ambiguous topics ask.

## Phone-first budgets (hard rules, learned on a real Redmi)

- Lesson HTML ≤ ~1.5 MB: `opt-level=z` wasm profile, deflate-raw + basE91 payload v2 (glue+WASM+font+voice in one
  stream), no PNG encoder in the web build.
- No per-frame GPU/CPU allocation churn: build GPU resources once
  (FrameCache), per frame only uniform writes + draws.
- Adaptive DPR cap (1.5 -> 1.25 -> 1.0 under sustained frame
  pressure, auto-recovering), max canvas dimension 1440, MSAA sample count queried
  from the adapter, WebGPU probed for real with WebGL2 fallback.
- On-page `#viz-status` diagnostics always: a failure is a readable
  message, never a blank page.
- A lesson is not "working" until it renders live on a real phone.

## Pipeline

1. Ground every material claim in primary sources; pin excerpts by hash;
   map steps/callouts/challenges to claim ids. Unknowns are explicit.
2. Write the pure sim model + reference cases + nearby wrong answers
   before the scene. Porting existing lessons follows rust-anything:
   record the original, replay the same inputs, gate on held-out inputs.
3. Build the scene with locked palette tokens (monochrome structure,
   saturated accents only for focus and invisible forces), ≤2 callouts
   per step (≤1 in Engine C), 5–7 steps.
4. Drive the toolchain (one native binary, no Node):
   `visualize route "<topic>"`, `visualize langs` (50 languages;
   Persian is Iranian Persian `fa-IR`, RTL),
   `visualize new <slug> --engine ... --lang fa-IR`, or start from
   existing material in any format:
   `visualize ingest <file>` — 17 formats: txt/md/html/csv/json/pdf/docx/pptx/epub/xlsx/odt/rtf/ods/srt/vtt/ipynb/tex
   (faithful structured draft — refine model/scene, never ship unrefined),
   edit `lessons/<slug>/lesson.json` + `model.rs`,
   `visualize check lessons/<slug>` (gates + headless light/dark shots),
   `visualize build lessons/<slug>` (one offline HTML, ≤1.5 MB),
   then phone verification on a real device.
5. `visualize review lessons/<slug>` emits the packet; two independent
   fresh-context verifiers (concept/evidence/physics and visual design)
   report before a lesson is called reviewed.
   `visualize publish <lesson.html> --docs docs` updates the gallery.

Read the matching reference before authoring: `references/engine-a.md`,
`references/engine-c.md`, `references/evidence.md`, `references/voice.md`,
`references/verification.md`, `references/phone-budgets.md`,
`references/lesson-format.md`, `references/i18n.md` (50 languages,
fa-IR/RTL, font subsets), `references/ingest.md` (any-format input),
`references/learner-data.md` (anonymous pre/post outcome data).

See `PORTING-LEDGER.md` for the full inventory, stack rationale, phase
status and the honest boundary: application code is 100% Rust; the
browser file additionally contains generated wasm-bindgen glue, an HTML
shell and WGSL shaders. No hand-written JS/TS/CSS.

Also available natively in Rust: talk-to-lesson grounded Q&A,
`visualize codemap` for codebase/PR maps, drawing/iso/unfold engines,
tissue/cloth/globe/light-bending primitives, `visualize voice`
recorded formant narration, Evidence V2 fail-closed gates.

## Shipped state (v1.0.0, phone-verified)

39 voiced lessons in the `docs/` gallery (1.33-1.56 MB each, all under
the 1.5 MB phone budget class), 50 languages incl. fa-IR, 17 ingest
formats, 8 engines, 125 MCP audit tools (`visualize mcp`), 28 evidence
gates. Verified on a real Redmi over 101 automated cycles: 57-59 fps,
WebGPU live, fa neural voice 18/20 and en 20/20 by the owner's ear,
3D orbit by finger. Neural narration is embedded per lesson (Opus);
device speech is only a fallback and never reads a lesson in a
wrong-language voice.
