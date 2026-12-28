//! ingest — any-format file -> draft lesson.
//!
//! `visualize ingest <file>` (wired in main.rs) turns a document the user
//! already has — txt, md, html, csv, json, pdf, docx, pptx, epub, xlsx, odt, rtf, ods, srt, vtt, ipynb, tex — into a
//! validated 5-7 step lesson draft: text extracted with section headings
//! preserved, language detected from script + stopwords, engine routed
//! from the topic, one evidence claim per step pinned to the SHA-256 of
//! the source file bytes. The model/scene are generic placeholders; the
//! assumption on every claim says so. CLI-only: ingest never
//! enters the phone WASM player.

use std::collections::BTreeMap;
use std::path::Path;
use viz_core::{Challenge, Claim, Control, Engine, Evidence, Lesson, Mode, Step, Telemetry};

/// Native XML pull tokenizer (Round 14: replaces quick-xml, -1 locked
/// crate). Streaming, non-recursive, no DTD/entity expansion: only the
/// five predefined entities + numeric character references decode;
/// custom entities and <!ENTITY declarations are rejected (XXE /
/// billion-laughs fail-closed), nesting depth is capped, and end-tag
/// names must match. Same event surface the extractors already used.
mod xml {
    pub mod events {
        #[derive(Debug, Clone, Copy)]
        pub struct QName<'a>(pub &'a [u8]);
        impl<'a> QName<'a> {
            pub fn as_ref(&self) -> &'a [u8] {
                self.0
            }
        }
        #[derive(Debug)]
        pub struct Attr<'a> {
            pub key: QName<'a>,
            pub value: Vec<u8>,
        }
        #[derive(Debug)]
        pub struct BytesStart<'a> {
            name: &'a [u8],
            attrs: &'a str,
        }
        impl<'a> BytesStart<'a> {
            pub fn new(name: &'a [u8], attrs: &'a str) -> Self {
                Self { name, attrs }
            }
            pub fn name(&self) -> QName<'a> {
                QName(self.name)
            }
            pub fn attributes(&self) -> impl Iterator<Item = Result<Attr<'a>, String>> {
                let mut out = Vec::new();
                let b = self.attrs.as_bytes();
                let mut i = 0;
                while i < b.len() {
                    while i < b.len() && b[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    if i >= b.len() {
                        break;
                    }
                    let ks = i;
                    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' {
                        i += 1;
                    }
                    let key = &b[ks..i];
                    while i < b.len() && b[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    let mut value = Vec::new();
                    if i < b.len() && b[i] == b'=' {
                        i += 1;
                        while i < b.len() && b[i].is_ascii_whitespace() {
                            i += 1;
                        }
                        if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                            let q = b[i];
                            i += 1;
                            let vs = i;
                            while i < b.len() && b[i] != q {
                                i += 1;
                            }
                            value = b[vs..i].to_vec();
                            if i < b.len() {
                                i += 1;
                            }
                        }
                    }
                    if !key.is_empty() {
                        out.push(Ok(Attr {
                            key: QName(key),
                            value,
                        }));
                    }
                }
                out.into_iter()
            }
        }
        #[derive(Debug)]
        pub struct BytesEnd<'a> {
            name: &'a [u8],
        }
        impl<'a> BytesEnd<'a> {
            pub fn new(name: &'a [u8]) -> Self {
                Self { name }
            }
            pub fn name(&self) -> QName<'a> {
                QName(self.name)
            }
        }
        #[derive(Debug)]
        pub struct BytesText<'a> {
            raw: &'a str,
            cdata: bool,
        }
        impl<'a> BytesText<'a> {
            pub fn new(raw: &'a str, cdata: bool) -> Self {
                Self { raw, cdata }
            }
            pub fn unescape(&self) -> Result<String, String> {
                if self.cdata {
                    return Ok(self.raw.to_string());
                }
                super::unescape(self.raw)
            }
        }
        #[derive(Debug)]
        pub enum Event<'a> {
            Start(BytesStart<'a>),
            Empty(BytesStart<'a>),
            End(BytesEnd<'a>),
            Text(BytesText<'a>),
            Eof,
            Other,
        }
    }
    use events::{BytesEnd, BytesStart, BytesText, Event};
    const MAX_DEPTH: usize = 512;
    pub fn unescape(s: &str) -> Result<String, String> {
        if !s.contains('&') {
            return Ok(s.to_string());
        }
        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        while let Some(i) = rest.find('&') {
            out.push_str(&rest[..i]);
            let tail = &rest[i..];
            let semi = tail.find(';').ok_or("xml: unterminated entity")?;
            if semi > 12 {
                return Err("xml: entity too long".into());
            }
            let ent = &tail[1..semi];
            match ent {
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "amp" => out.push('&'),
                "apos" => out.push('\''),
                "quot" => out.push('"'),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    let n = u32::from_str_radix(&ent[2..], 16).map_err(|_| "xml: bad char ref")?;
                    out.push(char::from_u32(n).ok_or("xml: bad char ref")?);
                }
                _ if ent.starts_with('#') => {
                    let n: u32 = ent[1..].parse().map_err(|_| "xml: bad char ref")?;
                    out.push(char::from_u32(n).ok_or("xml: bad char ref")?);
                }
                _ => return Err(format!("xml: custom entity &{ent}; rejected")),
            }
            rest = &tail[semi + 1..];
        }
        out.push_str(rest);
        Ok(out)
    }
    pub struct Reader<'a> {
        src: &'a str,
        pos: usize,
        stack: Vec<&'a [u8]>,
    }
    impl<'a> Reader<'a> {
        pub fn from_str(src: &'a str) -> Self {
            Self {
                src,
                pos: 0,
                stack: Vec::new(),
            }
        }
        pub fn read_event_into(&mut self, _buf: &mut Vec<u8>) -> Result<Event<'a>, String> {
            let s = self.src;
            if self.pos >= s.len() {
                if self.stack.is_empty() {
                    return Ok(Event::Eof);
                }
                return Err("xml: unclosed elements at EOF".into());
            }
            let rest = &s[self.pos..];
            if !rest.starts_with('<') {
                let end = rest.find('<').unwrap_or(rest.len());
                self.pos += end;
                return Ok(Event::Text(BytesText::new(&rest[..end], false)));
            }
            if let Some(tail) = rest.strip_prefix("<!--") {
                let end = tail.find("-->").ok_or("xml: unterminated comment")?;
                self.pos += 4 + end + 3;
                return Ok(Event::Other);
            }
            if let Some(tail) = rest.strip_prefix("<![CDATA[") {
                let end = tail.find("]]>").ok_or("xml: unterminated CDATA")?;
                self.pos += 9 + end + 3;
                return Ok(Event::Text(BytesText::new(&tail[..end], true)));
            }
            if rest.starts_with("<!") {
                if rest.to_ascii_uppercase().contains("<!ENTITY") {
                    return Err("xml: ENTITY declarations rejected".into());
                }
                // DOCTYPE / declarations: skip, honouring [ ] subset.
                let mut depth = 0i32;
                let mut i = 2;
                let b = rest.as_bytes();
                while i < b.len() {
                    match b[i] {
                        b'[' => depth += 1,
                        b']' => depth -= 1,
                        b'>' if depth <= 0 => {
                            self.pos += i + 1;
                            return Ok(Event::Other);
                        }
                        _ => {}
                    }
                    i += 1;
                }
                return Err("xml: unterminated declaration".into());
            }
            if rest.starts_with("<?") {
                let end = rest.find("?>").ok_or("xml: unterminated PI")?;
                self.pos += end + 2;
                return Ok(Event::Other);
            }
            // Tag: find '>' outside quotes.
            let b = rest.as_bytes();
            let mut i = 1;
            let mut quote = 0u8;
            while i < b.len() {
                if quote != 0 {
                    if b[i] == quote {
                        quote = 0;
                    }
                } else if b[i] == b'"' || b[i] == b'\'' {
                    quote = b[i];
                } else if b[i] == b'>' {
                    break;
                }
                i += 1;
            }
            if i >= b.len() {
                return Err("xml: unterminated tag".into());
            }
            let inner = &rest[1..i];
            self.pos += i + 1;
            if let Some(name) = inner.strip_prefix('/') {
                let name = name.trim().as_bytes();
                match self.stack.pop() {
                    Some(open) if open == name => Ok(Event::End(BytesEnd::new(name))),
                    _ => Err("xml: mismatched end tag".into()),
                }
            } else {
                let empty = inner.ends_with('/');
                let inner = if empty {
                    inner[..inner.len() - 1].trim_end()
                } else {
                    inner
                };
                let split = inner
                    .find(|c: char| c.is_whitespace())
                    .unwrap_or(inner.len());
                let (name, attrs) = inner.split_at(split);
                if name.is_empty() {
                    return Err("xml: empty tag name".into());
                }
                let start = BytesStart::new(name.as_bytes(), attrs);
                if empty {
                    Ok(Event::Empty(start))
                } else {
                    if self.stack.len() >= MAX_DEPTH {
                        return Err("xml: nesting too deep".into());
                    }
                    self.stack.push(name.as_bytes());
                    Ok(Event::Start(start))
                }
            }
        }
    }
}

/// Result of ingesting one file: the draft lesson plus provenance the CLI
/// prints (format, language, pinned source hash, opening excerpt).
#[derive(Debug, Clone, PartialEq)]
pub struct IngestOutcome {
    pub lesson: Lesson,
    pub format: String,
    pub detected_lang: String,
    pub source_sha256: String,
    pub excerpt: String,
}

const SUPPORTED: &str =
    "txt, md, html, csv, json, pdf, docx, pptx, epub, xlsx, odt, rtf, ods, srt, vtt, ipynb, tex";
const ASSUMPTION: &str = "ingested draft — refine model/scene";

/// Ingest `path` into a draft lesson. `lang_override` / `engine_override`
/// win over detection/routing when present.
pub fn ingest_file(
    path: &Path,
    lang_override: Option<&str>,
    engine_override: Option<Engine>,
) -> Result<IngestOutcome, String> {
    // Audit H4: hard caps before any allocation-heavy parsing.
    const MAX_INPUT: u64 = 64 * 1024 * 1024;
    let md = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if md.len() > MAX_INPUT {
        return Err(format!(
            "{} is {} bytes, over the {MAX_INPUT}-byte ingest cap",
            path.display(),
            md.len()
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let source_sha256 = viz_compiler::sha256_hex(&bytes);
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let format = match ext.as_str() {
        "htm" => "html",
        "markdown" => "md",
        "text" => "txt",
        other => other,
    }
    .to_string();
    let text = extract_text(&format, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = normalize(&text);
    if text.len() > 16 * 1024 * 1024 {
        return Err(format!("{}: extracted text over 16 MB cap", path.display()));
    }
    if text.trim().is_empty() {
        return Err(format!(
            "{}: no extractable text (scanned/image-only document?)",
            path.display()
        ));
    }

    let detected_lang = lang_override
        .map(|l| l.trim().to_lowercase())
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| detect_language(&text).to_string());

    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "ingested".into());
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "ingested".into());
    let slug = slugify(&stem);

    let units = chunk(&text);
    if units.is_empty() {
        return Err(format!("{}: no readable paragraphs", path.display()));
    }
    let topic =
        first_heading(&text).unwrap_or_else(|| stem.replace(['-', '_'], " ").trim().to_string());
    let topic = if topic.is_empty() {
        slug.clone()
    } else {
        topic
    };
    let about = truncate(
        &first_paragraph(&text).unwrap_or_else(|| topic.clone()),
        200,
    );
    let engine = engine_override
        .or_else(|| viz_core::route(&topic))
        .unwrap_or(Engine::Diagram);

    let mut steps = Vec::new();
    let mut claims = Vec::new();
    for (i, unit) in units.iter().enumerate() {
        let claim_id = format!("c{}", i + 1);
        let first = first_sentence(&unit.body);
        claims.push(Claim {
            id: claim_id.clone(),
            text: truncate(&first, 240),
            source_title: file_name.clone(),
            source_url: None,
            excerpt_sha256: Some(source_sha256.clone()),
            assumption: Some(ASSUMPTION.into()),
        });
        steps.push(Step {
            title: unit
                .title
                .clone()
                .unwrap_or_else(|| first_words(&unit.body, 6)),
            caption: truncate(&first, 140),
            narration: truncate(&unit.body, 600),
            focus: vec![],
            accents: vec![],
            sim: BTreeMap::new(),
            claims: vec![claim_id],
            level_captions: Default::default(),
        });
    }

    // Graph-family engines must carry a graph scene (validation):
    // seed it from the ingested steps as a chain the author refines.
    let graph = if engine.needs_graph_scene() {
        let n = steps.len().max(1);
        Some(viz_core::GraphScene {
            nodes: steps
                .iter()
                .enumerate()
                .map(|(i, step)| viz_core::GraphNode {
                    id: format!("step-{}", i + 1),
                    label: step.title.clone(),
                    x: if n == 1 {
                        0.5
                    } else {
                        0.12 + 0.76 * i as f64 / (n - 1) as f64
                    },
                    y: 0.5 + if i % 2 == 0 { -0.18 } else { 0.18 },
                    changed: false,
                    hub: i == 0,
                    weight: 0.5,
                })
                .collect(),
            edges: (0..n.saturating_sub(1))
                .map(|i| viz_core::GraphEdge { from: i, to: i + 1 })
                .collect(),
        })
    } else {
        None
    };
    let lesson = Lesson {
        slug,
        topic,
        about,
        lang: detected_lang.clone(),
        engine,
        mode: Mode::Studio,
        controls: vec![Control {
            id: "value".into(),
            label: "Value".into(),
            min: 0.0,
            max: 100.0,
            step: 1.0,
            default: 50.0,
            unit: None,
            stops: vec![],
        }],
        variants: vec![],
        steps,
        telemetry: vec![Telemetry {
            key: "value".into(),
            label: "Value".into(),
            unit: None,
            decimals: 0,
        }],
        challenge: Some(Challenge {
            prompt: "Move the value slider into the target band.".into(),
            output_key: "value".into(),
            target_min: 80.0,
            target_max: 100.0,
        }),
        evidence: Evidence {
            claims,
            refresh_by: None,
            domain: None,
        },
        pedagogy: Default::default(),
        graph,
    };
    lesson.validate().map_err(|errs| {
        let list: Vec<String> = errs.iter().map(|e| e.to_string()).collect();
        format!("ingested lesson failed validation: {}", list.join("; "))
    })?;

    Ok(IngestOutcome {
        excerpt: truncate(&text.replace('\n', " "), 500),
        lesson,
        format,
        detected_lang,
        source_sha256,
    })
}

// ------------------------------------------------------------- extraction
//
// Every extractor returns plain text where section headings are lines
// starting with "# " and paragraphs are separated by blank lines.

pub fn extract_text(format: &str, bytes: &[u8]) -> Result<String, String> {
    match format {
        "txt" => Ok(decode_text(bytes)),
        "md" => Ok(extract_markdown(&decode_text(bytes))),
        "html" => Ok(extract_html(&decode_text(bytes))),
        "csv" => Ok(extract_csv(&decode_text(bytes))),
        "json" => extract_json(&decode_text(bytes)),
        "pdf" => extract_pdf(bytes),
        "docx" => extract_docx(bytes),
        "pptx" => extract_pptx(bytes),
        "epub" => extract_epub(bytes),
        "xlsx" => extract_xlsx(bytes),
        "odt" => extract_odt(bytes),
        "rtf" => extract_rtf(bytes),
        "ods" => extract_ods(bytes),
        "srt" | "vtt" => extract_captions(&decode_text(bytes)),
        "ipynb" => extract_ipynb(&decode_text(bytes)),
        "tex" => extract_tex(&decode_text(bytes)),
        other => Err(format!(
            "unsupported format '.{other}' (supported: {SUPPORTED})"
        )),
    }
}

fn decode_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .trim_start_matches('\u{feff}')
        .to_string()
}

/// Collapse runs of blank lines, trim trailing space per line.
fn normalize(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut blank = true; // also strips leading blanks
    for line in text.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() {
            if !blank {
                out.push("");
                blank = true;
            }
        } else {
            out.push(line);
            blank = false;
        }
    }
    while out.last() == Some(&"") {
        out.pop();
    }
    out.join("\n")
}

