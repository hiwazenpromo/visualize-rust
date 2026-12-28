# Launch posts — ready to post (English, honest, no spam)

Post once per channel, answer every comment yourself, never buy or fake
engagement. Stagger: Show HN + r/rust day 1, X thread same day,
Product Hunt after the GitHub repo is live with the social preview set.

## Show HN

Title: Show HN: Visualize-Rust – any topic becomes a touchable 3D lesson in one offline HTML file (100% Rust)

Body:
Hi HN. I rewrote the open-source Visualize agent skill
(https://github.com/Aaryan1524/Visualize, MIT — full credit to Aaryan for
the original idea) from TypeScript/Three.js/Node into 100% Rust:
wgpu/WebGPU compiled to WASM plus a native binary, no Node, no npm.

Ask your coding agent to explain anything and it builds a manipulable 3D
model: running simulation, sliders, a guided causal story, evidence pinned
to sources, and a challenge. Each lesson is ONE offline HTML file
(1.33–1.56 MB) with engine, fonts and neural narration inside.

Measured, not marketed: 39 voiced lessons, 50 languages incl. Iranian
Persian (fa-IR) with RTL, 17 ingest formats (pdf/docx/pptx/epub/…),
startup 1.39 ms vs 93 ms Node, and 101 automated test cycles on a real
Redmi phone at 57–59 fps with WebGPU live.

Live gallery: https://viz.thin-wave.nyc.boxd.sh/
Repo: https://github.com/hiwazenpromo/visualize-rust

Happy to answer anything about the Rust/WASM payload packing (deflate-raw
+ basE91), the native text shaping, or the phone budgets.

## Reddit r/rust

Title: I rewrote a TypeScript/Three.js agent skill in 100% Rust (wgpu/WebGPU) — 39 voiced 3D lessons, each one offline HTML file

Body: same facts as Show HN, lead with the Rust parts: native SHA-256,
XML tokenizer, ZIP reader, PDF extractor, GSUB/GPOS shaping engines,
1,748 tests, zero runtime deps, lesson-min ratio 0.666 vs upstream.
Credit Aaryan1524/Visualize in the first paragraph. Link live gallery +
repo. Flair: project.

Also suitable: r/WebGPU, r/ClaudeAI (skill angle), r/edtech — one post
each, tailored first paragraph, never copy-paste identical.

## X thread (6 posts)

1. Reading about a jet engine is not understanding a jet engine. So I
built a tool that turns any topic into a 3D lesson you can touch. 🧵
[attach social preview image]
2. It's a from-scratch Rust rewrite of @Aaryan1524's Visualize skill
(MIT) — credit where it's due. TypeScript+Node out, wgpu/WebGPU in.
3. Every lesson is ONE offline HTML file, 1.33–1.56 MB: engine, fonts,
neural voice inside. 39 lessons, 50 languages incl. Persian RTL.
4. Verified on a real phone: 101 automated cycles, 57–59 fps, WebGPU
live, fa voice 18/20, en 20/20.
5. Live gallery (open on your phone): https://viz.thin-wave.nyc.boxd.sh/
6. Repo: https://github.com/hiwazenpromo/visualize-rust — a ⭐ helps
others find it. What topic should become a lesson next?

## Product Hunt

Name: Visualize-Rust
Tagline: Any topic becomes a touchable 3D lesson in one offline file
Description: Agent skill, 100% Rust (wgpu/WebGPU). 39 voiced lessons,
50 languages, 17 ingest formats, no Node. Inspired by and crediting
Aaryan1524/Visualize (MIT), rewritten and upgraded from scratch.
First comment: maker story + live gallery link + phone numbers.

## Upstream credit post (do this first)

Open a friendly issue/discussion on Aaryan1524/Visualize: thank the
author, link the Rust rewrite, list what changed, invite feedback.
Genuine credit first — it is also the single best visibility channel.
