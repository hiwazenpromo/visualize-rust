# Verification — tests, replay gates, shots, two verifiers, phone

Never self-review. A lesson is "reviewed" only after every gate below
passes on the *final* bytes; any rebuild that changes the file
invalidates prior shots, reviews, and hashes.

## 1. Model tests (`cargo test`)

```sh
cargo test --workspace
```

- [ ] Reference cases written *before* the model, derived
      independently (hand calculation, trace, primary source) — not
      copied from the model's own output.
- [ ] Every simulated claim and every challenge has a passing case
      **and a nearby wrong answer** that must fail (off-by-one input,
      wrong variant, just-outside target range).
- [ ] Boundaries: min/max of every control, defaults, each variant's
      values, `t = 0` and a late `t`. Outputs finite — no NaN, no
      infinity, at any reachable input.
- [ ] Determinism: same params → same outputs, native and WASM
      (bit-exact; the model is pure — see `lesson-format.md`).

## 2. Replay / held-out gates (porting existing lessons)

Porting follows rust-anything: record the original, replay, gate on
held-out inputs, never memorise recorded answers.

1. **Record** the original's behaviour: reference values at named
   inputs (e.g. turbofan fan push 35/80/83 at bypass 1/8/10,
   turbine 55/80/82, squeeze 30 at full throttle).
2. **Replay** the same inputs against the Rust model in tests; exact
   match required.
3. **Held-out gate**: additional inputs the port was not tuned on
   (interior points, boundaries, the other variant) checked against
   independently derived expectations. Passing only the recorded
   points proves memorisation, not a port.
- [ ] Palette/camera/light constants are replay-gated the same way
      (recorded values in tests, e.g. ortho frustum 7.5, rim 0.52,
      ACES 1.06) — a "looks close" retune fails the gate.

## 3. Build and check

```sh
visualize build lessons/<slug>     # single offline HTML, SHA-sealed
visualize check lessons/<slug>     # validation + budgets + evidence gate
```

`check` must be green before review: `Lesson::validate` (5–7 steps,
callout budget, no step overriding variant keys, claim ids resolve,
narration non-empty), evidence release-ready (`evidence.md`), HTML
≤1.5 MB and zero external references (`phone-budgets.md`).
Fix the lesson, never the check; never update a hash/digest just to
pass.

## 4. Headless screenshots, light + dark

- [ ] Fresh shots of the final build: step 0 light, step 0 dark, a
      mid-focus step, final step — headless wgpu (llvmpipe Vulkan is
      fine; it proves layout/tones, not phone performance).
- [ ] Inspect them yourself before dispatching verifiers:
      silhouette/proportions, joints connected, callouts in margin
      and off geometry/HUD, caption pill clear, light/dark contrast,
      subject large in frame, exactly one focus story per step.
- [ ] Both modes exercised: Interactive controls move model +
      telemetry; Play enters Studio, 6 s/step; switching back pauses
      and preserves state; challenge passes *and* un-passes when
      controls move back out.
- Shots are evidence for verifiers, not proof of phone behaviour.
- Lavapipe restore recipe (round 121, verified on Ubuntu 24.04 VM
  whose apt sources ship no mesa candidate): point apt at the
  official archive with a throwaway sources list, download (never
  install) the driver package, extract it, rewrite the ICD
  manifest to an absolute library path, and run headless with
  `VK_ICD_FILENAMES=/tmp/mesa/lvp_icd.json`. Measured round 121:
  mesa-vulkan-drivers 25.2.8-0ubuntu0.24.04.5, adapter
  `llvmpipe (LLVM 20.1.2, 256 bits) (Vulkan)`, player light/dark
  shots regenerated (99,520 / 115,893 bytes) and inspected.
  `/tmp` is ephemeral: re-run the recipe after a VM restart.

## 5. Two independent verifiers (parallel, fresh context)

```sh
visualize review lessons/<slug>    # emits the review brief/packet
```

Dispatch **both**, read-only, zero shared build context, in parallel
(prefer a distinct model family or pro tier):

- **Verifier 1 — Concept, Evidence & Physics.** Reads `model.rs`,
  `lesson.json`, claims + pinned excerpts, step-0/mid shots. Derives
  real-world constraints first; audits each claim's source meaning,
  scope, and counterexamples; checks every step and reference case;
  verifies physical layout fidelity (Engine A) or mapping honesty
  (Engine C). Returns per-claim, per-step, per-case verdicts.
- **Verifier 2 — Visual Design.** Sees **only** the fresh PNGs — no
  code, no narration. Grades silhouette, proportions, mechanical
  joints, HUD/callout clearance, light/dark contrast, whether the
  focus reads at a glance.

Fix loop: any blocker → targeted fix → rebuild → fresh shots → both
verifiers again, **max 2 rounds**. Blockers remaining after round 2:
stop, report them plainly, lesson stays unreviewed/draft. Nits are
recorded, not silently dropped.

## 6. Phone screenshot is truth

- [ ] The exact final HTML opened on a real phone: renders live,
      `#viz-status` shows the backend (WebGPU or WebGL2 fallback),
      orbit/pinch work, sliders move the scene, no crash, no blank
      page, lesson chrome legible at phone size.
- A headless pass, a desktop pass, or "it worked before the last
  change" is not phone verification. Until the phone confirms, the
  status is "not phone-verified yet" — say exactly that.
- [ ] Publish only after all gates: `visualize publish <html> --docs docs`.
      `.sources/` never publishes; changed bytes need fresh
      verification before they replace a published lesson.