fn extract_markdown(md: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_fence = false;
    let lines: Vec<&str> = md.lines().collect();
    let mut idx = 0;
    while idx < lines.len() {
        let line = lines[idx];
        idx += 1;
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            out.push(line.to_string());
            continue;
        }
        if let Some(h) = heading_text(t) {
            out.push(String::new());
            out.push(format!("# {h}"));
            out.push(String::new());
            continue;
        }
        // Setext heading: text line underlined with === or ---.
        if !t.is_empty()
            && idx < lines.len()
            && (lines[idx].trim().chars().all(|c| c == '=')
                || lines[idx].trim().chars().all(|c| c == '-'))
            && lines[idx].trim().len() >= 3
        {
            out.push(String::new());
            out.push(format!("# {t}"));
            out.push(String::new());
            idx += 1;
            continue;
        }
        // Table row: | a | b | -> "a; b"; separator row dropped.
        if t.starts_with('|') && t.ends_with('|') && t.len() > 2 {
            let cells: Vec<&str> = t[1..t.len() - 1].split('|').map(|c| c.trim()).collect();
            if cells
                .iter()
                .all(|c| c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
            {
                continue;
            }
            out.push(cells.join("; "));
            continue;
        }
        // Footnote definition: [^1]: text -> paragraph.
        if t.starts_with("[^")
            && let Some(end) = t.find("]:")
        {
            out.push(t[end + 2..].trim().to_string());
            continue;
        }
        // Strip inline markers and link syntax, keep the words.
        // List item: keep the bullet so steps read as lists.
        let numbered = t
            .split_once(". ")
            .map(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            .unwrap_or(false);
        let list_prefix =
            if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") || numbered {
                Some("• ")
            } else {
                None
            };
        let body = if list_prefix.is_some() {
            let stripped = t
                .strip_prefix("- ")
                .or_else(|| t.strip_prefix("* "))
                .or_else(|| t.strip_prefix("+ "))
                .unwrap_or(t);
            match stripped.split_once(". ") {
                Some((n, rest)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => rest,
                _ => stripped,
            }
        } else {
            t.trim_start_matches(['>', ' '])
        };
        let mut s = body
            .replace("**", "")
            .replace("__", "")
            .replace('`', "")
            .replace("![", "[");
        while let (Some(a), Some(b)) = (s.find("]("), s.find(')')) {
            if b < a {
                break;
            }
            // Audit round 2 (10M): `](` with no preceding `[` panicked
            // (label_start+1 > a). Not a link — leave the text as-is.
            let Some(label_start) = s[..a].rfind('[') else {
                break;
            };
            let label = s[label_start + 1..a].to_string();
            s = format!("{}{}{}", &s[..label_start], label, &s[b + 1..]);
        }
        if let Some(prefix) = list_prefix {
            out.push(format!("{prefix}{s}"));
        } else {
            out.push(s);
        }
    }
    out.join("\n")
}

/// "# Title" / "### Title" -> Some("Title"); a lone "#" is not a heading.
fn heading_text(line: &str) -> Option<String> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
        let h = line[hashes..].trim().trim_end_matches('#').trim();
        if !h.is_empty() {
            return Some(h.to_string());
        }
    }
    None
}

