# Engine C — Diagram (Braun/Rams tactile instruments)

For every abstract topic: algorithms, data structures, protocols,
distributed systems, ML, math, finance, circuits-as-logic. If the
subject has no physical body, it is Engine C — never a fake 3D scene.

```sh
visualize route "<topic>"                 # confirms diagram vs spatial
visualize new <slug> --engine diagram
```

Ambiguous route → ask the user; do not guess.

## The instrument look

A Braun/Rams hardware instrument on paper, not a SaaS dashboard:

- Light: warm gallery paper `#f6f5f0`; tiles/keys in clay tones
  (`#f1f0ea` / `#d6d4cc` / `#9b9991`), graphite `#4b4e54` for ink and
  machined detail. Dark: matte-ivory ceramic tiles on obsidian
  `#111317` — high contrast is intentional.
- [ ] Zero nested dashed boxes, zero top banners, zero badge soup.
      Structure comes from milled rails, keycaps, cavities, hairlines.
- [ ] Saturated accents (orange/cobalt/ember/teal/gold) mean exactly
      one thing each in this lesson — hit, miss, active, evicting,
      verified — and the meaning is stated where first used.
- [ ] Exactly one lit thing per step; everything else recedes.
- [ ] Text is short: part names 1–3 words, step title ≤8 words,
      numbers tabular. A label that doesn't fit is not drawn; nothing
      essential lives only in a small face label (phones shrink the
      whole instrument rather than rearranging it).
- [ ] ≥85% unobstructed canvas. The instrument is the page.

## The five primitives — map the concept, don't decorate

Choose by what the thing *is* in the concept:

| Primitive | Use for | Behaviour |
|---|---|---|
| `strip` | sequences, queues, registers, arrays, tapes | row of keycap cells; active cell depresses/lights; index shown |
| `track` | active pools, windows, recency rails, caches | milled rail with numbered cavities; tiles lift-and-arc on reorder; eviction drops off the named edge |
| `arc-link` | pointers, references, dependencies, jumps | whisper-thin Bézier; inactive = hairline, active = one gliding pulse dot |
| `stage-node` | endpoints, states, graph/tree nodes, actors | ceramic tile or dial circle; idle/active/muted states |
| `flow-pipe` | channels, streams, request/response, data flow | hairline conduit with packet beads; opposing directions get offset lanes (±laneOffset), never one shared line |

Layout primitives live in `viz-diagram` (`strip`, `arc_link`,
`ease_out_cubic`, `Rect`); `track`/`stage-node`/`flow-pipe` follow the
same geometry vocabulary in `scene.rs` until they land in the crate —
build them from `Rect` + tessellation, same tokens, same states.

Mapping rules:

- [ ] Build the shape the field already draws (ring for circular,
      tree for hierarchy, timeline for time). If a textbook sketch
      teaches it better than a rail of slots, use the textbook shape.
- [ ] One element per real element, counted true: one tile per cache
      slot, one bead per packet in flight, one coin per charge.
- [ ] Draw the cause: what is consumed travels to what consumed it;
      a rate has a visible source; an evicted tile visibly leaves by
      the eviction edge to somewhere meaningful.
- [ ] A pointer stands at its own slot, straight below/above it on
      screen — not on a lane in front of the rail.
- [ ] Identities the scene names are always drawn; a connection's
      tone shows whether it is in use. Idle ≠ active ≠ absent.
- [ ] Motion order: exits, then moves, then entries. Reorders hop
      over neighbours (arc), never slide through them.
- [ ] Dynamic sync prunes stale elements every step/variant change
      (remove-missing): no ghost tiles, arcs, or beads from a
      previous state.
- [ ] Stage size is constant across steps — layout must not grow or
      shrink per step (history-dependent framing is a defect).

## Steps and callouts

- 5–7 steps, causal order; the change each step teaches is visible
  at rest after the transition, not only during it.
- **≤1 callout per step, in the outer margin** (top or bottom;
  enforced: `Lesson::validate` counts `accents`, max 1 for diagram).
  The instrument labels itself; the callout names the one idea.
- [ ] Callout leader is short, lands on its element, crosses nothing
      that matters at that step.
- Controls change the instrument and a labelled result together: the
  first adjustment a learner makes must visibly do something.
- Telemetry: 2–4 quiet readouts bound to sim output keys (hit rate,
  depth, cost…), finite at every control setting, agreeing with what
  the instrument shows — one `SimModel`, no second arithmetic in the
  scene (see `lesson-format.md`).
- Challenge success is checked against the model, and clears if the
  learner moves controls back out of the passing condition.
