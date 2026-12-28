# Lesson format — `lesson.json`, `model.rs`, `scene.rs`

```sh
visualize route "<topic>"
visualize new <slug> --engine spatial|diagram   # scaffolds lessons/<slug>/
visualize build lessons/<slug>                  # -> single offline HTML
visualize check lessons/<slug>
visualize review lessons/<slug>
visualize publish <html> --docs docs
```

A lesson directory holds `lesson.json` (the manifest — agent-authored,
embedded verbatim in the HTML, parsed back by the player),
`model.rs` (pure sim), `scene.rs` (geometry/instrument), tests, and
private `.sources/` excerpts (`evidence.md`). The manifest parser is
hand-rolled (no serde in the phone WASM): unknown fields are ignored,
missing required fields error with the field name. Exact keys only —
a misnamed key is silently ignored, so copy from the schema below.

## `lesson.json` schema, field by field

Top level:

| Field | Type | Required | Rule |
|---|---|---|---|
| `slug` | string | yes | stable id, matches directory |
| `topic` | string | yes | the user's question, verbatim-ish |
| `about` | string | no (`""`) | one-line caption, not a subtitle paragraph |
| `engine` | `"spatial"` \| `"diagram"` | yes | strict split; anything else errors |
| `mode` | `"interactive"` \| `"studio"` | no (`"studio"`) | opening view; Play always enters Studio |
| `controls` | array | yes | see below; ids unique |
| `variants` | array | yes | presets owning control values |
| `steps` | array | yes | **5–7**, enforced |
| `telemetry` | array | yes | 2–4 readouts |
| `challenge` | object \| `null` | yes | one verified try-out, or null |
| `evidence` | object | yes | `{claims, refresh_by, domain}` |

`controls[]` — user-adjustable inputs; `id` is stable (deep links use it):

| Field | Rule |
|---|---|
| `id`, `label` | required strings |
| `min`, `max`, `default` | required numbers; default on the step grid |
| `step` | grid size, default `1`; values clamp + snap to grid |
| `unit` | string or `null` (`"%"`, `":1"`) |

`variants[]` — `{name, values}`: `name` required; `values` maps
control id → number. Variant-owned keys are locked: **no step may
override them** (validation error). Unknown control ids error.

`steps[]` — the causal storyboard:

| Field | Rule |
|---|---|
| `title` | required, ≤8 words |
| `caption` | one line, default `""` |
| `narration` | required, non-empty; 1–2 spoken sentences (`voice.md`) |
| `focus` | part/element ids lit this step (`[]` = all neutral) |
| `accents` | accented ids = callouts: **≤2 spatial, ≤1 diagram**, enforced |
| `sim` | control overrides for this step; never variant-owned keys |
| `claims` | evidence claim ids this step relies on; must resolve |

Effective values resolve defaults ← variant ← step, then clamp/snap.

`telemetry[]` — `{key, label, unit, decimals}`: `key` names a model
output; `decimals` default `0`. Finite at every control setting.

`challenge` — `{prompt, output_key, target_min, target_max}`: solved
when the model output is inside `[target_min, target_max]`, re-checked
live (moving controls back out un-solves it). For a compound condition
(variant + threshold), gate it in the model as a dedicated output key
— never weaken the check.

`evidence.claims[]` — `{id, text, source_title, source_url,
excerpt_sha256, assumption}`; `evidence.refresh_by` ISO date or null;
`evidence.domain` benchmark name or null. Full rules: `evidence.md`.

## Minimal example (diagram, abbreviated steps shown once)

```json
{
  "slug": "lru-cache",
  "topic": "How an LRU cache evicts",
  "about": "Least-recently-used eviction on a tactile rail",
  "engine": "diagram",
  "mode": "interactive",
  "controls": [
    {"id": "capacity", "label": "Capacity", "min": 2, "max": 8,
     "step": 1, "default": 4, "unit": null}
  ],
  "variants": [{"name": "Tight", "values": {"capacity": 3}}],
  "steps": [
    {"title": "A full cache must choose", "caption": "4 slots, 5th key arrives",
     "narration": "When every slot is full, the cache evicts the key used least recently.",
     "focus": ["track"], "accents": ["track"],
     "sim": {}, "claims": ["lru-eviction"]}
    /* …4–6 more steps, 5–7 total… */
  ],
  "telemetry": [
    {"key": "hitRate", "label": "Hit rate", "unit": "%", "decimals": 0}
  ],
  "challenge": {"prompt": "Reach 70% hits", "output_key": "hitRate",
                "target_min": 70, "target_max": 100},
  "evidence": {
    "claims": [
      {"id": "lru-eviction",
       "text": "LRU evicts the least recently used entry.",
       "source_title": "…primary source…", "source_url": "https://…",
       "excerpt_sha256": "<sha256 of .sources/lru-eviction.txt>",
       "assumption": null}
    ],
    "refresh_by": "2027-01-01",
    "domain": null
  }
}
```

## `model.rs` — the `SimModel` contract

One pure model drives animation, telemetry, and the challenge.
Single source of truth: the scene never recomputes model arithmetic.

```rust
use std::collections::BTreeMap;
use viz_core::SimModel;

pub struct MyModel;

impl SimModel for MyModel {
    fn evaluate(&self, params: &BTreeMap<String, f64>, t: f64)
        -> BTreeMap<String, f64>
    {
        // read controls with defaults, clamp to the control range
        let capacity = params.get("capacity").copied().unwrap_or(4.0)
            .clamp(2.0, 8.0);
        let mut out = BTreeMap::new();
        out.insert("hitRate".into(), /* … */ 0.0);
        out
    }
}
```

- [ ] Pure and deterministic: same params + `t` → same outputs,
      native and WASM bit-exact. No I/O, no randomness, no clock —
      `t` (seconds) is passed in.
- [ ] Missing params fall back to control defaults; every input
      clamped to its control range before use.
- [ ] Outputs finite for every reachable input, including `t = 0`.
      No NaN ever reaches telemetry, uniforms, or the challenge.
- [ ] Every `telemetry[].key` and `challenge.output_key` is an
      output key; scene-driving quantities (speeds, glow, flow
      rates) are output keys too.
- [ ] Reference cases + nearby wrong answers in tests, written from
      independent derivations before/alongside the model
      (`verification.md`).

## `scene.rs` — geometry/instrument template

Scaffolded by `visualize new`; fill in the subject, keep the contract:

- Builds meshes/instrument elements **once** (instanced kits for
  repeated parts); per frame only uniform writes + draws
  (`phone-budgets.md`).
- Registers part/element ids matching `steps[].focus`/`accents`;
  focus/accent/reveal are state changes, not rebuilds.
- Reads sim outputs for every moving/glowing/flowing quantity;
  sim-hidden parts stay hidden against step reveals.
- Engine A: sculpted forms + volumetrics (`engine-a.md`).
  Engine C: strip/track/arc-link/stage-node/flow-pipe, stale
  elements pruned each sync (`engine-c.md`).
- Palette tokens only for structure; accents mean one thing each.