fn extract_html(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    let mut skip: Option<&str> = None; // inside <script>/<style>
    while let Some(lt) = rest.find('<') {
        // Audit round 2 (10M): `<6...<script>` — a `<` not starting a
        // tag (next char not letter / ! ?) is literal text in browsers;
        // treating it as a tag swallowed the real <script> opener and
        // leaked script body into extracted text. Same for a second
        // `<` inside a tag: restart at the inner one.
        let after = rest[lt + 1..].chars().next();
        let tag_like =
            matches!(after, Some(c) if c.is_ascii_alphabetic() || c == '/' || c == '!' || c == '?');
        let inner_lt = rest[lt + 1..].find('<');
        let gt_rel = rest[lt..].find('>');
        if !tag_like || matches!((inner_lt, gt_rel), (Some(a), Some(b)) if a + 1 < b) {
            if skip.is_none() {
                out.push_str(&decode_entities(&rest[..lt + 1]));
            }
            rest = &rest[lt + 1..];
            continue;
        }
        if skip.is_none() {
            out.push_str(&decode_entities(&rest[..lt]));
        }
        let Some(gt) = gt_rel else {
            break;
        };
        let tag = rest[lt + 1..lt + gt].trim().to_lowercase();
        rest = &rest[lt + gt + 1..];
        let (closing, name) = match tag.strip_prefix('/') {
            Some(n) => (true, n),
            None => (false, tag.as_str()),
        };
        let name = name
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        match (skip, name, closing) {
            (Some(s), n, true) if s == n => skip = None,
            (Some(_), _, _) => {}
            (None, "script" | "style", false) => {
                skip = Some(if name == "script" { "script" } else { "style" })
            }
            (None, "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "caption", false) => {
                out.push_str("\n\n# ")
            }
            (None, "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "caption", true) => {
                out.push_str("\n\n")
            }
            (None, "li", false) => out.push_str("\n• "),
            (None, "tr", true) => out.push('\n'),
            (
                None,
                "p" | "div" | "br" | "section" | "article" | "blockquote" | "pre" | "table" | "ul"
                | "ol" | "figure" | "figcaption",
                _,
            ) => out.push_str("\n\n"),
            (None, "td" | "th", true) => out.push_str("; "),
            _ => {}
        }
    }
    if skip.is_none() {
        out.push_str(&decode_entities(rest));
    }
    // Heading lines must be single-line; collapse inner whitespace there.
    out.lines()
        .map(|l| {
            let l = l.trim();
            if let Some(h) = l.strip_prefix("# ") {
                format!("# {}", h.split_whitespace().collect::<Vec<_>>().join(" "))
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        let Some(semi) = tail.find(';').filter(|i| *i <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let ent = &tail[1..semi];
        let decoded = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "mdash" => Some('—'),
            "ndash" => Some('–'),
            "hellip" => Some('…'),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                u32::from_str_radix(&ent[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &tail[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn extract_csv(text: &str) -> String {
    let rows = parse_csv_delim(text, sniff_delimiter(text));
    let Some((header, data)) = rows.split_first() else {
        return String::new();
    };
    if data.is_empty() {
        return header.join(", ");
    }
    data.iter()
        .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
        .map(|row| {
            row.iter()
                .enumerate()
                .map(|(i, cell)| match header.get(i) {
                    Some(h) if !h.trim().is_empty() => {
                        format!("{}: {}", h.trim(), cell.trim())
                    }
                    _ => cell.trim().to_string(),
                })
                .collect::<Vec<_>>()
                .join("; ")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Delimiter sniffing: the candidate with most occurrences outside
/// quotes in the first line wins (comma default).
fn sniff_delimiter(text: &str) -> char {
    let first = text.lines().next().unwrap_or("");
    let mut best = (',', 0usize);
    for cand in [',', ';', '\t', '|'] {
        let mut in_q = false;
        let mut n = 0;
        for c in first.chars() {
            match c {
                '"' => in_q = !in_q,
                c if c == cand && !in_q => n += 1,
                _ => {}
            }
        }
        if n > best.1 {
            best = (cand, n);
        }
    }
    best.0
}

/// RFC-4180-ish: quoted fields, "" escapes, delimiter/newlines in quotes.
fn parse_csv_delim(text: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut chars = text.chars().peekable();
    let mut in_quotes = false;
    while let Some(c) = chars.next() {
        match c {
            '"' if in_quotes && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => in_quotes = !in_quotes,
            c if c == delim && !in_quotes => row.push(std::mem::take(&mut field)),
            '\n' if !in_quotes => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !in_quotes => {}
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows.into_iter()
        .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
        .collect()
}

// ------------------------------------------------------------------- json

enum Json {
    Str(String),
    Num(String),
    Bool(bool),
    Null,
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

struct JsonParser<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
    depth: usize,
}

impl JsonParser<'_> {
    fn ws(&mut self) {
        while self.chars.peek().is_some_and(|c| c.is_whitespace()) {
            self.chars.next();
        }
    }
    fn expect(&mut self, want: char) -> Result<(), String> {
        self.ws();
        match self.chars.next() {
            Some(c) if c == want => Ok(()),
            other => Err(format!("json: expected '{want}', got {other:?}")),
        }
    }
    fn value(&mut self) -> Result<Json, String> {
        self.depth += 1;
        if self.depth > 128 {
            return Err("json: nesting too deep".into());
        }
        let out = self.value_inner();
        self.depth -= 1;
        out
    }
    fn value_inner(&mut self) -> Result<Json, String> {
        self.ws();
        match self.chars.peek() {
            Some('{') => {
                self.chars.next();
                let mut obj = Vec::new();
                self.ws();
                if self.chars.peek() == Some(&'}') {
                    self.chars.next();
                    return Ok(Json::Obj(obj));
                }
                loop {
                    let key = match self.value()? {
                        Json::Str(s) => s,
                        _ => return Err("json: object key must be a string".into()),
                    };
                    self.expect(':')?;
                    let val = self.value()?;
                    obj.push((key, val));
                    self.ws();
                    match self.chars.next() {
                        Some(',') => {}
                        Some('}') => break,
                        other => return Err(format!("json: expected ',' or '}}', got {other:?}")),
                    }
                }
                Ok(Json::Obj(obj))
            }
            Some('[') => {
                self.chars.next();
                let mut arr = Vec::new();
                self.ws();
                if self.chars.peek() == Some(&']') {
                    self.chars.next();
                    return Ok(Json::Arr(arr));
                }
                loop {
                    arr.push(self.value()?);
                    self.ws();
                    match self.chars.next() {
                        Some(',') => {}
                        Some(']') => break,
                        other => return Err(format!("json: expected ',' or ']', got {other:?}")),
                    }
                }
                Ok(Json::Arr(arr))
            }
            Some('"') => Ok(Json::Str(self.string()?)),
            Some(_) => {
                let mut tok = String::new();
                while let Some(c) = self.chars.peek() {
                    if c.is_alphanumeric() || matches!(c, '-' | '+' | '.') {
                        tok.push(*c);
                        self.chars.next();
                    } else {
                        break;
                    }
                }
                match tok.as_str() {
                    "true" => Ok(Json::Bool(true)),
                    "false" => Ok(Json::Bool(false)),
                    "null" => Ok(Json::Null),
                    "" => Err("json: unexpected character".into()),
                    _ => Ok(Json::Num(tok)),
                }
            }
            None => Err("json: unexpected end of input".into()),
        }
    }
    fn string(&mut self) -> Result<String, String> {
        self.expect('"')?;
        let mut out = String::new();
        loop {
            match self.chars.next() {
                None => return Err("json: unterminated string".into()),
                Some('"') => break,
                Some('\\') => match self.chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some('u') => {
                        let hex: String = self.chars.by_ref().take(4).collect();
                        let mut code = u32::from_str_radix(&hex, 16)
                            .map_err(|_| "json: bad \\u escape".to_string())?;
                        // Combine a surrogate pair when one follows.
                        if (0xD800..0xDC00).contains(&code) {
                            let save: String = self.chars.by_ref().take(6).collect();
                            if let Some(lo) = save
                                .strip_prefix("\\u")
                                .and_then(|h| u32::from_str_radix(h, 16).ok())
                                .filter(|lo| (0xDC00..0xE000).contains(lo))
                            {
                                code = 0x10000 + ((code - 0xD800) << 10) + (lo - 0xDC00);
                            } else {
                                out.push_str(&save);
                            }
                        }
                        out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                    }
                    Some(c) => out.push(c),
                    None => return Err("json: unterminated escape".into()),
                },
                Some(c) => out.push(c),
            }
        }
        Ok(out)
    }
}

fn extract_json(text: &str) -> Result<String, String> {
    let mut parser = JsonParser {
        chars: text.chars().peekable(),
        depth: 0,
    };
    let root = parser.value()?;
    parser.ws();
    if parser.chars.peek().is_some() {
        return Err("json: trailing data after root value".into());
    }
    let mut lines = Vec::new();
    flatten_json(&root, None, &mut lines);
    Ok(lines.join("\n"))
}

/// Objects become "# key" sections when nested; scalars become
/// "key: value" lines; array items become paragraphs.
fn flatten_json(v: &Json, key: Option<&str>, out: &mut Vec<String>) {
    match v {
        Json::Str(s) => push_kv(out, key, s),
        Json::Num(n) => push_kv(out, key, n),
        Json::Bool(b) => push_kv(out, key, &b.to_string()),
        Json::Null => {}
        Json::Arr(items) => {
            if let Some(k) = key {
                out.push(String::new());
                out.push(format!("# {k}"));
                out.push(String::new());
            }
            for item in items {
                flatten_json(item, None, out);
                out.push(String::new());
            }
        }
        Json::Obj(pairs) => {
            if let Some(k) = key {
                out.push(String::new());
                out.push(format!("# {k}"));
                out.push(String::new());
            }
            for (k, val) in pairs {
                match val {
                    Json::Obj(_) | Json::Arr(_) => flatten_json(val, Some(k), out),
                    _ => flatten_json(val, Some(k), out),
                }
            }
        }
    }
}

fn push_kv(out: &mut Vec<String>, key: Option<&str>, value: &str) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    match key {
        Some(k) => out.push(format!("{k}: {value}")),
        None => out.push(value.to_string()),
    }
}

// -------------------------------------------------------------------- pdf

/// Native PDF text extractor (Round 85: replaces lopdf and its
/// subtree). Scans indirect objects (xref tables/streams are not
/// trusted), expands object streams, inflates FlateDecode streams
/// with a hard cap, walks the Pages Kids tree for page order, and
/// decodes Tj/TJ/'/" text with ToUnicode CMaps when present
/// (WinAnsi otherwise). Fail-closed caps: objects, pages, stream
/// and total text size. Text-layer only, like before: scanned PDFs
/// still error honestly.
struct PdfObj {
    dict: String,
    stream: Option<Vec<u8>>,
}

fn pdf_objects(bytes: &[u8]) -> BTreeMap<u32, PdfObj> {
    let mut objs: BTreeMap<u32, PdfObj> = BTreeMap::new();
    let b = bytes;
    let mut i = 0usize;
    while i < b.len() && objs.len() < 100_000 {
        // Find "<num> <gen> obj" at a line-ish boundary.
        let Some(rel) = find_subslice(&b[i..], b" obj") else {
            break;
        };
        let obj_kw = i + rel;
        // Walk back over "<gen> " then "<num>".
        let mut p = obj_kw;
        while p > 0 && b[p - 1] == b' ' {
            p -= 1;
        }
        let gen_end = p;
        while p > 0 && b[p - 1].is_ascii_digit() {
            p -= 1;
        }
        if p == gen_end {
            i = obj_kw + 4;
            continue;
        }
        let mut q = p;
        while q > 0 && b[q - 1] == b' ' {
            q -= 1;
        }
        let num_end = q;
        while q > 0 && b[q - 1].is_ascii_digit() {
            q -= 1;
        }
        if q == num_end {
            i = obj_kw + 4;
            continue;
        }
        let Ok(num) = std::str::from_utf8(&b[q..num_end])
            .unwrap_or("")
            .parse::<u32>()
        else {
            i = obj_kw + 4;
            continue;
        };
        let body_start = obj_kw + 4;
        let Some(end_rel) = find_subslice(&b[body_start..], b"endobj") else {
            break;
        };
        let body_end = body_start + end_rel;
        let body = &b[body_start..body_end];
        let (dict_bytes, stream) = match find_subslice(body, b"stream") {
            Some(s) if body[..s].contains(&b'<') => {
                let mut data_start = s + 6;
                if body.get(data_start) == Some(&b'\r') {
                    data_start += 1;
                }
                if body.get(data_start) == Some(&b'\n') {
                    data_start += 1;
                }
                let data_end = find_subslice(&body[data_start..], b"endstream")
                    .map(|e| data_start + e)
                    .unwrap_or(body.len());
                let mut data = &body[data_start..data_end];
                while matches!(data.last(), Some(b'\n' | b'\r')) {
                    data = &data[..data.len() - 1];
                }
                (&body[..s], Some(data.to_vec()))
            }
            _ => (body, None),
        };
        objs.insert(
            num,
            PdfObj {
                dict: String::from_utf8_lossy(dict_bytes).into_owned(),
                stream,
            },
        );
        i = body_end + 6;
    }
    // Expand object streams (/Type /ObjStm): header pairs then bodies.
    let objstm: Vec<u32> = objs
        .iter()
        .filter(|(_, o)| o.dict.contains("/ObjStm"))
        .map(|(n, _)| *n)
        .collect();
    for n in objstm {
        let Some(obj) = objs.get(&n) else { continue };
        let (Some(raw), dict) = (&obj.stream, obj.dict.clone()) else {
            continue;
        };
        let Some(data) = pdf_inflate(&dict, raw) else {
            continue;
        };
        let first = pdf_dict_int(&dict, "/First").unwrap_or(0) as usize;
        let count = pdf_dict_int(&dict, "/N").unwrap_or(0) as usize;
        if first == 0 || first > data.len() || count > 10_000 {
            continue;
        }
        let header = String::from_utf8_lossy(&data[..first]).into_owned();
        let nums: Vec<i64> = header
            .split_whitespace()
            .filter_map(|t| t.parse().ok())
            .collect();
        for pair in nums.chunks(2).take(count) {
            if pair.len() < 2 {
                break;
            }
            let (onum, off) = (pair[0] as u32, pair[1] as usize);
            let start = first + off;
            if start > data.len() {
                continue;
            }
            // End at next object's offset or stream end (approx: the
            // next header offset greater than this one).
            let end = nums
                .chunks(2)
                .filter(|p| p.len() == 2 && (p[1] as usize) > off)
                .map(|p| first + p[1] as usize)
                .min()
                .unwrap_or(data.len());
            objs.entry(onum).or_insert_with(|| PdfObj {
                dict: String::from_utf8_lossy(&data[start..end.min(data.len())]).into_owned(),
                stream: None,
            });
        }
    }
    objs
}

fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn pdf_dict_int(dict: &str, key: &str) -> Option<i64> {
    let pos = dict.find(key)? + key.len();
    dict[pos..].split_whitespace().next()?.parse().ok()
}

/// All "N G R" references following `key` in a dict (single or array).
fn pdf_dict_refs(dict: &str, key: &str) -> Vec<u32> {
    let Some(pos) = dict.find(key) else {
        return Vec::new();
    };
    let rest = &dict[pos + key.len()..];
    // Array value: only refs inside [...] (a following /Parent ref
    // must never be walked as a kid). Scalar: first ref only.
    let seg = if rest.trim_start().starts_with('[') {
        let open = rest.find('[').unwrap_or(0);
        let close = rest.find(']').unwrap_or(rest.len());
        &rest[open..close.min(rest.len())]
    } else {
        let end = rest.find(">>").unwrap_or(rest.len());
        &rest[..end.min(rest.len())]
    };
    let toks: Vec<&str> = seg
        .split(|c: char| c.is_whitespace() || "[]<>/".contains(c))
        .filter(|t| !t.is_empty())
        .collect();
    let mut refs = Vec::new();
    for w in toks.windows(3) {
        if !seg.trim_start().starts_with('[') && !refs.is_empty() {
            break;
        }
        if w[2] == "R" {
            if let Ok(n) = w[0].parse::<u32>() {
                refs.push(n);
            }
        }
    }
    refs
}

fn pdf_inflate(dict: &str, raw: &[u8]) -> Option<Vec<u8>> {
    const CAP: usize = 32 * 1024 * 1024;
    if dict.contains("/FlateDecode") {
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(raw, CAP)
            .or_else(|_| miniz_oxide::inflate::decompress_to_vec_with_limit(raw, CAP))
            .ok()
    } else if dict.contains("/Filter") {
        None // unsupported filter: fail closed, never garbage text
    } else {
        Some(raw.to_vec())
    }
}

/// ToUnicode CMap: bfchar + bfrange (array and range forms).
fn pdf_tounicode(cmap: &str) -> BTreeMap<u32, String> {
    let mut map = BTreeMap::new();
    // bfchar pairs and bfrange triples are both hex sequences; the
    // section keywords disambiguate. Parse per section.
    for (sec, is_range) in [("beginbfchar", false), ("beginbfrange", true)] {
        let mut rest = cmap;
        while let Some(p) = rest.find(sec) {
            let after = &rest[p + sec.len()..];
            let end = after
                .find(if is_range { "endbfrange" } else { "endbfchar" })
                .unwrap_or(after.len());
            let body = &after[..end];
            let toks: Vec<&str> = body
                .split(|c: char| c.is_whitespace() || "[]".contains(c))
                .filter(|t| t.len() >= 3 && t.starts_with('<') && t.ends_with('>'))
                .collect();
            if is_range {
                for line in body.lines() {
                    let lt: Vec<&str> = line
                        .split(|c: char| c.is_whitespace() || "[]".contains(c))
                        .filter(|t| t.len() >= 3 && t.starts_with('<') && t.ends_with('>'))
                        .collect();
                    if lt.len() < 3 {
                        continue;
                    }
                    let (Some(lo), Some(hi)) = (pdf_hex_u32(lt[0]), pdf_hex_u32(lt[1])) else {
                        continue;
                    };
                    if hi < lo || hi - lo > 4096 {
                        continue;
                    }
                    if lt.len() == 3 {
                        if let Some(dst) = pdf_hex_utf16(lt[2]) {
                            let mut units: Vec<u16> = dst.encode_utf16().collect();
                            for code in lo..=hi {
                                map.insert(code, String::from_utf16_lossy(&units));
                                if let Some(last) = units.last_mut() {
                                    *last = last.wrapping_add(1);
                                }
                            }
                        }
                    } else {
                        for (k, tok) in lt[2..].iter().enumerate() {
                            if lo + k as u32 > hi {
                                break;
                            }
                            if let Some(dst) = pdf_hex_utf16(tok) {
                                map.insert(lo + k as u32, dst);
                            }
                        }
                    }
                }
            } else {
                for w in toks.chunks(2) {
                    if w.len() == 2 {
                        if let (Some(code), Some(dst)) = (pdf_hex_u32(w[0]), pdf_hex_utf16(w[1])) {
                            map.insert(code, dst);
                        }
                    }
                }
            }
            rest = &after[end..];
        }
    }
    map
}

fn pdf_hex_u32(tok: &str) -> Option<u32> {
    u32::from_str_radix(tok.trim_matches(|c| c == '<' || c == '>'), 16).ok()
}

fn pdf_hex_utf16(tok: &str) -> Option<String> {
    let h = tok.trim_matches(|c| c == '<' || c == '>');
    if h.len() % 2 != 0 {
        return None;
    }
    let bytes: Vec<u8> = (0..h.len())
        .step_by(2)
        .filter_map(|i| u8::from_str_radix(&h[i..i + 2], 16).ok())
        .collect();
    if bytes.len() >= 2 && bytes.len() % 2 == 0 {
        let units: Vec<u16> = bytes
            .chunks(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        Some(String::from_utf16_lossy(&units))
    } else {
        Some(bytes.iter().map(|&b| b as char).collect())
    }
}

fn pdf_winansi(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            0x80 => '€',
            0x82 => '‚',
            0x83 => 'ƒ',
            0x84 => '„',
            0x85 => '…',
            0x86 => '†',
            0x87 => '‡',
            0x88 => 'ˆ',
            0x89 => '‰',
            0x8A => 'Š',
            0x8B => '‹',
            0x8C => 'Œ',
            0x8E => 'Ž',
            0x91 => '‘',
            0x92 => '’',
            0x93 => '“',
            0x94 => '”',
            0x95 => '•',
            0x96 => '–',
            0x97 => '—',
            0x98 => '˜',
            0x99 => '™',
            0x9A => 'š',
            0x9B => '›',
            0x9C => 'œ',
            0x9E => 'ž',
            0x9F => 'Ÿ',
            _ => b as char,
        })
        .collect()
}

fn pdf_decode_text(bytes: &[u8], cmap: Option<&BTreeMap<u32, String>>) -> String {
    match cmap {
        Some(map) if !map.is_empty() => {
            let mut out = String::new();
            let mut i = 0;
            while i < bytes.len() {
                if i + 1 < bytes.len() {
                    let code = u32::from_be_bytes([0, 0, bytes[i], bytes[i + 1]]);
                    if let Some(s) = map.get(&code) {
                        out.push_str(s);
                        i += 2;
                        continue;
                    }
                }
                if let Some(s) = map.get(&(bytes[i] as u32)) {
                    out.push_str(s);
                } else if bytes[i] >= 0x20 {
                    out.push_str(&pdf_winansi(&bytes[i..i + 1]));
                }
                i += 1;
            }
            out
        }
        _ => pdf_winansi(bytes),
    }
}

/// Tokenize a content stream and pull shown text in reading order.
fn pdf_content_text(data: &[u8], fonts: &BTreeMap<String, BTreeMap<u32, String>>) -> String {
    let mut out = String::new();
    let mut stack: Vec<PdfTok> = Vec::new();
    let mut cur_font = String::new();
    let mut pos = PdfPos::default();
    let mut i = 0usize;
    while i < data.len() {
        let c = data[i];
        match c {
            b'%' => {
                while i < data.len() && data[i] != b'\n' {
                    i += 1;
                }
            }
            b'(' => {
                let (s, n) = pdf_literal_string(&data[i..]);
                stack.push(PdfTok::Str(s));
                i += n;
            }
            b'<' if data.get(i + 1) != Some(&b'<') => {
                let end = find_subslice(&data[i..], b">")
                    .map(|e| i + e)
                    .unwrap_or(data.len());
                let hex: String = String::from_utf8_lossy(&data[i + 1..end])
                    .chars()
                    .filter(|c| c.is_ascii_hexdigit())
                    .collect();
                let mut bytes: Vec<u8> = (0..hex.len().saturating_sub(1))
                    .step_by(2)
                    .filter_map(|k| u8::from_str_radix(&hex[k..k + 2], 16).ok())
                    .collect();
                if hex.len() % 2 == 1 {
                    if let Ok(v) = u8::from_str_radix(&format!("{}0", &hex[hex.len() - 1..]), 16) {
                        bytes.push(v);
                    }
                }
                stack.push(PdfTok::Str(bytes));
                i = end + 1;
            }
            b'[' => {
                stack.push(PdfTok::ArrStart);
                i += 1;
            }
            b']' => {
                let mut items = Vec::new();
                while let Some(t) = stack.pop() {
                    if matches!(t, PdfTok::ArrStart) {
                        break;
                    }
                    items.push(t);
                }
                items.reverse();
                stack.push(PdfTok::Arr(items));
                i += 1;
            }
            b'/' => {
                let start = i + 1;
                let mut j = start;
                while j < data.len()
                    && !data[j].is_ascii_whitespace()
                    && !b"()<>[]{}/%".contains(&data[j])
                {
                    j += 1;
                }
                stack.push(PdfTok::Name(
                    String::from_utf8_lossy(&data[start..j]).into_owned(),
                ));
                i = j;
            }
            _ if c.is_ascii_whitespace() => {
                i += 1;
            }
            _ => {
                let start = i;
                while i < data.len()
                    && !data[i].is_ascii_whitespace()
                    && !b"()<>[]{}/%".contains(&data[i])
                {
                    i += 1;
                }
                if i == start {
                    i += 1;
                    continue;
                } // stray delimiter: never spin
                let word = String::from_utf8_lossy(&data[start..i]).into_owned();
                if let Ok(n) = word.parse::<f64>() {
                    stack.push(PdfTok::Num(n));
                } else {
                    pdf_operator(&word, &mut stack, &mut cur_font, &mut pos, fonts, &mut out);
                    stack.clear();
                }
            }
        }
        if out.len() > 8 * 1024 * 1024 {
            break;
        }
    }
    out
}

enum PdfTok {
    Str(Vec<u8>),
    Num(f64),
    Name(String),
    ArrStart,
    Arr(Vec<PdfTok>),
}

#[derive(Default)]
struct PdfPos {
    x: f64,
    y: f64,
    size: f64,
    have: bool,
}

fn pdf_operator(
    op: &str,
    stack: &mut [PdfTok],
    cur_font: &mut String,
    pos: &mut PdfPos,
    fonts: &BTreeMap<String, BTreeMap<u32, String>>,
    out: &mut String,
) {
    let cmap = fonts.get(cur_font.as_str());
    match op {
        "Tf" => {
            if let Some(PdfTok::Name(n)) = stack.first() {
                *cur_font = n.clone();
            }
            if let Some(PdfTok::Num(n)) = stack.get(1) {
                pos.size = *n;
            }
        }
        "Tm" => {
            let nums: Vec<f64> = stack
                .iter()
                .filter_map(|t| match t {
                    PdfTok::Num(n) => Some(*n),
                    _ => None,
                })
                .collect();
            if nums.len() >= 6 {
                let (x, y) = (nums[4], nums[5]);
                if pos.have {
                    if (y - pos.y).abs() > 2.0 {
                        out.push('\n');
                    } else if x - pos.x > pos.size.max(1.0) * 1.4 {
                        out.push(' ');
                    }
                }
                pos.x = x;
                pos.y = y;
                pos.have = true;
            }
        }
        "Tj" | "'" | "\"" => {
            if op != "Tj" {
                out.push('\n');
            }
            if let Some(PdfTok::Str(s)) = stack.last() {
                out.push_str(&pdf_decode_text(s, cmap));
            }
        }
        "TJ" => {
            if let Some(PdfTok::Arr(items)) = stack.last() {
                for it in items {
                    match it {
                        PdfTok::Str(s) => out.push_str(&pdf_decode_text(s, cmap)),
                        PdfTok::Num(n) if *n < -120.0 => out.push(' '),
                        _ => {}
                    }
                }
            }
        }
        "Td" | "TD" => {
            // Horizontal Td is glyph advance in per-glyph producers;
            // only a vertical move breaks the line.
            let nums: Vec<f64> = stack
                .iter()
                .filter_map(|t| match t {
                    PdfTok::Num(n) => Some(*n),
                    _ => None,
                })
                .collect();
            if nums.len() >= 2 && nums[1].abs() > 0.5 {
                out.push('\n');
            }
        }
        "T*" => out.push('\n'),
        _ => {}
    }
}

fn pdf_literal_string(data: &[u8]) -> (Vec<u8>, usize) {
    let mut out = Vec::new();
    let mut depth = 1i32;
    let mut i = 1usize;
    while i < data.len() && depth > 0 {
        match data[i] {
            b'\\' => {
                i += 1;
                match data.get(i) {
                    Some(b'n') => out.push(b'\n'),
                    Some(b'r') => out.push(b'\r'),
                    Some(b't') => out.push(b'\t'),
                    Some(b'(') => out.push(b'('),
                    Some(b')') => out.push(b')'),
                    Some(b'\\') => out.push(b'\\'),
                    Some(&d) if (b'0'..=b'7').contains(&d) => {
                        let mut val = (d - b'0') as u32;
                        for _ in 0..2 {
                            match data.get(i + 1) {
                                Some(&d2) if (b'0'..=b'7').contains(&d2) => {
                                    val = val * 8 + (d2 - b'0') as u32;
                                    i += 1;
                                }
                                _ => break,
                            }
                        }
                        out.push(val as u8);
                    }
                    Some(b'\n') => {}
                    Some(&other) => out.push(other),
                    None => {}
                }
                i += 1;
            }
            b'(' => {
                depth += 1;
                out.push(b'(');
                i += 1;
            }
            b')' => {
                depth -= 1;
                if depth > 0 {
                    out.push(b')');
                }
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    (out, i)
}

fn extract_pdf(bytes: &[u8]) -> Result<String, String> {
    if !bytes.starts_with(b"%PDF-") {
        return Err("pdf: cannot parse (missing %PDF- header)".into());
    }
    let objs = pdf_objects(bytes);
    if objs.is_empty() {
        return Err("pdf: cannot parse (no indirect objects)".into());
    }
    // Page order: Kids tree from the catalog, else object order.
    fn walk_pages(objs: &BTreeMap<u32, PdfObj>, node: u32, depth: usize, out: &mut Vec<u32>) {
        if depth > 32 || out.len() > 2000 {
            return;
        }
        let Some(obj) = objs.get(&node) else { return };
        if (obj.dict.contains("/Type/Page") || obj.dict.contains("/Type /Page"))
            && !obj.dict.contains("/Pages")
        {
            out.push(node);
            return;
        }
        for kid in pdf_dict_refs(&obj.dict, "/Kids") {
            walk_pages(objs, kid, depth + 1, out);
        }
    }
    let mut pages: Vec<u32> = Vec::new();
    if let Some((_, catalog)) = objs.iter().find(|(_, o)| o.dict.contains("/Catalog")) {
        for root in pdf_dict_refs(&catalog.dict, "/Pages") {
            walk_pages(&objs, root, 0, &mut pages);
        }
    }
    if pages.is_empty() {
        pages = objs
            .iter()
            .filter(|(_, o)| {
                (o.dict.contains("/Type/Page") || o.dict.contains("/Type /Page"))
                    && !o.dict.contains("/Pages")
            })
            .map(|(n, _)| *n)
            .collect();
    }
    if pages.len() > 2000 {
        return Err(format!(
            "pdf: {} pages, over the 2000-page cap",
            pages.len()
        ));
    }
    if pages.is_empty() {
        return Err("pdf: no pages".into());
    }
    let mut out = String::new();
    // Title from /Info dict (trailer or xref-stream dict text).
    let whole = String::from_utf8_lossy(bytes);
    if let Some(info_ref) = pdf_dict_refs(&whole, "/Info").first()
        && let Some(info) = objs.get(info_ref)
        && let Some(tp) = info.dict.find("/Title")
    {
        let rest = &info.dict[tp + 6..];
        let title = if let Some(p) = rest.find('(') {
            let (raw, _) = pdf_literal_string(&rest.as_bytes()[p..]);
            if raw.starts_with(&[0xFE, 0xFF]) {
                let units: Vec<u16> = raw[2..]
                    .chunks(2)
                    .filter(|c| c.len() == 2)
                    .map(|c| u16::from_be_bytes([c[0], c[1]]))
                    .collect();
                String::from_utf16_lossy(&units)
            } else {
                pdf_winansi(&raw)
            }
        } else {
            String::new()
        };
        if !title.trim().is_empty() {
            out.push_str(&format!("# {}\n\n", title.trim()));
        }
    }
    for (i, page_num) in pages.iter().enumerate() {
        let Some(page) = objs.get(page_num) else {
            continue;
        };
        // Font name -> ToUnicode map for this page (resources may be
        // inherited; scan page dict then parent dicts shallowly).
        let mut fonts: BTreeMap<String, BTreeMap<u32, String>> = BTreeMap::new();
        let mut dicts = vec![page.dict.clone()];
        for parent in pdf_dict_refs(&page.dict, "/Parent") {
            if let Some(p) = objs.get(&parent) {
                dicts.push(p.dict.clone());
            }
        }
        for dict in &dicts {
            // /Font << /F1 5 0 R ... >> or /Font 9 0 R
            let font_dicts: Vec<String> = {
                let mut v = vec![dict.clone()];
                for r in pdf_dict_refs(dict, "/Font") {
                    if let Some(o) = objs.get(&r) {
                        v.push(o.dict.clone());
                    }
                }
                v
            };
            for fd in &font_dicts {
                for (name, fref) in pdf_font_refs(fd) {
                    if fonts.contains_key(&name) {
                        continue;
                    }
                    let cmap = objs
                        .get(&fref)
                        .and_then(|fo| pdf_dict_refs(&fo.dict, "/ToUnicode").first().copied())
                        .and_then(|tref| objs.get(&tref))
                        .and_then(|to| {
                            to.stream
                                .as_ref()
                                .and_then(|raw| pdf_inflate(&to.dict, raw))
                        })
                        .map(|data| pdf_tounicode(&String::from_utf8_lossy(&data)))
                        .unwrap_or_default();
                    fonts.insert(name, cmap);
                }
            }
        }
        let mut page_text = String::new();
        for cref in pdf_dict_refs(&page.dict, "/Contents") {
            if let Some(content) = objs.get(&cref)
                && let Some(raw) = &content.stream
                && let Some(data) = pdf_inflate(&content.dict, raw)
            {
                page_text.push_str(&pdf_content_text(&data, &fonts));
                page_text.push('\n');
            }
        }
        // Normalize: collapse blank runs, trim lines.
        let cleaned: Vec<&str> = page_text
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .collect();
        if cleaned.is_empty() {
            continue;
        }
        if pages.len() > 1 {
            out.push_str(&format!("# Page {}\n\n", i + 1));
        }
        out.push_str(&cleaned.join("\n"));
        out.push_str("\n\n");
        if out.len() > 16 * 1024 * 1024 {
            break;
        }
    }
    if out.trim().is_empty() {
        return Err("pdf: no extractable text (scanned/image-only?)".into());
    }
    Ok(out)
}

/// "/F1 5 0 R" pairs inside a font dict segment.
fn pdf_font_refs(dict: &str) -> Vec<(String, u32)> {
    let Some(pos) = dict.find("/Font") else {
        return Vec::new();
    };
    let seg = &dict[pos..];
    let toks: Vec<&str> = seg
        .split(|c: char| c.is_whitespace() || "<>[]".contains(c))
        .filter(|t| !t.is_empty())
        .collect();
    let mut out = Vec::new();
    for w in toks.windows(4) {
        if w[0].starts_with('/') && w[3].starts_with('R') {
            if let Ok(n) = w[1].parse::<u32>() {
                out.push((w[0][1..].to_string(), n));
            }
        }
    }
    out
}

// ------------------------------------------------------- zip-based formats

/// Native ZIP reader (Round 15: replaces the `zip` crate and its
/// flate2/crc32fast/zopfli/weezl subtree). Central-directory parsing is
/// authoritative; local headers only locate data. Stored + deflate
/// entries, ZIP64 size/offset extras, CRC-32 verified, encrypted and
/// multi-disk archives rejected, entry count and expanded size capped
/// before allocation (zip-bomb fail-closed).
struct ZipEntryMeta {
    name: String,
    method: u16,
    crc: u32,
    comp_size: u64,
    size: u64,
    local_offset: u64,
}

struct ZipArchive {
    bytes: Vec<u8>,
    entries: Vec<ZipEntryMeta>,
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (0u32.wrapping_sub(crc & 1)));
        }
    }
    !crc
}

fn u16le(b: &[u8], o: usize) -> Result<u16, String> {
    b.get(o..o + 2)
        .map(|v| u16::from_le_bytes([v[0], v[1]]))
        .ok_or_else(|| "truncated zip container".to_string())
}

fn u32le(b: &[u8], o: usize) -> Result<u32, String> {
    b.get(o..o + 4)
        .map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]))
        .ok_or_else(|| "truncated zip container".to_string())
}

fn open_zip(bytes: &[u8]) -> Result<ZipArchive, String> {
    // End of central directory: last 22..=65557 bytes, signature PK\x05\x06.
    if bytes.len() < 22 {
        return Err("not a readable zip container (too small)".into());
    }
    let scan = bytes.len().saturating_sub(22 + 65_535);
    let mut eocd = None;
    for i in (scan..=bytes.len() - 22).rev() {
        if &bytes[i..i + 4] == b"PK\x05\x06" {
            let comment = u16le(bytes, i + 20)? as usize;
            if i + 22 + comment == bytes.len() {
                eocd = Some(i);
                break;
            }
        }
    }
    let eocd = eocd.ok_or("not a readable zip container (no end record)")?;
    if u16le(bytes, eocd + 4)? != 0 || u16le(bytes, eocd + 6)? != 0 {
        return Err("multi-disk zip containers are not supported".into());
    }
    let count = u16le(bytes, eocd + 10)? as usize;
    if count > 4096 {
        return Err(format!(
            "zip container has {count} entries, over the 4096 cap"
        ));
    }
    let cd_size = u32le(bytes, eocd + 12)? as usize;
    let cd_off = u32le(bytes, eocd + 16)? as usize;
    if cd_off.checked_add(cd_size).is_none_or(|end| end > eocd) {
        return Err("zip central directory out of bounds".into());
    }
    let mut entries = Vec::with_capacity(count);
    let mut o = cd_off;
    for _ in 0..count {
        if bytes.get(o..o + 4) != Some(b"PK\x01\x02") {
            return Err("zip central directory entry is malformed".into());
        }
        let flags = u16le(bytes, o + 8)?;
        if flags & 1 != 0 {
            return Err("encrypted zip entries are not supported".into());
        }
        let method = u16le(bytes, o + 10)?;
        let crc = u32le(bytes, o + 16)?;
        let mut comp_size = u32le(bytes, o + 20)? as u64;
        let mut size = u32le(bytes, o + 24)? as u64;
        let name_len = u16le(bytes, o + 28)? as usize;
        let extra_len = u16le(bytes, o + 30)? as usize;
        let comment_len = u16le(bytes, o + 32)? as usize;
        let mut local_offset = u32le(bytes, o + 42)? as u64;
        let name_start = o + 46;
        let extra_start = name_start + name_len;
        let next = extra_start + extra_len + comment_len;
        if next > cd_off + cd_size {
            return Err("zip central directory entry overruns directory".into());
        }
        let name = String::from_utf8_lossy(&bytes[name_start..extra_start]).into_owned();
        // ZIP64 extra (0x0001): u64 fields in size, comp, offset order,
        // present only where the 32-bit field is 0xffffffff.
        let extra = &bytes[extra_start..extra_start + extra_len];
        let mut e = 0usize;
        while e + 4 <= extra.len() {
            let tag = u16le(extra, e)?;
            let len = u16le(extra, e + 2)? as usize;
            let body = extra
                .get(e + 4..e + 4 + len)
                .ok_or("zip extra field overruns entry")?;
            if tag == 0x0001 {
                let mut b = 0usize;
                let take = |body: &[u8], b: &mut usize| -> Result<u64, String> {
                    let v = body
                        .get(*b..*b + 8)
                        .map(|v| u64::from_le_bytes(v.try_into().unwrap()))
                        .ok_or("zip64 extra field truncated")?;
                    *b += 8;
                    Ok(v)
                };
                if size == 0xffff_ffff {
                    size = take(body, &mut b)?;
                }
                if comp_size == 0xffff_ffff {
                    comp_size = take(body, &mut b)?;
                }
                if local_offset == 0xffff_ffff {
                    local_offset = take(body, &mut b)?;
                }
            }
            e += 4 + len;
        }
        entries.push(ZipEntryMeta {
            name,
            method,
            crc,
            comp_size,
            size,
            local_offset,
        });
        o = next;
    }
    Ok(ZipArchive {
        bytes: bytes.to_vec(),
        entries,
    })
}

fn zip_entry(archive: &mut ZipArchive, name: &str) -> Result<String, String> {
    // Audit H4: decompression-bomb guard — declared size + capped inflate.
    const MAX_ENTRY: u64 = 32 * 1024 * 1024;
    let meta = archive
        .entries
        .iter()
        .find(|e| e.name == name)
        .ok_or_else(|| format!("missing {name} in container"))?;
    if meta.size > MAX_ENTRY {
        return Err(format!(
            "{name} expands to {} bytes, over the {MAX_ENTRY}-byte cap",
            meta.size
        ));
    }
    let lo = usize::try_from(meta.local_offset)
        .map_err(|_| format!("{name} local offset out of range"))?;
    if archive.bytes.get(lo..lo + 4) != Some(b"PK\x03\x04") {
        return Err(format!("{name} local header is malformed"));
    }
    let name_len = u16le(&archive.bytes, lo + 26)? as usize;
    let extra_len = u16le(&archive.bytes, lo + 28)? as usize;
    let data_start = lo + 30 + name_len + extra_len;
    let comp_len = usize::try_from(meta.comp_size)
        .map_err(|_| format!("{name} compressed size out of range"))?;
    let data = archive
        .bytes
        .get(data_start..data_start + comp_len)
        .ok_or_else(|| format!("{name} data overruns container"))?;
    let buf = match meta.method {
        0 => data.to_vec(),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, MAX_ENTRY as usize)
            .map_err(|e| format!("read {name}: inflate failed ({e:?})"))?,
        m => return Err(format!("{name} uses unsupported zip method {m}")),
    };
    if buf.len() as u64 != meta.size {
        return Err(format!(
            "{name} expanded to {} bytes, declared {}",
            buf.len(),
            meta.size
        ));
    }
    if crc32(&buf) != meta.crc {
        return Err(format!("{name} CRC-32 mismatch"));
    }
    Ok(decode_text(&buf))
}

fn zip_names(archive: &mut ZipArchive) -> Vec<String> {
    archive.entries.iter().map(|e| e.name.clone()).collect()
}

/// Paragraphs from Office XML: `para` elements group `text` runs.
/// Returns (is_heading, text) per non-empty paragraph. For docx the
/// heading flag comes from a `w:pStyle` of Heading1..3 inside the
/// paragraph; pptx has no such marker, so callers promote slide titles.
fn xml_paragraphs(xml: &str, para: &[u8], text_tag: &[u8]) -> Result<Vec<(bool, String)>, String> {
    use xml::events::Event;
    let mut reader = xml::Reader::from_str(xml);
    let mut buf = Vec::new();
    let mut paras = Vec::new();
    let mut cur = String::new();
    let mut heading = false;
    let mut in_text = false;
    // Table state: w:tbl/a:tbl rows of w:tc/a:tc cells; cell paragraphs
    // join with "; " into one row paragraph (fidelity: tables survive).
    let mut in_table = 0usize;
    let mut row_cells: Vec<String> = Vec::new();
    let mut cell_text = String::new();
    let mut in_cell = false;
    let mut list_item = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                match e.name().as_ref() {
                    b"w:tbl" | b"a:tbl" => in_table += 1,
                    b"w:tr" | b"a:tr" => row_cells.clear(),
                    b"w:tc" | b"a:tc" => {
                        in_cell = true;
                        cell_text.clear();
                    }
                    b"w:numPr" => list_item = true,
                    _ => {}
                }
                if e.name().as_ref() == para {
                    cur.clear();
                    heading = false;
                    list_item = false;
                } else if e.name().as_ref() == text_tag {
                    in_text = true;
                } else if e.name().as_ref() == b"w:pStyle" {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"w:val" {
                            let v = String::from_utf8_lossy(&attr.value).to_lowercase();
                            if v.starts_with("heading") || v == "title" {
                                heading = true;
                            }
                        }
                    }
                }
            }
            Ok(Event::Empty(e)) => match e.name().as_ref() {
                b"w:numPr" => list_item = true,
                b"w:tab" | b"a:tab" => cur.push(' '),
                b"w:br" | b"a:br" => cur.push(' '),
                b"w:pStyle" => {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"w:val" {
                            let v = String::from_utf8_lossy(&attr.value).to_lowercase();
                            if v.starts_with("heading") || v == "title" {
                                heading = true;
                            }
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Text(e)) => {
                if in_text {
                    if let Ok(t) = e.unescape() {
                        cur.push_str(&t);
                    }
                }
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"w:tbl" | b"a:tbl" => in_table = in_table.saturating_sub(1),
                b"w:tc" | b"a:tc" => {
                    in_cell = false;
                    row_cells.push(cell_text.split_whitespace().collect::<Vec<_>>().join(" "));
                    cell_text.clear();
                }
                b"w:tr" | b"a:tr" => {
                    let row = row_cells.join("; ");
                    if row.trim_matches([';', ' ']).is_empty() {
                        // empty row: skip
                    } else {
                        paras.push((false, row));
                    }
                    row_cells.clear();
                }
                name if name == text_tag => in_text = false,
                name if name == para => {
                    let text = cur.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !text.is_empty() {
                        if in_cell && in_table > 0 {
                            if !cell_text.is_empty() {
                                cell_text.push(' ');
                            }
                            cell_text.push_str(&text);
                        } else if list_item {
                            paras.push((heading, format!("• {text}")));
                        } else {
                            paras.push((heading, text));
                        }
                    }
                    cur.clear();
                    heading = false;
                    list_item = false;
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => {
                // Corrupt XML is an error, not partial success (audit M7),
                // unless we already recovered a full document body.
                if paras.is_empty() {
                    return Err(format!("xml parse error: {e}"));
                }
                break;
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(paras)
}

/// XLSX: shared strings + worksheet rows (shared/inline/numeric cells).
fn extract_xlsx(bytes: &[u8]) -> Result<String, String> {
    use xml::events::Event;
    let mut archive = open_zip(bytes)?;
    let mut shared: Vec<String> = Vec::new();
    if let Ok(xml) = zip_entry(&mut archive, "xl/sharedStrings.xml") {
        let mut reader = xml::Reader::from_str(&xml);
        let mut buf = Vec::new();
        let (mut in_si, mut in_t, mut cur) = (false, false, String::new());
        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(e)) => match e.name().as_ref() {
                    b"si" => {
                        in_si = true;
                        cur.clear();
                    }
                    b"t" => in_t = true,
                    _ => {}
                },
                Ok(Event::Text(e)) if in_si && in_t => {
                    if let Ok(t) = e.unescape() {
                        cur.push_str(&t);
                    }
                }
                Ok(Event::End(e)) => match e.name().as_ref() {
                    b"t" => in_t = false,
                    b"si" => {
                        in_si = false;
                        shared.push(cur.clone());
                    }
                    _ => {}
                },
                Ok(Event::Eof) => break,
                Err(e) => return Err(format!("xlsx sharedStrings xml: {e}")),
                _ => {}
            }
            buf.clear();
        }
    }
    let mut sheets: Vec<String> = zip_names(&mut archive)
        .into_iter()
        .filter(|n| n.starts_with("xl/worksheets/sheet") && n.ends_with(".xml"))
        .collect();
    sheets.sort();
    if sheets.is_empty() {
        return Err("xlsx: no worksheets found".into());
    }
    let mut out: Vec<String> = Vec::new();
    for (si, name) in sheets.iter().enumerate() {
        let xml = zip_entry(&mut archive, name)?;
        out.push(format!("# Sheet {}", si + 1));
        let mut reader = xml::Reader::from_str(&xml);
        let mut buf = Vec::new();
        let mut row: Vec<String> = Vec::new();
        let mut cell = String::new();
        let mut cell_type = String::new();
        let mut in_v = false;
        let mut in_is_t = false;
        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(e)) => match e.name().as_ref() {
                    b"row" => row.clear(),
                    b"c" => {
                        cell.clear();
                        cell_type.clear();
                        for attr in e.attributes().flatten() {
                            if attr.key.as_ref() == b"t" {
                                cell_type = String::from_utf8_lossy(&attr.value).into_owned();
                            }
                        }
                    }
                    b"v" => in_v = true,
                    b"t" => in_is_t = true,
                    _ => {}
                },
                Ok(Event::Text(e)) if in_v || in_is_t => {
                    if let Ok(t) = e.unescape() {
                        cell.push_str(&t);
                    }
                }
                Ok(Event::End(e)) => match e.name().as_ref() {
                    b"v" => in_v = false,
                    b"t" => in_is_t = false,
                    b"c" => {
                        let value = if cell_type == "s" {
                            cell.trim()
                                .parse::<usize>()
                                .ok()
                                .and_then(|i| shared.get(i).cloned())
                                .unwrap_or_default()
                        } else {
                            cell.trim().to_string()
                        };
                        row.push(value);
                    }
                    b"row" => {
                        let line = row.join("; ");
                        if !line.trim_matches([';', ' ']).is_empty() {
                            out.push(line);
                            out.push(String::new());
                        }
                        row.clear();
                    }
                    _ => {}
                },
                Ok(Event::Eof) => break,
                Err(e) => return Err(format!("xlsx sheet xml: {e}")),
                _ => {}
            }
            buf.clear();
        }
    }
    Ok(out.join("\n"))
}

/// ODT: content.xml text:h headings + text:p paragraphs (spans flattened).
fn extract_odt(bytes: &[u8]) -> Result<String, String> {
    use xml::events::Event;
    let mut archive = open_zip(bytes)?;
    let xml = zip_entry(&mut archive, "content.xml")?;
    let mut reader = xml::Reader::from_str(&xml);
    let mut buf = Vec::new();
    let mut out: Vec<String> = Vec::new();
    let mut depth = 0usize;
    let mut heading = false;
    let mut cur = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                b"text:h" => {
                    depth += 1;
                    heading = true;
                    cur.clear();
                }
                b"text:p" => {
                    depth += 1;
                    if depth == 1 {
                        heading = false;
                        cur.clear();
                    }
                }
                b"text:s" => cur.push(' '),
                b"text:tab" => cur.push(' '),
                b"text:line-break" => cur.push(' '),
                _ => {}
            },
            Ok(Event::Empty(e)) => match e.name().as_ref() {
                b"text:s" | b"text:tab" | b"text:line-break" => cur.push(' '),
                _ => {}
            },
            Ok(Event::Text(e)) if depth > 0 => {
                if let Ok(t) = e.unescape() {
                    cur.push_str(&t);
                }
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"text:h" | b"text:p" => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        let text = cur.split_whitespace().collect::<Vec<_>>().join(" ");
                        if !text.is_empty() {
                            if heading {
                                out.push(format!("# {text}"));
                            } else {
                                out.push(text);
                            }
                            out.push(String::new());
                        }
                        cur.clear();
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("odt content xml: {e}")),
            _ => {}
        }
        buf.clear();
    }
    if out.is_empty() {
        return Err("odt: no text in content.xml".into());
    }
    Ok(out.join("\n"))
}

