# Phone budgets — hard rules learned on a real Redmi

Every rule below exists because a real phone showed a blank page or
crashed. They are enforced in the build/check path, not advice.
A lesson is not "working" until it renders live on a real phone.

## The budgets

| Budget | Limit | Why |
|---|---|---|
| Single-file HTML | **≤1.5 MB** | Phone download/parse/memory; the 3.93 MB raw-base64 build crashed the phone. Reference: turbofan lesson 1.27 MB. |
| WASM embed | deflate-raw compressed, `DecompressionStream('deflate-raw')` in the shell | Raw WASM base64 inflates ~33%; deflate roughly halves the file. It must be `deflate-raw`, not `deflate`/`gzip` — wrong format = blank page. |
| WASM profile | `opt-level=z`, no PNG encoder in the web build | egui's text stack alone added ~2.4 MB and broke the budget; the phone file uses the HUD glyph atlas (36 KB subset font) over the same player state. Audit every new dependency against size before adding it. |
| Per-frame allocation | **zero** GPU/CPU churn: FrameCache builds pipelines, MSAA/depth textures, and buffers once; per frame = uniform writes + draws | Recreating MSAA/depth textures and all buffers every frame crashed the phone seconds after first paint. Resize is the only rebuild trigger. |
| DPR | cap **1.5**, max canvas dimension **1440** | Full-DPR rendering on a phone GPU is fill-rate suicide; 1.5 is visually indistinguishable for clay CAD at arm's length. |
| MSAA | sample count **queried from the adapter** (4 if supported, else 1) | Hard-coded 4 fails on WebGL2 adapters that can't multisample the surface format. |
| Backend | real WebGPU probe (`new_instance_with_webgpu_detection`) + **WebGL2 fallback**, backend-correct limits | `navigator.gpu` existing ≠ an adapter existing. Locking onto WebGPU without probing is wgpu's documented trap — it produced the blank page. |
| Diagnostics | on-page `#viz-status` always: loading → backend/MSAA line, or the exact error/panic text | A failure must be a readable message, never a blank paper page. If it breaks on the learner's phone, the status line is the bug report. |
| External refs | zero — one offline HTML file, SHA-256 sealed | Lessons are shared as files and opened offline; a CDN font or script is a blank page waiting for a tunnel. |

## Blank-page lessons, as rules

1. **Probe, don't assume.** Adapter creation can fail where the API
   exists. Probe for real, fall back to WebGL2, show which backend
   won in `#viz-status`.
2. **Every failure path writes to `#viz-status`.** Init errors,
   panics, decompression failures — caught and displayed. An
   unhandled rejection in the shell is a blank page.
3. **Init name is generated, not guessed.** The wasm-bindgen entry
   (`__wbg_init`) comes from the generated glue; hand-writing the
   call name broke startup once. Use the glue as generated.
4. **`deflate-raw` exactly.** Compressor and `DecompressionStream`
   format strings must agree; test the packed file, not the parts.
5. **Canvas sized to screen** before first frame, `touch-action:none`
   so orbit/pinch gestures reach the canvas instead of scrolling.

## Crash lessons, as rules

1. **Build GPU resources once.** FrameCache owns textures/buffers/
   pipelines; scene code writes uniforms and issues draws. Anything
   allocated per frame is a bug, however small.
2. **Cap the pixels.** DPR 1.5 / 1440 max dimension, MSAA queried.
   Desktop headless shots prove nothing about phone fill rate.
3. **Cap the bytes.** ≤1.5 MB total. New crate, font, texture, or
   font pack: measure the HTML before/after; if it breaks
   the budget, it doesn't ship in the phone file. (Voice is device
   speech synthesis — zero embedded bytes; see voice.md.)
4. **Instanced density.** Repeated hardware (blades, fasteners, fins,
   tiles, beads) is one instanced draw built once, not N meshes
   rebuilt per step.
5. **Step/variant changes write uniforms, not geometry.** Focus,
   reveal, flow intensity, and camera are state, not rebuilds.

## Verify

```sh
visualize build lessons/<slug>
visualize check lessons/<slug>   # size + zero-external-refs gate
```

Then the only verdict that counts: the exact final HTML on a real
phone — renders, `#viz-status` names the backend, orbit/pinch and
sliders live, survives a full Studio play-through without crashing.
Report "not phone-verified yet" until that screenshot exists
(`verification.md`).
