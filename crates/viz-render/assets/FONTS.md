# HUD subset fonts

Per-script subsets of Noto Sans (SIL Open Font License 1.1,
https://openfontlicense.org), subsetted with fontTools.

Embedded in the player (every lesson):
- `font-latin.ttf` — Latin + Latin Extended + Vietnamese + symbols
- `font-arabic.ttf` — Arabic block + presentation forms (fa-IR/ar/ur/ps)
- `font-cyrillic-greek.ttf` — Cyrillic + Greek
- `font-hebrew.ttf` — Hebrew

Per-lesson font packs (full script block; `visualize build` embeds only
the lesson's own script as a payload, player rasterizes at startup):
`font-devanagari.ttf`, `font-bengali.ttf`, `font-telugu.ttf`,
`font-tamil.ttf`, `font-gujarati.ttf`, `font-kannada.ttf`,
`font-malayalam.ttf`, `font-odia.ttf`, `font-gurmukhi.ttf`,
`font-thai.ttf`, `font-ethiopic.ttf`, `font-myanmar.ttf`,
`font-khmer.ttf`, `font-sinhala.ttf` (11–67 KB each).

Han / Japanese / Hangul (round 91): exact-charset CFF packs
`font-han.otf` (19,352 B), `font-japanese.otf` (44,808 B),
`font-hangul.otf` (38,336 B) subset from Noto Sans CJK Regular
(SC/JP/KR faces, OFL) with fontTools — UI strings + native name +
CJK punctuation/fullwidth, full kana block for Japanese, jamo blocks
for Korean; fontdue rasterizes CFF. Lesson-content glyphs beyond a
pack still fall back to the device font via Canvas2D in viz-web.

Regenerate a pack with e.g.:

    python3 -m fontTools.subset NotoSansDevanagari-Regular.ttf \
      --output-file=font-devanagari.ttf \
      --unicodes="U+0900-097F,U+A8E0-A8FF,U+0020-007E,U+2000-206F" \
      --layout-features='akhn,half,kern,mark,mkmk,dist' --no-hinting --desubroutinize  # Indic packs: retain conjunct/half ligatures (round 83) + GPOS kern/mark for the native GPOS engine in hud.rs (round 88; non-Latin packs likewise, Ethiopic/Latin kept GPOS-free by measured size)