/// RTF (Round 2): universal legacy interchange (WordPad/LibreOffice/Google
/// Docs export). Native parser: control words, \par/\line breaks, \uN
/// unicode (with \uc fallback skip), \'hh hex bytes, escaped braces;
/// destination groups (font/color/info tables) skipped whole.
fn extract_rtf(bytes: &[u8]) -> Result<String, String> {
    let src = String::from_utf8_lossy(bytes);
    if !src.trim_start().starts_with("{\\rtf") {
        return Err("rtf: missing {\\rtf header".into());
    }
    const SKIP: &[&str] = &[
        "fonttbl",
        "colortbl",
        "stylesheet",
        "info",
        "pict",
        "object",
        "header",
        "footer",
        "footnote",
        "annotation",
        "generator",
        "themedata",
        "colorschememapping",
        "latentstyles",
        "datastore",
    ];
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    let mut skip_depth = 0usize;
    let mut uc_skip = 1usize;
    let mut pending_skip = 0usize;
    while i < chars.len() {
        match chars[i] {
            '{' => {
                if skip_depth > 0 {
                    skip_depth += 1;
                }
                i += 1;
            }
            '}' => {
                skip_depth = skip_depth.saturating_sub(1);
                i += 1;
            }
            '\\' => {
                i += 1;
                if i >= chars.len() {
                    break;
                }
                match chars[i] {
                    '{' | '}' | '\\' => {
                        if skip_depth == 0 {
                            out.push(chars[i]);
                        }
                        i += 1;
                    }
                    '\'' => {
                        let hex: String = chars.iter().skip(i + 1).take(2).collect();
                        if skip_depth == 0 {
                            if let Ok(b) = u8::from_str_radix(&hex, 16) {
                                out.push(b as char);
                            }
                        }
                        i += 3;
                    }
                    '*' => {
                        skip_depth = skip_depth.max(1);
                        i += 1;
                    }
                    c if c.is_ascii_alphabetic() => {
                        let start = i;
                        while i < chars.len() && chars[i].is_ascii_alphabetic() {
                            i += 1;
                        }
                        let word: String = chars[start..i].iter().collect();
                        let mut neg = false;
                        if i < chars.len() && chars[i] == '-' {
                            neg = true;
                            i += 1;
                        }
                        let ns = i;
                        while i < chars.len() && chars[i].is_ascii_digit() {
                            i += 1;
                        }
                        let num: Option<i64> = if ns < i {
                            chars[ns..i]
                                .iter()
                                .collect::<String>()
                                .parse::<i64>()
                                .ok()
                                .map(|n| if neg { -n } else { n })
                        } else {
                            None
                        };
                        if i < chars.len() && chars[i] == ' ' {
                            i += 1;
                        }
                        if skip_depth > 0 {
                            continue;
                        }
                        match word.as_str() {
                            w if SKIP.contains(&w) => skip_depth = 1,
                            "par" | "sect" => out.push_str("\n\n"),
                            "line" => out.push('\n'),
                            "tab" => out.push(' '),
                            "uc" => uc_skip = num.unwrap_or(1).max(0) as usize,
                            "u" => {
                                if let Some(n) = num {
                                    let cp = if n < 0 { (n + 65536) as u32 } else { n as u32 };
                                    if let Some(ch) = char::from_u32(cp) {
                                        out.push(ch);
                                    }
                                    pending_skip = uc_skip;
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {
                        i += 1;
                    }
                }
            }
            '\r' | '\n' => {
                i += 1;
            }
            c => {
                if skip_depth == 0 {
                    if pending_skip > 0 {
                        pending_skip -= 1;
                    } else {
                        out.push(c);
                    }
                }
                i += 1;
            }
        }
    }
    let text = out.trim().to_string();
    if text.is_empty() {
        return Err("rtf: no extractable text".into());
    }
    Ok(text)
}

/// ODS (Round 2): OpenDocument spreadsheet — content.xml table rows become
/// pipe-joined lines under a sheet heading, mirroring the xlsx extractor.
fn extract_ods(bytes: &[u8]) -> Result<String, String> {
    use xml::events::Event;
    let mut archive = open_zip(bytes)?;
    let xml = zip_entry(&mut archive, "content.xml")?;
    let mut reader = xml::Reader::from_str(&xml);
    let mut buf = Vec::new();
    let mut out: Vec<String> = Vec::new();
    let mut sheet = 0usize;
    let mut in_cell = false;
    let mut cell = String::new();
    let mut row: Vec<String> = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                b"table:table" => {
                    sheet += 1;
                    out.push(format!("# Sheet {sheet}"));
                    out.push(String::new());
                }
                b"table:table-row" => row.clear(),
                b"table:table-cell" | b"table:covered-table-cell" => {
                    in_cell = true;
                    cell.clear();
                }
                b"text:s" | b"text:tab" | b"text:line-break" if in_cell => cell.push(' '),
                _ => {}
            },
            Ok(Event::Empty(e)) => {
                if in_cell
                    && matches!(
                        e.name().as_ref(),
                        b"text:s" | b"text:tab" | b"text:line-break"
                    )
                {
                    cell.push(' ');
                }
            }
            Ok(Event::Text(e)) if in_cell => {
                if let Ok(t) = e.unescape() {
                    cell.push_str(&t);
                }
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"table:table-cell" | b"table:covered-table-cell" => {
                    in_cell = false;
                    row.push(cell.split_whitespace().collect::<Vec<_>>().join(" "));
                }
                b"table:table-row" => {
                    let line = row
                        .iter()
                        .filter(|c| !c.is_empty())
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" | ");
                    if !line.is_empty() {
                        out.push(line);
                        out.push(String::new());
                    }
                    row.clear();
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("ods content xml: {e}")),
            _ => {}
        }
        buf.clear();
    }
    if out.iter().all(|l| l.is_empty() || l.starts_with("# Sheet")) {
        return Err("ods: no cell text in content.xml".into());
    }
    Ok(out.join("\n"))
}

/// Timed-text lecture captions (SRT/WebVTT) -> transcript paragraphs.
/// Cue indices, timestamps, WEBVTT header, NOTE/STYLE/REGION blocks and
/// inline tags (<i>, <v Speaker>, <c.class>) are stripped; cue text lines
/// join into flowing paragraphs so a recorded lecture becomes a lesson.
fn extract_captions(src: &str) -> Result<String, String> {
    let mut out: Vec<String> = Vec::new();
    let mut skip_block = false;
    for raw in src.lines() {
        let line = raw.trim();
        if line.is_empty() {
            skip_block = false;
            continue;
        }
        if line.starts_with("WEBVTT")
            || line.starts_with("NOTE")
            || line == "STYLE"
            || line == "REGION"
        {
            skip_block = line != "WEBVTT" || line.len() > 6;
            if line.starts_with("NOTE") || line == "STYLE" || line == "REGION" {
                skip_block = true;
            }
            continue;
        }
        if skip_block {
            continue;
        }
        if line.contains("-->") {
            continue;
        }
        if line.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        // Strip inline tags, keep spoken text (voice span name dropped).
        let mut text = String::new();
        let mut in_tag = false;
        for c in line.chars() {
            match c {
                '<' => in_tag = true,
                '>' => in_tag = false,
                _ if !in_tag => text.push(c),
                _ => {}
            }
        }
        let text = text.trim().to_string();
        if !text.is_empty() {
            out.push(text);
        }
    }
    if out.is_empty() {
        return Err("captions: no cue text found".into());
    }
    Ok(out.join("\n"))
}

// ------------------------------------------------------- ipynb / tex
//
// Round 4 lens: computational-STEM authoring. STEM teachers' material
// lives in Jupyter notebooks (markdown + code + outputs) and LaTeX
// lecture notes; v5 has no ingest at all.

fn json_get<'a>(v: &'a Json, key: &str) -> Option<&'a Json> {
    match v {
        Json::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, val)| val),
        _ => None,
    }
}

