# Ingest — any educational material → interactive lesson scaffold

```sh
visualize ingest <file> [--lang fa-IR] [--engine auto|spatial|diagram] [--dir lessons]
visualize check lessons/<slug>
visualize build lessons/<slug>     # one offline HTML, ≤1.5 MB
```

## Supported formats (pure Rust, CLI-only deps — phone WASM untouched)

| Format | Extraction |
|---|---|
| `txt` / `text` | paragraphs; `#` lines are headings |
| `md` / `markdown` | ATX + setext headings → sections, tables → `cell; cell`, lists keep bullets, footnotes, markup stripped |
| `html` / `htm` | h1–h6/caption → sections, lists, table rows `cell; cell`, entities decoded, script/style dropped |
| `csv` | delimiter sniffed (`,` `;` tab `|`); first row header; rows become `header: value` lines |
| `json` | keys/sections flattened to readable lines |
| `pdf` | text layer via lopdf, title metadata + per-page sections (scanned/image PDFs error clearly — no OCR) |
| `docx` | `Heading*`/`Title` → sections, tables, lists, footnotes/endnotes |
| `pptx` | slide titles + body + tables + speaker notes |
| `epub` | OPF spine reading order (container.xml → manifest/spine), XHTML chapters |
| `xlsx` | shared/inline/numeric cells across worksheets |
| `odt` | headings + paragraphs, spans flattened |
| `rtf` | control words, `\uN` unicode, destination groups skipped |
| `ods` | sheet rows as pipe-joined lines under sheet headings |
| `srt` / `vtt` | lecture captions: cue text only, timestamps/notes/tags stripped |
| `ipynb` | Jupyter markdown + code cells + text outputs (images never leak) |
| `tex` | LaTeX title/sections → headings, math inner text, escapes resolved, comments stripped |

## Pipeline

1. Extract text, headings preserved as `# ` section lines.
2. Detect language (script blocks + characteristic letters + stopword
   scoring across the 50; `--lang` overrides). Persian with پ/چ/گ/ژ is
   detected as `fa` → normalized to Iranian Persian `fa-IR`.
3. Route engine from the topic (`visualize route` rules; `--engine`
   overrides; ambiguous → diagram).
4. Chunk into 5–7 steps: sections when there are ≥5, else paragraphs,
   merged/split to land in range. Step title/caption/narration come from
   the source text itself.
5. Generic `value` control + telemetry + challenge wired to the generic
   model; one evidence claim per step, drafted from its first sentence,
   pinned to the **SHA-256 of the source file**, excerpt saved to
   `.sources/excerpt.txt`.
6. Writes `lessons/<slug>/{lesson.json,model.rs,scene.rs,README.md}` —
   refuses to overwrite.

## Honest boundary

Ingest creates a **faithful structured draft**: the source's own words,
structure, language and provenance, in a playable lesson shell. It does
not invent a simulation. The agent/teacher then refines `model.rs`
(real sim + reference cases) and `scene.rs` (Engine A geometry or
Engine C instrument) for full 3D fidelity, grounds claims in primary
sources, and runs `check` + the two verifiers before calling it reviewed.
Never present an unrefined ingest draft as a finished lesson.

## Known limits

- PDF: text layer only; encrypted PDFs fail to parse.
- DOCX headers/footers/textboxes ignored; corrupt XML errors instead
  of returning partial text.
- Language: Persian without پ/چ/گ/ژ reads as Arabic; Bulgarian as
  Russian; very short Latin texts default to English. `--lang` fixes it.
