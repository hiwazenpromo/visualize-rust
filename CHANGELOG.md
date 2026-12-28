# Changelog

## 1.0.0 — 2026-12-28

First deploy-ready release. 100% Rust application code (wgpu/WebGPU,
WebGL2 fallback), no Node, no hand-written JS/TS/CSS.

- 39 voiced lessons in the `docs/` gallery, each one offline HTML file
  (1,330,837 / 1,362,509 / 1,556,473 B min/median/max), neural narration
  embedded as Opus (fa + en), owner ear-verified 18/20 fa, 20/20 en.
- 50 languages incl. Iranian Persian (fa-IR), RTL mirroring, native
  GSUB/GPOS shaping, bidi isolates, dynamic CJK subsetting.
- Any-format ingest: 17 formats (txt/md/html/csv/json/pdf/docx/pptx/
  epub/xlsx/odt/rtf/ods/srt/vtt/ipynb/tex), claims hash-pinned.
- 8 engines, 11 primitives, 8 volumetrics, 15 finishes, talk-to-lesson
  with native on-screen keyboard, codemap, 125 MCP audit tools,
  28 evidence gates, 6 CI workflows.
- Phone-verified on a real Redmi over 101 automated cycles:
  57-59 fps, WebGPU live, 3D orbit by finger, zero layout overlap;
  adaptive DPR cap under frame pressure.
- Supply chain: locked crates allowlisted by name+version+checksum,
  build-execution inventory fail-closed, builds `--locked --offline`.

License: MIT, keeping the original Visualize attribution (Aaryan).