/// Notebook multiline fields are a string or an array of line strings.
fn json_text(v: &Json) -> String {
    match v {
        Json::Str(s) => s.clone(),
        Json::Arr(items) => items
            .iter()
            .filter_map(|i| match i {
                Json::Str(s) => Some(s.as_str()),
                _ => None,
            })
            .collect(),
        _ => String::new(),
    }
}

fn extract_ipynb(text: &str) -> Result<String, String> {
    let mut parser = JsonParser {
        chars: text.chars().peekable(),
        depth: 0,
    };
    let root = parser.value().map_err(|e| format!("ipynb: {e}"))?;
    let cells = match json_get(&root, "cells") {
        Some(Json::Arr(cells)) => cells,
        _ => return Err("ipynb: no cells array (not a notebook?)".into()),
    };
    if cells.len() > 10_000 {
        return Err(format!(
            "ipynb: {} cells, over the 10000-cell cap",
            cells.len()
        ));
    }
    let mut out: Vec<String> = Vec::new();
    for cell in cells {
        let kind = match json_get(cell, "cell_type") {
            Some(Json::Str(k)) => k.as_str(),
            _ => continue,
        };
        let source = json_get(cell, "source").map(json_text).unwrap_or_default();
        match kind {
            "markdown" => {
                let md = extract_markdown(&source);
                if !md.trim().is_empty() {
                    out.push(md);
                }
            }
            "code" => {
                if !source.trim().is_empty() {
                    out.push(source.trim_end().to_string());
                }
                // Keep textual results (stream + text/plain); never images.
                if let Some(Json::Arr(outputs)) = json_get(cell, "outputs") {
                    for output in outputs {
                        let mut text = json_get(output, "text").map(json_text).unwrap_or_default();
                        if text.is_empty() {
                            if let Some(data) = json_get(output, "data") {
                                text = json_get(data, "text/plain")
                                    .map(json_text)
                                    .unwrap_or_default();
                            }
                        }
                        if !text.trim().is_empty() {
                            out.push(text.trim_end().to_string());
                        }
                    }
                }
            }
            "raw" if !source.trim().is_empty() => out.push(source.trim_end().to_string()),
            _ => {}
        }
    }
    if out.is_empty() {
        return Err("ipynb: no markdown/code cell text".into());
    }
    Ok(out.join("\n\n"))
}

fn extract_tex(src: &str) -> Result<String, String> {
    // Title from the preamble, body between document markers when present.
    let mut out = String::new();
    if let Some(title) = tex_command_arg(src, "title") {
        out.push_str(&format!("# {}\n\n", tex_fragment(&title).trim()));
    }
    let body = match src.find("\\begin{document}") {
        Some(i) => &src[i + "\\begin{document}".len()..],
        None => src,
    };
    let body = match body.find("\\end{document}") {
        Some(i) => &body[..i],
        None => body,
    };
    // Strip unescaped % comments line by line.
    let mut cleaned = String::with_capacity(body.len());
    for line in body.lines() {
        let mut cut = line.len();
        let bytes = line.as_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'%' && (i == 0 || bytes[i - 1] != b'\\') {
                cut = i;
                break;
            }
        }
        cleaned.push_str(&line[..cut]);
        cleaned.push('\n');
    }
    out.push_str(&tex_fragment(&cleaned));
    if out.trim().is_empty() {
        return Err("tex: no extractable text".into());
    }
    Ok(out)
}

/// First `\name{...}` argument in `src`, brace-balanced.
fn tex_command_arg(src: &str, name: &str) -> Option<String> {
    let needle = format!("\\{name}");
    let mut rest = src;
    while let Some(i) = rest.find(&needle) {
        let after = &rest[i + needle.len()..];
        let after = after.strip_prefix('*').unwrap_or(after);
        let after = after.trim_start();
        if let Some(braced) = after.strip_prefix('{') {
            let (inner, _) = tex_read_braced(braced);
            return Some(inner);
        }
        rest = &rest[i + needle.len()..];
    }
    None
}

/// Read until the matching `}` (input starts just after `{`).
/// Returns (inner, remainder after the closing brace).
fn tex_read_braced(s: &str) -> (String, &str) {
    let mut depth = 1usize;
    let mut inner = String::new();
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                inner.push(c);
                if let Some((_, next)) = chars.next() {
                    inner.push(next);
                }
            }
            '{' => {
                depth += 1;
                inner.push(c);
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return (inner, &s[i + 1..]);
                }
                inner.push(c);
            }
            _ => inner.push(c),
        }
    }
    (inner, "")
}

