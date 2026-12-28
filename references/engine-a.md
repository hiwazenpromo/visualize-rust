# Engine A — Spatial (wgpu PBR clay CAD)

For every physical subject: machines, instruments, vehicles, organs,
astronomical systems, fluid/thermal/optical devices. If it exists in
space and has a real layout, it is Engine A — never a diagram of boxes.

```sh
visualize route "<topic>"                 # confirms spatial vs diagram
visualize new <slug> --engine spatial
```

Ambiguous route → ask the user; do not guess. A topic with both a
physical object and an abstract process: the object is the scene, the
process is shown *in* it (flow, heat, motion), not as a separate diagram.

## Ground the object before modelling

- [ ] Verify the real layout first: asymmetric arrangement, flow/load
      paths, proportions, and 3–5 canonical numbers (dimensions, ratios,
      speeds) from primary sources → these become evidence claims
      (see `evidence.md`).
- [ ] Record them in a `VERIFIED_ARCHITECTURE` comment at the top of
      `scene.rs`: what was checked, what is reconstructed/inferred.
- [ ] Inferred internals (undisclosed by the maker) render translucent/
      frosted and are labelled inferred — never presented as known.
- [ ] One part per real element, counted true (one blade row = the real
      blade count if the count is the lesson; otherwise state the
      simplification as an assumption).

## Sculpted CAD, never stacked boxes

A box proxy reads as a diagram and teaches nothing about the object.
Build compound-curved forms from `viz-geometry`:

- `lofted_shell(rings)` — bodies, cowlings, fuselages, hulls, organ
  walls: a sequence of cross-section rings (`ring_x(x, radius, segments)`
  for round stations, custom point rings for asymmetric ones).
- `airfoil_section(code, chord, points)` — NACA 4-digit sections for
  wings, fan/compressor blades, fins, spoilers. Twist/sweep by lofting
  rotated, offset sections.
- `disc_x(x, radius, segments, flip)` — caps, bulkheads, rotor faces.
- Turned parts (shafts, collars, hubs): lofted rings of varying radius
  along the axis, with bevel stations — not cylinders with sharp rims.
- Plates/blocks only where the real part *is* a plate/block, with
  beveled edges.

Craft rules:

- [ ] No floating parts: every sub-assembly connects via struts,
      collars, flanges, mounts, or a base. A part rests on something.
- [ ] Distinct functions get distinct silhouettes; the learner should
      tell parts apart before reading any label.
- [ ] Detail belongs to its part and moves with it (seams, fasteners,
      vents modelled on the part, instanced where repeated — one draw
      call per repeated kit, built once; see `phone-budgets.md`).
- [ ] Sim-driven hiding must not be overridden by step reveal glides:
      parts the model hides stay hidden until the model shows them.
- [ ] Cutaway over x-ray: remove a sector of shell so internals are
      seen in place, with wall thickness visible at the cut faces.

## Clay palette (locked tokens)

Structure is monochrome; saturation is meaning. Renderer takes only
these tokens for structure (`viz_core::palette`):

| Token | Hex | Use |
|---|---|---|
| clayLight | `#f1f0ea` | outer housings, plates, shells |
| clayMid | `#d6d4cc` | secondary casings, inner baffles |
| clayDark | `#9b9991` | frames, collars, structure |
| graphite | `#4b4e54` | shafts, fasteners, machined metal |
| paper (light bg) | `#f6f5f0` | light-theme backdrop |
| obsidian (dark bg) | `#111317` | dark-theme backdrop |

Accents — reserved for the current focus and for invisible forces,
one meaning per accent per lesson, stated where first used:

| Accent | Meaning |
|---|---|
| orange | drive, energy, primary focus |
| cobalt | cool flow, intake, data in |
| ember | heat, pressure, combustion |
| teal | verified/clean state, mist, exhaust-clean |
| gold | compression, torque, charge |

- [ ] Natural materials (wood, bronze, felt, rubber, copper, tissue)
      keep their hue under focus; everything else obeys the lock.
- [ ] Exactly one focus story per step: focused parts take the accent,
      the rest recede toward the backdrop tone (mix, not transparency).
- [ ] Light rig and exposure are recorded constants (ACES 1.06, rim
      0.52 in light theme) — do not retune per lesson to fix a dark
      model; fix the model's tones instead.

## Camera

- Orthographic by default: frustum height 7.5, near 0.2, far 120.
  Ortho keeps proportions honest and steps comparable.
- Telephoto (fov 26) only when product-lens depth genuinely fits the
  subject; record the choice in `scene.rs`.
- Orbit: drag rotate, pinch/wheel zoom, zoom clamped 0.45–4.2, polar
  clamped 0.06π–0.88π so the model never flips. Orbit acts on open
  canvas only, never over HUD controls.
- [ ] Frame so the subject clears the bottom caption pill and Tune
      drawer (aim the target slightly low) at phone aspect, not just
      desktop.
- [ ] Same framing family across steps: move/zoom to what the step is
      about, but no jump cuts that lose the object's orientation.
- [ ] Subject spans the frame: ≥85% unobstructed canvas, subject large
      enough that its smallest taught part is legible on a phone.

## Volumetrics for invisible forces (WGSL)

Air, plume, heat, mist, and flow are shaders, not transparent cones:

- Air volume: soft fBM mist shells, cobalt→sky, alpha capped 0.52.
- Jet plume: hot core, Mach-diamond banding, ember shear sheath;
  intensity/length driven by sim outputs via uniforms.
- Combustor/mist/ribbons: same pattern — a volume whose density,
  colour, and speed come from the model, updated by uniform writes
  only (no per-frame allocation; `phone-budgets.md`).
- [ ] Every volumetric quantity maps to a sim output key; if the
      slider doesn't change the volume, the volume is decoration —
      wire it or remove it.
- [ ] Direction is unambiguous: flow visibly travels source → sink,
      and a rate has a visible source.

## Steps and callouts

- 5–7 steps, causal order: each step changes one thing and the change
  is visible at rest, not only mid-transition.
- **≤2 callouts per step** (enforced: `Lesson::validate` counts
  `accents`). A callout anchors on its part's outer surface, sits in
  open margin, and never lies across another part or the HUD.
- Part names 1–3 words; step title ≤8 words. If it needs a paragraph,
  it belongs in narration/Evidence, not on the canvas.
- Telemetry: 2–4 quiet readouts bound to sim output keys, visible in
  both modes, finite at every control setting.
