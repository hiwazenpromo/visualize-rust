# How transformer attention finds meaning

Visualize-Rust lesson (`attention`, engine: diagram).

## Workflow

```sh
visualize check .            # gates: validation, evidence, size, screenshots
visualize build .            # -> dist/attention.html (single offline file, ≤1.5 MB)
visualize review .           # two-verifier review packet
visualize publish dist/attention.html --docs ../../docs
```

## Files

- `lesson.json` — the manifest: controls, variants, 5–7 steps, telemetry,
  challenge, evidence claims. Schema: `references/lesson-format.md`.
- `model.rs` — pure sim model + reference-case tests.
- `scene.rs` — scene construction + per-frame apply.
- `.sources/` — pinned source excerpts; each claim's `excerpt_sha256`
  is the SHA-256 of its excerpt file. Draft claims (null hash) block
  release-ready status in `visualize check`.

A lesson is not "working" until it renders live on a real phone.