/// LaTeX fragment -> plain text: sectioning becomes "# " headings,
/// formatting commands unwrap, math keeps its inner text, unknown
/// commands drop (their braced argument is kept), escapes resolve.
fn tex_fragment(src: &str) -> String {
    const HEADINGS: &[&str] = &["part", "chapter", "section", "subsection", "subsubsection"];
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while !rest.is_empty() {
        let c = rest.chars().next().unwrap();
        match c {
            '\\' => {
                let after = &rest[1..];
                let name_len = after
                    .char_indices()
                    .take_while(|(_, ch)| ch.is_ascii_alphabetic())
                    .map(|(i, ch)| i + ch.len_utf8())
                    .last()
                    .unwrap_or(0);
                if name_len == 0 {
                    // Single-char escape: \& \% \$ \# \_ \{ \} \\ \( \) \[ \]
                    let sym = after.chars().next().unwrap_or(' ');
                    match sym {
                        '&' | '%' | '$' | '#' | '_' | '{' | '}' => out.push(sym),
                        '\\' => out.push('\n'),
                        _ => {}
                    }
                    rest = &after[sym.len_utf8()..];
                    continue;
                }
                let name = &after[..name_len];
                let mut tail = &after[name_len..];
                tail = tail.strip_prefix('*').unwrap_or(tail);
                // Optional [..] argument.
                let trimmed = tail.trim_start_matches([' ', '\t']);
                if let Some(bracket) = trimmed.strip_prefix('[') {
                    if let Some(end) = bracket.find(']') {
                        tail = &bracket[end + 1..];
                    }
                }
                let trimmed = tail.trim_start_matches([' ', '\t', '\n']);
                if let Some(braced) = trimmed.strip_prefix('{') {
                    let (inner, remainder) = tex_read_braced(braced);
                    if HEADINGS.contains(&name) {
                        out.push_str(&format!("\n\n# {}\n\n", tex_fragment(&inner).trim()));
                    } else if name == "href" {
                        // \href{url}{text}: keep the visible text.
                        let rem = remainder.trim_start_matches([' ', '\t', '\n']);
                        if let Some(second) = rem.strip_prefix('{') {
                            let (text, after_second) = tex_read_braced(second);
                            out.push_str(&tex_fragment(&text));
                            rest = after_second;
                            continue;
                        }
                        out.push_str(&tex_fragment(&inner));
                    } else if name != "begin"
                        && name != "end"
                        && name != "label"
                        && name != "ref"
                        && name != "cite"
                        && name != "includegraphics"
                    {
                        out.push_str(&tex_fragment(&inner));
                    }
                    rest = remainder;
                } else {
                    if name == "item" {
                        out.push_str("\n- ");
                    } else if name == "par" || name == "newline" {
                        out.push_str("\n\n");
                    } else {
                        out.push(' ');
                    }
                    rest = tail;
                }
            }
            '$' => {
                // Math delimiters drop, inner text stays.
                rest = rest.strip_prefix("$$").unwrap_or(&rest[1..]);
            }
            '{' | '}' => rest = &rest[1..],
            '~' => {
                out.push(' ');
                rest = &rest[1..];
            }
            _ => {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}

fn extract_docx(bytes: &[u8]) -> Result<String, String> {
    let mut archive = open_zip(bytes)?;
    let xml = zip_entry(&mut archive, "word/document.xml")?;
    let mut paras = xml_paragraphs(&xml, b"w:p", b"w:t")?;
    for part in ["word/footnotes.xml", "word/endnotes.xml"] {
        if let Ok(xml) = zip_entry(&mut archive, part)
            && let Ok(notes) = xml_paragraphs(&xml, b"w:p", b"w:t")
        {
            paras.extend(notes);
        }
    }
    if paras.is_empty() {
        return Err("docx: no text in word/document.xml".into());
    }
    Ok(paras
        .iter()
        .map(|(h, t)| if *h { format!("# {t}") } else { t.clone() })
        .collect::<Vec<_>>()
        .join("\n\n"))
}

fn extract_pptx(bytes: &[u8]) -> Result<String, String> {
    let mut archive = open_zip(bytes)?;
    let mut slides: Vec<String> = zip_names(&mut archive)
        .into_iter()
        .filter(|n| n.starts_with("ppt/slides/slide") && n.ends_with(".xml"))
        .collect();
    slides.sort_by_key(|n| {
        n.trim_start_matches("ppt/slides/slide")
            .trim_end_matches(".xml")
            .parse::<u32>()
            .unwrap_or(0)
    });
    if slides.is_empty() {
        return Err("pptx: no ppt/slides/slide*.xml in container".into());
    }
    let mut out = Vec::new();
    for slide in &slides {
        let xml = zip_entry(&mut archive, slide)?;
        let paras = xml_paragraphs(&xml, b"a:p", b"a:t")?;
        let mut iter = paras.into_iter();
        if let Some((_, title)) = iter.next() {
            out.push(format!("# {title}"));
            let body: Vec<String> = iter.map(|(_, t)| t).collect();
            // A title-only slide still needs a body for narration.
            out.push(if body.is_empty() {
                title
            } else {
                body.join("\n\n")
            });
        }
    }
    // Speaker notes carry the actual teaching script.
    let mut notes: Vec<String> = zip_names(&mut archive)
        .into_iter()
        .filter(|n| n.starts_with("ppt/notesSlides/notesSlide") && n.ends_with(".xml"))
        .collect();
    notes.sort();
    for note in &notes {
        if let Ok(xml) = zip_entry(&mut archive, note)
            && let Ok(paras) = xml_paragraphs(&xml, b"a:p", b"a:t")
        {
            for (_, t) in paras {
                out.push(t);
            }
        }
    }
    if out.is_empty() {
        return Err("pptx: slides contain no text".into());
    }
    Ok(out.join("\n\n"))
}

/// Resolve EPUB reading order: META-INF/container.xml -> OPF rootfile ->
/// manifest id->href + spine idref sequence. None on any inconsistency
/// (caller falls back to sorted content documents).
fn epub_spine(archive: &mut ZipArchive) -> Option<Vec<String>> {
    let container = zip_entry(archive, "META-INF/container.xml").ok()?;
    let rootfile = attr_value(&container, "full-path")?;
    let opf = zip_entry(archive, &rootfile).ok()?;
    let base = match rootfile.rfind('/') {
        Some(i) => rootfile[..i + 1].to_string(),
        None => String::new(),
    };
    // manifest: <item id=".." href=".."/>
    let mut manifest: std::collections::HashMap<String, String> = Default::default();
    for item in opf.split("<item ").skip(1) {
        let tag = item.split('>').next().unwrap_or("");
        if let (Some(id), Some(href)) = (attr_value(tag, "id"), attr_value(tag, "href")) {
            manifest.insert(id, href);
        }
    }
    let spine = opf.split("<spine").nth(1)?;
    let mut docs = Vec::new();
    for itemref in spine.split("<itemref ").skip(1) {
        let tag = itemref.split('>').next().unwrap_or("");
        if let Some(idref) = attr_value(tag, "idref")
            && let Some(href) = manifest.get(&idref)
        {
            let href = href.split('#').next().unwrap_or(href);
            docs.push(format!("{base}{href}"));
        }
    }
    if docs.is_empty() { None } else { Some(docs) }
}

fn attr_value(tag: &str, name: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{name}={quote}");
        if let Some(start) = tag.find(&needle) {
            let rest = &tag[start + needle.len()..];
            if let Some(end) = rest.find(quote) {
                return Some(decode_entities(&rest[..end]));
            }
        }
    }
    None
}

fn extract_epub(bytes: &[u8]) -> Result<String, String> {
    let mut archive = open_zip(bytes)?;
    // Spine order from container.xml -> OPF manifest/spine (reading
    // order is author intent; alphabetical is only the fallback).
    let spine_docs = epub_spine(&mut archive);
    let docs: Vec<String> = match spine_docs {
        Some(d) if !d.is_empty() => d,
        _ => zip_names(&mut archive)
            .into_iter()
            .filter(|n| {
                let l = n.to_lowercase();
                (l.ends_with(".xhtml") || l.ends_with(".html") || l.ends_with(".htm"))
                    && !l.contains("nav")
                    && !l.contains("toc")
            })
            .collect(),
    };
    if docs.is_empty() {
        return Err("epub: no xhtml/html content documents in container".into());
    }
    let mut out = Vec::new();
    for doc in &docs {
        let html = zip_entry(&mut archive, doc)?;
        let text = extract_html(&html);
        if !text.trim().is_empty() {
            out.push(text);
        }
    }
    if out.is_empty() {
        return Err("epub: content documents contain no text".into());
    }
    Ok(out.join("\n\n"))
}

// ------------------------------------------------------ language detection

/// Detect the dominant language of `text` as an ISO 639-1 code.
///
/// Non-Latin scripts are decided by Unicode block, with characteristic
/// letters splitting the shared blocks (Arabic -> fa/ar/ur/ps, Cyrillic
/// -> ru/uk, Devanagari -> hi/mr/ne by stopwords). Latin script is
/// decided by stopword scoring plus diacritic hints. Anything unknown
/// falls back to "en".
pub fn detect_language(text: &str) -> &'static str {
    #[derive(Default)]
    struct Scripts {
        arabic: usize,
        cyrillic: usize,
        devanagari: usize,
        bengali: usize,
        tamil: usize,
        telugu: usize,
        kannada: usize,
        malayalam: usize,
        gujarati: usize,
        gurmukhi: usize,
        odia: usize,
        thai: usize,
        hebrew: usize,
        greek: usize,
        armenian: usize,
        ethiopic: usize,
        myanmar: usize,
        khmer: usize,
        sinhala: usize,
        hangul: usize,
        kana: usize,
        han: usize,
        latin: usize,
    }
    let mut s = Scripts::default();
    for c in text.chars() {
        match c as u32 {
            0x0600..=0x06FF
            | 0x0750..=0x077F
            | 0x08A0..=0x08FF
            | 0xFB50..=0xFDFF
            | 0xFE70..=0xFEFF => s.arabic += 1,
            0x0400..=0x04FF => s.cyrillic += 1,
            0x0900..=0x097F => s.devanagari += 1,
            0x0980..=0x09FF => s.bengali += 1,
            0x0B80..=0x0BFF => s.tamil += 1,
            0x0C00..=0x0C7F => s.telugu += 1,
            0x0C80..=0x0CFF => s.kannada += 1,
            0x0D00..=0x0D7F => s.malayalam += 1,
            0x0A80..=0x0AFF => s.gujarati += 1,
            0x0A00..=0x0A7F => s.gurmukhi += 1,
            0x0B00..=0x0B7F => s.odia += 1,
            0x0E00..=0x0E7F => s.thai += 1,
            0x0590..=0x05FF => s.hebrew += 1,
            0x0370..=0x03FF => s.greek += 1,
            0x0530..=0x058F => s.armenian += 1,
            0x1200..=0x137F => s.ethiopic += 1,
            0x1000..=0x109F => s.myanmar += 1,
            0x1780..=0x17FF => s.khmer += 1,
            0x0D80..=0x0DFF => s.sinhala += 1,
            0xAC00..=0xD7AF | 0x1100..=0x11FF => s.hangul += 1,
            0x3040..=0x30FF => s.kana += 1,
            0x4E00..=0x9FFF | 0x3400..=0x4DBF => s.han += 1,
            0x0041..=0x005A | 0x0061..=0x007A | 0x00C0..=0x024F => s.latin += 1,
            _ => {}
        }
    }
    // Japanese mixes kanji with kana; any real kana presence wins over han.
    if s.kana >= 2 && s.kana + s.han >= s.latin && s.kana >= s.hangul {
        return "ja";
    }
    let ranked: [(usize, &str); 20] = [
        (s.arabic, "arabic"),
        (s.cyrillic, "cyrillic"),
        (s.devanagari, "devanagari"),
        (s.bengali, "bn"),
        (s.tamil, "ta"),
        (s.telugu, "te"),
        (s.kannada, "kn"),
        (s.malayalam, "ml"),
        (s.gujarati, "gu"),
        (s.gurmukhi, "pa"),
        (s.odia, "or"),
        (s.thai, "th"),
        (s.hebrew, "he"),
        (s.greek, "el"),
        (s.ethiopic, "am"),
        (s.myanmar, "my"),
        (s.khmer, "km"),
        (s.sinhala, "si"),
        (s.hangul, "ko"),
        (s.han, "zh"),
    ];
    let (best_count, best) = ranked.iter().max_by_key(|(n, _)| *n).copied().unwrap();
    if best_count == 0 || s.latin > best_count {
        // Armenian has no stopword table here; spec fallback is en,
        // which the Latin scorer also returns for empty/unknown text.
        let _ = s.armenian;
        return detect_latin(text);
    }
    match best {
        "arabic" => {
            let count = |letters: &str| text.chars().filter(|c| letters.contains(*c)).count();
            let fa = count("پچگژ");
            let ur = count("ٹڈڑےھ");
            let ps = count("ښږډړټځڅ");
            if fa == 0 && ur == 0 && ps == 0 {
                "ar"
            } else if fa >= ur && fa >= ps {
                // Registry code is fa-IR (Iranian Persian proof gate);
                // bare "fa" is only an input alias, never a detection.
                "fa-IR"
            } else if ur >= ps {
                "ur"
            } else {
                "ps"
            }
        }
        "cyrillic" => {
            if text.chars().any(|c| "іїєґІЇЄҐ".contains(c)) {
                "uk"
            } else {
                "ru"
            }
        }
        "devanagari" => {
            let score = |words: &[&str]| {
                text.split(|c: char| !('\u{0900}'..='\u{097f}').contains(&c))
                    .filter(|w| words.contains(w))
                    .count()
            };
            let hi = score(&["है", "हैं", "का", "की", "के", "और", "में", "नहीं", "यह", "वह"]);
            let mr = score(&["आहे", "आहेत", "आणि", "चा", "ची", "चे", "मध्ये", "नाही", "हे", "ते"]);
            let ne = score(&["छ", "छन्", "र", "मा", "हो", "हुन्", "यो", "त्यो", "नेपाल"]);
            if mr > hi && mr >= ne {
                "mr"
            } else if ne > hi {
                "ne"
            } else {
                "hi"
            }
        }
        other => match other {
            "bn" => "bn",
            "ta" => "ta",
            "te" => "te",
            "kn" => "kn",
            "ml" => "ml",
            "gu" => "gu",
            "pa" => "pa",
            "or" => "or",
            "th" => "th",
            "he" => "he",
            "el" => "el",
            "am" => "am",
            "my" => "my",
            "km" => "km",
            "si" => "si",
            "ko" => "ko",
            _ => "zh",
        },
    }
}

fn detect_latin(text: &str) -> &'static str {
    const TABLES: &[(&str, &[&str])] = &[
        (
            "en",
            &[
                "the", "and", "of", "to", "in", "is", "you", "that", "it", "for", "on", "are",
                "with", "as", "this", "how", "what", "when", "from", "an",
            ],
        ),
        (
            "es",
            &[
                "el", "la", "de", "que", "los", "del", "las", "por", "un", "para", "con", "una",
                "su", "al", "es", "lo", "como", "más", "pero", "sus",
            ],
        ),
        (
            "fr",
            &[
                "le", "la", "de", "des", "et", "à", "un", "une", "du", "est", "dans", "que", "qui",
                "pour", "pas", "sur", "plus", "par", "au", "ce",
            ],
        ),
        (
            "de",
            &[
                "der", "die", "und", "den", "von", "zu", "mit", "sich", "des", "auf", "für", "ist",
                "im", "dem", "nicht", "ein", "eine", "als", "auch", "es",
            ],
        ),
        (
            "pt",
            &[
                "o", "a", "de", "que", "e", "do", "da", "em", "um", "para", "com", "não", "uma",
                "os", "no", "se", "na", "por", "mais", "as",
            ],
        ),
        (
            "it",
            &[
                "il", "di", "che", "e", "la", "per", "un", "in", "con", "del", "sono", "le", "dei",
                "a", "da", "gli", "come", "questo", "ma", "anche",
            ],
        ),
        (
            "nl",
            &[
                "de", "het", "een", "van", "ik", "te", "dat", "die", "in", "is", "hij", "het",
                "niet", "zijn", "op", "aan", "met", "als", "voor", "had",
            ],
        ),
        (
            "pl",
            &[
                "i", "w", "na", "nie", "to", "się", "z", "do", "jak", "ale", "o", "po", "jest",
                "za", "od", "tak", "dla", "przez", "co", "tylko",
            ],
        ),
        (
            "tr",
            &[
                "bir", "ve", "bu", "da", "de", "ne", "çok", "için", "gibi", "daha", "en", "hiç",
                "kadar", "sonra", "önce", "ile", "ama", "çünkü", "nasıl", "olan",
            ],
        ),
        (
            "vi",
            &[
                "và", "của", "là", "trong", "cho", "với", "không", "một", "các", "được", "có",
                "người", "này", "khi", "để", "như", "về", "cũng", "những", "từ",
            ],
        ),
        (
            "id",
            &[
                "dan", "yang", "di", "ini", "dengan", "untuk", "tidak", "dari", "dalam", "akan",
                "pada", "juga", "saya", "ke", "itu", "atau", "ada", "karena", "seperti", "lebih",
            ],
        ),
        (
            "sv",
            &[
                "och", "det", "att", "i", "en", "jag", "hon", "som", "han", "på", "den", "med",
                "var", "sig", "för", "så", "till", "är", "men", "ett",
            ],
        ),
        (
            "fi",
            &[
                "ja", "on", "ei", "että", "se", "kun", "niin", "kuin", "mutta", "ovat", "joka",
                "myös", "vain", "jos", "tai", "sen", "tämä", "mitä", "kuin", "nyt",
            ],
        ),
        (
            "cs",
            &[
                "a", "se", "na", "je", "to", "v", "že", "s", "z", "do", "si", "pro", "jako", "ale",
                "by", "k", "po", "tak", "i", "o",
            ],
        ),
        (
            "sk",
            &[
                "a", "sa", "na", "je", "to", "v", "že", "s", "z", "do", "si", "pre", "ako", "ale",
                "by", "k", "po", "tak", "i", "o",
            ],
        ),
        (
            "hu",
            &[
                "a", "az", "és", "hogy", "nem", "van", "volt", "meg", "el", "is", "de", "mint",
                "egy", "azt", "csak", "vagy", "ki", "be", "ha", "már",
            ],
        ),
        (
            "ro",
            &[
                "și", "în", "de", "la", "un", "o", "pe", "care", "este", "nu", "cu", "mai",
                "pentru", "ca", "din", "se", "au", "fost", "prin", "sau",
            ],
        ),
    ];
    let words: Vec<String> = text
        .to_lowercase()
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();
    // Diacritic hints: (letters, lang, points per occurrence, capped).
    const HINTS: &[(&str, &str)] = &[
        ("şğışİ", "tr"),
        ("łżź", "pl"),
        ("řěů", "cs"),
        ("ľä", "sk"),
        ("őű", "hu"),
        ("șț", "ro"),
        ("å", "sv"),
        ("ãõ", "pt"),
        ("ñ", "es"),
        ("ß", "de"),
        ("ăâđêôơư", "vi"),
    ];
    let mut best: (&str, usize) = ("en", 0);
    for (lang, stops) in TABLES {
        let mut score = words.iter().filter(|w| stops.contains(&w.as_str())).count() * 2;
        for (letters, hint_lang) in HINTS {
            if hint_lang == lang {
                score += text.chars().filter(|c| letters.contains(*c)).count().min(4);
            }
        }
        if score > best.1 {
            best = (lang, score);
        }
    }
    match best.0 {
        "es" => "es",
        "fr" => "fr",
        "de" => "de",
        "pt" => "pt",
        "it" => "it",
        "nl" => "nl",
        "pl" => "pl",
        "tr" => "tr",
        "vi" => "vi",
        "id" => "id",
        "sv" => "sv",
        "fi" => "fi",
        "cs" => "cs",
        "sk" => "sk",
        "hu" => "hu",
        "ro" => "ro",
        _ => "en",
    }
}

// -------------------------------------------------------------- chunking

struct Unit {
    title: Option<String>,
    body: String,
}

/// Split extracted text into 5..=7 step units: by "# " sections when
/// there are at least five, otherwise by paragraphs; then merge/split
/// into range.
fn chunk(text: &str) -> Vec<Unit> {
    let sections = sections(text);
    let mut units: Vec<Unit> = if sections.len() >= 5 {
        sections
    } else {
        paragraphs(text)
    };
    units.retain(|u| !u.body.trim().is_empty());
    if units.len() > 7 {
        units = group_into(units, 7);
    }
    while units.len() < 5 {
        // Split the longest unit at its middle sentence (or word).
        let Some(idx) = units
            .iter()
            .enumerate()
            .max_by_key(|(_, u)| u.body.chars().count())
            .map(|(i, _)| i)
        else {
            break;
        };
        let Some((a, b)) = split_half(&units[idx].body) else {
            break;
        };
        let title = units[idx].title.take();
        units[idx].body = a;
        units.insert(
            idx + 1,
            Unit {
                title: None,
                body: b,
            },
        );
        if units[idx].title.is_none() {
            units[idx].title = title;
        }
    }
    units
}

