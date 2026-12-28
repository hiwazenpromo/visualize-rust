# Voice — narration writing and Studio playback

## Current status (honest)

**Narration playback is built (P5):** in Studio Play, the player speaks
each step's `narration` through the device's speech synthesis
(`SpeechSynthesis` via web-sys from Rust — no hand-written JS), voice
selected by the lesson's BCP-47 lang tag (fa-IR for Iranian Persian),
re-speaking on step change, cancelling on pause/mute/Interactive.
The Mute button is localized for all 50 languages; deep links carry
`mute=1`.

Honest limits: synthesis quality and language coverage depend on the
voices installed on the learner's device — a phone without a Persian
voice will fall back or stay silent. Captions therefore still carry
the lesson: every step's `narration` is shown as on-screen text, and
empty narration fails validation. No network TTS is ever called; the
lesson stays one offline file.

## Studio playback timing

- Play enters Studio; playback advances **6 s per step**, then holds
  on the final step. Switching to Interactive pauses playback and
  preserves inputs, step, variant, and camera.
- 6 s of speech ≈ 12–18 words. Budget narration accordingly:
  **1–2 short sentences, front-load the causal claim** in the first
  sentence; the second sentence points at what to look at or try.
- If a step needs more words than 6 s holds, the step is doing two
  jobs: split it (still 5–7 steps total) or move detail into the
  caption/Evidence drawer. Never speed-read a paragraph.
- The visible change and the sentence about it land together: name
  the part as it lights up, the number as telemetry moves.

## Writing narration

- [ ] Spoken plain language: short sentences, concrete verbs, the
      subject named ("The fan splits the air…"), no nominalisations,
      no "utilize", no acronym without its expansion on first use.
- [ ] One idea per step, causal order across steps: cause before
      effect, mechanism before consequence, misconception named and
      corrected where it naturally arises.
- [ ] Numbers as spoken: "thirty times the pressure", "eight to one"
      — and every number maps to an evidence claim (`evidence.md`).
      Units always; comparisons always with their denominator.
- [ ] Point at the scene, don't redescribe it: "Watch the outer
      stream" beats a sentence listing what is already visible.
- [ ] Invite one action where it teaches: "Try raising the throttle"
      — only when that control is live at that step and the result
      is visible immediately.
- [ ] Variant-aware: if a variant changes the facts (airliner vs
      fighter), narration must stay true in both, or the step locks
      the variant. Never narrate a number the current variant
      contradicts.
- [ ] Title ≤8 words, caption one line; narration is not the caption
      repeated — caption labels, narration explains.
- [ ] Read it aloud once. If you stumble, the learner will too.
      If it sounds like documentation, rewrite it as speech.
- [ ] Silent requests are respected: a lesson asked for without
      voice still gets full captions; narration text is never
      optional, audio is.

## Voice contract for authors

- Speech is synthesized from `steps[].narration` verbatim at playback;
  nothing audio is embedded, so narration edits need no regeneration.
- Transcript parity: what is spoken is what the caption shows. No
  spoken-only claims, no caption-only numbers.
- Test on a real device when the lesson language is not the device's
  default: voice availability is the one part `visualize check`
  cannot prove.

Recorded voice (2026-12-28): `visualize voice <lesson-dir>` renders
per-step narration with a pure-Rust formant synthesizer (en+fa),
mu-law embedded payload budget enforced (default 350 KB), WAV tracks
+ manifest with sha256. Quality is robotic formant, not Kokoro;
device SpeechSynthesis remains the quality fallback.

Pre-rendered neural Opus (round 75): `visualize voice-import
<lesson-dir> <opus-dir>` imports `step-N.opus` narration rendered
offline (e.g. by an optional fa voice pack), validating Ogg Opus
RFC 7845 page CRCs, OpusHead/OpusTags, granule duration and bitrate
in native Rust, and enforcing the embedded base85 budget before
writing `voice/step-N.opus` + manifest v2 (`timbre_measured:false`).
Round-74 bytes: median lesson 53,871 B, max 156,071 B at 24 kbps,
inside the 246,181 B headroom — no TTS model embedded. Playback
is wired (round 76): `visualize build` re-validates the imported
tracks, frames them (`pack_opus_payload`), embeds them base85 as
`#viz-voice` inside the package seal (v4 seal; voiceless lessons
keep the legacy v3 seal byte-identical), and viz-web plays the
current step through the browser's native Opus decoder
(`AudioContext.decodeAudioData` + one-shot buffer source, via
web-sys; Chrome/Android documented, Safari container caveats).
Pause/mute/step-change cancels via a generation guard; any decode
failure falls back to device SpeechSynthesis for that lesson,
never silence. Measured round 76: rebuilt voiceless lesson
1,326,759 B (+4,004 B playback code, still 0.665 of the current
version's smallest lesson); a 6-step lesson with 12 s of 24 kbps
Opus embedded builds at 1,392,762 B, inside the 1,572,864 B phone
budget, all check gates green. Timbre quality is NOT claimed:
the owner's ear test on his Redmi is the gate.

Round 77 actual neural fa render: tiny-ava v1 Parisa (20.4 MB ONNX,
CC BY 4.0, Mehdi Allahyari / OncillaAI) + persian-g2p-tiny int8
(8.4 MB, MIT) downloaded and run offline (onnxruntime CPU); all 5
fa-IR narration steps of lru-cache-fa rendered (42,831 ms total,
RMS 0.041-0.054, peak <=0.79), encoded Ogg Opus 24 kbps mono
(129,522 B), voice-imported (embedded estimate 161,905 B) and built
into lessons/lru-cache-fa/dist/lru-cache-fa.html = 1,490,610 B
<= 1,572,864 B phone budget, check all gates green, package seal
verified. Attribution in lessons/lru-cache-fa/voice/ATTRIBUTION.md.
Ear-test copy: ~/workspace/your_files/lru-cache-fa-voice-ear-test.html.
NOT claimed solved: Redmi playback + owner ear verdict remain gates;
only 1 of 39 lessons voiced so far.