/// (heading, body) sections; text before the first heading is a
/// title-less intro section. Heading-only sections merge forward.
fn sections(text: &str) -> Vec<Unit> {
    let mut out: Vec<Unit> = Vec::new();
    let mut title: Option<String> = None;
    let mut body: Vec<&str> = Vec::new();
    let flush = |title: &mut Option<String>, body: &mut Vec<&str>, out: &mut Vec<Unit>| {
        let text = body.join("\n").trim().to_string();
        if !text.is_empty() {
            out.push(Unit {
                title: title.take(),
                body: text,
            });
        } else if title.is_some() && out.is_empty() {
            // Keep a leading heading as the next section's title.
        } else {
            *title = None;
        }
        body.clear();
    };
    for line in text.lines() {
        if let Some(h) = heading_text(line.trim()) {
            flush(&mut title, &mut body, &mut out);
            title = Some(h);
        } else {
            body.push(line);
        }
    }
    flush(&mut title, &mut body, &mut out);
    out
}

/// Paragraphs, each optionally titled by a preceding heading.
fn paragraphs(text: &str) -> Vec<Unit> {
    let mut out: Vec<Unit> = Vec::new();
    let mut title: Option<String> = None;
    let mut cur: Vec<&str> = Vec::new();
    for block in text.split("\n\n") {
        for line in block.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(h) = heading_text(line) {
                if !cur.is_empty() {
                    out.push(Unit {
                        title: title.take(),
                        body: cur.join(" "),
                    });
                    cur.clear();
                }
                title = Some(h);
            } else {
                cur.push(line);
            }
        }
        if !cur.is_empty() {
            out.push(Unit {
                title: title.take(),
                body: cur.join(" "),
            });
            cur.clear();
        }
    }
    out.retain(|u| !u.body.trim().is_empty());
    out
}

/// Merge contiguous units into exactly `n` balanced groups.
fn group_into(units: Vec<Unit>, n: usize) -> Vec<Unit> {
    let total = units.len();
    let mut out = Vec::with_capacity(n);
    let mut iter = units.into_iter().peekable();
    for g in 0..n {
        let take = total / n + usize::from(g < total % n);
        let mut title = None;
        let mut bodies = Vec::new();
        for _ in 0..take {
            if let Some(u) = iter.next() {
                if title.is_none() {
                    title = u.title;
                }
                bodies.push(u.body);
            }
        }
        out.push(Unit {
            title,
            body: bodies.join("\n\n"),
        });
    }
    out
}

/// Split text into two non-empty halves at the sentence boundary nearest
/// the middle, falling back to the middle word boundary.
fn split_half(text: &str) -> Option<(String, String)> {
    let sentences = split_sentences(text);
    if sentences.len() >= 2 {
        let mid = sentences.len() / 2;
        let a = sentences[..mid].join(" ");
        let b = sentences[mid..].join(" ");
        if !a.trim().is_empty() && !b.trim().is_empty() {
            return Some((a, b));
        }
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() >= 2 {
        let mid = words.len() / 2;
        return Some((words[..mid].join(" "), words[mid..].join(" ")));
    }
    None
}

fn split_sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        cur.push(c);
        if matches!(c, '.' | '!' | '?' | '؟' | '۔' | '。' | '！' | '？')
            && chars.peek().is_some_and(|n| n.is_whitespace())
        {
            out.push(cur.trim().to_string());
            cur.clear();
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out.into_iter().filter(|s| !s.is_empty()).collect()
}

fn first_sentence(text: &str) -> String {
    split_sentences(&text.replace('\n', " "))
        .into_iter()
        .next()
        .unwrap_or_else(|| text.trim().to_string())
}

fn first_heading(text: &str) -> Option<String> {
    text.lines().find_map(|l| heading_text(l.trim()))
}

fn first_paragraph(text: &str) -> Option<String> {
    text.split("\n\n")
        .map(|b| {
            b.lines()
                .filter(|l| heading_text(l.trim()).is_none())
                .collect::<Vec<_>>()
                .join(" ")
                .trim()
                .to_string()
        })
        .find(|p| !p.is_empty())
}

fn first_words(text: &str, n: usize) -> String {
    let words: Vec<&str> = text.split_whitespace().take(n).collect();
    truncate(&words.join(" "), 60)
}

/// Char-safe truncation with an ellipsis when cut.
fn truncate(text: &str, max_chars: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let cut: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

fn slugify(stem: &str) -> String {
    let mut slug = String::new();
    for c in stem.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        "ingested-lesson".into()
    } else {
        slug
    }
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "viz-ingest-test-{name}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Write a fixture, ingest it, assert the contract, print its size.
    fn check(name: &str, file: &str, bytes: &[u8], format: &str) -> IngestOutcome {
        let dir = temp_dir(name);
        let path = dir.join(file);
        std::fs::write(&path, bytes).unwrap();
        let out =
            ingest_file(&path, None, None).unwrap_or_else(|e| panic!("ingest {file} failed: {e}"));
        println!(
            "fixture {file}: {} bytes -> {} steps",
            bytes.len(),
            out.lesson.steps.len()
        );
        assert_eq!(out.format, format);
        assert_eq!(out.source_sha256.len(), 64);
        assert!(
            (5..=7).contains(&out.lesson.steps.len()),
            "steps: {}",
            out.lesson.steps.len()
        );
        out.lesson.validate().expect("lesson must validate");
        assert_eq!(out.lesson.evidence.claims.len(), out.lesson.steps.len());
        for claim in &out.lesson.evidence.claims {
            assert_eq!(
                claim.excerpt_sha256.as_deref(),
                Some(out.source_sha256.as_str())
            );
            assert_eq!(claim.assumption.as_deref(), Some(ASSUMPTION));
        }
        std::fs::remove_dir_all(&dir).ok();
        out
    }

    const PARAS: [&str; 6] = [
        "The fan pulls air into the engine and squeezes it. Most of the air bypasses the core and produces thrust directly.",
        "The compressor raises the pressure of the core air in many stages. Each stage adds energy and makes the air hotter.",
        "Fuel mixes with the compressed air in the combustor. The mixture burns continuously and expands at high temperature.",
        "The turbine extracts energy from the hot exhaust gas. That energy drives the compressor and the fan through shafts.",
        "The nozzle accelerates the exhaust to high speed. Thrust comes from pushing air backwards faster than it arrived.",
        "Controls keep the engine inside safe limits at all times. Sensors watch temperature, pressure and shaft speed.",
    ];

    fn zip_fixture(entries: &[(&str, &str)]) -> Vec<u8> {
        // Native stored-entry ZIP writer (round 15: no zip crate).
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, content) in entries {
            let offset = out.len() as u32;
            let crc = crc32(content.as_bytes());
            let len = content.len() as u32;
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0x800u16.to_le_bytes()); // UTF-8 names
            out.extend_from_slice(&0u16.to_le_bytes()); // stored
            out.extend_from_slice(&[0u8; 4]); // time/date
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(content.as_bytes());
            central.extend_from_slice(b"PK\x01\x02");
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0x800u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&[0u8; 4]);
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&len.to_le_bytes());
            central.extend_from_slice(&len.to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0u8; 12]); // extra/comment/disk/attrs
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let cd_off = out.len() as u32;
        let cd_len = central.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&[0u8; 4]);
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_len.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn native_zip_deflate_crc_and_rejections() {
        // Deflated entry roundtrip + CRC mismatch + encrypted rejection.
        let content = "hello zip ".repeat(50);
        let comp = miniz_oxide::deflate::compress_to_vec(content.as_bytes(), 6);
        let mut bytes = zip_fixture(&[("a.txt", &content)]);
        // Patch the stored fixture into a deflated one by rebuilding:
        let crc = crc32(content.as_bytes());
        let mut out = Vec::new();
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x800u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&[0u8; 4]);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        out.extend_from_slice(&(content.len() as u32).to_le_bytes());
        out.extend_from_slice(&5u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(b"a.txt");
        out.extend_from_slice(&comp);
        let cd_off = out.len() as u32;
        out.extend_from_slice(b"PK\x01\x02");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x800u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&[0u8; 4]);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        out.extend_from_slice(&(content.len() as u32).to_le_bytes());
        out.extend_from_slice(&5u16.to_le_bytes());
        out.extend_from_slice(&[0u8; 12]);
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(b"a.txt");
        let cd_len = out.len() as u32 - cd_off;
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&[0u8; 4]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&cd_len.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        let mut archive = open_zip(&out).unwrap();
        assert_eq!(zip_entry(&mut archive, "a.txt").unwrap(), content);
        // Corrupt one stored byte: CRC must reject.
        let pos = bytes.windows(5).position(|w| w == b"hello").unwrap();
        bytes[pos] = b'H';
        let mut archive = open_zip(&bytes).unwrap();
        assert!(
            zip_entry(&mut archive, "a.txt")
                .unwrap_err()
                .contains("CRC")
        );
        // Truncated container rejected, never panics.
        assert!(open_zip(&out[..10]).is_err());
        assert!(open_zip(b"not a zip at all........").is_err());
    }

    #[test]
    fn txt_ingests() {
        let text = PARAS.join("\n\n");
        let out = check("txt", "jet-engine.txt", text.as_bytes(), "txt");
        assert_eq!(out.detected_lang, "en");
        assert_eq!(out.lesson.lang, "en");
        assert_eq!(out.lesson.engine, Engine::Spatial); // "engine" routes
        assert_eq!(out.lesson.slug, "jet-engine");
    }

    #[test]
    fn md_ingests_with_sections() {
        let mut md = String::from("# How a Jet Engine Works\n\n");
        for (i, p) in PARAS.iter().enumerate() {
            md.push_str(&format!("## Stage {}\n\n{p}\n\n", i + 1));
        }
        let out = check("md", "jet.md", md.as_bytes(), "md");
        assert_eq!(out.lesson.topic, "How a Jet Engine Works");
        assert_eq!(out.lesson.steps.len(), 6);
        assert_eq!(out.lesson.steps[0].title, "Stage 1");
    }

    #[test]
    fn audit2_md_link_without_open_bracket_no_panic() {
        // Found by 10M round: `](` with no `[` before it.
        let t = extract_text("md", b"title](http://x) and ](y) plain").unwrap();
        assert!(t.contains("title"), "{t}");
        let t2 = extract_text("md", b"[label](http://x) ok").unwrap();
        assert!(t2.contains("label"), "{t2}");
    }

    #[test]
    fn audit2_html_bogus_lt_does_not_leak_script() {
        // Found by 10M round 406: bogus `<6` swallowed the script opener.
        let t = extract_text(
            "html",
            b"<html><head><title>x<6y</title><script>alert(1)</script></head><body><h1>H</h1><p>body</p></body></html>",
        )
        .unwrap();
        assert!(!t.lines().any(|l| l.trim() == "alert(1)"), "{t}");
        assert!(t.contains("body"), "{t}");
    }

    #[test]
    fn html_ingests_with_headings_and_entities() {
        let mut html = String::from(
            "<html><head><title>x</title><style>.a{color:red}</style></head><body>\
             <h1>Cache &amp; Memory</h1><script>var secret=1;</script>",
        );
        for (i, p) in PARAS.iter().enumerate() {
            html.push_str(&format!("<h2>Part {}</h2><p>{p}</p>", i + 1));
        }
        html.push_str("</body></html>");
        let out = check("html", "cache.html", html.as_bytes(), "html");
        assert_eq!(out.lesson.topic, "Cache & Memory");
        assert_eq!(out.lesson.engine, Engine::Diagram); // "cache" routes
        assert!(!out.excerpt.contains("secret"));
    }

    #[test]
    fn csv_ingests_rows() {
        let mut csv = String::from("stage,what happens,note\n");
        for (i, p) in PARAS.iter().enumerate() {
            csv.push_str(&format!(
                "Stage {},\"{}\",row {}\n",
                i + 1,
                p.replace('"', "\"\""),
                i + 1
            ));
        }
        let out = check("csv", "stages.csv", csv.as_bytes(), "csv");
        assert!(out.lesson.steps[0].narration.contains("stage: Stage 1"));
    }

    #[test]
    fn json_ingests_flattened() {
        let items: Vec<String> = PARAS
            .iter()
            .enumerate()
            .map(|(i, p)| format!("{{\"title\": \"Stage {}\", \"body\": \"{}\"}}", i + 1, p))
            .collect();
        let json = format!(
            "{{\"topic\": \"jet engine\", \"stages\": [{}]}}",
            items.join(",")
        );
        let out = check("json", "stages.json", json.as_bytes(), "json");
        assert!(out.excerpt.contains("topic: jet engine"));
    }

    #[test]
    fn docx_ingests() {
        let mut body = String::from(
            "<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr>\
             <w:r><w:t>How a Jet Engine Works</w:t></w:r></w:p>",
        );
        for p in PARAS {
            body.push_str(&format!("<w:p><w:r><w:t>{p}</w:t></w:r></w:p>"));
        }
        let xml = format!(
            "<?xml version=\"1.0\"?><w:document xmlns:w=\"urn:x\"><w:body>{body}</w:body></w:document>"
        );
        let bytes = zip_fixture(&[("word/document.xml", &xml)]);
        let out = check("docx", "jet.docx", &bytes, "docx");
        assert_eq!(out.lesson.topic, "How a Jet Engine Works");
    }

    #[test]
    fn pptx_ingests() {
        let mut entries: Vec<(String, String)> = Vec::new();
        for (i, p) in PARAS.iter().enumerate() {
            let xml = format!(
                "<?xml version=\"1.0\"?><p:sld xmlns:a=\"urn:x\" xmlns:p=\"urn:y\"><p:cSld><p:spTree>\
                 <p:sp><p:txBody><a:p><a:r><a:t>Stage {}</a:t></a:r></a:p>\
                 <a:p><a:r><a:t>{p}</a:t></a:r></a:p></p:txBody></p:sp>\
                 </p:spTree></p:cSld></p:sld>",
                i + 1
            );
            entries.push((format!("ppt/slides/slide{}.xml", i + 1), xml));
        }
        let refs: Vec<(&str, &str)> = entries
            .iter()
            .map(|(n, c)| (n.as_str(), c.as_str()))
            .collect();
        let bytes = zip_fixture(&refs);
        let out = check("pptx", "jet.pptx", &bytes, "pptx");
        assert_eq!(out.lesson.steps.len(), 6);
        assert_eq!(out.lesson.steps[0].title, "Stage 1");
    }

    #[test]
    fn epub_ingests() {
        let mut entries: Vec<(String, String)> =
            vec![("mimetype".into(), "application/epub+zip".into())];
        for (i, p) in PARAS.iter().enumerate() {
            entries.push((
                format!("OEBPS/chapter{}.xhtml", i + 1),
                format!(
                    "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body>\
                     <h1>Chapter {}</h1><p>{p}</p></body></html>",
                    i + 1
                ),
            ));
        }
        let refs: Vec<(&str, &str)> = entries
            .iter()
            .map(|(n, c)| (n.as_str(), c.as_str()))
            .collect();
        let bytes = zip_fixture(&refs);
        let out = check("epub", "jet.epub", &bytes, "epub");
        assert_eq!(out.lesson.steps.len(), 6);
    }

    #[test]
    fn xlsx_ingests_shared_and_numeric_cells() {
        let shared = format!(
            "<?xml version=\"1.0\"?><sst>{}</sst>",
            PARAS
                .iter()
                .map(|p| format!("<si><t>{p}</t></si>"))
                .collect::<String>()
        );
        let rows: String = PARAS
            .iter()
            .enumerate()
            .map(|(i, _)| {
                format!(
                    "<row><c t=\"s\"><v>{i}</v></c><c><v>{}</v></c></row>",
                    i + 1
                )
            })
            .collect();
        let sheet =
            format!("<?xml version=\"1.0\"?><worksheet><sheetData>{rows}</sheetData></worksheet>");
        let bytes = zip_fixture(&[
            ("xl/sharedStrings.xml", &shared),
            ("xl/worksheets/sheet1.xml", &sheet),
        ]);
        let out = check("xlsx", "stages.xlsx", &bytes, "xlsx");
        assert_eq!(out.format, "xlsx");
        assert!(out.excerpt.contains("Sheet 1"));
    }

    #[test]
    fn odt_ingests_headings_and_paragraphs() {
        let body: String = PARAS
            .iter()
            .map(|p| format!("<text:p>{p}</text:p>"))
            .collect();
        let xml = format!(
            "<?xml version=\"1.0\"?><office:document-content xmlns:text=\"urn:x\" xmlns:office=\"urn:y\">\
             <office:body><office:text><text:h>How a Jet Engine Works</text:h>{body}</office:text></office:body></office:document-content>"
        );
        let bytes = zip_fixture(&[("content.xml", &xml)]);
        let out = check("odt", "jet.odt", &bytes, "odt");
        assert_eq!(out.lesson.topic, "How a Jet Engine Works");
    }

    #[test]
    fn rtf_ingests_paragraphs_and_unicode() {
        let mut body = String::from(
            "{\\rtf1\\ansi{\\fonttbl{\\f0 Arial;}}\\f0\\fs24 caf\\u233? \\u1587\\u1604\\u1575\\u1605\\par ",
        );
        for p in PARAS {
            body.push_str(p);
            body.push_str("\\par ");
        }
        body.push_str("\\par}");
        let out = check("rtf", "jet.rtf", body.as_bytes(), "rtf");
        assert_eq!(out.format, "rtf");
        assert!(out.excerpt.contains("café"), "excerpt: {}", out.excerpt);
        assert!(!out.excerpt.contains("Arial"), "font table leaked");
    }

    #[test]
    fn ods_ingests_sheet_rows() {
        let rows: String = PARAS.iter().enumerate().map(|(i, p)| {
            format!("<table:table-row><table:table-cell><text:p>{p}</text:p></table:table-cell><table:table-cell><text:p>{}</text:p></table:table-cell></table:table-row>", i + 1)
        }).collect();
        let xml = format!(
            "<?xml version=\"1.0\"?><office:document-content xmlns:table=\"urn:t\" xmlns:text=\"urn:x\" xmlns:office=\"urn:y\"><office:body><office:spreadsheet><table:table>{rows}</table:table></office:spreadsheet></office:body></office:document-content>"
        );
        let bytes = zip_fixture(&[("content.xml", &xml)]);
        let out = check("ods", "stages.ods", &bytes, "ods");
        assert_eq!(out.format, "ods");
        assert!(out.excerpt.contains("Sheet 1"));
    }

    #[test]
    fn srt_ingests_cue_text_without_timestamps() {
        let mut body = String::new();
        for (i, p) in PARAS.iter().enumerate() {
            body.push_str(&format!(
                "{}\n00:00:{:02},000 --> 00:00:{:02},500\n<p>{p}</p>\n\n",
                i + 1,
                i * 5,
                i * 5 + 4
            ));
        }
        let out = check("srt", "lecture.srt", body.as_bytes(), "srt");
        assert_eq!(out.format, "srt");
        assert!(!out.excerpt.contains("-->"));
    }

    #[test]
    fn vtt_ingests_voice_spans_and_skips_notes() {
        let mut body = String::from("WEBVTT\n\nNOTE generated by recorder\n\n");
        for (i, p) in PARAS.iter().enumerate() {
            body.push_str(&format!(
                "00:00:{:02}.000 --> 00:00:{:02}.500\n<v Teacher>{p}</v>\n\n",
                i * 5,
                i * 5 + 4
            ));
        }
        let out = check("vtt", "lecture.vtt", body.as_bytes(), "vtt");
        assert_eq!(out.format, "vtt");
        assert!(!out.excerpt.contains("NOTE"));
    }

    #[test]
    fn ipynb_ingests_markdown_code_and_text_outputs() {
        let mut cells = String::new();
        for (i, p) in PARAS.iter().enumerate() {
            if i > 0 {
                cells.push(',');
            }
            cells.push_str(&format!(
                "{{\"cell_type\":\"markdown\",\"source\":[\"# Stage {}\n\",\"{p}\"]}},\
                 {{\"cell_type\":\"code\",\"source\":\"value = {}\",\"outputs\":\
                 [{{\"output_type\":\"stream\",\"text\":[\"result {}\n\"]}},\
                  {{\"output_type\":\"display_data\",\"data\":{{\"image/png\":\"iVBORw0KGgo=\"}}}}]}}",
                i + 1,
                i + 1,
                i + 1
            ));
        }
        let body = format!("{{\"cells\":[{cells}],\"nbformat\":4,\"nbformat_minor\":5}}");
        let out = check("ipynb", "lecture.ipynb", body.as_bytes(), "ipynb");
        assert_eq!(out.format, "ipynb");
        assert!(!out.excerpt.contains("iVBORw0KGgo"), "image output leaked");
    }

    #[test]
    fn tex_ingests_sections_math_and_escapes() {
        let mut body = String::from(
            "\\documentclass{article}\n\\title{Heat \\& Motion}\n\\begin{document}\n\
             % a comment that must not leak\n",
        );
        for (i, p) in PARAS.iter().enumerate() {
            body.push_str(&format!(
                "\\section{{Stage {}}}\n{p} The energy is $E = mc^2$ and \\textbf{{100\\%}} sure.\n\n",
                i + 1
            ));
        }
        body.push_str("\\end{document}\n");
        let out = check("tex", "lecture.tex", body.as_bytes(), "tex");
        assert_eq!(out.format, "tex");
        assert!(
            out.excerpt.contains("Heat & Motion"),
            "title: {}",
            out.excerpt
        );
        assert!(!out.excerpt.contains("must not leak"));
    }

    /// Minimal hand-written PDF: uncompressed content stream, Tj lines,
    /// computed xref offsets. native extractor must extract the text.
    fn pdf_fixture(lines: &[&str]) -> Vec<u8> {
        let mut content = String::from("BT /F1 12 Tf 72 720 Td 16 TL\n");
        for line in lines {
            let esc = line
                .replace('\\', "\\\\")
                .replace('(', "\\(")
                .replace(')', "\\)");
            content.push_str(&format!("({esc}) Tj T*\n"));
        }
        content.push_str("ET");
        let objects: Vec<String> = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".into(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
             /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
                .into(),
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            ),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
                .into(),
        ];
        let mut pdf = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (i, obj) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.push_str(&format!("{} 0 obj\n{obj}\nendobj\n", i + 1));
        }
        let xref = pdf.len();
        pdf.push_str(&format!("xref\n0 {}\n", objects.len() + 1));
        pdf.push_str("0000000000 65535 f \n");
        for off in &offsets {
            pdf.push_str(&format!("{off:010} 00000 n \n"));
        }
        pdf.push_str(&format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        ));
        pdf.into_bytes()
    }

    #[test]
    fn pdf_ingests() {
        // One Tj line per paragraph; blank-ish separator lines keep the
        // paragraphs apart after extraction.
        let mut lines: Vec<&str> = Vec::new();
        for p in PARAS {
            lines.push(p);
            lines.push("");
        }
        let bytes = pdf_fixture(&lines);
        let out = check("pdf", "jet.pdf", &bytes, "pdf");
        assert!(out.excerpt.contains("fan pulls air"));
    }

    #[test]
    fn pdf_per_glyph_td_and_tj() {
        // Per-glyph producers emit "x 0 Td <hex> Tj" per glyph: the
        // horizontal Td is advance, not a line break (round 85).
        let bytes = pdf_fixture(&["placeholder"]);
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let _ = text;
        let content = "BT /F1 12 Tf 1 0 0 -1 0 30 Tm (R) Tj 7 0 Td (u) Tj \
                       7 0 Td (s) Tj 7 0 Td (t) Tj ET";
        let objs = format!(
            "<< /Type /Catalog /Pages 2 0 R >>|<< /Type /Pages /Kids [3 0 R] /Count 1 >>|\
             << /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>|\
             << /Length {} >>\nstream\n{content}\nendstream|\
             << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
            content.len()
        );
        let mut pdf = String::from("%PDF-1.4\n");
        for (i, obj) in objs.split('|').enumerate() {
            pdf.push_str(&format!("{} 0 obj\n{obj}\nendobj\n", i + 1));
        }
        let out = extract_pdf(pdf.as_bytes()).unwrap();
        assert!(out.contains("Rust"), "extracted: {out:?}");
        assert!(extract_pdf(b"not a pdf").is_err());
    }

    #[test]
    fn overrides_win() {
        let dir = temp_dir("override");
        let path = dir.join("note.txt");
        std::fs::write(&path, PARAS.join("\n\n")).unwrap();
        let out = ingest_file(&path, Some("fa"), Some(Engine::Diagram)).unwrap();
        assert_eq!(out.detected_lang, "fa");
        assert_eq!(out.lesson.lang, "fa");
        assert_eq!(out.lesson.engine, Engine::Diagram);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn short_text_still_makes_five_steps() {
        let text = "Air enters the fan. It is squeezed by the compressor. \
                    Fuel burns in the combustor. The turbine spins the shafts. \
                    Exhaust leaves through the nozzle. Thrust pushes the aircraft forward.";
        let out = check("short", "short.txt", text.as_bytes(), "txt");
        assert_eq!(out.lesson.steps.len(), 5);
    }

    #[test]
    fn unsupported_and_empty_fail() {
        let dir = temp_dir("bad");
        let path = dir.join("x.xyz");
        std::fs::write(&path, "hello").unwrap();
        assert!(ingest_file(&path, None, None).is_err());
        let path = dir.join("empty.txt");
        std::fs::write(&path, "   \n\n").unwrap();
        assert!(ingest_file(&path, None, None).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn language_detection() {
        let cases: &[(&str, &str)] = &[
            (
                "fa-IR",
                "این کتاب دربارهٔ موتور جت است و چگونگی کار کردن آن را گام به گام توضیح می‌دهد",
            ),
            (
                "ar",
                "هذا الكتاب يشرح كيف يعمل المحرك وما هي الأجزاء الأساسية التي يتكون منها",
            ),
            (
                "ur",
                "یہ کتاب بتاتی ہے کہ انجن کیسے کام کرتا ہے اور اس کے بڑے حصے کون سے ہیں",
            ),
            (
                "ru",
                "Эта книга объясняет, как работает двигатель и из каких частей он состоит",
            ),
            (
                "uk",
                "Ця книга пояснює, як працює двигун і з яких частин він складається",
            ),
            ("zh", "这本书解释了喷气发动机的工作原理以及它的主要组成部分"),
            (
                "ja",
                "この本はジェットエンジンの仕組みとその主な部品について説明しています",
            ),
            (
                "ko",
                "이 책은 제트 엔진이 어떻게 작동하는지와 그 주요 부품에 대해 설명합니다",
            ),
            (
                "hi",
                "यह किताब बताती है कि इंजन कैसे काम करता है और इसके मुख्य भाग कौन से हैं",
            ),
            (
                "bn",
                "এই বইটি ব্যাখ্যা করে ইঞ্জিন কীভাবে কাজ করে এবং এর প্রধান অংশগুলি কী",
            ),
            (
                "th",
                "หนังสือเล่มนี้อธิบายว่าเครื่องยนต์ทำงานอย่างไรและมีส่วนประกอบหลักอะไรบ้าง",
            ),
            (
                "he",
                "הספר הזה מסביר איך המנוע עובד ומהם החלקים העיקריים שלו",
            ),
            (
                "el",
                "Αυτό το βιβλίο εξηγεί πώς λειτουργεί ο κινητήρας και ποια είναι τα κύρια μέρη του",
            ),
            (
                "en",
                "This book explains how the engine works and what its main parts are for",
            ),
            (
                "es",
                "Este libro explica cómo funciona el motor y cuáles son sus partes principales para el vuelo",
            ),
            (
                "fr",
                "Ce livre explique comment le moteur fonctionne et quelles sont les parties principales pour le vol",
            ),
            (
                "de",
                "Dieses Buch erklärt, wie der Motor funktioniert und was seine wichtigsten Teile für den Flug sind",
            ),
            (
                "pt",
                "Este livro explica como o motor funciona e quais são as suas partes principais para o voo",
            ),
            (
                "it",
                "Questo libro spiega come funziona il motore e quali sono le sue parti principali per il volo",
            ),
            (
                "tr",
                "Bu kitap motorun nasıl çalıştığını ve ana parçalarının neler olduğunu açıklar",
            ),
            (
                "id",
                "Buku ini menjelaskan bagaimana mesin bekerja dan apa saja bagian utamanya untuk penerbangan",
            ),
            (
                "vi",
                "Cuốn sách này giải thích động cơ hoạt động như thế nào và các bộ phận chính của nó",
            ),
            (
                "nl",
                "Dit boek legt uit hoe de motor werkt en wat de belangrijkste onderdelen zijn voor de vlucht",
            ),
            (
                "pl",
                "Ta książka wyjaśnia, jak działa silnik i jakie są jego główne części do lotu",
            ),
        ];
        for (want, sample) in cases {
            assert_eq!(detect_language(sample), *want, "sample: {sample}");
        }
        // Round 95: Persian detection returns the registry code fa-IR,
        // never the bare input alias "fa" (scenario seed 1095 caught it).
        assert_eq!(
            detect_language("این کتاب چگونگی کار موتور و بخش‌های اصلی آن را توضیح می‌دهد"),
            "fa-IR"
        );
    }

    #[test]
    fn ingest_fidelity_tables_lists_footnotes_spine() {
        // Markdown table + list + setext + footnote survive.
        let md = "Title Here\n==========\n\n| Part | Role |\n|---|---|\n| Fan | Thrust |\n\n- first item\n- second item\n\n[^1]: footnote text here\n";
        let t = extract_text("md", md.as_bytes()).unwrap();
        assert!(t.contains("# Title Here"), "{t}");
        assert!(t.contains("Fan; Thrust"), "{t}");
        assert!(t.contains("• first item"), "{t}");
        assert!(t.contains("footnote text here"), "{t}");
        // HTML table/list/h4.
        let html =
            "<h4>Head</h4><ul><li>alpha</li></ul><table><tr><td>a</td><td>b</td></tr></table>";
        let t = extract_text("html", html.as_bytes()).unwrap();
        assert!(t.contains("# Head"), "{t}");
        assert!(t.contains("• alpha"), "{t}");
        assert!(t.contains("a; b"), "{t}");
        // CSV semicolon delimiter sniffed.
        let t = extract_text("csv", b"name;role\nfan;thrust\ncore;burn").unwrap();
        assert!(t.contains("name: fan; role: thrust"), "{t}");
        // DOCX table + list + footnotes.
        let doc = r#"<?xml version="1.0"?><w:document xmlns:w="x"><w:body>
          <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Engine</w:t></w:r></w:p>
          <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Fan</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Thrust</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
          <w:p><w:pPr><w:numPr/></w:pPr><w:r><w:t>list point</w:t></w:r></w:p>
          </w:body></w:document>"#;
        let foot = r#"<?xml version="1.0"?><w:footnotes xmlns:w="x"><w:footnote><w:p><w:r><w:t>note text</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
        let bytes = zip_fixture(&[("word/document.xml", doc), ("word/footnotes.xml", foot)]);
        let t = extract_text("docx", &bytes).unwrap();
        assert!(t.contains("# Engine"), "{t}");
        assert!(t.contains("Fan; Thrust"), "{t}");
        assert!(t.contains("• list point"), "{t}");
        assert!(t.contains("note text"), "{t}");
        // PPTX speaker notes.
        let slide = r#"<?xml version="1.0"?><p:sld xmlns:a="x"><a:p><a:r><a:t>Slide Title</a:t></a:r></a:p></p:sld>"#;
        let notes = r#"<?xml version="1.0"?><p:notes xmlns:a="x"><a:p><a:r><a:t>speaker script</a:t></a:r></a:p></p:notes>"#;
        let bytes = zip_fixture(&[
            ("ppt/slides/slide1.xml", slide),
            ("ppt/notesSlides/notesSlide1.xml", notes),
        ]);
        let t = extract_text("pptx", &bytes).unwrap();
        assert!(t.contains("speaker script"), "{t}");
        // EPUB spine order beats alphabetical.
        let container = r#"<?xml version="1.0"?><container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#;
        let opf = r#"<?xml version="1.0"?><package><manifest><item id="b" href="b.xhtml"/><item id="a" href="a.xhtml"/></manifest><spine><itemref idref="b"/><itemref idref="a"/></spine></package>"#;
        let bytes = zip_fixture(&[
            ("META-INF/container.xml", container),
            ("OEBPS/content.opf", opf),
            (
                "OEBPS/a.xhtml",
                "<html><body><p>alpha chapter</p></body></html>",
            ),
            (
                "OEBPS/b.xhtml",
                "<html><body><p>beta chapter</p></body></html>",
            ),
        ]);
        let t = extract_text("epub", &bytes).unwrap();
        assert!(t.find("beta").unwrap() < t.find("alpha").unwrap(), "{t}");
        // Corrupt XML errors instead of partial success.
        let bytes = zip_fixture(&[("word/document.xml", "<w:document><w:p><w:t>broken")]);
        assert!(extract_text("docx", &bytes).is_err());
    }

    #[test]
    fn native_xml_tokenizer_entities_cdata_attrs_and_rejections() {
        use super::xml::events::Event;
        // Entities + numeric refs + CDATA + quoted '>' in attribute.
        let src = r#"<?xml version="1.0"?><w:p w:val="a>b"><w:t>fish &amp; &#x627;</w:t><![CDATA[<raw>]]></w:p>"#;
        let mut r = super::xml::Reader::from_str(src);
        let mut buf = Vec::new();
        let mut texts = Vec::new();
        loop {
            match r.read_event_into(&mut buf).unwrap() {
                Event::Text(t) => texts.push(t.unescape().unwrap()),
                Event::Eof => break,
                _ => {}
            }
        }
        assert!(
            texts.iter().any(|t| t.contains("fish & \u{627}")),
            "{texts:?}"
        );
        assert!(texts.iter().any(|t| t == "<raw>"), "{texts:?}");
        // Custom entity / ENTITY decl / mismatched end all fail closed.
        for bad in [
            "<a>&xxe;</a>",
            "<!DOCTYPE a [<!ENTITY x \"y\">]><a>z</a>",
            "<a></b>",
            "<a><b></a></b>",
        ] {
            let mut r = super::xml::Reader::from_str(bad);
            let mut buf = Vec::new();
            let mut err = false;
            for _ in 0..16 {
                match r.read_event_into(&mut buf) {
                    Ok(Event::Text(t)) => {
                        if t.unescape().is_err() {
                            err = true;
                            break;
                        }
                    }
                    Ok(Event::Eof) => break,
                    Ok(_) => {}
                    Err(_) => {
                        err = true;
                        break;
                    }
                }
            }
            assert!(err, "must reject: {bad}");
        }
    }
}
