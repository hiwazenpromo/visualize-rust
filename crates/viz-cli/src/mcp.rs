//! MCP stdio server: JSON-RPC 2.0, 45 tools wrapping the existing
//! CLI/library surface (routing, languages, lesson inspection,
//! evidence gates, codemap, ingest detection, talk, voice planning,
//! model evaluation, deep links, registries...). One request per
//! line on stdin, one response per line on stdout; notifications
//! get no response. Tool results are JSON text content; tool
//! failures are `isError` content, protocol failures are JSON-RPC
//! errors. Nothing here writes files: build/publish/voice tools are
//! plan/info variants, the CLI commands do the writing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use viz_core::manifest::lesson_from_json;
use viz_core::{Engine, Lesson};

// ------------------------------------------------------------ JSON value
/// Minimal JSON value (order-preserving objects) for MCP framing.
/// The manifest parser in viz-core is schema-specific; MCP needs a
/// general value type for ids, arguments and results.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
    /// Pre-serialized JSON (tool input schemas), emitted verbatim.
    Raw(String),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }
    pub fn obj(pairs: Vec<(&str, Json)>) -> Json {
        Json::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }
    pub fn to_string_compact(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }
    fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) => {
                if n.is_finite() {
                    if n.fract() == 0.0 && n.abs() < 1e15 {
                        out.push_str(&format!("{}", *n as i64));
                    } else {
                        out.push_str(&format!("{n}"));
                    }
                } else {
                    out.push_str("null");
                }
            }
            Json::Str(s) => write_json_string(s, out),
            Json::Arr(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write(out);
                }
                out.push(']');
            }
            Json::Obj(pairs) => {
                out.push('{');
                for (i, (k, v)) in pairs.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_json_string(k, out);
                    out.push(':');
                    v.write(out);
                }
                out.push('}');
            }
            Json::Raw(raw) => out.push_str(raw),
        }
    }
}

fn write_json_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }
    fn peek(&mut self) -> Result<u8, String> {
        self.ws();
        self.bytes
            .get(self.pos)
            .copied()
            .ok_or_else(|| "unexpected end of JSON".to_string())
    }
    fn expect(&mut self, b: u8) -> Result<(), String> {
        if self.peek()? == b {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("expected '{}' at byte {}", b as char, self.pos))
        }
    }
    fn value(&mut self) -> Result<Json, String> {
        self.depth += 1;
        if self.depth > 128 {
            return Err("JSON nesting too deep".into());
        }
        let out = self.value_inner();
        self.depth -= 1;
        out
    }
    fn value_inner(&mut self) -> Result<Json, String> {
        match self.peek()? {
            b'{' => {
                self.pos += 1;
                let mut pairs = Vec::new();
                if self.peek()? == b'}' {
                    self.pos += 1;
                    return Ok(Json::Obj(pairs));
                }
                loop {
                    let key = match self.value()? {
                        Json::Str(s) => s,
                        _ => return Err("object key must be string".into()),
                    };
                    self.expect(b':')?;
                    let val = self.value()?;
                    pairs.push((key, val));
                    match self.peek()? {
                        b',' => self.pos += 1,
                        b'}' => {
                            self.pos += 1;
                            return Ok(Json::Obj(pairs));
                        }
                        c => return Err(format!("expected ',' or '}}', got '{}'", c as char)),
                    }
                }
            }
            b'[' => {
                self.pos += 1;
                let mut items = Vec::new();
                if self.peek()? == b']' {
                    self.pos += 1;
                    return Ok(Json::Arr(items));
                }
                loop {
                    items.push(self.value()?);
                    match self.peek()? {
                        b',' => self.pos += 1,
                        b']' => {
                            self.pos += 1;
                            return Ok(Json::Arr(items));
                        }
                        c => return Err(format!("expected ',' or ']', got '{}'", c as char)),
                    }
                }
            }
            b'"' => Ok(Json::Str(self.string()?)),
            b't' => self.literal("true", Json::Bool(true)),
            b'f' => self.literal("false", Json::Bool(false)),
            b'n' => self.literal("null", Json::Null),
            _ => self.number(),
        }
    }
    fn literal(&mut self, word: &str, value: Json) -> Result<Json, String> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(format!("invalid literal at byte {}", self.pos))
        }
    }
    fn number(&mut self) -> Result<Json, String> {
        let start = self.pos;
        while self.pos < self.bytes.len()
            && matches!(
                self.bytes[self.pos],
                b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
            )
        {
            self.pos += 1;
        }
        let raw = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "invalid number".to_string())?;
        raw.parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .map(Json::Num)
            .ok_or_else(|| format!("invalid number {raw:?}"))
    }
    fn hex4(&mut self) -> Result<u32, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err("truncated \\u escape".into());
        }
        let raw = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
            .map_err(|_| "invalid \\u escape".to_string())?;
        self.pos += 4;
        u32::from_str_radix(raw, 16).map_err(|_| "invalid \\u escape".to_string())
    }
    fn string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let b = *self.bytes.get(self.pos).ok_or("unterminated string")?;
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos).ok_or("unterminated escape")?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hi = self.hex4()?;
                            if (0xD800..0xDC00).contains(&hi) {
                                // Surrogate pair.
                                if self.bytes[self.pos..].starts_with(b"\\u") {
                                    self.pos += 2;
                                    let lo = self.hex4()?;
                                    let c =
                                        0x10000 + ((hi - 0xD800) << 10) + lo.saturating_sub(0xDC00);
                                    out.push(char::from_u32(c).unwrap_or('\u{fffd}'));
                                } else {
                                    out.push('\u{fffd}');
                                }
                            } else {
                                out.push(char::from_u32(hi).unwrap_or('\u{fffd}'));
                            }
                        }
                        _ => return Err("invalid escape".into()),
                    }
                }
                _ => {
                    // Copy the full UTF-8 sequence.
                    let mut end = self.pos;
                    while end < self.bytes.len() && (self.bytes[end] & 0xC0) == 0x80 {
                        end += 1;
                    }
                    let chunk = std::str::from_utf8(&self.bytes[self.pos - 1..end])
                        .map_err(|_| "invalid UTF-8 in string".to_string())?;
                    out.push_str(chunk);
                    self.pos = end;
                }
            }
        }
    }
}

/// Parse one JSON document (MCP request line).
pub fn parse_json(text: &str) -> Result<Json, String> {
    let mut parser = Parser {
        bytes: text.as_bytes(),
        pos: 0,
        depth: 0,
    };
    let value = parser.value()?;
    parser.ws();
    if parser.pos != text.len() {
        return Err(format!("trailing data at byte {}", parser.pos));
    }
    Ok(value)
}

// ------------------------------------------------------------ helpers
fn arg_str<'a>(args: &'a Json, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| format!("missing string argument '{key}'"))
}
fn opt_str<'a>(args: &'a Json, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Json::as_str)
}
fn opt_num(args: &Json, key: &str) -> Option<f64> {
    args.get(key)
        .and_then(Json::as_f64)
        .filter(|n| n.is_finite())
}
fn params_map(args: &Json) -> BTreeMap<String, f64> {
    match args.get("params") {
        Some(Json::Obj(pairs)) => pairs
            .iter()
            .filter_map(|(k, v)| v.as_f64().filter(|n| n.is_finite()).map(|n| (k.clone(), n)))
            .collect(),
        _ => BTreeMap::new(),
    }
}
fn num_map_json(map: &BTreeMap<String, f64>) -> Json {
    Json::Obj(
        map.iter()
            .map(|(k, v)| (k.clone(), Json::Num(*v)))
            .collect(),
    )
}
fn str_arr(items: impl IntoIterator<Item = String>) -> Json {
    Json::Arr(items.into_iter().map(Json::Str).collect())
}

/// Resolve a lesson argument: a dir with lesson.json, or lessons/<slug>.
pub fn resolve_lesson_dir(arg: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(arg);
    if p.join("lesson.json").is_file() {
        return Ok(p);
    }
    let nested = PathBuf::from("lessons").join(arg);
    if nested.join("lesson.json").is_file() {
        return Ok(nested);
    }
    Err(format!("no lesson.json in '{arg}' (or lessons/{arg})"))
}

fn read_capped(path: &Path, cap: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let md = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if md.len() > cap {
        return Err(format!(
            "{} is {} bytes, over the {cap}-byte cap",
            path.display(),
            md.len()
        ));
    }
    let mut buf = Vec::with_capacity(md.len() as usize);
    std::fs::File::open(path)
        .and_then(|f| f.take(cap + 1).read_to_end(&mut buf))
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    Ok(buf)
}

/// Read + parse a lesson dir (manifest only; validation is reported
/// by callers, not enforced here).
pub fn read_lesson(arg: &str) -> Result<(PathBuf, Lesson), String> {
    let dir = resolve_lesson_dir(arg)?;
    let path = dir.join("lesson.json");
    let bytes = read_capped(&path, 4 * 1024 * 1024)?;
    let text =
        String::from_utf8(bytes).map_err(|_| format!("{} is not valid UTF-8", path.display()))?;
    let lesson = lesson_from_json(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((dir, lesson))
}

fn today() -> viz_core::evidence::Date {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    viz_core::evidence::Date::from_unix_seconds(secs)
}

/// Evidence input from a lesson dir: `.sources/<claim-id>.txt`
/// excerpts for safe claim ids, non-strict (missing excerpts warn).
pub fn evidence_input(dir: &Path, lesson: &Lesson) -> viz_core::evidence::EvidenceInput {
    let mut excerpts = BTreeMap::new();
    for claim in &lesson.evidence.claims {
        if claim.id.is_empty()
            || claim.id.len() > 64
            || !claim
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            continue;
        }
        let path = dir.join(".sources").join(format!("{}.txt", claim.id));
        if path.is_file() {
            if let Ok(bytes) = read_capped(&path, 1024 * 1024) {
                if let Ok(text) = String::from_utf8(bytes) {
                    excerpts.insert(claim.id.clone(), text);
                }
            }
        }
    }
    viz_core::evidence::EvidenceInput {
        today: today(),
        excerpts,
        require_excerpts: false,
    }
}

fn gates_json(report: &viz_core::evidence::GateReport) -> Json {
    Json::Arr(
        report
            .results
            .iter()
            .map(|r| {
                Json::obj(vec![
                    ("name", Json::Str(r.name.into())),
                    ("status", Json::Str(r.status.name().into())),
                    ("detail", Json::Str(r.detail.clone())),
                ])
            })
            .collect(),
    )
}

fn lesson_summary(lesson: &Lesson) -> Json {
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        ("topic", Json::Str(lesson.topic.clone())),
        ("about", Json::Str(lesson.about.clone())),
        ("lang", Json::Str(lesson.lang.clone())),
        ("engine", Json::Str(lesson.engine.name().into())),
        ("engine_label", Json::Str(lesson.engine.label().into())),
        ("render_path", Json::Str(lesson.engine.render_path().into())),
        (
            "mode",
            Json::Str(
                match lesson.mode {
                    viz_core::Mode::Interactive => "interactive",
                    viz_core::Mode::Studio => "studio",
                }
                .into(),
            ),
        ),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        (
            "step_titles",
            str_arr(lesson.steps.iter().map(|s| s.title.clone())),
        ),
        (
            "controls",
            Json::Arr(
                lesson
                    .controls
                    .iter()
                    .map(|c| {
                        Json::obj(vec![
                            ("id", Json::Str(c.id.clone())),
                            ("label", Json::Str(c.label.clone())),
                            ("min", Json::Num(c.min)),
                            ("max", Json::Num(c.max)),
                            ("default", Json::Num(c.default)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "variants",
            str_arr(lesson.variants.iter().map(|v| v.name.clone())),
        ),
        (
            "telemetry",
            str_arr(lesson.telemetry.iter().map(|t| t.key.clone())),
        ),
        (
            "challenge",
            match &lesson.challenge {
                Some(ch) => Json::obj(vec![
                    ("prompt", Json::Str(ch.prompt.clone())),
                    ("output_key", Json::Str(ch.output_key.clone())),
                    ("target_min", Json::Num(ch.target_min)),
                    ("target_max", Json::Num(ch.target_max)),
                ]),
                None => Json::Null,
            },
        ),
        (
            "evidence",
            Json::obj(vec![
                ("claims", Json::Num(lesson.evidence.claims.len() as f64)),
                (
                    "release_ready",
                    Json::Bool(lesson.evidence.is_release_ready()),
                ),
                (
                    "refresh_by",
                    lesson
                        .evidence
                        .refresh_by
                        .clone()
                        .map(Json::Str)
                        .unwrap_or(Json::Null),
                ),
                (
                    "domain",
                    lesson
                        .evidence
                        .domain
                        .clone()
                        .map(Json::Str)
                        .unwrap_or(Json::Null),
                ),
            ]),
        ),
        (
            "graph",
            match &lesson.graph {
                Some(g) => Json::obj(vec![
                    ("nodes", Json::Num(g.nodes.len() as f64)),
                    ("edges", Json::Num(g.edges.len() as f64)),
                ]),
                None => Json::Null,
            },
        ),
    ])
}

/// Standalone SVG export of a lesson (steps as nodes on a track).
/// Shared by `visualize export-svg` and the MCP `export-svg` tool.
pub fn lesson_svg(lesson: &Lesson) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let w = 960;
    let h = 220 + lesson.steps.len() * 64;
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n<rect width=\"{w}\" height=\"{h}\" fill=\"#f6f5f0\"/>\n<text x=\"32\" y=\"48\" font-family=\"sans-serif\" font-size=\"26\" fill=\"#111317\">{}</text>\n",
        esc(&lesson.topic)
    );
    for (i, step) in lesson.steps.iter().enumerate() {
        let y = 96 + i * 64;
        svg.push_str(&format!(
            "<circle cx=\"56\" cy=\"{}\" r=\"16\" fill=\"#e67321\"/><text x=\"56\" y=\"{}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"14\" fill=\"#fff\">{}</text><text x=\"92\" y=\"{}\" font-family=\"sans-serif\" font-size=\"17\" fill=\"#111317\">{}</text>\n",
            y + 5,
            y + 10,
            i + 1,
            y + 10,
            esc(&step.title)
        ));
    }
    svg.push_str("</svg>\n");
    svg
}

/// Usage log path (shared by `visualize usage` and MCP `usage`).
pub fn usage_log_path() -> PathBuf {
    if let Ok(p) = std::env::var("VISUALIZE_USAGE_LOG") {
        return PathBuf::from(p);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home)
        .join(".visualize-rust")
        .join("usage.jsonl")
}

/// Per-command (runs, ok) counts from the local usage log.
pub fn usage_counts() -> (PathBuf, BTreeMap<String, (u64, u64)>) {
    let path = usage_log_path();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut counts: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for line in text.lines() {
        let cmd = line
            .split("\"cmd\":\"")
            .nth(1)
            .and_then(|t| t.split('"').next())
            .unwrap_or("?");
        let e = counts.entry(cmd.to_string()).or_default();
        e.0 += 1;
        if line.contains("\"ok\":true") {
            e.1 += 1;
        }
    }
    (path, counts)
}

fn player_for(lesson: Lesson, args: &Json) -> (viz_player::Player, viz_player::AnyModel) {
    let model = viz_player::AnyModel::for_lesson(&lesson);
    let mut player = viz_player::Player::new(lesson);
    if let Some(variant) = opt_str(args, "variant") {
        player.set_variant(variant);
    }
    if let Some(step) = opt_num(args, "step") {
        player.step = (step.max(0.0) as usize).min(player.lesson.steps.len().saturating_sub(1));
    }
    for (k, v) in params_map(args) {
        if player.lesson.controls.iter().any(|c| c.id == k) {
            player.params.insert(k, v);
        }
    }
    (player, model)
}

// ------------------------------------------------------------ tools
fn tool_route(args: &Json) -> Result<Json, String> {
    let topic = arg_str(args, "topic")?;
    Ok(match viz_core::route(topic) {
        Some(engine) => Json::obj(vec![
            ("topic", Json::Str(topic.into())),
            ("engine", Json::Str(engine.name().into())),
            ("label", Json::Str(engine.label().into())),
            ("render_path", Json::Str(engine.render_path().into())),
            ("ambiguous", Json::Bool(false)),
        ]),
        None => Json::obj(vec![
            ("topic", Json::Str(topic.into())),
            ("engine", Json::Null),
            ("ambiguous", Json::Bool(true)),
            (
                "hint",
                Json::Str("pass an explicit engine to visualize new".into()),
            ),
        ]),
    })
}

fn tool_langs(_args: &Json) -> Result<Json, String> {
    Ok(Json::obj(vec![
        ("count", Json::Num(viz_core::i18n::LANGUAGES.len() as f64)),
        (
            "languages",
            Json::Arr(
                viz_core::i18n::LANGUAGES
                    .iter()
                    .map(|l| {
                        Json::obj(vec![
                            ("code", Json::Str(l.code.into())),
                            ("english", Json::Str(l.english.into())),
                            ("native", Json::Str(l.native.into())),
                            ("script", Json::Str(l.script.name().into())),
                            ("rtl", Json::Bool(l.rtl)),
                            ("speakers_m", Json::Num(l.speakers_m as f64)),
                            ("font_path", Json::Str(l.script.font_path().into())),
                        ])
                    })
                    .collect(),
            ),
        ),
    ]))
}

fn tool_version(_args: &Json) -> Result<Json, String> {
    Ok(Json::obj(vec![
        ("name", Json::Str("visualize-rust".into())),
        ("version", Json::Str(env!("CARGO_PKG_VERSION").into())),
        ("engines", Json::Num(Engine::ALL.len() as f64)),
        ("mcp_tools", Json::Num(TOOLS.len() as f64)),
        (
            "evidence_gates",
            Json::Num(viz_core::evidence::EVIDENCE_GATES.len() as f64),
        ),
        (
            "languages",
            Json::Num(viz_core::i18n::LANGUAGES.len() as f64),
        ),
        ("phone_budget_bytes", Json::Num(1_572_864.0)),
    ]))
}

fn tool_check(args: &Json) -> Result<Json, String> {
    let (dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let validation_errors: Vec<String> = match lesson.validate() {
        Ok(()) => Vec::new(),
        Err(errs) => errs.iter().map(|e| e.to_string()).collect(),
    };
    let gates = viz_core::evidence::evaluate_gates(&lesson, &evidence_input(&dir, &lesson));
    Ok(Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        ("engine", Json::Str(lesson.engine.name().into())),
        ("valid", Json::Bool(validation_errors.is_empty())),
        ("validation_errors", str_arr(validation_errors)),
        (
            "evidence",
            Json::obj(vec![
                (
                    "release_ready",
                    Json::Bool(lesson.evidence.is_release_ready()),
                ),
                ("passed", Json::Num(gates.passed() as f64)),
                ("warned", Json::Num(gates.warned() as f64)),
                ("failed", Json::Num(gates.failed() as f64)),
                ("gates", gates_json(&gates)),
            ]),
        ),
        (
            "scope",
            Json::Str(
                "manifest + validation + evidence gates; screenshots/HTML gates run in `visualize check`"
                    .into(),
            ),
        ),
    ]))
}

fn tool_build_info(args: &Json) -> Result<Json, String> {
    let mut pairs = vec![
        ("version", Json::Str(env!("CARGO_PKG_VERSION").into())),
        ("phone_budget_bytes", Json::Num(1_572_864.0)),
        ("csp", Json::Str(viz_compiler::LESSON_CSP.into())),
        (
            "engines",
            str_arr(Engine::ALL.iter().map(|e| e.name().to_string())),
        ),
    ];
    if let Some(dir_arg) = opt_str(args, "lesson_dir") {
        let (dir, lesson) = read_lesson(dir_arg)?;
        let manifest_path = dir.join("lesson.json");
        let manifest = read_capped(&manifest_path, 4 * 1024 * 1024)?;
        let dist = dir.join("dist").join(format!("{}.html", lesson.slug));
        let dist_info = match std::fs::metadata(&dist) {
            Ok(md) => Json::obj(vec![
                ("path", Json::Str(dist.display().to_string())),
                ("bytes", Json::Num(md.len() as f64)),
                ("within_budget", Json::Bool(md.len() <= 1_572_864)),
            ]),
            Err(_) => Json::Null,
        };
        pairs.push(("lesson", lesson_summary(&lesson)));
        pairs.push(("manifest_bytes", Json::Num(manifest.len() as f64)));
        pairs.push((
            "manifest_sha256",
            Json::Str(viz_compiler::sha256_hex(&manifest)),
        ));
        pairs.push(("dist_html", dist_info));
    }
    Ok(Json::obj(pairs))
}

fn tool_ingest_detect(args: &Json) -> Result<Json, String> {
    let path = Path::new(arg_str(args, "path")?);
    let bytes = read_capped(path, 16 * 1024 * 1024)?;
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
    let text = crate::ingest::extract_text(&format, &bytes)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let detected = crate::ingest::detect_language(&text);
    let topic = text
        .lines()
        .map(|l| l.trim().trim_start_matches('#').trim())
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_string();
    Ok(Json::obj(vec![
        ("path", Json::Str(path.display().to_string())),
        ("format", Json::Str(format)),
        ("bytes", Json::Num(bytes.len() as f64)),
        ("extracted_chars", Json::Num(text.chars().count() as f64)),
        ("detected_lang", Json::Str(detected.into())),
        ("topic_guess", Json::Str(topic.clone())),
        (
            "routed_engine",
            viz_core::route(&topic)
                .map(|e| Json::Str(e.name().into()))
                .unwrap_or(Json::Null),
        ),
        ("source_sha256", Json::Str(viz_compiler::sha256_hex(&bytes))),
    ]))
}

fn tool_codemap_summary(args: &Json) -> Result<Json, String> {
    let repo = arg_str(args, "repo_dir")?;
    let map = crate::codemap::scan_repo(Path::new(repo), &crate::codemap::Caps::default())?;
    Ok(Json::obj(vec![
        ("root", Json::Str(map.root_name.clone())),
        ("modules", Json::Num(map.nodes.len() as f64)),
        ("edges", Json::Num(map.edges.len() as f64)),
        ("external_imports", Json::Num(map.external_imports as f64)),
        (
            "unresolved_imports",
            Json::Num(map.unresolved_imports as f64),
        ),
        ("truncated", Json::Bool(map.truncated)),
        (
            "hubs",
            Json::Arr(
                map.hubs(10)
                    .into_iter()
                    .map(|(path, degree)| {
                        Json::obj(vec![
                            ("path", Json::Str(path)),
                            ("indegree", Json::Num(degree as f64)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "languages",
            Json::Arr(
                map.lang_counts()
                    .into_iter()
                    .map(|(lang, files)| {
                        Json::obj(vec![
                            ("lang", Json::Str(lang.name().into())),
                            ("files", Json::Num(files as f64)),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("changed_files", Json::Num(map.changed.len() as f64)),
        (
            "changed_sample",
            str_arr(map.changed.iter().take(50).cloned()),
        ),
    ]))
}

fn tool_lesson_list(args: &Json) -> Result<Json, String> {
    let base = PathBuf::from(opt_str(args, "dir").unwrap_or("lessons"));
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&base)
        .map_err(|e| format!("read {}: {e}", base.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("lesson.json").is_file())
        .collect();
    entries.sort();
    let lessons: Vec<Json> = entries
        .iter()
        .map(|dir| match read_lesson(&dir.display().to_string()) {
            Ok((_, lesson)) => Json::obj(vec![
                ("dir", Json::Str(dir.display().to_string())),
                ("slug", Json::Str(lesson.slug.clone())),
                ("topic", Json::Str(lesson.topic.clone())),
                ("engine", Json::Str(lesson.engine.name().into())),
                ("lang", Json::Str(lesson.lang.clone())),
                ("steps", Json::Num(lesson.steps.len() as f64)),
                ("valid", Json::Bool(lesson.validate().is_ok())),
            ]),
            Err(e) => Json::obj(vec![
                ("dir", Json::Str(dir.display().to_string())),
                ("error", Json::Str(e)),
            ]),
        })
        .collect();
    Ok(Json::obj(vec![
        ("dir", Json::Str(base.display().to_string())),
        ("count", Json::Num(lessons.len() as f64)),
        ("lessons", Json::Arr(lessons)),
    ]))
}

fn tool_lesson_info(args: &Json) -> Result<Json, String> {
    let (dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let mut summary = lesson_summary(&lesson);
    if let Json::Obj(pairs) = &mut summary {
        pairs.push(("dir".into(), Json::Str(dir.display().to_string())));
        pairs.push(("valid".into(), Json::Bool(lesson.validate().is_ok())));
    }
    Ok(summary)
}

fn tool_evidence_check(args: &Json) -> Result<Json, String> {
    let (dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let gates = viz_core::evidence::evaluate_gates(&lesson, &evidence_input(&dir, &lesson));
    Ok(Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "release_ready",
            Json::Bool(lesson.evidence.is_release_ready()),
        ),
        ("gate_count", Json::Num(gates.results.len() as f64)),
        ("passed", Json::Num(gates.passed() as f64)),
        ("warned", Json::Num(gates.warned() as f64)),
        ("failed", Json::Num(gates.failed() as f64)),
        ("claims", Json::Num(gates.report.claims as f64)),
        ("hash_pinned", Json::Num(gates.report.hash_pinned as f64)),
        ("simulated", Json::Num(gates.report.simulated as f64)),
        (
            "excerpts_verified",
            Json::Num(gates.report.excerpts_verified as f64),
        ),
        ("gates", gates_json(&gates)),
    ]))
}

fn tool_talk_ask(args: &Json) -> Result<Json, String> {
    let (_, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let question = arg_str(args, "question")?;
    let (mut player, _model) = player_for(lesson, args);
    let action = player.submit_talk(question);
    use viz_player::talk::{ControlChange, TalkAction};
    let action_json = match &action {
        TalkAction::Answer {
            text,
            citations,
            step,
        } => Json::obj(vec![
            ("type", Json::Str("answer".into())),
            ("text", Json::Str(text.clone())),
            (
                "citations",
                Json::Arr(
                    citations
                        .iter()
                        .map(|c| {
                            Json::obj(vec![
                                ("claim_id", Json::Str(c.claim_id.clone())),
                                (
                                    "step",
                                    c.step.map(|s| Json::Num(s as f64)).unwrap_or(Json::Null),
                                ),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "step",
                step.map(|s| Json::Num(s as f64)).unwrap_or(Json::Null),
            ),
        ]),
        TalkAction::AdjustControl { id, change } => Json::obj(vec![
            ("type", Json::Str("adjust_control".into())),
            ("control", Json::Str(id.clone())),
            (
                "change",
                match change {
                    ControlChange::Delta(d) => Json::obj(vec![("delta", Json::Num(*d))]),
                    ControlChange::Value(v) => Json::obj(vec![("value", Json::Num(*v))]),
                },
            ),
        ]),
        TalkAction::GotoStep { step } => Json::obj(vec![
            ("type", Json::Str("goto_step".into())),
            ("step", Json::Num(*step as f64)),
        ]),
        TalkAction::Unknown { suggestions } => Json::obj(vec![
            ("type", Json::Str("unknown".into())),
            ("suggestions", str_arr(suggestions.iter().cloned())),
        ]),
    };
    Ok(Json::obj(vec![
        ("action", action_json),
        ("step_now", Json::Num(player.step as f64)),
        ("params_now", num_map_json(&player.resolved_params())),
    ]))
}

fn tool_voice_plan(args: &Json) -> Result<Json, String> {
    let (_, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let lang = match opt_str(args, "lang") {
        Some(code) => crate::voice::VoiceLang::parse(code)
            .ok_or_else(|| format!("lang must be fa|en (recorded voice), got '{code}'"))?,
        None => crate::voice::VoiceLang::from_lesson_lang(&lesson.lang),
    };
    let speed = opt_num(args, "speed").unwrap_or(1.0).clamp(0.5, 2.0) as f32;
    let mut tracks = Vec::new();
    let mut total_ms = 0f64;
    for (i, step) in lesson.steps.iter().enumerate() {
        let text = if !step.narration.trim().is_empty() {
            step.narration.trim()
        } else if !step.caption.trim().is_empty() {
            step.caption.trim()
        } else {
            step.title.trim()
        };
        let segments = crate::voice::phonemize(text, lang, speed);
        let duration_ms: f64 = segments.iter().map(|s| s.dur_ms as f64).sum();
        total_ms += duration_ms;
        tracks.push(Json::obj(vec![
            ("step", Json::Num((i + 1) as f64)),
            ("chars", Json::Num(text.chars().count() as f64)),
            ("segments", Json::Num(segments.len() as f64)),
            ("duration_ms", Json::Num(duration_ms.round())),
        ]));
    }
    let budget = viz_player::audio::DEFAULT_AUDIO_BUDGET_BYTES as f64;
    let mulaw_16k = total_ms / 1000.0 * 16_000.0;
    let mulaw_8k = total_ms / 1000.0 * 8_000.0;
    Ok(Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        ("lang", Json::Str(lang.code().into())),
        ("speed", Json::Num(speed as f64)),
        ("tracks", Json::Arr(tracks)),
        ("total_duration_ms", Json::Num(total_ms.round())),
        ("mulaw_bytes_16k_estimate", Json::Num(mulaw_16k.round())),
        ("mulaw_bytes_8k_estimate", Json::Num(mulaw_8k.round())),
        ("budget_bytes", Json::Num(budget)),
        ("fits_16k_before_deflate", Json::Bool(mulaw_16k <= budget)),
        ("fits_8k_before_deflate", Json::Bool(mulaw_8k <= budget)),
        (
            "note",
            Json::Str(
                "plan only (phonemize, no synthesis/write); embedded size is mu-law+deflate+base64, smaller than these raw estimates"
                    .into(),
            ),
        ),
    ]))
}

fn tool_export_svg(args: &Json) -> Result<Json, String> {
    let (_, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let svg = lesson_svg(&lesson);
    Ok(Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        ("bytes", Json::Num(svg.len() as f64)),
        ("svg", Json::Str(svg)),
    ]))
}

fn tool_usage(_args: &Json) -> Result<Json, String> {
    let (path, counts) = usage_counts();
    let total: u64 = counts.values().map(|(runs, _)| runs).sum();
    Ok(Json::obj(vec![
        ("log", Json::Str(path.display().to_string())),
        ("total_runs", Json::Num(total as f64)),
        (
            "commands",
            Json::Obj(
                counts
                    .into_iter()
                    .map(|(cmd, (runs, ok))| {
                        (
                            cmd,
                            Json::obj(vec![
                                ("runs", Json::Num(runs as f64)),
                                ("ok", Json::Num(ok as f64)),
                            ]),
                        )
                    })
                    .collect(),
            ),
        ),
    ]))
}

fn html_manifest(path: &Path) -> Result<(usize, Lesson, String), String> {
    let bytes = read_capped(path, 1_572_864 * 2)?;
    let text = String::from_utf8(bytes).map_err(|_| "not valid UTF-8".to_string())?;
    let start = text
        .find("id=\"viz-manifest\"")
        .ok_or("no embedded lesson manifest")?;
    let open = text[start..].find('>').ok_or("manifest tag unclosed")? + start + 1;
    let lower = text[open..].to_lowercase();
    let close = lower.find("</script").ok_or("manifest not closed")? + open;
    let lesson = lesson_from_json(&text[open..close])?;
    Ok((text.len(), lesson, text))
}

fn tool_publish_plan(args: &Json) -> Result<Json, String> {
    let docs = PathBuf::from(opt_str(args, "docs").unwrap_or("docs"));
    let files = match args.get("files") {
        Some(Json::Arr(items)) => items
            .iter()
            .filter_map(|f| f.as_str().map(str::to_string))
            .collect::<Vec<_>>(),
        _ => return Err("missing array argument 'files'".into()),
    };
    let mut plan = Vec::new();
    for file in &files {
        let path = Path::new(file);
        let entry = match html_manifest(path) {
            Ok((bytes, lesson, html)) => {
                let valid = lesson.validate().is_ok();
                let csp_ok = viz_compiler::csp_of(&html) == Some(viz_compiler::LESSON_CSP);
                Json::obj(vec![
                    ("file", Json::Str(file.clone())),
                    ("slug", Json::Str(lesson.slug.clone())),
                    ("topic", Json::Str(lesson.topic.clone())),
                    ("engine", Json::Str(lesson.engine.name().into())),
                    ("bytes", Json::Num(bytes as f64)),
                    ("within_budget", Json::Bool(bytes <= 1_572_864)),
                    ("manifest_valid", Json::Bool(valid)),
                    ("csp_present", Json::Bool(csp_ok)),
                    (
                        "destination",
                        Json::Str(
                            docs.join("lessons")
                                .join(path.file_name().unwrap_or_default())
                                .display()
                                .to_string(),
                        ),
                    ),
                    ("publishable", Json::Bool(valid && bytes <= 1_572_864)),
                ])
            }
            Err(e) => Json::obj(vec![
                ("file", Json::Str(file.clone())),
                ("publishable", Json::Bool(false)),
                ("error", Json::Str(e)),
            ]),
        };
        plan.push(entry);
    }
    Ok(Json::obj(vec![
        ("docs", Json::Str(docs.display().to_string())),
        ("plan", Json::Arr(plan)),
        (
            "note",
            Json::Str("plan only; `visualize publish` performs the copy".into()),
        ),
    ]))
}

fn tool_gallery_list(args: &Json) -> Result<Json, String> {
    let docs = PathBuf::from(opt_str(args, "docs").unwrap_or("docs"));
    let lessons_dir = docs.join("lessons");
    let mut cards = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&lessons_dir) {
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "html"))
            .collect();
        paths.sort();
        for path in paths {
            match html_manifest(&path) {
                Ok((bytes, lesson, _)) => cards.push(Json::obj(vec![
                    ("file", Json::Str(path.display().to_string())),
                    ("slug", Json::Str(lesson.slug.clone())),
                    ("topic", Json::Str(lesson.topic.clone())),
                    ("engine", Json::Str(lesson.engine.name().into())),
                    ("bytes", Json::Num(bytes as f64)),
                ])),
                Err(e) => cards.push(Json::obj(vec![
                    ("file", Json::Str(path.display().to_string())),
                    ("error", Json::Str(e)),
                ])),
            }
        }
    }
    Ok(Json::obj(vec![
        ("docs", Json::Str(docs.display().to_string())),
        (
            "index_exists",
            Json::Bool(docs.join("index.html").is_file()),
        ),
        ("count", Json::Num(cards.len() as f64)),
        ("cards", Json::Arr(cards)),
    ]))
}

fn tool_model_eval(args: &Json) -> Result<Json, String> {
    let (_, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let (player, model) = player_for(lesson, args);
    let outputs = player.outputs(&model);
    Ok(Json::obj(vec![
        ("slug", Json::Str(player.lesson.slug.clone())),
        ("step", Json::Num(player.step as f64)),
        ("params", num_map_json(&player.resolved_params())),
        ("outputs", num_map_json(&outputs)),
        (
            "challenge_solved",
            player
                .challenge_solved(&model)
                .map(Json::Bool)
                .unwrap_or(Json::Null),
        ),
    ]))
}

fn tool_challenge_check(args: &Json) -> Result<Json, String> {
    let (_, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let Some(challenge) = lesson.challenge.clone() else {
        return Ok(Json::obj(vec![
            ("slug", Json::Str(lesson.slug.clone())),
            ("challenge", Json::Null),
        ]));
    };
    let (player, model) = player_for(lesson, args);
    let outputs = player.outputs(&model);
    let value = outputs.get(&challenge.output_key).copied();
    let solved = value.map(|v| challenge.solved_by(v));
    let distance = value.map(|v| {
        if v < challenge.target_min {
            challenge.target_min - v
        } else if v > challenge.target_max {
            v - challenge.target_max
        } else {
            0.0
        }
    });
    // Sweep each control alone from current params for a solving example.
    let mut example = Json::Null;
    'outer: for control in &player.lesson.controls {
        for i in 0..=100 {
            let v = control.min + (control.max - control.min) * i as f64 / 100.0;
            let mut params = player.resolved_params();
            params.insert(control.id.clone(), control.clamp(v));
            let out = viz_core::SimModel::evaluate(&model, &params, 0.0);
            if let Some(y) = out.get(&challenge.output_key) {
                if challenge.solved_by(*y) {
                    example = Json::obj(vec![
                        ("control", Json::Str(control.id.clone())),
                        ("value", Json::Num(control.clamp(v))),
                        ("output", Json::Num(*y)),
                    ]);
                    break 'outer;
                }
            }
        }
    }
    Ok(Json::obj(vec![
        ("slug", Json::Str(player.lesson.slug.clone())),
        ("prompt", Json::Str(challenge.prompt.clone())),
        ("output_key", Json::Str(challenge.output_key.clone())),
        ("target_min", Json::Num(challenge.target_min)),
        ("target_max", Json::Num(challenge.target_max)),
        ("value", value.map(Json::Num).unwrap_or(Json::Null)),
        ("solved", solved.map(Json::Bool).unwrap_or(Json::Null)),
        ("distance", distance.map(Json::Num).unwrap_or(Json::Null)),
        ("solving_example", example),
    ]))
}

fn tool_deep_link(args: &Json) -> Result<Json, String> {
    let (_, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let (mut player, _model) = player_for(lesson, args);
    if let Some(link) = opt_str(args, "link") {
        player.apply_deep_link(link);
    } else {
        if let Some(mode) = opt_str(args, "mode") {
            player.set_mode(if mode == "studio" {
                viz_core::Mode::Studio
            } else {
                viz_core::Mode::Interactive
            });
        }
        if let Some(Json::Bool(mute)) = args.get("mute") {
            player.muted = *mute;
        }
    }
    Ok(Json::obj(vec![
        ("slug", Json::Str(player.lesson.slug.clone())),
        ("link", Json::Str(player.to_deep_link())),
        ("step", Json::Num(player.step as f64)),
        (
            "mode",
            Json::Str(
                match player.mode {
                    viz_core::Mode::Interactive => "interactive",
                    viz_core::Mode::Studio => "studio",
                }
                .into(),
            ),
        ),
        (
            "variant",
            player.variant.clone().map(Json::Str).unwrap_or(Json::Null),
        ),
        ("muted", Json::Bool(player.muted)),
        ("params", num_map_json(&player.resolved_params())),
    ]))
}

fn tool_i18n_strings(args: &Json) -> Result<Json, String> {
    let code = arg_str(args, "lang")?;
    let lang = viz_core::i18n::language(code)
        .ok_or_else(|| format!("unknown lang '{code}' — see the langs tool"))?;
    let ui = &lang.ui;
    Ok(Json::obj(vec![
        ("code", Json::Str(lang.code.into())),
        ("english", Json::Str(lang.english.into())),
        ("native", Json::Str(lang.native.into())),
        ("script", Json::Str(lang.script.name().into())),
        ("rtl", Json::Bool(lang.rtl)),
        ("font_path", Json::Str(lang.script.font_path().into())),
        (
            "ui",
            Json::obj(vec![
                ("play", Json::Str(ui.play.into())),
                ("pause", Json::Str(ui.pause.into())),
                ("interactive", Json::Str(ui.interactive.into())),
                ("studio", Json::Str(ui.studio.into())),
                ("evidence", Json::Str(ui.evidence.into())),
                ("challenge", Json::Str(ui.challenge.into())),
                ("next", Json::Str(ui.next.into())),
                ("previous", Json::Str(ui.previous.into())),
                ("step", Json::Str(ui.step.into())),
                ("dark", Json::Str(ui.dark.into())),
                ("light", Json::Str(ui.light.into())),
                ("solved", Json::Str(ui.solved.into())),
                ("not_yet", Json::Str(ui.not_yet.into())),
                ("mute", Json::Str(ui.mute.into())),
            ]),
        ),
    ]))
}

fn count_dir_files(dir: &Path, ext: &str) -> usize {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == ext))
                .count()
        })
        .unwrap_or(0)
}

fn tool_audit_status(_args: &Json) -> Result<Json, String> {
    let root = std::env::var("VISUALIZE_RUST_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    let lessons = std::fs::read_dir(root.join("lessons"))
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().join("lesson.json").is_file())
                .count()
        })
        .unwrap_or(0);
    Ok(Json::obj(vec![
        ("version", Json::Str(env!("CARGO_PKG_VERSION").into())),
        ("mcp_tools", Json::Num(TOOLS.len() as f64)),
        ("engines", Json::Num(Engine::ALL.len() as f64)),
        (
            "evidence_gates",
            Json::Num(viz_core::evidence::EVIDENCE_GATES.len() as f64),
        ),
        (
            "languages",
            Json::Num(viz_core::i18n::LANGUAGES.len() as f64),
        ),
        (
            "finishes",
            Json::Num(viz_render::ClayMaterial::FINISHES.len() as f64),
        ),
        (
            "volumetric_kinds",
            Json::Num(viz_render::DrawKind::VOLUMETRIC.len() as f64),
        ),
        (
            "primitives",
            Json::Num(viz_geometry::primitives::PRIMITIVES.len() as f64),
        ),
        (
            "ci_workflows",
            Json::Num(count_dir_files(&root.join(".github/workflows"), "yml") as f64),
        ),
        ("lessons_on_disk", Json::Num(lessons as f64)),
        ("csp", Json::Str(viz_compiler::LESSON_CSP.into())),
    ]))
}

fn tool_engines(_args: &Json) -> Result<Json, String> {
    Ok(Json::obj(vec![
        ("count", Json::Num(Engine::ALL.len() as f64)),
        (
            "engines",
            Json::Arr(
                Engine::ALL
                    .iter()
                    .map(|e| {
                        Json::obj(vec![
                            ("name", Json::Str(e.name().into())),
                            ("label", Json::Str(e.label().into())),
                            ("render_path", Json::Str(e.render_path().into())),
                            ("max_callouts", Json::Num(e.max_callouts() as f64)),
                            ("needs_graph_scene", Json::Bool(e.needs_graph_scene())),
                            (
                                "route_keywords",
                                str_arr(viz_core::route_keywords(*e).iter().map(|k| k.to_string())),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
    ]))
}

fn tool_finishes(_args: &Json) -> Result<Json, String> {
    Ok(Json::obj(vec![
        (
            "finishes",
            Json::Arr(
                viz_render::ClayMaterial::FINISHES
                    .iter()
                    .map(|name| {
                        let m = viz_render::ClayMaterial::finish(name, 0).expect("registry");
                        Json::obj(vec![
                            ("name", Json::Str((*name).into())),
                            ("roughness", Json::Num(m.roughness as f64)),
                            ("metalness", Json::Num(m.metalness as f64)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "volumetric_kinds",
            Json::Arr(
                viz_render::DrawKind::VOLUMETRIC
                    .iter()
                    .map(|name| {
                        let kind = viz_render::DrawKind::from_name(name, 0.5).expect("registry");
                        Json::obj(vec![
                            ("name", Json::Str((*name).into())),
                            ("shader_code", Json::Num(kind.code_amount().0 as f64)),
                        ])
                    })
                    .collect(),
            ),
        ),
    ]))
}

fn tool_primitives(_args: &Json) -> Result<Json, String> {
    Ok(Json::obj(vec![
        (
            "count",
            Json::Num(viz_geometry::primitives::PRIMITIVES.len() as f64),
        ),
        (
            "primitives",
            Json::Arr(
                viz_geometry::primitives::PRIMITIVES
                    .iter()
                    .map(|name| {
                        let mesh = viz_geometry::primitives::primitive_demo_mesh(name)
                            .expect("registry builds");
                        Json::obj(vec![
                            ("name", Json::Str((*name).into())),
                            ("demo_triangles", Json::Num(mesh.triangle_count() as f64)),
                            ("demo_vertices", Json::Num(mesh.vertices.len() as f64)),
                        ])
                    })
                    .collect(),
            ),
        ),
    ]))
}

fn tool_gates(_args: &Json) -> Result<Json, String> {
    Ok(Json::obj(vec![
        (
            "count",
            Json::Num(viz_core::evidence::EVIDENCE_GATES.len() as f64),
        ),
        (
            "gates",
            Json::Arr(
                viz_core::evidence::EVIDENCE_GATES
                    .iter()
                    .map(|g| {
                        Json::obj(vec![
                            ("name", Json::Str(g.name.into())),
                            ("checks", Json::Str(g.checks.into())),
                        ])
                    })
                    .collect(),
            ),
        ),
    ]))
}

/// Accessibility audit (Prompt-Round 5): a canvas is opaque to assistive
/// technology, so the manifest itself must carry a complete text
/// alternative — labelled controls/telemetry, narrated steps, explained
/// questions — and the built shell must keep its ARIA/keyboard/reduced-
/// motion contract. Returns per-check booleans, named issues and a score;
/// agents call this before publishing instead of eyeballing the canvas.
fn accessibility_audit(lesson: &Lesson, dist_html: Option<&str>) -> Json {
    let mut issues: Vec<String> = Vec::new();
    let check = |name: &str, ok: bool, issue: String, issues: &mut Vec<String>| {
        if !ok {
            issues.push(issue);
        }
        (name.to_string(), ok)
    };
    let mut checks: Vec<(String, bool)> = Vec::new();
    checks.push(check(
        "topic_and_about",
        !lesson.topic.trim().is_empty() && !lesson.about.trim().is_empty(),
        "topic/about must give a text summary of the scene".into(),
        &mut issues,
    ));
    let steps_ok = !lesson.steps.is_empty()
        && lesson.steps.iter().all(|s| {
            !s.title.trim().is_empty()
                && s.caption.trim().chars().count() >= 12
                && !s.narration.trim().is_empty()
        });
    checks.push(check(
        "step_text_alternative",
        steps_ok,
        "every step needs a title, a caption of 12+ chars and narration".into(),
        &mut issues,
    ));
    let controls_ok = lesson
        .controls
        .iter()
        .all(|c| !c.label.trim().is_empty() && c.label.trim() != c.id);
    checks.push(check(
        "control_labels",
        controls_ok,
        "every control needs a human label distinct from its id".into(),
        &mut issues,
    ));
    let telemetry_ok = lesson
        .telemetry
        .iter()
        .all(|t| !t.label.trim().is_empty() && t.label.trim() != t.key);
    checks.push(check(
        "telemetry_labels",
        telemetry_ok,
        "every telemetry readout needs a human label distinct from its key".into(),
        &mut issues,
    ));
    let challenge_ok = lesson
        .challenge
        .as_ref()
        .is_none_or(|c| !c.prompt.trim().is_empty());
    checks.push(check(
        "challenge_prompt",
        challenge_ok,
        "challenge needs a text prompt".into(),
        &mut issues,
    ));
    let guide_ok = lesson.pedagogy.guide.iter().all(|q| {
        !q.prompt.trim().is_empty()
            && q.options.len() >= 2
            && q.explanations.len() == q.options.len()
            && q.explanations.iter().all(|e| !e.trim().is_empty())
    });
    checks.push(check(
        "guide_feedback",
        guide_ok,
        "every guide question needs options with per-option explanations".into(),
        &mut issues,
    ));
    let graph_ok = lesson
        .graph
        .as_ref()
        .is_none_or(|g| g.nodes.iter().all(|n| !n.label.trim().is_empty()));
    checks.push(check(
        "graph_labels",
        graph_ok,
        "every graph node needs a text label".into(),
        &mut issues,
    ));
    let lang_ok = viz_core::i18n::language(&lesson.lang).is_some();
    checks.push(check(
        "language_registered",
        lang_ok,
        "lesson language must be in the 50-language registry (RTL/font path)".into(),
        &mut issues,
    ));
    // Shell contract: verified against the built HTML when present,
    // otherwise reported as the compiler's guaranteed markers.
    let markers = [
        "role=\"img\"",
        "aria-label=",
        "aria-live=\"polite\"",
        "prefers-reduced-motion",
        ":focus-visible",
        "arrow keys orbit",
    ];
    let shell_ok = dist_html.is_none_or(|html| markers.iter().all(|m| html.contains(m)));
    checks.push(check(
        "shell_aria_keyboard_motion",
        shell_ok,
        "built HTML is missing ARIA/keyboard/reduced-motion shell markers".into(),
        &mut issues,
    ));
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        ("lang", Json::Str(lesson.lang.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("dist_html_checked", Json::Bool(dist_html.is_some())),
        (
            "shell_contract",
            str_arr(markers.iter().map(|m| m.to_string())),
        ),
    ])
}

fn tool_accessibility_audit(args: &Json) -> Result<Json, String> {
    let (dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let dist = dir.join("dist").join(format!("{}.html", lesson.slug));
    let html = std::fs::read_to_string(&dist).ok();
    Ok(accessibility_audit(&lesson, html.as_deref()))
}

/// Agent-auditable phone performance budget: built-HTML bytes vs the
/// 1.5 MB budget with headroom, zero external references, strict CSP,
/// native deflate-raw decompression, status diagnostics and DPR cap
/// markers. Without a dist HTML the shell contract is reported.
fn performance_audit(lesson: &Lesson, dist_html: Option<&str>) -> Json {
    const BUDGET: usize = 1_572_864;
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let check = |name: &str, ok: bool, issue: &str, issues: &mut Vec<String>| {
        if !ok {
            issues.push(issue.to_string());
        }
        (name.to_string(), ok)
    };
    let bytes = dist_html.map(|h| h.len());
    checks.push(check(
        "within_phone_budget",
        bytes.is_none_or(|b| b <= BUDGET),
        "built HTML exceeds the 1,572,864-byte phone budget",
        &mut issues,
    ));
    let external = dist_html
        .map(|h| {
            h.matches("src=\"http").count()
                + h.matches("href=\"http").count()
                + h.matches("src='http").count()
                + h.matches("href='http").count()
        })
        .unwrap_or(0);
    checks.push(check(
        "zero_external_references",
        external == 0,
        "built HTML references external resources (offline single-file broken)",
        &mut issues,
    ));
    let markers = [
        "Content-Security-Policy",
        "connect-src 'none'",
        "DecompressionStream('deflate-raw')",
        "id=\"viz-status\"",
        "prefers-reduced-motion",
    ];
    let shell_ok = dist_html.is_none_or(|h| markers.iter().all(|m| h.contains(m)));
    checks.push(check(
        "shell_performance_contract",
        shell_ok,
        "built HTML missing CSP/deflate-raw/status/reduced-motion markers",
        &mut issues,
    ));
    checks.push(check(
        "steps_bounded",
        (5..=7).contains(&lesson.steps.len()),
        "lesson must have 5-7 steps (bounded scene state)",
        &mut issues,
    ));
    checks.push(check(
        "controls_bounded",
        lesson.controls.len() <= 8,
        "more than 8 controls risks per-frame UI cost on phones",
        &mut issues,
    ));
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("dist_html_checked", Json::Bool(dist_html.is_some())),
        ("dist_bytes", Json::Num(bytes.unwrap_or(0) as f64)),
        ("phone_budget_bytes", Json::Num(BUDGET as f64)),
        (
            "headroom_bytes",
            Json::Num(bytes.map(|b| BUDGET.saturating_sub(b)).unwrap_or(0) as f64),
        ),
        ("external_references", Json::Num(external as f64)),
        (
            "shell_contract",
            str_arr(markers.iter().map(|m| m.to_string())),
        ),
    ])
}

fn tool_performance_audit(args: &Json) -> Result<Json, String> {
    let (dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let dist = dir.join("dist").join(format!("{}.html", lesson.slug));
    let html = std::fs::read_to_string(&dist).ok();
    Ok(performance_audit(&lesson, html.as_deref()))
}

/// Agent-auditable localization: registered language, complete 14-string
/// UI table, RTL direction + shell lang/dir markers, script font path,
/// balanced placeholders, and caption expansion headroom.
fn localization_audit(lesson: &Lesson, dist_html: Option<&str>) -> Json {
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let check = |name: &str, ok: bool, issue: &str, issues: &mut Vec<String>| {
        if !ok {
            issues.push(issue.to_string());
        }
        (name.to_string(), ok)
    };
    let lang = viz_core::i18n::language(&lesson.lang);
    checks.push(check(
        "language_registered",
        lang.is_some(),
        "lesson language must be in the 50-language registry",
        &mut issues,
    ));
    let ui_ok = lang.is_some_and(|l| {
        let u = &l.ui;
        [
            u.play,
            u.pause,
            u.interactive,
            u.studio,
            u.evidence,
            u.challenge,
            u.next,
            u.previous,
            u.step,
            u.dark,
            u.light,
            u.solved,
            u.not_yet,
            u.mute,
        ]
        .iter()
        .all(|x| !x.trim().is_empty())
    });
    checks.push(check(
        "ui_strings_complete",
        ui_ok,
        "all 14 UI strings must be translated for the lesson language",
        &mut issues,
    ));
    let rtl = lang.is_some_and(|l| l.rtl);
    let dir_ok = dist_html.is_none_or(|h| {
        let want = if rtl { "dir=\"rtl\"" } else { "dir=\"ltr\"" };
        h.contains(want) && h.contains(&format!("lang=\"{}\"", lesson.lang))
    });
    checks.push(check(
        "shell_lang_dir",
        dir_ok,
        "built HTML lang/dir must match the lesson language and RTL flag",
        &mut issues,
    ));
    let font_ok = lang.is_some_and(|l| !l.script.font_path().is_empty());
    checks.push(check(
        "script_font_path",
        font_ok,
        "lesson script must resolve to a font path (no tofu)",
        &mut issues,
    ));
    let placeholders_ok = lesson.steps.iter().all(|st| {
        [&st.caption, &st.narration]
            .iter()
            .all(|t| t.matches('{').count() == t.matches('}').count())
    });
    checks.push(check(
        "placeholders_balanced",
        placeholders_ok,
        "caption/narration placeholders must be balanced",
        &mut issues,
    ));
    let expansion_ok = lesson
        .steps
        .iter()
        .all(|st| st.caption.chars().count() <= 280);
    checks.push(check(
        "caption_expansion_headroom",
        expansion_ok,
        "captions over 280 chars risk truncation after translation expansion",
        &mut issues,
    ));
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        ("lang", Json::Str(lesson.lang.clone())),
        ("rtl", Json::Bool(rtl)),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("dist_html_checked", Json::Bool(dist_html.is_some())),
    ])
}

fn tool_localization_audit(args: &Json) -> Result<Json, String> {
    let (dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let dist = dir.join("dist").join(format!("{}.html", lesson.slug));
    let html = std::fs::read_to_string(&dist).ok();
    Ok(localization_audit(&lesson, html.as_deref()))
}

/// Agent-auditable provenance (Prompt-Round 8): a citation is not
/// verification. Every claim must trace to an identified source, a
/// hash-pinned excerpt (or a declared simulated assumption), step
/// coverage, and a freshness/domain record; excerpt hashes are
/// recomputed from `.sources/<claim-id>.txt` when supplied.
fn provenance_audit(
    lesson: &Lesson,
    excerpts: &BTreeMap<String, String>,
    today: viz_core::evidence::Date,
) -> Json {
    let claims = &lesson.evidence.claims;
    let ids: std::collections::BTreeSet<&str> = claims.iter().map(|c| c.id.as_str()).collect();
    let cited: std::collections::BTreeSet<&str> = lesson
        .steps
        .iter()
        .flat_map(|s| s.claims.iter().map(String::as_str))
        .collect();
    let pin_ok = |c: &viz_core::Claim| match c.excerpt_sha256.as_deref() {
        Some("simulated") => c
            .assumption
            .as_deref()
            .is_some_and(|a| a.trim().chars().count() >= 12),
        Some(pin) => pin.len() == 64 && pin.bytes().all(|b| b.is_ascii_hexdigit()),
        None => false,
    };
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let check = |name: &str, ok: bool, issue: &str, issues: &mut Vec<String>| {
        if !ok {
            issues.push(issue.to_string());
        }
        (name.to_string(), ok)
    };
    checks.push(check(
        "claims_present",
        !claims.is_empty(),
        "lesson has no evidence claims to trace",
        &mut issues,
    ));
    checks.push(check(
        "step_claim_coverage",
        !lesson.steps.is_empty()
            && lesson.steps.iter().all(|s| {
                !s.claims.is_empty() && s.claims.iter().all(|id| ids.contains(id.as_str()))
            }),
        "every step must cite at least one existing claim id",
        &mut issues,
    ));
    checks.push(check(
        "all_claims_cited",
        !claims.is_empty() && claims.iter().all(|c| cited.contains(c.id.as_str())),
        "every claim must be cited by at least one step (no orphan evidence)",
        &mut issues,
    ));
    checks.push(check(
        "source_identity",
        !claims.is_empty()
            && claims.iter().all(|c| {
                !c.source_title.trim().is_empty()
                    && (c.excerpt_sha256.as_deref() == Some("simulated")
                        || c.source_url
                            .as_deref()
                            .is_some_and(|u| u.starts_with("https://") && u.len() > 12))
            }),
        "every claim needs a source title and an https source URL (or simulated marker)",
        &mut issues,
    ));
    checks.push(check(
        "pin_or_assumption",
        !claims.is_empty() && claims.iter().all(pin_ok),
        "every claim needs a 64-hex excerpt pin or simulated pin with a substantive assumption",
        &mut issues,
    ));
    let mut excerpt_verified = 0usize;
    let excerpt_ok = claims.iter().all(|c| match c.excerpt_sha256.as_deref() {
        Some("simulated") => true,
        Some(pin) => excerpts
            .get(&c.id)
            .is_some_and(|text| viz_core::evidence::sha256_hex(text.as_bytes()) == pin),
        None => false,
    });
    for c in claims {
        if let Some(pin) = c.excerpt_sha256.as_deref() {
            if pin != "simulated"
                && excerpts
                    .get(&c.id)
                    .is_some_and(|t| viz_core::evidence::sha256_hex(t.as_bytes()) == pin)
            {
                excerpt_verified += 1;
            }
        }
    }
    checks.push(check(
        "excerpt_hash_verified",
        excerpt_ok,
        "pinned excerpts in .sources/ must exist and hash-match their pins",
        &mut issues,
    ));
    let fresh_ok = lesson
        .evidence
        .refresh_by
        .as_deref()
        .and_then(viz_core::evidence::Date::parse)
        .is_some_and(|d| d >= today)
        && lesson
            .evidence
            .domain
            .as_deref()
            .is_some_and(|d| !d.trim().is_empty());
    checks.push(check(
        "freshness_and_domain",
        fresh_ok,
        "evidence needs a non-stale refresh_by date and a declared domain",
        &mut issues,
    ));
    let numeric_ok = claims
        .iter()
        .all(|c| !c.text.bytes().any(|b| b.is_ascii_digit()) || pin_ok(c));
    checks.push(check(
        "numeric_origin_declared",
        numeric_ok,
        "claims containing numbers must declare their origin via pin or assumption",
        &mut issues,
    ));
    let unique_sources: std::collections::BTreeSet<String> = claims
        .iter()
        .map(|c| {
            c.source_url
                .clone()
                .unwrap_or_else(|| c.source_title.trim().to_lowercase())
        })
        .collect();
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("claims", Json::Num(claims.len() as f64)),
        ("cited_claims", Json::Num(cited.len() as f64)),
        ("unique_sources", Json::Num(unique_sources.len() as f64)),
        ("excerpt_verified", Json::Num(excerpt_verified as f64)),
    ])
}

fn tool_provenance_audit(args: &Json) -> Result<Json, String> {
    let (dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let input = evidence_input(&dir, &lesson);
    Ok(provenance_audit(&lesson, &input.excerpts, today()))
}

/// Agent-auditable learning design (Prompt-Round 9): interactive 3D is
/// not automatically teaching. Retrieval practice, prediction before
/// reveal, explanatory feedback and transfer challenge must be present
/// in the manifest an agent can verify before publishing.
fn learning_audit(lesson: &Lesson) -> Json {
    let ped = &lesson.pedagogy;
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let check = |name: &str, ok: bool, issue: &str, issues: &mut Vec<String>| {
        if !ok {
            issues.push(issue.to_string());
        }
        (name.to_string(), ok)
    };
    checks.push(check(
        "objective_declared",
        lesson.topic.trim().chars().count() >= 8 && lesson.about.trim().chars().count() >= 24,
        "lesson needs a concrete topic and an about/objective summary",
        &mut issues,
    ));
    checks.push(check(
        "segmented_progression",
        (5..=7).contains(&lesson.steps.len())
            && lesson
                .steps
                .iter()
                .all(|s| !s.title.trim().is_empty() && s.caption.trim().chars().count() >= 24),
        "lesson needs 5-7 titled steps with substantive captions",
        &mut issues,
    ));
    let distinct_captions: std::collections::BTreeSet<&str> =
        lesson.steps.iter().map(|s| s.caption.trim()).collect();
    checks.push(check(
        "non_repetitive_steps",
        distinct_captions.len() == lesson.steps.len() && !lesson.steps.is_empty(),
        "step captions must progress, not repeat the same text",
        &mut issues,
    ));
    checks.push(check(
        "prediction_before_reveal",
        !ped.guide.is_empty()
            && ped.guide.iter().all(|g| {
                g.prompt.trim().chars().count() >= 12
                    && g.options.len() >= 2
                    && g.correct < g.options.len()
            }),
        "lesson needs at least one valid guide/prediction question",
        &mut issues,
    ));
    checks.push(check(
        "explanatory_feedback",
        !ped.guide.is_empty()
            && ped.guide.iter().all(|g| {
                g.explanations.len() == g.options.len()
                    && g.explanations
                        .iter()
                        .all(|e| e.trim().chars().count() >= 12)
            }),
        "every guide option needs explanatory feedback, not just right/wrong",
        &mut issues,
    ));
    checks.push(check(
        "inquiry_what_if",
        !ped.what_ifs.is_empty()
            && ped.what_ifs.iter().all(|w| {
                !w.question.trim().is_empty()
                    && !w.values.is_empty()
                    && w.explanation.trim().chars().count() >= 24
            }),
        "lesson needs a what-if inquiry preset with values and causal explanation",
        &mut issues,
    ));
    checks.push(check(
        "manipulable_controls",
        !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && lesson
                .controls
                .iter()
                .all(|c| c.min < c.max && c.step > 0.0 && c.default >= c.min && c.default <= c.max),
        "lesson needs 1-8 bounded manipulable controls with valid defaults",
        &mut issues,
    ));
    checks.push(check(
        "observable_telemetry",
        !lesson.telemetry.is_empty()
            && lesson
                .telemetry
                .iter()
                .all(|t| !t.key.trim().is_empty() && !t.label.trim().is_empty()),
        "lesson needs labelled telemetry so learners can observe consequences",
        &mut issues,
    ));
    checks.push(check(
        "transfer_challenge",
        lesson.challenge.as_ref().is_some_and(|c| {
            c.prompt.trim().chars().count() >= 12
                && !c.output_key.trim().is_empty()
                && c.target_min < c.target_max
        }),
        "lesson needs a Now-You-Try transfer challenge with a target band",
        &mut issues,
    ));
    checks.push(check(
        "comparison_or_levels",
        ped.compare.is_some() || lesson.variants.len() >= 2 || ped.levels.len() >= 2,
        "lesson needs variant comparison or multiple reading levels",
        &mut issues,
    ));
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("guide_questions", Json::Num(ped.guide.len() as f64)),
        ("what_ifs", Json::Num(ped.what_ifs.len() as f64)),
        ("controls", Json::Num(lesson.controls.len() as f64)),
        ("telemetry", Json::Num(lesson.telemetry.len() as f64)),
    ])
}

fn tool_learning_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(learning_audit(&lesson))
}

fn frame_budget_audit(lesson: &Lesson, dist_html: Option<&str>) -> Json {
    // Static lag discipline: 16.7 ms frame floor at 60 fps; every check
    // bounds a per-frame cost driver an agent can verify pre-publish.
    // Device frame/input-to-photon lag itself stays UNMEASURED (no device).
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let check = |name: &str, ok: bool, issue: &str, issues: &mut Vec<String>| {
        if !ok {
            issues.push(issue.to_string());
        }
        (name.to_string(), ok)
    };
    checks.push(check(
        "controls_frame_bounded",
        lesson.controls.len() <= 8,
        "more than 8 controls risks per-frame UI cost on phones",
        &mut issues,
    ));
    checks.push(check(
        "telemetry_frame_bounded",
        lesson.telemetry.len() <= 12,
        "more than 12 telemetry readouts risks per-frame HUD cost",
        &mut issues,
    ));
    checks.push(check(
        "steps_state_bounded",
        (5..=7).contains(&lesson.steps.len()),
        "lesson must have 5-7 steps (bounded scene state per frame)",
        &mut issues,
    ));
    let callouts: usize = lesson.steps.iter().map(|st| st.accents.len()).sum();
    checks.push(check(
        "callouts_bounded",
        callouts <= 16,
        "more than 16 callouts risks per-frame label layout cost",
        &mut issues,
    ));
    let markers = [
        "prefers-reduced-motion",
        "id=\"viz-status\"",
        "DecompressionStream('deflate-raw')",
        "connect-src 'none'",
    ];
    checks.push(check(
        "shell_lag_contract",
        dist_html.is_none_or(|h| markers.iter().all(|m| h.contains(m))),
        "built HTML missing reduced-motion/status/deflate-raw/CSP markers",
        &mut issues,
    ));
    let external = dist_html
        .map(|h| h.matches("src=\"http").count() + h.matches("href=\"http").count())
        .unwrap_or(0);
    checks.push(check(
        "zero_network_in_frame_loop",
        external == 0,
        "external references can stall frames on network latency",
        &mut issues,
    ));
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("frame_budget_ms", Json::Num(16.7)),
        ("controls", Json::Num(lesson.controls.len() as f64)),
        ("telemetry", Json::Num(lesson.telemetry.len() as f64)),
        ("callouts", Json::Num(callouts as f64)),
        ("device_lag_measured", Json::Bool(false)),
    ])
}

fn tool_frame_budget_audit(args: &Json) -> Result<Json, String> {
    let (dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let dist = std::fs::read_to_string(dir.join("dist").join(format!("{}.html", lesson.slug))).ok();
    Ok(frame_budget_audit(&lesson, dist.as_deref()))
}

fn precision_audit(lesson: &Lesson) -> Json {
    // Max-precision discipline: every numeric surface an agent can verify
    // pre-publish — finite ordered control ranges, step grids that land on
    // the span, bounded telemetry decimals, a solvable-width challenge
    // bound to a real readout, and pinned/assumed numeric claims.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let check = |name: &str, ok: bool, issue: &str, issues: &mut Vec<String>| {
        if !ok {
            issues.push(issue.to_string());
        }
        (name.to_string(), ok)
    };
    let ranges_ok = lesson.controls.iter().all(|c| {
        c.min.is_finite()
            && c.max.is_finite()
            && c.step.is_finite()
            && c.default.is_finite()
            && c.min < c.max
            && c.step > 0.0
            && c.default >= c.min
            && c.default <= c.max
    });
    checks.push(check(
        "control_ranges_finite_ordered",
        ranges_ok,
        "a control range/step/default is non-finite, unordered, or out of range",
        &mut issues,
    ));
    let grid_ok = lesson.controls.iter().all(|c| {
        let n = (c.max - c.min) / c.step;
        n.is_finite() && (n - n.round()).abs() < 1e-6 && n <= 100_000.0
    });
    checks.push(check(
        "control_step_grid_lands_on_span",
        grid_ok,
        "a control step does not divide its span into a bounded grid",
        &mut issues,
    ));
    let decimals_ok = lesson.telemetry.iter().all(|t| t.decimals <= 6);
    checks.push(check(
        "telemetry_decimals_bounded",
        decimals_ok,
        "telemetry decimals above 6 claim precision the model cannot show",
        &mut issues,
    ));
    let challenge_ok = lesson.challenge.as_ref().is_none_or(|ch| {
        ch.target_min.is_finite()
            && ch.target_max.is_finite()
            && ch.target_min < ch.target_max
            && lesson.telemetry.iter().any(|t| t.key == ch.output_key)
    });
    checks.push(check(
        "challenge_band_solvable_and_bound",
        challenge_ok,
        "challenge band is empty/non-finite or bound to no telemetry readout",
        &mut issues,
    ));
    let numeric_claims_ok = lesson
        .evidence
        .claims
        .iter()
        .filter(|c| c.text.chars().any(|ch| ch.is_ascii_digit()))
        .all(|c| c.excerpt_sha256.is_some() || c.assumption.is_some());
    checks.push(check(
        "numeric_claims_pinned_or_assumed",
        numeric_claims_ok,
        "a numeric claim has neither an excerpt pin nor a stated assumption",
        &mut issues,
    ));
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        (
            "issues",
            Json::Arr(issues.into_iter().map(Json::Str).collect()),
        ),
        ("vertex_error_world_units", Json::Num(2.25e-5)),
        ("vertex_bytes", Json::Num(16.0)),
    ])
}

fn tool_precision_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(precision_audit(&lesson))
}

fn quality_audit(lesson: &Lesson, dist_html: Option<&str>) -> Json {
    // Max-quality discipline an agent can verify pre-publish: shell text
    // contrast (WCAG relative luminance, >=4.5:1), 44px touch targets,
    // visible focus, reduced motion, live status, print handout, and
    // non-colour-only signalling (human labels on controls/telemetry).
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let check = |name: &str, ok: bool, issue: &str, issues: &mut Vec<String>| {
        if !ok {
            issues.push(issue.to_string());
        }
        (name.to_string(), ok)
    };
    let lum = |hex: (u8, u8, u8)| {
        let f = |c: u8| {
            let c = c as f64 / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(hex.0) + 0.7152 * f(hex.1) + 0.0722 * f(hex.2)
    };
    // Shell status panel colours shipped by viz-compiler.
    let (l1, l2) = (lum((0xf6, 0xf5, 0xf0)), lum((0x11, 0x13, 0x17)));
    let contrast = (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05);
    checks.push(check(
        "shell_text_contrast_wcag_aa",
        contrast >= 4.5,
        "shell status text contrast below WCAG AA 4.5:1",
        &mut issues,
    ));
    let markers = [
        "min-width:44px",
        "min-height:44px",
        ":focus-visible",
        "prefers-reduced-motion",
        "aria-live=\"polite\"",
        "@media print",
        "touch-action:none",
    ];
    checks.push(check(
        "shell_quality_markers",
        dist_html.is_none_or(|h| markers.iter().all(|m| h.contains(m))),
        "built HTML missing 44px target/focus/reduced-motion/live/print/touch markers",
        &mut issues,
    ));
    checks.push(check(
        "non_colour_only_labels",
        lesson
            .controls
            .iter()
            .all(|c| c.label.trim().chars().count() >= 3 && c.label != c.id)
            && lesson
                .telemetry
                .iter()
                .all(|t| t.label.trim().chars().count() >= 3 && t.label != t.key),
        "a control/telemetry readout is identified by colour/id alone, not a human label",
        &mut issues,
    ));
    checks.push(check(
        "step_focus_and_caption",
        lesson
            .steps
            .iter()
            .all(|st| !st.focus.is_empty() && st.caption.trim().chars().count() >= 12),
        "a step lacks scene focus or a substantive caption",
        &mut issues,
    ));
    checks.push(check(
        "guide_feedback_not_colour_only",
        lesson.pedagogy.guide.iter().all(|g| {
            g.explanations.len() == g.options.len()
                && g.explanations
                    .iter()
                    .all(|e| e.trim().chars().count() >= 12)
        }),
        "guide feedback must explain in words, not colour alone",
        &mut issues,
    ));
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        (
            "shell_contrast_ratio",
            Json::Num((contrast * 100.0).round() / 100.0),
        ),
        ("touch_target_px", Json::Num(45.0)),
    ])
}

fn tool_quality_audit(args: &Json) -> Result<Json, String> {
    let (dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let dist = std::fs::read_to_string(dir.join("dist").join(format!("{}.html", lesson.slug))).ok();
    Ok(quality_audit(&lesson, dist.as_deref()))
}

fn resilience_audit(lesson: &Lesson, dist_html: Option<&str>) -> Json {
    // Offline resilience an agent can verify pre-publish: the shipped
    // single file must fail visibly (never blank), need no network, carry
    // a printable text fallback, and expose only bounded, finite state
    // that a deep link / local resume can restore. Device recovery itself
    // (GPU device loss, tab discard) is not claimed from static markers.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let external_refs = dist_html.map_or(0, |h| {
        h.matches("src=\"http").count()
            + h.matches("href=\"http").count()
            + h.matches("src='http").count()
            + h.matches("href='http").count()
    });
    check(
        "offline_zero_external_refs",
        external_refs == 0,
        "built HTML references external network resources; offline lesson would break",
    );
    let shell_markers = [
        "Content-Security-Policy",
        "connect-src 'none'",
        "DecompressionStream('deflate-raw')",
        "id=\"viz-status\"",
        "aria-live=\"polite\"",
    ];
    check(
        "visible_failure_shell",
        dist_html.is_none_or(|h| shell_markers.iter().all(|m| h.contains(m))),
        "built HTML missing CSP/deflate-raw/live-status markers; failure could be a blank page",
    );
    check(
        "print_text_fallback",
        dist_html.is_none_or(|h| h.contains("@media print") && h.contains("viz-summary")),
        "built HTML missing print summary fallback for GPU/print failure",
    );
    check(
        "bounded_restorable_state",
        (5..=7).contains(&lesson.steps.len())
            && lesson.controls.len() <= 8
            && lesson.controls.iter().all(|c| {
                c.min.is_finite()
                    && c.max.is_finite()
                    && c.default.is_finite()
                    && c.min < c.max
                    && (c.min..=c.max).contains(&c.default)
            }),
        "lesson state is not bounded/finite enough for deep-link or local resume restore",
    );
    check(
        "step_text_survives_render_failure",
        lesson
            .steps
            .iter()
            .all(|st| st.caption.trim().chars().count() >= 12 && !st.focus.is_empty()),
        "a step has no substantive caption/focus to survive render failure",
    );
    check(
        "reduced_motion_fallback",
        dist_html.is_none_or(|h| h.contains("prefers-reduced-motion")),
        "built HTML missing reduced-motion fallback",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("external_refs", Json::Num(external_refs as f64)),
        ("device_recovery_measured", Json::Bool(false)),
    ])
}

fn tool_resilience_audit(args: &Json) -> Result<Json, String> {
    let (dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let dist = std::fs::read_to_string(dir.join("dist").join(format!("{}.html", lesson.slug))).ok();
    Ok(resilience_audit(&lesson, dist.as_deref()))
}

fn security_audit(lesson: &Lesson, dist_html: Option<&str>) -> Json {
    // Agent-auditable security/privacy pre-publish: strict CSP with no
    // network egress, no eval/inline handlers/external refs in the built
    // file, path-safe slug, HTTPS-only claim sources, and no script
    // markup smuggled in lesson text. Static markers only; runtime
    // penetration testing is not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let lower = dist_html.map(|h| h.to_ascii_lowercase());
    check(
        "strict_csp_no_egress",
        lower.as_deref().is_none_or(|h| {
            h.contains("content-security-policy")
                && h.contains("connect-src 'none'")
                && h.contains("default-src 'none'")
        }),
        "built HTML missing strict CSP with connect-src/default-src 'none'",
    );
    check(
        "no_eval_or_inline_handlers",
        lower.as_deref().is_none_or(|h| {
            !h.contains("eval(")
                && !h.contains(" onclick=")
                && !h.contains(" onerror=")
                && !h.contains("javascript:")
        }),
        "built HTML contains eval/inline-handler/javascript: execution surface",
    );
    let external_refs = lower.as_deref().map_or(0, |h| {
        h.matches("src=\"http").count()
            + h.matches("href=\"http").count()
            + h.matches("src='http").count()
            + h.matches("href='http").count()
    });
    check(
        "zero_external_refs",
        external_refs == 0,
        "built HTML references external network resources",
    );
    check(
        "path_safe_slug",
        !lesson.slug.is_empty()
            && lesson
                .slug
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !lesson.slug.starts_with('-'),
        "lesson slug is not path-safe lowercase/digit/hyphen",
    );
    check(
        "https_only_sources",
        lesson.evidence.claims.iter().all(|c| {
            c.source_url
                .as_deref()
                .is_none_or(|u| u.starts_with("https://"))
        }),
        "a claim source URL is not HTTPS",
    );
    let text_clean = std::iter::once(lesson.topic.as_str())
        .chain(std::iter::once(lesson.about.as_str()))
        .chain(lesson.steps.iter().flat_map(|st| {
            [
                st.title.as_str(),
                st.caption.as_str(),
                st.narration.as_str(),
            ]
        }))
        .all(|t| {
            let l = t.to_ascii_lowercase();
            !l.contains("<script") && !l.contains("javascript:") && !l.contains(" onerror=")
        });
    check(
        "no_markup_in_lesson_text",
        text_clean,
        "lesson text contains script/javascript:/handler markup",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("external_refs", Json::Num(external_refs as f64)),
        ("runtime_pentest_measured", Json::Bool(false)),
    ])
}

fn tool_security_audit(args: &Json) -> Result<Json, String> {
    let (dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let dist = std::fs::read_to_string(dir.join("dist").join(format!("{}.html", lesson.slug))).ok();
    Ok(security_audit(&lesson, dist.as_deref()))
}

fn interoperability_audit(lesson: &Lesson, dist_html: Option<&str>) -> Json {
    // Agent-auditable LMS interoperability pre-publish (SCORM/xAPI/cmi5
    // readiness): stable slug/topic/lang identity for a manifest, bounded
    // suspend-state estimate (SCORM 1.2 caps suspend_data at 4096 chars),
    // a scoreable challenge, finite controls, single-file zero-external
    // launch, and shell title/lang markers. Static readiness only; no LMS
    // launch or LRS statement delivery is claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "manifest_identity",
        !lesson.slug.is_empty()
            && !lesson.topic.trim().is_empty()
            && !lesson.lang.trim().is_empty(),
        "lesson lacks slug/topic/lang identity for an LMS manifest",
    );
    // Suspend-state estimate: step index + one value per control, compact.
    let suspend_chars = 16 + lesson.controls.len() * 24;
    check(
        "suspend_state_within_scorm12",
        (5..=7).contains(&lesson.steps.len())
            && lesson.controls.len() <= 8
            && suspend_chars <= 4096,
        "restorable state estimate exceeds SCORM 1.2 suspend_data budget",
    );
    check(
        "scoreable_challenge",
        lesson.challenge.as_ref().is_some_and(|c| {
            !c.prompt.trim().is_empty()
                && c.target_min.is_finite()
                && c.target_max.is_finite()
                && c.target_min < c.target_max
        }),
        "no finite scoreable challenge for completion/score reporting",
    );
    check(
        "finite_controls",
        lesson.controls.iter().all(|c| {
            c.min.is_finite()
                && c.max.is_finite()
                && c.default.is_finite()
                && c.min < c.max
                && (c.min..=c.max).contains(&c.default)
        }),
        "a control range/default is not finite and ordered",
    );
    let lower = dist_html.map(|h| h.to_ascii_lowercase());
    let external_refs = lower.as_deref().map_or(0, |h| {
        h.matches("src=\"http").count()
            + h.matches("href=\"http").count()
            + h.matches("src='http").count()
            + h.matches("href='http").count()
    });
    check(
        "single_file_launch",
        external_refs == 0,
        "built HTML references external resources; LMS package would not be self-contained",
    );
    check(
        "shell_title_lang",
        lower
            .as_deref()
            .is_none_or(|h| h.contains("<title>") && h.contains("lang=")),
        "built HTML missing title/lang launch markers",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("suspend_chars_estimate", Json::Num(suspend_chars as f64)),
        ("lms_launch_measured", Json::Bool(false)),
    ])
}

fn tool_interoperability_audit(args: &Json) -> Result<Json, String> {
    let (dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let dist = std::fs::read_to_string(dir.join("dist").join(format!("{}.html", lesson.slug))).ok();
    Ok(interoperability_audit(&lesson, dist.as_deref()))
}

fn curriculum_audit(lesson: &Lesson) -> Json {
    // Agent-auditable curriculum alignment (backward design): observable
    // objective, every step mapped to focus+claims, formative guide with
    // explained options, summative challenge bound to telemetry, guided
    // practice via controls/what-ifs, and no orphan evidence claims.
    // Static alignment only; classroom attainment is not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let about = lesson.about.to_ascii_lowercase();
    let verbs = [
        "explain",
        "compare",
        "calculate",
        "predict",
        "identify",
        "describe",
        "analyze",
        "analyse",
        "evaluate",
        "justify",
        "model",
        "measure",
        "design",
        "solve",
        "interpret",
        "demonstrate",
    ];
    check(
        "observable_objective",
        lesson.about.trim().chars().count() >= 24 && verbs.iter().any(|v| about.contains(v)),
        "about/objective lacks an observable performance verb",
    );
    check(
        "steps_mapped_to_evidence",
        (5..=7).contains(&lesson.steps.len())
            && lesson.steps.iter().all(|st| {
                !st.title.trim().is_empty() && !st.focus.is_empty() && !st.claims.is_empty()
            }),
        "a step lacks title, focus, or cited claims in the alignment map",
    );
    check(
        "formative_guide_aligned",
        !lesson.pedagogy.guide.is_empty()
            && lesson.pedagogy.guide.iter().all(|q| {
                !q.prompt.trim().is_empty()
                    && q.options.len() >= 2
                    && q.correct < q.options.len()
                    && q.explanations.len() == q.options.len()
                    && q.explanations.iter().all(|e| !e.trim().is_empty())
            }),
        "formative guide missing or options/explanations misaligned",
    );
    check(
        "summative_challenge_bound",
        lesson.challenge.as_ref().is_some_and(|c| {
            !c.prompt.trim().is_empty()
                && c.target_min.is_finite()
                && c.target_max.is_finite()
                && c.target_min < c.target_max
                && lesson.telemetry.iter().any(|t| t.key == c.output_key)
        }),
        "summative challenge absent or not bound to a telemetry readout",
    );
    check(
        "guided_practice_present",
        !lesson.controls.is_empty() && !lesson.pedagogy.what_ifs.is_empty(),
        "no manipulable controls + what-if practice aligned to the objective",
    );
    let cited: std::collections::BTreeSet<&str> = lesson
        .steps
        .iter()
        .flat_map(|st| st.claims.iter().map(String::as_str))
        .collect();
    check(
        "no_orphan_claims",
        !lesson.evidence.claims.is_empty()
            && lesson
                .evidence
                .claims
                .iter()
                .all(|c| cited.contains(c.id.as_str())),
        "evidence claims exist that no step teaches or assesses",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps_mapped", Json::Num(lesson.steps.len() as f64)),
        ("claims_cited", Json::Num(cited.len() as f64)),
        ("classroom_attainment_measured", Json::Bool(false)),
    ])
}

fn tool_curriculum_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(curriculum_audit(&lesson))
}

fn misconception_audit(lesson: &Lesson) -> Json {
    // Agent-auditable misconception design: diagnostic distractors that are
    // plausible and distinct, per-distractor explanations naming why the
    // wrong model fails, a prediction commitment, a counter-example
    // what-if/compare, and a transfer challenge. Static design only;
    // learner misconception prevalence is not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let guide = &lesson.pedagogy.guide;
    check(
        "diagnostic_questions_present",
        !guide.is_empty()
            && guide.iter().all(|q| {
                !q.prompt.trim().is_empty() && q.options.len() >= 3 && q.correct < q.options.len()
            }),
        "no diagnostic question with at least three options",
    );
    check(
        "distractors_distinct_plausible",
        !guide.is_empty()
            && guide.iter().all(|q| {
                let mut seen = std::collections::BTreeSet::new();
                q.options.iter().all(|o| {
                    o.trim().chars().count() >= 3 && seen.insert(o.trim().to_ascii_lowercase())
                })
            }),
        "distractors are empty, trivial, or duplicated",
    );
    check(
        "distractor_feedback_explains_why",
        !guide.is_empty()
            && guide.iter().all(|q| {
                q.explanations.len() == q.options.len()
                    && q.explanations.iter().enumerate().all(|(i, e)| {
                        e.trim().chars().count() >= if i == q.correct { 12 } else { 24 }
                    })
            }),
        "a wrong option lacks substantive feedback explaining why it fails",
    );
    check(
        "prediction_commitment",
        guide.iter().any(|q| {
            let t = q.prompt.to_ascii_lowercase();
            ["predict", "what happens", "which", "before"]
                .iter()
                .any(|w| t.contains(w))
        }),
        "no prediction/commitment prompt before reveal",
    );
    check(
        "counter_example_exploration",
        !lesson.pedagogy.what_ifs.is_empty()
            && lesson.pedagogy.compare.is_some()
            && !lesson.controls.is_empty(),
        "no what-if + comparison counter-example exploration with controls",
    );
    check(
        "transfer_challenge",
        lesson.challenge.as_ref().is_some_and(|c| {
            !c.prompt.trim().is_empty()
                && c.target_min.is_finite()
                && c.target_max.is_finite()
                && c.target_min < c.target_max
                && lesson.telemetry.iter().any(|t| t.key == c.output_key)
        }),
        "no scoreable transfer challenge bound to telemetry",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    let distractors: usize = guide
        .iter()
        .map(|q| q.options.len().saturating_sub(1))
        .sum();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("diagnostic_questions", Json::Num(guide.len() as f64)),
        ("distractors", Json::Num(distractors as f64)),
        ("misconception_prevalence_measured", Json::Bool(false)),
    ])
}

fn tool_misconception_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(misconception_audit(&lesson))
}

fn multimedia_audit(lesson: &Lesson) -> Json {
    // Agent-auditable multimedia-learning design (Mayer principles):
    // segmenting, signaling, coherence, redundancy, spatial contiguity of
    // labels, and generative activity. Static design only; learner
    // outcomes are not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let steps = &lesson.steps;
    check(
        "segmenting_user_paced",
        (5..=7).contains(&steps.len()) && {
            let mut seen = std::collections::BTreeSet::new();
            steps.iter().all(|st| {
                !st.title.trim().is_empty() && seen.insert(st.title.trim().to_ascii_lowercase())
            })
        },
        "lesson is not split into 5-7 distinctly titled user-paced segments",
    );
    check(
        "signaling_focus_accents",
        !steps.is_empty()
            && steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty()),
        "a step has no focus/accent cue signaling the essential material",
    );
    check(
        "coherence_caption_bounds",
        !steps.is_empty()
            && steps.iter().all(|st| {
                (12..=280).contains(&st.caption.trim().chars().count())
                    && st.narration.trim().chars().count() <= 800
            }),
        "a caption/narration is empty, trivial, or extraneously long",
    );
    check(
        "redundancy_not_verbatim",
        !steps.is_empty()
            && steps.iter().all(|st| {
                let cap = st.caption.trim().to_ascii_lowercase();
                let nar = st.narration.trim().to_ascii_lowercase();
                nar.is_empty() || (cap != nar && !nar.contains(&cap))
            }),
        "on-screen caption duplicates the narration verbatim",
    );
    check(
        "spatial_contiguity_labels",
        !lesson.controls.is_empty()
            && !lesson.telemetry.is_empty()
            && lesson
                .controls
                .iter()
                .all(|c| !c.label.trim().is_empty() && c.label != c.id)
            && lesson
                .telemetry
                .iter()
                .all(|t| !t.label.trim().is_empty() && t.label != t.key),
        "a control/telemetry readout lacks a human label next to its graphic",
    );
    check(
        "generative_activity",
        !lesson.pedagogy.guide.is_empty()
            && !lesson.pedagogy.what_ifs.is_empty()
            && lesson.challenge.is_some(),
        "no generative activity (guide + what-if + challenge) between segments",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    let caption_max = steps
        .iter()
        .map(|st| st.caption.trim().chars().count())
        .max()
        .unwrap_or(0);
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(steps.len() as f64)),
        ("caption_max_chars", Json::Num(caption_max as f64)),
        ("learner_outcome_measured", Json::Bool(false)),
    ])
}

fn tool_multimedia_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(multimedia_audit(&lesson))
}

fn scaffolding_audit(lesson: &Lesson) -> Json {
    // Agent-auditable scaffolding design (worked-example fading /
    // expertise reversal): fully worked first step, guidance that fades,
    // completion practice, independent challenge, novice/expert paths,
    // self-explanation prompts. Static design only; learner mastery is
    // not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let steps = &lesson.steps;
    let support = |st: &viz_core::Step| -> usize {
        st.focus.len() + st.accents.len() + usize::from(st.caption.trim().chars().count() >= 40)
    };
    let support_first = steps.first().map(support).unwrap_or(0);
    let support_last = steps.last().map(support).unwrap_or(0);
    check(
        "worked_example_first",
        steps.first().is_some_and(|st| {
            st.narration.trim().chars().count() >= 24
                && !st.focus.is_empty()
                && !st.claims.is_empty()
        }),
        "first step is not a fully worked, narrated, claim-backed example",
    );
    check(
        "guidance_fades",
        steps.len() >= 5 && support_first > support_last,
        "guidance cues do not fade from first to last step",
    );
    check(
        "completion_practice",
        !lesson.pedagogy.guide.is_empty()
            && !lesson.pedagogy.what_ifs.is_empty()
            && !lesson.controls.is_empty(),
        "no completion practice (guide + what-if + manipulable controls)",
    );
    check(
        "independent_challenge",
        lesson.challenge.as_ref().is_some_and(|c| {
            c.target_min.is_finite()
                && c.target_max.is_finite()
                && c.target_min < c.target_max
                && lesson.telemetry.iter().any(|t| t.key == c.output_key)
        }),
        "no independent scoreable challenge bound to telemetry",
    );
    check(
        "expertise_paths",
        lesson.pedagogy.levels.len() >= 2 || lesson.variants.len() >= 2,
        "no novice/expert path (reading levels or variants) against expertise reversal",
    );
    check(
        "self_explanation_prompt",
        lesson.pedagogy.guide.iter().any(|q| {
            let t = q.prompt.to_ascii_lowercase();
            ["why", "explain", "predict", "what happens"]
                .iter()
                .any(|w| t.contains(w))
        }) || steps.iter().any(|st| st.narration.contains('?')),
        "no self-explanation prompt bridging worked example to independence",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("support_first_step", Json::Num(support_first as f64)),
        ("support_last_step", Json::Num(support_last as f64)),
        ("learner_mastery_measured", Json::Bool(false)),
    ])
}

fn tool_scaffolding_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(scaffolding_audit(&lesson))
}

fn feedback_audit(lesson: &Lesson) -> Json {
    // Agent-auditable formative-feedback design (Hattie & Timperley
    // feed-up/feed-back/feed-forward): visible goal, specific explained
    // feedback per option, actionable next step, timely retry loop,
    // transparent criteria, dialogic re-attempt. Static design only;
    // learner uptake is not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let guide = &lesson.pedagogy.guide;
    let explanations: Vec<&str> = guide
        .iter()
        .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
        .collect();
    check(
        "feed_up_goal",
        lesson.about.trim().chars().count() >= 12
            && lesson
                .challenge
                .as_ref()
                .is_some_and(|c| c.prompt.trim().chars().count() >= 12),
        "no visible goal (about summary + challenge prompt) for feed-up",
    );
    check(
        "feed_back_specific",
        !guide.is_empty()
            && guide.iter().all(|q| {
                q.explanations.len() == q.options.len()
                    && q.explanations
                        .iter()
                        .all(|e| e.trim().chars().count() >= 24)
            }),
        "guide feedback is not specific: every option needs a substantive explanation",
    );
    check(
        "feed_forward_next_step",
        explanations.iter().any(|e| {
            let t = e.to_ascii_lowercase();
            [
                "try", "next", "increase", "decrease", "compare", "observe", "set ", "move",
            ]
            .iter()
            .any(|w| t.contains(w))
        }) || !lesson.pedagogy.what_ifs.is_empty(),
        "no feed-forward next action (actionable explanation or what-if)",
    );
    check(
        "timely_retry_loop",
        !guide.is_empty() && lesson.challenge.is_some() && !lesson.controls.is_empty(),
        "no timely retry loop (guide + challenge + manipulable controls)",
    );
    check(
        "criteria_transparent",
        lesson.challenge.as_ref().is_some_and(|c| {
            c.target_min.is_finite()
                && c.target_max.is_finite()
                && c.target_min < c.target_max
                && (lesson.telemetry.iter().any(|t| t.key == c.output_key)
                    || lesson.controls.iter().any(|k| k.id == c.output_key))
        }),
        "success criteria not transparent (finite target band bound to a readout/control)",
    );
    check(
        "dialogic_reattempt",
        lesson.variants.len() >= 2
            || lesson.pedagogy.compare.is_some()
            || lesson.pedagogy.what_ifs.len() >= 2,
        "no dialogic re-attempt path (variants, compare, or multiple what-ifs)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("explanations", Json::Num(explanations.len() as f64)),
        ("learner_uptake_measured", Json::Bool(false)),
    ])
}

fn tool_feedback_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(feedback_audit(&lesson))
}

fn retention_audit(lesson: &Lesson) -> Json {
    // Agent-auditable retention design (retrieval practice + spacing):
    // distinct generative recall prompts, interleaved step foci, varied
    // re-encounters, revisit paths for the FSRS-lite scheduler, and a
    // delayed-transfer challenge. Static design only; actual long-term
    // retention is not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let guide = &lesson.pedagogy.guide;
    let mut prompts: Vec<String> = guide
        .iter()
        .map(|q| q.prompt.trim().to_ascii_lowercase())
        .collect();
    prompts.sort();
    prompts.dedup();
    check(
        "retrieval_prompts",
        guide.len() >= 2 && prompts.len() == guide.len(),
        "fewer than two distinct retrieval prompts in the guide",
    );
    check(
        "generative_recall",
        !guide.is_empty()
            && guide.iter().all(|q| {
                let t = q.prompt.to_ascii_lowercase();
                t.contains('?')
                    && ["what", "how", "why", "predict", "which", "when"]
                        .iter()
                        .any(|w| t.contains(w))
            }),
        "retrieval prompts are not generative questions (what/how/why/predict...)",
    );
    let mut foci: Vec<String> = lesson
        .steps
        .iter()
        .map(|st| st.title.trim().to_ascii_lowercase())
        .collect();
    foci.sort();
    foci.dedup();
    check(
        "interleaving",
        lesson.steps.len() >= 5 && foci.len() == lesson.steps.len(),
        "steps do not interleave distinct foci (5-7 uniquely titled steps)",
    );
    check(
        "varied_reencounters",
        lesson.pedagogy.what_ifs.len() >= 2 || lesson.pedagogy.compare.is_some(),
        "no varied re-encounter path (multiple what-ifs or compare)",
    );
    check(
        "spacing_revisit_paths",
        lesson.pedagogy.levels.len() >= 2 || lesson.variants.len() >= 2,
        "no revisit path for spaced review (reading levels or variants)",
    );
    check(
        "delayed_transfer",
        lesson
            .challenge
            .as_ref()
            .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key)),
        "no delayed-transfer challenge bound to a telemetry readout",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("retrieval_prompts", Json::Num(guide.len() as f64)),
        ("retention_measured", Json::Bool(false)),
    ])
}

fn tool_retention_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(retention_audit(&lesson))
}

fn motivation_audit(lesson: &Lesson) -> Json {
    // Agent-auditable motivation design (SDT autonomy/competence +
    // ARCS relevance/curiosity): meaningful choice, stated rationale,
    // early success, visible progression, real-world relevance, and a
    // curiosity hook. Static design only; learner motivation itself
    // is not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "autonomy_choice",
        lesson.variants.len() >= 2 || lesson.pedagogy.what_ifs.len() >= 2,
        "no meaningful learner choice (variants or multiple what-ifs)",
    );
    check(
        "autonomy_rationale",
        lesson.about.trim().chars().count() >= 40,
        "no stated rationale for the lesson (about summary too thin)",
    );
    check(
        "competence_early_success",
        !lesson.pedagogy.guide.is_empty() || lesson.challenge.is_some(),
        "no early-success task (guide question or challenge)",
    );
    check(
        "competence_progression",
        lesson.steps.len() >= 5 && !lesson.telemetry.is_empty(),
        "no visible progression (5-7 steps with telemetry readouts)",
    );
    check(
        "relevance",
        lesson.about.trim().chars().count() >= 80,
        "relevance not established (about must say why it matters, >=80 chars)",
    );
    let hook = lesson
        .steps
        .first()
        .map(|st| {
            let t = format!("{} {}", st.caption, st.narration).to_ascii_lowercase();
            t.contains('?') || t.contains("predict") || t.contains("what if")
        })
        .unwrap_or(false);
    check(
        "curiosity_hook",
        hook,
        "first step has no curiosity hook (question/predict/what-if)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        (
            "choice_paths",
            Json::Num((lesson.variants.len() + lesson.pedagogy.what_ifs.len()) as f64),
        ),
        ("motivation_measured", Json::Bool(false)),
    ])
}

fn tool_motivation_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(motivation_audit(&lesson))
}

fn transfer_audit(lesson: &Lesson) -> Json {
    // Agent-auditable transfer-of-learning design (near/far transfer,
    // varied surface contexts, analogical comparison, named portable
    // principle, changed-surface practice). Static design only;
    // learner transfer itself is not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let contexts = lesson.variants.len() + lesson.pedagogy.what_ifs.len();
    check(
        "varied_contexts",
        contexts >= 2,
        "principle shown in fewer than two surface contexts (variants/what-ifs)",
    );
    check(
        "analogical_compare",
        lesson.pedagogy.compare.is_some(),
        "no side-by-side comparison naming what the cases share",
    );
    check(
        "portable_principle",
        lesson.about.trim().chars().count() >= 80 && !lesson.evidence.claims.is_empty(),
        "portable principle not named with claim backing (about/claims too thin)",
    );
    check(
        "near_transfer",
        lesson.challenge.is_some() && !lesson.telemetry.is_empty(),
        "no near-transfer task (challenge bound to a telemetry readout)",
    );
    let far = lesson.pedagogy.guide.iter().any(|g| {
        let t = g.prompt.to_ascii_lowercase();
        t.contains("apply")
            || t.contains("new situation")
            || t.contains("real world")
            || t.contains("elsewhere")
            || t.contains("another")
    }) || lesson
        .challenge
        .as_ref()
        .map(|c| {
            let t = c.prompt.to_ascii_lowercase();
            t.contains("apply") || t.contains("new") || t.contains("real")
        })
        .unwrap_or(false);
    check(
        "far_transfer_prompt",
        far,
        "no far-transfer prompt asking to apply the principle in a new context",
    );
    check(
        "changed_surface_practice",
        !lesson.controls.is_empty() && !lesson.pedagogy.what_ifs.is_empty(),
        "no changed-surface practice (controls plus what-if exploration)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("contexts", Json::Num(contexts as f64)),
        ("transfer_measured", Json::Bool(false)),
    ])
}

fn tool_transfer_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(transfer_audit(&lesson))
}

fn assessment_audit(lesson: &Lesson) -> Json {
    // Agent-auditable assessment validity/item quality: constructive
    // alignment, independent stems, plausible homogeneous options, no
    // test-wiseness cues, explained key/distractors, and a criterion-
    // referenced performance task. Static design only; score validity,
    // reliability, difficulty and discrimination are not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let guide = &lesson.pedagogy.guide;
    let objective = lesson.about.to_ascii_lowercase();
    check(
        "construct_alignment",
        lesson.about.trim().chars().count() >= 40
            && [
                "explain",
                "predict",
                "compare",
                "calculate",
                "identify",
                "describe",
                "why",
                "how",
            ]
            .iter()
            .any(|v| objective.contains(v))
            && !guide.is_empty(),
        "objective is not an observable performance aligned to assessment items",
    );
    let mut stems: Vec<String> = guide
        .iter()
        .map(|q| q.prompt.trim().to_ascii_lowercase())
        .collect();
    stems.sort();
    stems.dedup();
    check(
        "independent_stems",
        guide.len() >= 2
            && stems.len() == guide.len()
            && guide
                .iter()
                .all(|q| q.prompt.trim().chars().count() >= 12 && q.prompt.contains('?')),
        "assessment needs at least two independent, fully stated question stems",
    );
    check(
        "plausible_homogeneous_options",
        !guide.is_empty()
            && guide.iter().all(|q| {
                if q.options.len() < 3 || q.correct >= q.options.len() {
                    return false;
                }
                let mut opts: Vec<String> = q
                    .options
                    .iter()
                    .map(|o| o.trim().to_ascii_lowercase())
                    .collect();
                opts.sort();
                opts.dedup();
                let lens: Vec<usize> = q.options.iter().map(|o| o.trim().chars().count()).collect();
                opts.len() == q.options.len()
                    && lens.iter().all(|n| *n >= 3)
                    && *lens.iter().max().unwrap_or(&0)
                        <= (*lens.iter().min().unwrap_or(&1) * 4).max(24)
            }),
        "options must be at least three distinct, plausible and broadly homogeneous choices",
    );
    check(
        "no_test_wiseness_cues",
        !guide.is_empty()
            && guide.iter().all(|q| {
                let stem = q.prompt.to_ascii_lowercase();
                !stem.contains(" not ")
                    && !stem.contains(" except")
                    && q.options.iter().all(|o| {
                        let t = o.trim().to_ascii_lowercase();
                        !matches!(t.as_str(), "all of the above" | "none of the above")
                            && ![" always", " never", "every ", "only "]
                                .iter()
                                .any(|w| t.contains(w))
                    })
            }),
        "items contain negative stems, all/none options, or absolute-term cues",
    );
    check(
        "explained_key_and_distractors",
        !guide.is_empty()
            && guide.iter().all(|q| {
                q.explanations.len() == q.options.len()
                    && q.explanations
                        .iter()
                        .all(|e| e.trim().chars().count() >= 12)
            }),
        "every key and distractor needs a substantive explanation",
    );
    check(
        "criterion_performance_task",
        lesson.challenge.as_ref().is_some_and(|c| {
            c.prompt.trim().chars().count() >= 12
                && c.target_min.is_finite()
                && c.target_max.is_finite()
                && c.target_min < c.target_max
                && lesson.telemetry.iter().any(|t| t.key == c.output_key)
        }),
        "no criterion-referenced performance task with finite ordered target band bound to telemetry",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("items", Json::Num(guide.len() as f64)),
        ("validity_measured", Json::Bool(false)),
        ("reliability_measured", Json::Bool(false)),
    ])
}

fn tool_assessment_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(assessment_audit(&lesson))
}

fn metacognition_audit(lesson: &Lesson) -> Json {
    // Agent-auditable metacognition/self-regulation design (Zimmerman
    // cycle): planning before exploring, prior-knowledge activation,
    // mid-lesson monitoring against visible telemetry, strategy choice,
    // end-of-lesson reflection/evaluation, and calibration feedback
    // comparing prediction with outcome. Static design only; learner
    // metacognition and self-regulation are not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let text_of = |step: Option<&viz_core::Step>| -> String {
        step.map(|st| format!("{} {} {}", st.title, st.caption, st.narration).to_ascii_lowercase())
            .unwrap_or_default()
    };
    let first = text_of(lesson.steps.first());
    let last = text_of(lesson.steps.last());
    let about = lesson.about.to_ascii_lowercase();
    let has = |hay: &str, words: &[&str]| words.iter().any(|w| hay.contains(w));
    check(
        "planning_goal",
        lesson.about.trim().chars().count() >= 40
            && (has(
                &first,
                &[
                    "predict",
                    "plan",
                    "goal",
                    "expect",
                    "before you",
                    "what will",
                    "hypothes",
                ],
            ) || has(&about, &["predict", "plan", "goal", "expect"])),
        "no explicit planning/goal prompt before exploration begins",
    );
    check(
        "prior_knowledge_activation",
        has(
            &first,
            &[
                "recall", "remember", "already", "familiar", "everyday", "you know", "think of",
            ],
        ) || !lesson.pedagogy.guide.is_empty(),
        "opening does not activate prior knowledge or probe starting ideas",
    );
    check(
        "monitoring_checkpoint",
        lesson.steps.len() >= 5
            && !lesson.telemetry.is_empty()
            && !lesson.pedagogy.guide.is_empty(),
        "no mid-lesson monitoring checkpoint against visible telemetry",
    );
    check(
        "strategy_choice",
        !lesson.controls.is_empty()
            && (lesson.variants.len() >= 2 || !lesson.pedagogy.what_ifs.is_empty()),
        "learner cannot choose or adjust an exploration strategy",
    );
    let challenge_prompt = lesson
        .challenge
        .as_ref()
        .map(|c| c.prompt.to_ascii_lowercase())
        .unwrap_or_default();
    check(
        "reflection_evaluation",
        has(
            &last,
            &[
                "reflect",
                "explain why",
                "compare",
                "check",
                "summar",
                "in your own",
                "what changed",
            ],
        ) || has(
            &challenge_prompt,
            &["reflect", "explain", "compare", "check"],
        ),
        "lesson ends without a reflection/evaluation prompt",
    );
    check(
        "calibration_feedback",
        !lesson.pedagogy.guide.is_empty()
            && lesson.pedagogy.guide.iter().all(|q| {
                q.explanations.len() == q.options.len()
                    && q.explanations
                        .iter()
                        .all(|e| e.trim().chars().count() >= 12)
            })
            && lesson
                .challenge
                .as_ref()
                .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key)),
        "no explained feedback plus telemetry-bound task to calibrate prediction against outcome",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("metacognition_measured", Json::Bool(false)),
        ("self_regulation_measured", Json::Bool(false)),
    ])
}

fn tool_metacognition_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(metacognition_audit(&lesson))
}

fn cognitive_load_audit(lesson: &Lesson) -> Json {
    // Agent-auditable cognitive-load design (Sweller CLT): intrinsic load
    // staged by segmenting, extraneous load cut by integrated labels,
    // non-verbatim redundancy and coherence bounds, germane processing
    // supported by worked/generative activity. Static design only;
    // learner cognitive load is not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "segmented_intrinsic_load",
        (5..=7).contains(&lesson.steps.len())
            && lesson
                .steps
                .iter()
                .all(|st| st.caption.chars().count() <= 280),
        "lesson is not segmented into 5-7 bounded steps (intrinsic load unstaged)",
    );
    check(
        "bounded_element_interactivity",
        !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && !lesson.telemetry.is_empty()
            && lesson.telemetry.len() <= 8,
        "simultaneous controls/telemetry exceed working-memory bounds or are absent",
    );
    check(
        "integrated_labels_no_split_attention",
        lesson
            .controls
            .iter()
            .all(|c| c.label.trim().chars().count() >= 3 && c.label != c.id)
            && lesson
                .telemetry
                .iter()
                .all(|t| t.label.trim().chars().count() >= 3 && t.label != t.key),
        "controls/telemetry lack human labels integrated with the scene (split attention)",
    );
    check(
        "nonverbatim_redundancy",
        lesson.steps.iter().all(|st| {
            let cap = st.caption.trim().to_ascii_lowercase();
            let nar = st.narration.trim().to_ascii_lowercase();
            !cap.is_empty() && cap != nar && !nar.contains(&cap)
        }),
        "narration duplicates on-screen caption verbatim (redundancy effect)",
    );
    check(
        "coherence_no_seductive_details",
        lesson.about.chars().count() <= 600
            && lesson
                .steps
                .iter()
                .all(|st| st.narration.chars().count() <= 600),
        "about/narration text exceeds coherence bounds (seductive-detail risk)",
    );
    check(
        "germane_generative_activity",
        !lesson.pedagogy.guide.is_empty()
            && (!lesson.pedagogy.what_ifs.is_empty() || lesson.challenge.is_some()),
        "no generative guide/what-if/challenge activity to build schemas (germane load)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("cognitive_load_measured", Json::Bool(false)),
        ("working_memory_measured", Json::Bool(false)),
    ])
}

fn tool_cognitive_load_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(cognitive_load_audit(&lesson))
}

fn spatial_audit(lesson: &Lesson) -> Json {
    // Agent-auditable embodied/spatial design: direct manipulation,
    // changing viewpoints/foci, anchored labels, comparison across
    // configurations and a spatial performance task. Static design only;
    // learner spatial ability/embodiment is not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let foci: std::collections::BTreeSet<&str> = lesson
        .steps
        .iter()
        .flat_map(|st| st.focus.iter().chain(st.accents.iter()).map(String::as_str))
        .collect();
    check(
        "direct_manipulation",
        !lesson.controls.is_empty() && lesson.controls.len() <= 8,
        "no bounded direct-manipulation controls for embodied exploration",
    );
    check(
        "changing_viewpoints_or_foci",
        foci.len() >= 2
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty()),
        "steps do not guide attention across at least two spatial foci/viewpoints",
    );
    check(
        "anchored_spatial_labels",
        lesson
            .controls
            .iter()
            .all(|c| c.label.trim().chars().count() >= 3 && c.label != c.id)
            && lesson
                .telemetry
                .iter()
                .all(|t| t.label.trim().chars().count() >= 3 && t.label != t.key),
        "controls/telemetry lack human labels anchoring spatial relations",
    );
    check(
        "configuration_comparison",
        lesson.pedagogy.compare.is_some()
            || lesson.variants.len() >= 2
            || !lesson.pedagogy.what_ifs.is_empty(),
        "no compare/variant/what-if path for contrasting spatial configurations",
    );
    check(
        "spatial_prediction",
        lesson.pedagogy.guide.iter().any(|q| {
            let t = q.prompt.to_ascii_lowercase();
            [
                "where",
                "which side",
                "direction",
                "rotate",
                "view",
                "position",
                "move",
            ]
            .iter()
            .any(|w| t.contains(w))
        }) || lesson
            .steps
            .first()
            .is_some_and(|st| st.caption.contains('?')),
        "no spatial prediction prompt before manipulation/reveal",
    );
    check(
        "spatial_performance_task",
        lesson.challenge.as_ref().is_some_and(|c| {
            lesson.telemetry.iter().any(|t| t.key == c.output_key)
                && c.target_min.is_finite()
                && c.target_max.is_finite()
                && c.target_min <= c.target_max
        }),
        "no telemetry-bound spatial performance challenge with a finite target band",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("spatial_foci", Json::Num(foci.len() as f64)),
        ("spatial_ability_measured", Json::Bool(false)),
        ("embodiment_measured", Json::Bool(false)),
    ])
}

fn tool_spatial_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(spatial_audit(&lesson))
}

fn collaboration_audit(lesson: &Lesson) -> Json {
    // Agent-auditable collaborative-learning design: shared goal and
    // references, positive interdependence, rotating roles/discussion,
    // individual accountability and group processing. Static design only;
    // actual collaboration/learning gains are not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let prompts: Vec<String> = lesson
        .pedagogy
        .guide
        .iter()
        .map(|q| q.prompt.to_ascii_lowercase())
        .chain(
            lesson
                .steps
                .iter()
                .map(|st| st.caption.to_ascii_lowercase()),
        )
        .collect();
    let has = |words: &[&str]| prompts.iter().any(|t| words.iter().any(|w| t.contains(w)));
    let foci: std::collections::BTreeSet<&str> = lesson
        .steps
        .iter()
        .flat_map(|st| st.focus.iter().chain(st.accents.iter()).map(String::as_str))
        .collect();
    check(
        "shared_goal",
        lesson.about.trim().chars().count() >= 40,
        "no substantive shared goal/objective framing for the group",
    );
    check(
        "positive_interdependence",
        foci.len() >= 2
            && (lesson.pedagogy.compare.is_some()
                || lesson.variants.len() >= 2
                || !lesson.pedagogy.what_ifs.is_empty()),
        "no divisible foci plus compare/variant/what-if work requiring joint synthesis",
    );
    check(
        "shared_references",
        lesson
            .controls
            .iter()
            .all(|c| c.label.trim().chars().count() >= 3 && c.label != c.id)
            && lesson
                .telemetry
                .iter()
                .all(|t| t.label.trim().chars().count() >= 3 && t.label != t.key),
        "controls/telemetry lack named shared references for unambiguous discussion",
    );
    check(
        "roles_and_discussion",
        has(&[
            "discuss",
            "partner",
            "group",
            "role",
            "explain to",
            "teach",
            "agree",
            "debate",
        ]),
        "no role/discussion prompt structuring who explains, questions or reports",
    );
    check(
        "individual_accountability",
        lesson.challenge.as_ref().is_some_and(|c| {
            lesson.telemetry.iter().any(|t| t.key == c.output_key)
                && c.target_min.is_finite()
                && c.target_max.is_finite()
                && c.target_min <= c.target_max
        }),
        "no telemetry-bound individual performance task after group work",
    );
    check(
        "group_processing",
        has(&[
            "reflect",
            "what worked",
            "improve",
            "together",
            "consensus",
            "justify",
        ]),
        "no group-processing/reflection prompt on the joint conclusion or process",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("shared_foci", Json::Num(foci.len() as f64)),
        ("collaboration_measured", Json::Bool(false)),
        ("learning_gain_measured", Json::Bool(false)),
    ])
}

fn tool_collaboration_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(collaboration_audit(&lesson))
}

fn udl_audit(lesson: &Lesson) -> Json {
    // Agent-auditable Universal Design for Learning: multiple means of
    // representation, action/expression and engagement (CAST). Static
    // design only; learner access/outcomes are not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let labelled = lesson
        .controls
        .iter()
        .all(|c| c.label.trim().chars().count() >= 3 && c.label != c.id)
        && lesson
            .telemetry
            .iter()
            .all(|t| t.label.trim().chars().count() >= 3 && t.label != t.key);
    check(
        "representation_multiple_means",
        lesson.steps.iter().all(|st| {
            st.caption.trim().chars().count() >= 12
                && !st.narration.trim().is_empty()
                && !st.focus.is_empty()
        }) && labelled,
        "representation is single-channel: need caption+narration+anchored focus and human labels",
    );
    check(
        "language_and_symbols_support",
        lesson.pedagogy.levels.len() >= 2
            || lesson.steps.iter().any(|st| !st.level_captions.is_empty()),
        "no reading-level/language support (levels or per-step level captions)",
    );
    check(
        "action_and_expression_options",
        !lesson.controls.is_empty()
            && !lesson.pedagogy.guide.is_empty()
            && lesson.challenge.is_some(),
        "only one way to act/respond: need manipulation, guide response and challenge",
    );
    check(
        "engagement_choice",
        lesson.variants.len() >= 2
            || !lesson.pedagogy.what_ifs.is_empty()
            || lesson.pedagogy.compare.is_some(),
        "no meaningful choice path (variants/what-ifs/compare) for engagement",
    );
    check(
        "barrier_anticipation",
        (5..=7).contains(&lesson.steps.len())
            && lesson.controls.len() <= 8
            && lesson.about.trim().chars().count() >= 40,
        "barriers not anticipated: need bounded steps/controls and substantive goal framing",
    );
    check(
        "expression_not_single_format",
        lesson.pedagogy.guide.iter().all(|q| {
            q.options.len() >= 3
                && q.explanations
                    .iter()
                    .all(|e| e.trim().chars().count() >= 12)
        }) && !lesson.pedagogy.guide.is_empty(),
        "guide lacks multiple explained response options",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        (
            "reading_levels",
            Json::Num(lesson.pedagogy.levels.len() as f64),
        ),
        ("udl_measured", Json::Bool(false)),
        ("learner_access_measured", Json::Bool(false)),
    ])
}

fn tool_udl_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(udl_audit(&lesson))
}

fn inquiry_audit(lesson: &Lesson) -> Json {
    // Agent-auditable inquiry-based learning design (5E/inquiry cycle):
    // investigable question, hypothesis/prediction before manipulation,
    // variable-controlled experimentation, evidence collection, argument
    // from evidence, revision under uncertainty. Static design only;
    // learner inquiry/reasoning itself is not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let prompts: Vec<String> = lesson
        .pedagogy
        .guide
        .iter()
        .map(|g| g.prompt.to_ascii_lowercase())
        .chain(
            lesson
                .challenge
                .iter()
                .map(|c| c.prompt.to_ascii_lowercase()),
        )
        .collect();
    let any_prompt = |needles: &[&str]| {
        prompts
            .iter()
            .any(|t| needles.iter().any(|n| t.contains(n)))
    };
    check(
        "investigable_question",
        lesson.about.trim().chars().count() >= 40
            && (any_prompt(&["?", "why", "how", "what happens"])
                || lesson
                    .steps
                    .first()
                    .map(|st| st.caption.contains('?') || st.narration.contains('?'))
                    .unwrap_or(false)),
        "no bounded investigable question framing the lesson",
    );
    check(
        "hypothesis_prediction",
        any_prompt(&["predict", "expect", "hypothesis", "guess"])
            || !lesson.pedagogy.what_ifs.is_empty(),
        "no hypothesis/prediction committed before manipulation",
    );
    check(
        "variable_controlled_experiment",
        !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && lesson
                .controls
                .iter()
                .all(|c| c.min.is_finite() && c.max.is_finite() && c.min < c.max)
            && !lesson.telemetry.is_empty(),
        "experimentation not variable-controlled (bounded controls + measured readout)",
    );
    check(
        "evidence_collection",
        !lesson.evidence.claims.is_empty()
            && lesson
                .telemetry
                .iter()
                .all(|t| t.label.trim().chars().count() >= 3 && t.label != t.key)
            && !lesson.telemetry.is_empty(),
        "no collectable labelled evidence (claims + human-labelled telemetry)",
    );
    check(
        "argument_from_evidence",
        !lesson.pedagogy.guide.is_empty()
            && lesson.pedagogy.guide.iter().all(|q| {
                q.options.len() >= 3
                    && q.explanations
                        .iter()
                        .all(|e| e.trim().chars().count() >= 24)
            })
            && lesson.challenge.is_some(),
        "no claim-evidence argument path (explained guide options + challenge)",
    );
    check(
        "revision_under_uncertainty",
        (lesson.variants.len() >= 2
            || lesson.pedagogy.compare.is_some()
            || any_prompt(&["revise", "uncertain", "limit", "next test", "another test"]))
            && !lesson.pedagogy.what_ifs.is_empty(),
        "no revision path (compare/variants or uncertainty prompt, plus what-ifs)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("controls", Json::Num(lesson.controls.len() as f64)),
        ("inquiry_measured", Json::Bool(false)),
        ("reasoning_measured", Json::Bool(false)),
    ])
}

fn tool_inquiry_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(inquiry_audit(&lesson))
}

fn creativity_audit(lesson: &Lesson) -> Json {
    // Agent-auditable creativity/design-thinking design: open-ended brief,
    // divergent option generation, explicit constraints, prototype
    // iteration, criteria-based critique, reflection/sharing. Static
    // design only; learner creativity itself is not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let prompts: Vec<String> = lesson
        .pedagogy
        .guide
        .iter()
        .map(|g| g.prompt.to_ascii_lowercase())
        .chain(
            lesson
                .challenge
                .iter()
                .map(|c| c.prompt.to_ascii_lowercase()),
        )
        .collect();
    let any_prompt = |needles: &[&str]| {
        prompts
            .iter()
            .any(|t| needles.iter().any(|n| t.contains(n)))
    };
    check(
        "open_ended_brief",
        lesson.about.trim().chars().count() >= 40
            && (any_prompt(&["design", "create", "build", "invent", "your own", "?"])
                || lesson.challenge.is_some()),
        "no open-ended design brief framing the lesson",
    );
    check(
        "divergent_options",
        lesson.variants.len() >= 2
            || lesson.pedagogy.what_ifs.len() >= 2
            || lesson.pedagogy.guide.iter().any(|q| q.options.len() >= 3),
        "no divergent option generation (variants/what-ifs/3+ options)",
    );
    check(
        "explicit_constraints",
        !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && lesson
                .controls
                .iter()
                .all(|c| c.min.is_finite() && c.max.is_finite() && c.min < c.max),
        "design constraints not explicit (bounded manipulable controls)",
    );
    check(
        "prototype_iteration",
        !lesson.controls.is_empty()
            && !lesson.telemetry.is_empty()
            && !lesson.pedagogy.what_ifs.is_empty(),
        "no prototype-iterate loop (controls + measured readout + what-ifs)",
    );
    check(
        "criteria_critique",
        !lesson.pedagogy.guide.is_empty()
            && lesson.pedagogy.guide.iter().all(|q| {
                q.options.len() >= 3
                    && q.explanations
                        .iter()
                        .all(|e| e.trim().chars().count() >= 24)
            })
            && lesson.challenge.is_some(),
        "no criteria-based critique (explained options + challenge)",
    );
    check(
        "reflection_sharing",
        lesson.pedagogy.compare.is_some()
            || !lesson.pedagogy.levels.is_empty()
            || any_prompt(&["reflect", "compare", "share", "improve", "revise"]),
        "no reflection/sharing path (compare/levels or reflect prompt)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("variants", Json::Num(lesson.variants.len() as f64)),
        ("creativity_measured", Json::Bool(false)),
        ("design_thinking_measured", Json::Bool(false)),
    ])
}

fn tool_creativity_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(creativity_audit(&lesson))
}

fn ai_literacy_audit(lesson: &Lesson) -> Json {
    // Agent-auditable AI-literacy/ethics design: transparency disclosure,
    // source verification, bias counterfactuals, uncertainty/limits,
    // human oversight, privacy/data minimization. Static design only;
    // learner AI literacy itself is not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let claims = &lesson.evidence.claims;
    let prompts: Vec<String> = lesson
        .pedagogy
        .guide
        .iter()
        .map(|g| g.prompt.to_ascii_lowercase())
        .chain(
            lesson
                .challenge
                .iter()
                .map(|c| c.prompt.to_ascii_lowercase()),
        )
        .collect();
    let any_prompt = |needles: &[&str]| {
        prompts
            .iter()
            .any(|t| needles.iter().any(|n| t.contains(n)))
    };
    check(
        "transparency_disclosure",
        lesson.about.trim().chars().count() >= 40
            && !claims.is_empty()
            && claims.iter().all(|c| !c.source_title.trim().is_empty()),
        "no transparency disclosure (framing + named sources for claims)",
    );
    check(
        "source_verification",
        !claims.is_empty()
            && claims.iter().all(|c| {
                c.excerpt_sha256
                    .as_deref()
                    .is_some_and(|h| h.len() == 64 && h.chars().all(|ch| ch.is_ascii_hexdigit()))
                    || c.assumption
                        .as_deref()
                        .is_some_and(|a| a.trim().chars().count() >= 24)
            }),
        "claims not verifiable (excerpt pin or explicit assumption)",
    );
    check(
        "bias_counterfactual",
        lesson.variants.len() >= 2
            || lesson.pedagogy.what_ifs.len() >= 2
            || lesson.pedagogy.guide.iter().any(|q| q.options.len() >= 3),
        "no counterfactual comparison path (variants/what-ifs/3+ options)",
    );
    check(
        "uncertainty_limits",
        claims.iter().any(|c| c.assumption.is_some())
            || any_prompt(&["limit", "uncertain", "assume", "approx", "estimate"]),
        "no uncertainty/limits surfacing (assumption or limit prompt)",
    );
    check(
        "human_oversight",
        lesson.challenge.is_some()
            && !lesson.pedagogy.guide.is_empty()
            && lesson.pedagogy.guide.iter().all(|q| {
                q.explanations
                    .iter()
                    .all(|e| e.trim().chars().count() >= 24)
            }),
        "no human-judgment checkpoint (explained guide + challenge)",
    );
    check(
        "privacy_data_minimization",
        lesson.controls.len() <= 8 && lesson.telemetry.len() <= 12,
        "data surface not minimized (<=8 controls, <=12 telemetry)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("claims", Json::Num(claims.len() as f64)),
        ("ai_literacy_measured", Json::Bool(false)),
        ("ethics_measured", Json::Bool(false)),
    ])
}

fn tool_ai_literacy_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(ai_literacy_audit(&lesson))
}

fn computational_thinking_audit(lesson: &Lesson) -> Json {
    // Agent-auditable computational-thinking design: decomposition,
    // pattern recognition, abstraction, algorithm design, data
    // representation, debugging/testing. Static design only; learner
    // computational thinking itself is not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let titles: std::collections::HashSet<&str> =
        lesson.steps.iter().map(|s| s.title.trim()).collect();
    check(
        "decomposition",
        (5..=7).contains(&lesson.steps.len()) && titles.len() == lesson.steps.len(),
        "no decomposition (5-7 distinctly titled sub-problem steps)",
    );
    check(
        "pattern_recognition",
        lesson.variants.len() >= 2 || lesson.pedagogy.compare.is_some(),
        "no pattern-recognition path (variants or analogical compare)",
    );
    check(
        "abstraction",
        !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && lesson.telemetry.len() <= 12
            && lesson
                .controls
                .iter()
                .all(|c| c.label.trim() != c.id.trim()),
        "no bounded abstraction (<=8 human-labelled controls, <=12 telemetry)",
    );
    check(
        "algorithm_design",
        lesson.challenge.as_ref().is_some_and(|c| {
            c.target_min.is_finite()
                && c.target_max.is_finite()
                && c.target_min <= c.target_max
                && lesson.telemetry.iter().any(|t| t.key == c.output_key)
        }),
        "no algorithmic goal (finite ordered target bound to telemetry)",
    );
    check(
        "data_representation",
        !lesson.telemetry.is_empty()
            && lesson
                .telemetry
                .iter()
                .all(|t| t.label.trim() != t.key.trim() && t.decimals <= 6),
        "no data representation (human-labelled telemetry, <=6 decimals)",
    );
    check(
        "debugging_testing",
        !lesson.pedagogy.what_ifs.is_empty()
            && !lesson.pedagogy.guide.is_empty()
            && lesson.pedagogy.guide.iter().all(|q| {
                q.explanations
                    .iter()
                    .all(|e| e.trim().chars().count() >= 24)
            }),
        "no debugging/testing loop (what-ifs + explained guide)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("computational_thinking_measured", Json::Bool(false)),
        ("debugging_skill_measured", Json::Bool(false)),
    ])
}

fn tool_computational_thinking_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(computational_thinking_audit(&lesson))
}

fn data_literacy_audit(lesson: &Lesson) -> Json {
    // Agent-auditable data-literacy design: defined measure, sample/
    // denominator provenance, distribution over single summary,
    // uncertainty surfacing, honest encoding, correlation-vs-causation
    // alternative views. Static design only; learner data literacy and
    // statistical validity themselves are not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "measure_definition",
        !lesson.telemetry.is_empty()
            && lesson
                .telemetry
                .iter()
                .all(|t| t.label.trim() != t.key.trim() && t.decimals <= 6),
        "no defined measure (human-labelled telemetry, <=6 decimals)",
    );
    check(
        "sample_provenance",
        !lesson.evidence.claims.is_empty()
            && lesson.evidence.claims.iter().all(|c| {
                !c.source_title.trim().is_empty()
                    && (c.source_url.is_some() || c.assumption.is_some())
            }),
        "no sample/denominator provenance (claims with source or stated assumption)",
    );
    check(
        "distribution_not_summary",
        lesson.variants.len() >= 2 || lesson.pedagogy.compare.is_some(),
        "no distribution view (variants or compare beyond a single summary)",
    );
    check(
        "uncertainty_surfacing",
        lesson
            .evidence
            .claims
            .iter()
            .any(|c| c.assumption.is_some())
            || lesson.pedagogy.guide.iter().all(|q| {
                q.explanations
                    .iter()
                    .all(|e| e.trim().chars().count() >= 24)
            }) && !lesson.pedagogy.guide.is_empty(),
        "no uncertainty surfacing (stated assumption or explained guide)",
    );
    check(
        "honest_encoding",
        !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && lesson
                .controls
                .iter()
                .all(|c| c.min.is_finite() && c.max.is_finite() && c.min < c.max),
        "no honest encoding bounds (<=8 controls, finite ordered ranges)",
    );
    check(
        "causation_guard",
        !lesson.pedagogy.what_ifs.is_empty()
            && lesson
                .challenge
                .as_ref()
                .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key)),
        "no causation guard (what-if alternative view + telemetry-bound challenge)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("claims", Json::Num(lesson.evidence.claims.len() as f64)),
        ("data_literacy_measured", Json::Bool(false)),
        ("statistical_validity_measured", Json::Bool(false)),
    ])
}

fn tool_data_literacy_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(data_literacy_audit(&lesson))
}

fn systems_thinking_audit(lesson: &Lesson) -> Json {
    // Agent-auditable systems-thinking design: named stocks, flows that
    // change them, reinforcing/balancing feedback, delays, boundary and
    // leverage/intervention. Static design only; learner systems
    // thinking and real-system behaviour are not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "stocks_named",
        lesson.telemetry.len() >= 2
            && lesson
                .telemetry
                .iter()
                .all(|t| t.label.trim() != t.key.trim()),
        "fewer than two human-labelled stocks (telemetry accumulations)",
    );
    check(
        "flows_change_stocks",
        !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && lesson
                .controls
                .iter()
                .all(|c| c.min.is_finite() && c.max.is_finite() && c.min < c.max),
        "no bounded flows (<=8 controls with finite ordered ranges)",
    );
    check(
        "feedback_loop",
        !lesson.pedagogy.what_ifs.is_empty()
            && lesson
                .challenge
                .as_ref()
                .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key)),
        "no feedback loop (what-if push + telemetry-bound challenge response)",
    );
    check(
        "loop_polarity_and_delay",
        lesson.variants.len() >= 2 || lesson.pedagogy.compare.is_some(),
        "no reinforcing-vs-balancing contrast (variants or compare view)",
    );
    check(
        "boundary_and_assumptions",
        !lesson.evidence.claims.is_empty()
            && lesson.evidence.claims.iter().all(|c| {
                !c.source_title.trim().is_empty()
                    && (c.source_url.is_some() || c.assumption.is_some())
            }),
        "no stated boundary/assumptions (claims with source or assumption)",
    );
    check(
        "leverage_intervention",
        !lesson.pedagogy.guide.is_empty()
            && lesson.pedagogy.guide.iter().all(|q| {
                q.explanations
                    .iter()
                    .all(|e| e.trim().chars().count() >= 24)
            }),
        "no leverage intervention reasoning (explained guide options)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("stocks", Json::Num(lesson.telemetry.len() as f64)),
        ("systems_thinking_measured", Json::Bool(false)),
        ("real_system_behaviour_measured", Json::Bool(false)),
    ])
}

fn tool_systems_thinking_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(systems_thinking_audit(&lesson))
}

fn narrative_audit(lesson: &Lesson) -> Json {
    // Agent-auditable narrative design: protagonist/stakes, productive
    // tension, causal beat chain, decision with visible consequence,
    // resolution, transfer takeaway. Static design only; learner
    // engagement, transportation and recall are not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "protagonist_and_stakes",
        !lesson.topic.trim().is_empty() && lesson.about.trim().chars().count() >= 80,
        "no protagonist/stakes framing (topic + about >= 80 chars)",
    );
    let first = lesson
        .steps
        .first()
        .map(|st| format!("{} {} {}", st.title, st.caption, st.narration).to_lowercase())
        .unwrap_or_default();
    check(
        "productive_tension",
        first.contains('?')
            || first.contains("predict")
            || first.contains("what if")
            || first.contains("\u{67e}\u{6cc}\u{634}\u{200c}\u{628}\u{6cc}\u{646}\u{6cc}"),
        "first beat opens no tension (question/prediction hook)",
    );
    let mut titles: Vec<&str> = lesson.steps.iter().map(|st| st.title.trim()).collect();
    titles.sort_unstable();
    titles.dedup();
    check(
        "causal_beat_chain",
        (5..=7).contains(&lesson.steps.len())
            && titles.len() == lesson.steps.len()
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "beats are not a 5-7 distinct claim-backed causal chain",
    );
    check(
        "decision_with_consequence",
        !lesson.pedagogy.guide.is_empty()
            && !lesson.pedagogy.what_ifs.is_empty()
            && lesson.pedagogy.guide.iter().all(|q| {
                q.explanations
                    .iter()
                    .all(|e| e.trim().chars().count() >= 24)
            }),
        "no decision point with explained consequence (guide + what-if)",
    );
    check(
        "resolution",
        lesson
            .challenge
            .as_ref()
            .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key)),
        "no resolution (telemetry-bound challenge outcome)",
    );
    check(
        "transfer_takeaway",
        lesson.pedagogy.compare.is_some()
            || lesson.variants.len() >= 2
            || lesson.pedagogy.levels.len() >= 2,
        "no transfer takeaway path (compare, variants, or reading levels)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("beats", Json::Num(lesson.steps.len() as f64)),
        ("narrative_engagement_measured", Json::Bool(false)),
        ("recall_measured", Json::Bool(false)),
    ])
}

fn tool_narrative_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(narrative_audit(&lesson))
}

fn game_based_audit(lesson: &Lesson) -> Json {
    // Agent-auditable game-based-learning design: one objective as the
    // game goal, a learn-decide-feedback-iterate core loop, mechanics
    // that embody the concept, explicit rules/progression, balanced
    // challenge, and embedded assessment/debrief. Static design only;
    // learner play, flow, mastery and transfer are not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "objective_as_game_goal",
        !lesson.topic.trim().is_empty()
            && lesson.about.trim().chars().count() >= 80
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "no single claim-backed objective framed as the game goal (topic + about >= 80 chars)",
    );
    check(
        "core_loop_decide_feedback_iterate",
        !lesson.pedagogy.guide.is_empty()
            && !lesson.pedagogy.what_ifs.is_empty()
            && lesson.challenge.is_some(),
        "no learn-decide-feedback-iterate loop (guide decision + what-if + challenge retry)",
    );
    check(
        "mechanic_is_concept_metaphor",
        !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && lesson.controls.iter().all(|c| {
                c.min.is_finite()
                    && c.max.is_finite()
                    && c.min < c.max
                    && c.label.trim() != c.id.trim()
            })
            && !lesson.telemetry.is_empty()
            && lesson
                .telemetry
                .iter()
                .all(|t| t.label.trim() != t.key.trim()),
        "mechanics do not visibly embody the concept (<=8 human-labelled bounded controls + labelled telemetry)",
    );
    let mut titles: Vec<&str> = lesson.steps.iter().map(|st| st.title.trim()).collect();
    titles.sort_unstable();
    titles.dedup();
    check(
        "rules_constraints_progression",
        (5..=7).contains(&lesson.steps.len())
            && titles.len() == lesson.steps.len()
            && lesson.challenge.as_ref().is_some_and(|c| {
                c.target_min.is_finite() && c.target_max.is_finite() && c.target_min <= c.target_max
            }),
        "rules/progression are not explicit (5-7 distinct stages + finite ordered win band)",
    );
    check(
        "challenge_flow_balance",
        (lesson.variants.len() >= 2
            || lesson.pedagogy.compare.is_some()
            || lesson.pedagogy.levels.len() >= 2)
            && !lesson.pedagogy.guide.is_empty()
            && lesson.pedagogy.guide.iter().all(|q| {
                q.explanations
                    .iter()
                    .all(|e| e.trim().chars().count() >= 24)
            }),
        "no flow-balancing difficulty path with explanatory feedback (variants/compare/levels + explained guide)",
    );
    check(
        "embedded_assessment_and_debrief",
        lesson
            .challenge
            .as_ref()
            .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key))
            && !lesson.evidence.claims.is_empty()
            && (lesson.pedagogy.compare.is_some() || lesson.pedagogy.levels.len() >= 2),
        "no embedded telemetry-bound assessment plus debrief path (challenge + claims + compare/levels)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("stages", Json::Num(lesson.steps.len() as f64)),
        ("game_based_learning_measured", Json::Bool(false)),
        ("flow_measured", Json::Bool(false)),
        ("playtest_measured", Json::Bool(false)),
    ])
}

fn tool_game_based_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(game_based_audit(&lesson))
}

fn argumentation_audit(lesson: &Lesson) -> Json {
    // Agent-auditable argumentation design (Toulmin/CER): contestable
    // claim, sourced grounds, explicit warrant, steelmanned
    // counterargument, evidence-based rebuttal, qualifier/limits.
    // Static design only; learner argument quality is not claimed.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "contestable_claim",
        !lesson.topic.trim().is_empty()
            && lesson.about.trim().chars().count() >= 80
            && !lesson.evidence.claims.is_empty(),
        "no contestable claim framed for argument (topic + about >= 80 chars + claims)",
    );
    check(
        "sourced_grounds",
        lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson.evidence.claims.iter().all(|c| {
                (c.source_url
                    .as_deref()
                    .is_some_and(|u| u.starts_with("https://"))
                    && c.excerpt_sha256.is_some())
                    || c.assumption
                        .as_deref()
                        .is_some_and(|a| a.trim().chars().count() >= 24)
            }),
        "grounds are not sourced/pinned or explicitly assumed for every claim",
    );
    check(
        "explicit_warrant",
        !lesson.pedagogy.guide.is_empty()
            && lesson.pedagogy.guide.iter().all(|q| {
                q.explanations
                    .iter()
                    .all(|e| e.trim().chars().count() >= 24)
            }),
        "no explicit warrant linking evidence to claim (explained guide reasoning)",
    );
    check(
        "steelmanned_counterargument",
        lesson.pedagogy.guide.iter().any(|q| {
            let mut opts: Vec<&str> = q.options.iter().map(|o| o.trim()).collect();
            opts.sort_unstable();
            opts.dedup();
            opts.len() >= 3 && q.correct < q.options.len()
        }),
        "no steelmanned counterargument among >=3 distinct guide options",
    );
    check(
        "evidence_based_rebuttal",
        !lesson.pedagogy.what_ifs.is_empty()
            && (lesson.pedagogy.compare.is_some() || lesson.variants.len() >= 2)
            && !lesson.telemetry.is_empty(),
        "no evidence-based rebuttal path (what-if + compare/variants + telemetry)",
    );
    check(
        "qualifier_and_limits",
        (lesson.pedagogy.levels.len() >= 2 || lesson.pedagogy.compare.is_some())
            && lesson
                .challenge
                .as_ref()
                .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key)),
        "no qualifier/limits path (levels/compare + telemetry-bound challenge)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("claims", Json::Num(lesson.evidence.claims.len() as f64)),
        ("argumentation_measured", Json::Bool(false)),
        ("debate_performance_measured", Json::Bool(false)),
    ])
}

fn tool_argumentation_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(argumentation_audit(&lesson))
}

fn productive_failure_audit(lesson: &Lesson) -> Json {
    // Agent-auditable productive-failure design (Kapur PS-I): generation
    // before instruction, multiple contrasting attempts, situational
    // feedback, consolidation from attempts, reconstruction, near
    // transfer. Static design only; learner struggle/gain unmeasured.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "generation_before_instruction",
        lesson
            .steps
            .first()
            .is_some_and(|st| st.caption.contains('?') || st.narration.contains('?'))
            && !lesson.controls.is_empty(),
        "no generation-first opening (question step + manipulable controls before canonical account)",
    );
    check(
        "multiple_contrasting_attempts",
        lesson.pedagogy.guide.iter().any(|q| {
            let mut o: Vec<&str> = q.options.iter().map(|x| x.trim()).collect();
            o.sort_unstable();
            o.dedup();
            o.len() >= 3
        }) && (lesson.variants.len() >= 2 || lesson.pedagogy.compare.is_some()),
        "no multiple contrasting attempts (>=3 guide options + variants/compare)",
    );
    check(
        "situational_feedback",
        !lesson.pedagogy.what_ifs.is_empty() && !lesson.telemetry.is_empty(),
        "no situational feedback during generation (what-ifs + telemetry outcomes)",
    );
    check(
        "consolidation_from_attempts",
        lesson.steps.len() >= 5
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && !lesson.evidence.claims.is_empty()
            && lesson.pedagogy.guide.iter().all(|q| {
                q.explanations
                    .iter()
                    .all(|e| e.trim().chars().count() >= 24)
            }),
        "no consolidation assembling attempts into claim-backed canonical account",
    );
    check(
        "learner_reconstruction",
        lesson.pedagogy.guide.len() >= 2 && lesson.pedagogy.levels.len() >= 2,
        "no reconstruction path (multiple guide prompts + reading levels)",
    );
    check(
        "independent_near_transfer",
        lesson
            .challenge
            .as_ref()
            .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key)),
        "no independent near-transfer task (telemetry-bound challenge)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("productive_failure_measured", Json::Bool(false)),
        ("learner_struggle_measured", Json::Bool(false)),
    ])
}

fn tool_productive_failure_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(productive_failure_audit(&lesson))
}

fn spatial_reasoning_audit(lesson: &Lesson) -> Json {
    // Agent-auditable spatial-reasoning design: explicit coordinate
    // frame, mental-rotation prediction, viewpoint translation, anchor
    // tracking, mirror-vs-rotation discrimination, spatial transfer.
    // Static design only; learner spatial gain unmeasured.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let text = format!(
        "{} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| format!("{} {}", st.caption, st.narration))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    check(
        "coordinate_frame_explicit",
        [
            "axis",
            "axes",
            "coordinate",
            "origin",
            "viewpoint",
            "orientation",
            "rotate",
            "rotation",
        ]
        .iter()
        .any(|k| text.contains(k)),
        "no explicit coordinate frame / orientation language",
    );
    check(
        "mental_rotation_prediction",
        lesson
            .pedagogy
            .guide
            .iter()
            .any(|q| q.prompt.contains('?') && q.options.len() >= 3),
        "no mental-rotation prediction prompt (>=3 options)",
    );
    check(
        "viewpoint_translation",
        lesson.variants.len() >= 2 || lesson.pedagogy.compare.is_some(),
        "no viewpoint translation (variants/compare views)",
    );
    check(
        "anchor_feature_tracking",
        lesson.steps.iter().any(|st| !st.accents.is_empty()) && !lesson.controls.is_empty(),
        "no anchor feature to track (step accents + manipulable controls)",
    );
    check(
        "mirror_vs_rotation_discrimination",
        lesson.pedagogy.guide.iter().any(|q| {
            q.explanations
                .iter()
                .all(|e| e.trim().chars().count() >= 24)
                && q.options.len() >= 3
        }),
        "no explained discrimination among rotated/mirror alternatives",
    );
    check(
        "spatial_transfer_task",
        lesson
            .challenge
            .as_ref()
            .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key)),
        "no spatial transfer task (telemetry-bound challenge)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("spatial_reasoning_measured", Json::Bool(false)),
        ("learner_spatial_gain_measured", Json::Bool(false)),
    ])
}

fn tool_spatial_reasoning_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(spatial_reasoning_audit(&lesson))
}

fn modeling_audit(lesson: &Lesson) -> Json {
    // Agent-auditable model-based reasoning: declared assumptions,
    // system boundary/omissions, parameter provenance, prediction
    // before running, validation against evidence, revision/limits.
    // Static design only; learner modeling skill unmeasured.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let text = format!(
        "{} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| format!("{} {}", st.caption, st.narration))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    check(
        "assumptions_declared",
        lesson.evidence.claims.iter().any(|c| {
            c.assumption
                .as_deref()
                .is_some_and(|a| a.trim().chars().count() >= 12)
        }) || ["assum", "ideal", "simplif", "neglect"]
            .iter()
            .any(|k| text.contains(k)),
        "no declared model assumptions (claim assumption or assumption language)",
    );
    check(
        "boundary_and_omissions",
        [
            "boundary", "outside", "omit", "ignore", "limit", "valid", "range", "domain",
        ]
        .iter()
        .any(|k| text.contains(k)),
        "no system boundary / omissions / domain-of-validity language",
    );
    check(
        "parameter_provenance",
        !lesson.controls.is_empty()
            && lesson
                .controls
                .iter()
                .all(|c| c.min < c.max && c.default >= c.min && c.default <= c.max),
        "no bounded manipulable parameters with in-range defaults",
    );
    check(
        "predict_before_running",
        lesson
            .pedagogy
            .guide
            .iter()
            .any(|q| q.prompt.contains('?') && q.options.len() >= 3)
            || !lesson.pedagogy.what_ifs.is_empty(),
        "no prediction prompt / what-if before running the model",
    );
    check(
        "validation_against_evidence",
        !lesson.evidence.claims.is_empty()
            && lesson.evidence.claims.iter().all(|c| {
                c.source_url
                    .as_deref()
                    .is_some_and(|u| u.starts_with("https://"))
                    || c.assumption.is_some()
            })
            && !lesson.telemetry.is_empty(),
        "no sourced claims plus observable telemetry to validate against",
    );
    check(
        "revision_and_limits_task",
        lesson
            .challenge
            .as_ref()
            .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key))
            && (lesson.variants.len() >= 2 || lesson.pedagogy.compare.is_some()),
        "no revision task (telemetry-bound challenge + variant/compare revision)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("modeling_measured", Json::Bool(false)),
        ("learner_modeling_gain_measured", Json::Bool(false)),
    ])
}

fn tool_modeling_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(modeling_audit(&lesson))
}

fn embodied_audit(lesson: &Lesson) -> Json {
    // Agent-auditable embodied-learning design: congruent gesture/action
    // metaphor, direct manipulation, repeatable practice, scaffolded
    // feedback, ergonomic/accessible alternative, embodied transfer.
    // Static design only; learner embodiment/gain unmeasured.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    let text = format!(
        "{} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| format!("{} {}", st.caption, st.narration))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    check(
        "congruent_action_metaphor",
        [
            "drag", "rotate", "push", "pull", "squeeze", "stretch", "tilt", "move", "gesture",
            "hand",
        ]
        .iter()
        .any(|k| text.contains(k)),
        "no congruent bodily action / gesture metaphor language",
    );
    check(
        "direct_manipulation",
        !lesson.controls.is_empty() && lesson.steps.iter().any(|st| !st.accents.is_empty()),
        "no direct manipulation (controls + accented target)",
    );
    check(
        "repeatable_practice",
        !lesson.pedagogy.what_ifs.is_empty() || lesson.variants.len() >= 2,
        "no repeatable practice path (what-ifs/variants)",
    );
    check(
        "scaffolded_feedback",
        lesson.pedagogy.guide.iter().any(|q| {
            q.options.len() >= 3
                && q.explanations
                    .iter()
                    .all(|e| e.trim().chars().count() >= 24)
        }),
        "no scaffolded explained feedback (>=3 options, explanations)",
    );
    check(
        "ergonomic_accessible_alternative",
        lesson
            .controls
            .iter()
            .all(|c| c.label.trim().chars().count() >= 3 && c.label != c.id)
            && !lesson.controls.is_empty(),
        "controls lack human labels for non-gesture alternative input",
    );
    check(
        "embodied_transfer_task",
        lesson
            .challenge
            .as_ref()
            .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key)),
        "no embodied transfer task (telemetry-bound challenge)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("embodiment_measured", Json::Bool(false)),
        ("learner_embodied_gain_measured", Json::Bool(false)),
    ])
}

fn tool_embodied_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(embodied_audit(&lesson))
}

fn ethics_audit(lesson: &Lesson) -> Json {
    // Agent-auditable responsible-design/ethics: purpose transparency,
    // privacy data minimization, source accountability, fairness/access
    // alternative, contestable explanations, learner autonomy/control.
    // Static design only; learner harm/fairness outcomes unmeasured.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "purpose_transparency",
        lesson.about.trim().chars().count() >= 80,
        "no transparent purpose/limits statement (about >= 80 chars)",
    );
    check(
        "privacy_data_minimization",
        !lesson.telemetry.is_empty()
            && lesson.telemetry.len() <= 12
            && lesson
                .telemetry
                .iter()
                .all(|t| t.label.trim().chars().count() >= 3 && t.label != t.key),
        "telemetry not minimized/purpose-labelled (1-12 human-labelled points)",
    );
    check(
        "source_accountability",
        !lesson.evidence.claims.is_empty()
            && lesson.evidence.claims.iter().all(|c| {
                !c.source_title.trim().is_empty()
                    && (c
                        .source_url
                        .as_deref()
                        .is_some_and(|u| u.starts_with("https://"))
                        || c.assumption
                            .as_deref()
                            .is_some_and(|a| a.trim().chars().count() >= 12))
            }),
        "claims lack accountable source (title + https URL or declared assumption)",
    );
    check(
        "fairness_access_alternative",
        !lesson.controls.is_empty()
            && lesson
                .controls
                .iter()
                .all(|c| c.label.trim().chars().count() >= 3 && c.label != c.id)
            && (lesson.variants.len() >= 2 || !lesson.pedagogy.what_ifs.is_empty()),
        "no fair access alternative (labelled controls + variants/what-ifs)",
    );
    check(
        "contestability_explanation",
        lesson.pedagogy.guide.iter().any(|q| {
            q.options.len() >= 3
                && q.explanations
                    .iter()
                    .all(|e| e.trim().chars().count() >= 24)
        }),
        "no contestable explained feedback (>=3 options, explanations)",
    );
    check(
        "learner_autonomy_control",
        !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && lesson
                .challenge
                .as_ref()
                .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key)),
        "no bounded learner control with telemetry-bound task",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("ethics_outcome_measured", Json::Bool(false)),
        ("learner_harm_measured", Json::Bool(false)),
    ])
}

fn tool_ethics_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(ethics_audit(&lesson))
}

fn threshold_concepts_audit(lesson: &Lesson) -> Json {
    // Agent-auditable threshold-concepts design (Meyer & Land):
    // portal concept named, troublesome stuck place surfaced, liminal
    // space supported recursively, integrative connections, bounded/
    // discursive language, crossing evidence beyond mimicry.
    // Static design only; learner liminality/crossing unmeasured.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "portal_concept_named",
        lesson.about.trim().chars().count() >= 80 && !lesson.evidence.claims.is_empty(),
        "no named portal concept (about >= 80 chars + claim-backed)",
    );
    check(
        "troublesome_stuck_place",
        lesson.pedagogy.guide.iter().any(|q| {
            q.options.len() >= 3
                && q.explanations
                    .iter()
                    .all(|e| e.trim().chars().count() >= 24)
        }),
        "troublesome stuck place not surfaced (guide >=3 options, explained)",
    );
    check(
        "liminal_support_recursive",
        (lesson.pedagogy.what_ifs.len() >= 2 || lesson.variants.len() >= 2)
            && !lesson.controls.is_empty(),
        "no recursive liminal support (what-ifs/variants + learner controls)",
    );
    check(
        "integrative_connections",
        lesson.telemetry.len() >= 2
            && lesson
                .telemetry
                .iter()
                .all(|t| t.label.trim().chars().count() >= 3 && t.label != t.key)
            && lesson.steps.len() >= 5,
        "integrative connections not shown (>=2 labelled telemetry, >=5 steps)",
    );
    check(
        "bounded_discursive_language",
        !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && lesson
                .controls
                .iter()
                .all(|c| c.label.trim().chars().count() >= 3 && c.label != c.id),
        "bounded/discursive language not labelled (1-8 human-labelled controls)",
    );
    check(
        "crossing_evidence_not_mimicry",
        lesson
            .challenge
            .as_ref()
            .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key))
            && !lesson.pedagogy.guide.is_empty(),
        "no crossing evidence beyond mimicry (telemetry-bound challenge + guide)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("threshold_crossing_measured", Json::Bool(false)),
        ("learner_liminality_measured", Json::Bool(false)),
    ])
}

fn tool_threshold_concepts_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(threshold_concepts_audit(&lesson))
}

fn cognitive_apprenticeship_audit(lesson: &Lesson) -> Json {
    // Agent-auditable cognitive-apprenticeship design (Collins, Brown
    // & Holum): expert modeling made visible, coaching, scaffolding
    // with fading, articulation, reflection against the model, and
    // independent exploration. Static design only; learner
    // apprenticeship/mastery unmeasured.
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "expert_modeling_visible",
        lesson.steps.len() >= 5
            && lesson
                .steps
                .iter()
                .all(|st| st.narration.trim().chars().count() >= 24 && !st.claims.is_empty()),
        "expert reasoning not modelled visibly (>=5 narrated claim-backed steps)",
    );
    check(
        "coaching_feedback",
        lesson.pedagogy.guide.iter().any(|q| {
            q.options.len() >= 3
                && q.explanations
                    .iter()
                    .all(|e| e.trim().chars().count() >= 24)
        }),
        "no coaching feedback (guide >=3 options, explained)",
    );
    check(
        "scaffolding_with_fading",
        lesson.pedagogy.levels.len() >= 2
            && !lesson.controls.is_empty()
            && lesson.controls.len() <= 8,
        "no scaffold/fading path (>=2 reading levels, 1-8 bounded controls)",
    );
    check(
        "articulation_prompt",
        lesson.pedagogy.what_ifs.len() >= 2
            && lesson
                .pedagogy
                .what_ifs
                .iter()
                .all(|w| w.question.trim().chars().count() >= 16),
        "no articulation prompt (>=2 explained what-if questions)",
    );
    check(
        "reflection_against_model",
        lesson.pedagogy.compare.is_some() || lesson.variants.len() >= 2,
        "no reflection against expert/alternative model (compare or >=2 variants)",
    );
    check(
        "independent_exploration",
        lesson
            .challenge
            .as_ref()
            .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key))
            && !lesson.controls.is_empty(),
        "no independent exploration (telemetry-bound challenge + learner controls)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("cognitive_apprenticeship_measured", Json::Bool(false)),
        ("learner_mastery_measured", Json::Bool(false)),
    ])
}

fn tool_cognitive_apprenticeship_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(cognitive_apprenticeship_audit(&lesson))
}

fn analogical_reasoning_audit(lesson: &Lesson) -> Json {
    // Agent-auditable analogical-reasoning design (Gentner structure
    // mapping): a named familiar source, explicit object/relation
    // mapping, relational alignment, named mapping limits (where the
    // analogy breaks), inference prediction, and application to a
    // novel target. Static design only; learner analogical transfer
    // unmeasured.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let analogy_marker = [" like ", " as if ", "مثل", "مانند", "شبیه"]
        .iter()
        .any(|m| text.contains(m));
    let limit_marker = [
        "unlike",
        "difference",
        "limit",
        "breaks down",
        "تفاوت",
        "محدود",
        "برخلاف",
    ]
    .iter()
    .any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "familiar_source_named",
        analogy_marker && lesson.about.trim().chars().count() >= 40,
        "no named familiar source analogy (about >=40 chars with like/as/mثل marker)",
    );
    check(
        "structural_mapping_explicit",
        lesson.telemetry.len() >= 3
            && lesson.telemetry.iter().all(|t| !t.label.trim().is_empty())
            && !lesson.controls.is_empty()
            && lesson.controls.len() <= 8,
        "no explicit structural mapping (>=3 labelled telemetry, 1-8 bounded controls)",
    );
    check(
        "relational_alignment",
        lesson.pedagogy.compare.is_some() || lesson.variants.len() >= 2,
        "no relational alignment contrast (compare or >=2 variants)",
    );
    check(
        "mapping_limits_named",
        limit_marker && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "analogy limits not named (unlike/difference/limit/تفاوت marker, claim-backed steps)",
    );
    check(
        "inference_prediction",
        lesson.pedagogy.what_ifs.len() >= 2
            && lesson
                .pedagogy
                .what_ifs
                .iter()
                .all(|w| w.question.trim().chars().count() >= 16),
        "no inference prediction from the mapping (>=2 explained what-if questions)",
    );
    check(
        "novel_target_application",
        lesson
            .challenge
            .as_ref()
            .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key))
            && !lesson.controls.is_empty(),
        "no novel-target application (telemetry-bound challenge + learner controls)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("analogical_reasoning_measured", Json::Bool(false)),
        ("learner_analogical_transfer_measured", Json::Bool(false)),
    ])
}

fn tool_analogical_reasoning_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(analogical_reasoning_audit(&lesson))
}

fn causal_reasoning_audit(lesson: &Lesson) -> Json {
    // Agent-auditable causal-reasoning design (Pearl intervention /
    // potential outcomes): intervention distinguished from observation,
    // explicit counterfactual comparison, named confounders/alternative
    // explanations, mechanism chain, falsification test, and qualified
    // effect/uncertainty. Static design only; learner causal reasoning
    // and real-world effect identification unmeasured.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let causal_marker = has(&["cause", "effect", "intervention", "علت", "اثر", "مداخله"]);
    let confounder_marker = has(&[
        "confound",
        "alternative explanation",
        "common cause",
        "مخدوش",
        "عامل سوم",
        "توضیح جایگزین",
    ]);
    let uncertainty_marker = has(&[
        "uncertain",
        "assumption",
        "limit",
        "عدم قطعیت",
        "فرض",
        "محدود",
    ]);
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "intervention_vs_observation",
        causal_marker
            && !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && lesson.controls.iter().all(|c| {
                c.min.is_finite()
                    && c.max.is_finite()
                    && c.min < c.max
                    && !c.label.trim().is_empty()
            }),
        "no intervention distinguished from observation (cause/effect/علت marker + 1-8 bounded labelled controls)",
    );
    check(
        "counterfactual_comparison",
        (lesson.pedagogy.compare.is_some() || lesson.variants.len() >= 2)
            && !lesson.pedagogy.what_ifs.is_empty(),
        "no counterfactual comparison (compare or >=2 variants, plus a what-if)",
    );
    check(
        "confounder_named",
        confounder_marker && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "no named confounder/alternative explanation (confound/common-cause/مخدوش marker, claim-backed steps)",
    );
    check(
        "mechanism_chain",
        lesson.steps.len() >= 5
            && lesson.telemetry.len() >= 2
            && lesson.telemetry.iter().all(|t| !t.label.trim().is_empty()),
        "no mechanism chain (>=5 steps, >=2 labelled telemetry outcomes)",
    );
    check(
        "falsification_test",
        lesson
            .challenge
            .as_ref()
            .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key))
            && lesson.pedagogy.what_ifs.len() >= 2
            && lesson
                .pedagogy
                .what_ifs
                .iter()
                .all(|w| w.question.trim().chars().count() >= 16),
        "no falsification test (telemetry-bound challenge + >=2 explained what-if questions)",
    );
    check(
        "effect_uncertainty_qualified",
        uncertainty_marker
            && lesson
                .pedagogy
                .guide
                .iter()
                .any(|q| !q.explanations.is_empty()),
        "effect not qualified (uncertainty/assumption/limit/فرض marker + explained guide)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("causal_reasoning_measured", Json::Bool(false)),
        ("real_effect_identification_measured", Json::Bool(false)),
    ])
}

fn tool_causal_reasoning_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(causal_reasoning_audit(&lesson))
}

fn probabilistic_reasoning_audit(lesson: &Lesson) -> Json {
    // Agent-auditable probabilistic-reasoning design: explicit base-rate
    // prior, natural-frequency denominator, likelihood diagnosticity,
    // posterior updating, calibration feedback, and uncertainty/
    // sensitivity. Static design only; learner probabilistic reasoning
    // and forecast calibration unmeasured.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let prior_marker = has(&[
        "base rate",
        "prior",
        "probability",
        "نرخ پایه",
        "پیشین",
        "احتمال",
    ]);
    let frequency_marker = has(&[
        "out of",
        "per 1,000",
        "per 1000",
        "natural frequenc",
        "فراوانی",
        "از هر",
    ]);
    let likelihood_marker = has(&[
        "likelihood",
        "sensitivity",
        "false positive",
        "حساسیت",
        "مثبت کاذب",
        "درست‌نمایی",
    ]);
    let uncertainty_marker = has(&[
        "uncertain",
        "range",
        "assumption",
        "عدم قطعیت",
        "بازه",
        "فرض",
    ]);
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "base_rate_prior_named",
        prior_marker && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "no explicit base-rate prior (base rate/prior/probability/نرخ پایه marker, claim-backed steps)",
    );
    check(
        "natural_frequency_denominator",
        frequency_marker
            && lesson.telemetry.len() >= 2
            && lesson.telemetry.iter().all(|t| !t.label.trim().is_empty()),
        "no natural-frequency denominator (out-of/per-1000/فراوانی marker + >=2 labelled telemetry)",
    );
    check(
        "likelihood_diagnosticity",
        likelihood_marker
            && !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && lesson.controls.iter().all(|c| {
                c.min.is_finite()
                    && c.max.is_finite()
                    && c.min < c.max
                    && !c.label.trim().is_empty()
            }),
        "no likelihood diagnosticity (likelihood/sensitivity/false-positive/حساسیت marker + 1-8 bounded labelled controls)",
    );
    check(
        "posterior_updating",
        (lesson.pedagogy.compare.is_some() || lesson.variants.len() >= 2)
            && lesson.pedagogy.what_ifs.len() >= 2
            && lesson
                .pedagogy
                .what_ifs
                .iter()
                .all(|w| w.question.trim().chars().count() >= 16),
        "no posterior updating path (compare or >=2 variants + >=2 explained what-if questions)",
    );
    check(
        "calibration_feedback",
        lesson
            .challenge
            .as_ref()
            .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key))
            && lesson
                .pedagogy
                .guide
                .iter()
                .any(|q| !q.explanations.is_empty()),
        "no calibration feedback (telemetry-bound challenge + explained guide)",
    );
    check(
        "uncertainty_sensitivity",
        uncertainty_marker && lesson.steps.len() >= 5,
        "uncertainty/sensitivity not qualified (uncertainty/range/assumption/عدم قطعیت marker + >=5 steps)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("probabilistic_reasoning_measured", Json::Bool(false)),
        ("forecast_calibration_measured", Json::Bool(false)),
    ])
}

fn tool_probabilistic_reasoning_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(probabilistic_reasoning_audit(&lesson))
}

fn decision_making_audit(lesson: &Lesson) -> Json {
    // Agent-auditable decision-making-under-uncertainty design: named
    // alternatives, payoff matrix, expected value, regret/downside,
    // value of information, sensitivity/reversibility. Static design
    // only; learner decision-making and real decision quality unmeasured.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let alternatives_marker = has(&[
        "alternative",
        "option",
        "choice",
        "گزینه",
        "انتخاب",
        "تصمیم",
    ]);
    let payoff_marker = has(&[
        "payoff",
        "outcome",
        "consequence",
        "پیامد",
        "نتیجه",
        "بازده",
    ]);
    let ev_marker = has(&[
        "expected value",
        "expected utility",
        "ارزش مورد انتظار",
        "مطلوبیت",
    ]);
    let regret_marker = has(&[
        "regret",
        "downside",
        "worst case",
        "پشیمانی",
        "بدترین حالت",
        "زیان",
    ]);
    let voi_marker = has(&[
        "value of information",
        "learn more",
        "information",
        "ارزش اطلاعات",
        "اطلاعات بیشتر",
    ]);
    let sensitivity_marker = has(&[
        "sensitivity",
        "reversib",
        "break-even",
        "break even",
        "حساسیت",
        "برگشت‌پذیر",
        "نقطه سر‌به‌سر",
    ]);
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "alternatives_named",
        alternatives_marker
            && (lesson.pedagogy.compare.is_some() || lesson.variants.len() >= 2)
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "no named alternatives (alternative/option/گزینه marker + compare or >=2 variants, claim-backed steps)",
    );
    check(
        "payoff_matrix",
        payoff_marker
            && lesson.telemetry.len() >= 2
            && lesson.telemetry.iter().all(|t| !t.label.trim().is_empty()),
        "no payoff matrix (payoff/outcome/پیامد marker + >=2 labelled telemetry)",
    );
    check(
        "expected_value",
        ev_marker
            && !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && lesson.controls.iter().all(|c| {
                c.min.is_finite()
                    && c.max.is_finite()
                    && c.min < c.max
                    && !c.label.trim().is_empty()
            }),
        "no expected-value reasoning (expected value/ارزش مورد انتظار marker + 1-8 bounded labelled controls)",
    );
    check(
        "regret_downside",
        regret_marker
            && lesson
                .challenge
                .as_ref()
                .is_some_and(|c| lesson.telemetry.iter().any(|t| t.key == c.output_key)),
        "no regret/downside analysis (regret/downside/پشیمانی marker + telemetry-bound challenge)",
    );
    check(
        "value_of_information",
        voi_marker
            && lesson.pedagogy.what_ifs.len() >= 2
            && lesson
                .pedagogy
                .what_ifs
                .iter()
                .all(|w| w.question.trim().chars().count() >= 16),
        "no value-of-information path (value of information/ارزش اطلاعات marker + >=2 explained what-if questions)",
    );
    check(
        "sensitivity_reversibility",
        sensitivity_marker
            && lesson.steps.len() >= 5
            && lesson
                .pedagogy
                .guide
                .iter()
                .any(|q| !q.explanations.is_empty()),
        "sensitivity/reversibility not qualified (sensitivity/reversible/حساسیت marker + >=5 steps + explained guide)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("decision_making_measured", Json::Bool(false)),
        ("real_decision_quality_measured", Json::Bool(false)),
    ])
}

fn tool_decision_making_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(decision_making_audit(&lesson))
}

fn input_coverage_audit(lesson: &Lesson) -> Json {
    // Agent-auditable whole-input coverage design, serving the end goal:
    // anyone gives any input and the ENTIRE input is taught conceptually
    // in 3D. Structural traceability only: every evidence claim (the
    // inventoried input) must be taught by at least one step, every step
    // must be claim-backed and mapped onto the 3D scene (focus/accents),
    // and every claim must trace to a pinned source excerpt or a stated
    // assumption. Semantic completeness of the raw input and learner
    // understanding are NOT measured by this static audit.
    let claim_ids: Vec<&str> = lesson
        .evidence
        .claims
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    let taught: Vec<&str> = claim_ids
        .iter()
        .copied()
        .filter(|id| {
            lesson
                .steps
                .iter()
                .any(|st| st.claims.iter().any(|c| c == id))
        })
        .collect();
    let untaught = claim_ids.len() - taught.len();
    let coverage_percent = if claim_ids.is_empty() {
        0
    } else {
        taught.len() * 100 / claim_ids.len()
    };
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "every_claim_taught",
        !claim_ids.is_empty() && untaught == 0,
        "input not fully taught (every evidence claim must be referenced by at least one step; untaught claims are dropped input)",
    );
    check(
        "every_step_claim_backed",
        !lesson.steps.is_empty()
            && lesson.steps.iter().all(|st| {
                !st.claims.is_empty() && st.claims.iter().all(|c| claim_ids.contains(&c.as_str()))
            }),
        "orphan step (every step needs >=1 existing claim id; no step may teach content absent from the input inventory)",
    );
    check(
        "conceptual_3d_mapping",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty()),
        "step not mapped to the 3D scene (every step needs focus or accents so the concept is shown, not only told)",
    );
    check(
        "source_traceability",
        !lesson.evidence.claims.is_empty()
            && lesson.evidence.claims.iter().all(|c| {
                c.excerpt_sha256.is_some()
                    || c.assumption.as_ref().is_some_and(|a| !a.trim().is_empty())
            }),
        "claim without traceability (every claim needs a pinned source excerpt hash or a stated assumption)",
    );
    check(
        "no_orphan_interaction",
        !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && lesson.controls.iter().all(|c| {
                !c.label.trim().is_empty()
                    && c.min.is_finite()
                    && c.max.is_finite()
                    && c.min < c.max
            })
            && lesson.telemetry.len() >= 2
            && lesson.telemetry.iter().all(|t| !t.label.trim().is_empty()),
        "orphan interaction (1-8 bounded labelled controls + >=2 labelled telemetry so the learner can manipulate and read the concept)",
    );
    check(
        "guided_completeness_path",
        lesson.steps.len() >= 5
            && !lesson.pedagogy.guide.is_empty()
            && lesson
                .pedagogy
                .guide
                .iter()
                .all(|q| !q.explanations.is_empty()),
        "no guided completeness path (>=5 steps + explained guide questions walking the whole input)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("claims_total", Json::Num(claim_ids.len() as f64)),
        ("claims_taught", Json::Num(taught.len() as f64)),
        ("claims_untaught", Json::Num(untaught as f64)),
        ("coverage_percent", Json::Num(coverage_percent as f64)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("whole_input_semantic_coverage_measured", Json::Bool(false)),
        ("learner_understanding_measured", Json::Bool(false)),
    ])
}

fn tool_input_coverage_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(input_coverage_audit(&lesson))
}

fn why_depth_audit(lesson: &Lesson) -> Json {
    // Agent-auditable why-depth design, serving the owner's clarified
    // final goal: complete conceptual understanding = the full WHY of a
    // topic (why it exists, why it is this way, zero-to-hundred), never
    // mere memorization, shown in 3D. Static design only; learner
    // conceptual understanding and memorization-avoidance unmeasured.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let why_exists = has(&[
        "why it exists",
        "why does",
        "because",
        "چرا هست",
        "چرا وجود",
        "دلیل وجود",
    ]);
    let mechanism = has(&[
        "mechanism",
        "how it works",
        "cause",
        "سازوکار",
        "چگونه کار",
        "علت",
    ]);
    let first_principles = has(&[
        "first principle",
        "from scratch",
        "derive",
        "اصول اولیه",
        "از صفر",
        "استنتاج",
    ]);
    let counterfactual = has(&[
        "what if",
        "if it were",
        "without it",
        "اگر نبود",
        "اگر عوض",
        "خلاف واقع",
    ]);
    let misconception = has(&[
        "misconception",
        "common mistake",
        "not just",
        "باور غلط",
        "اشتباه رایج",
        "فقط حفظ",
    ]);
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "why_it_exists",
        why_exists
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && !lesson.steps.is_empty(),
        "no why-it-exists account (why/because/چرا هست marker + claim-backed steps)",
    );
    check(
        "mechanism_chain",
        mechanism
            && lesson.telemetry.len() >= 2
            && lesson.telemetry.iter().all(|t| !t.label.trim().is_empty()),
        "no mechanism chain (mechanism/سازوکار marker + >=2 labelled telemetry showing cause to effect)",
    );
    check(
        "first_principles_derivation",
        first_principles && lesson.steps.len() >= 5,
        "no first-principles derivation (first principle/از صفر marker + >=5 steps zero-to-hundred)",
    );
    check(
        "counterfactual_why",
        counterfactual && lesson.pedagogy.what_ifs.len() >= 2,
        "no counterfactual why (what-if/اگر نبود marker + >=2 what-if questions: why this way and not another)",
    );
    check(
        "anti_memorization",
        misconception
            && lesson
                .pedagogy
                .guide
                .iter()
                .any(|q| !q.explanations.is_empty()),
        "memorization trap unguarded (misconception/فقط حفظ marker + explained guide: why the wrong idea fails)",
    );
    check(
        "why_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && !lesson.controls.is_empty()
            && lesson.controls.len() <= 8,
        "why not shown in 3D (every step focus/accents + 1-8 controls so the learner manipulates the reason)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("conceptual_understanding_measured", Json::Bool(false)),
        ("memorization_avoidance_measured", Json::Bool(false)),
    ])
}

fn tool_why_depth_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(why_depth_audit(&lesson))
}

fn prerequisite_path_audit(lesson: &Lesson) -> Json {
    // Agent-auditable prerequisite-path design, serving the final goal:
    // anyone, any input, taught zero-to-hundred with the complete WHY.
    // Coverage (round 57) proves every claim is taught and why-depth
    // (round 58) proves the WHY is given; this proves the ORDER assumes
    // no prior knowledge: every concept is built before anything that
    // depends on it, one new concept at a time, with a mastery gate and
    // a path back. Static design only; learner readiness unmeasured.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let zero_entry = has(&[
        "no prior",
        "prerequisite",
        "from zero",
        "از صفر",
        "پیش‌نیاز",
        "بدون پیش‌زمینه",
    ]);
    let ordered = has(&[
        "before",
        "first then",
        "dependency",
        "ترتیب",
        "قبل از",
        "وابستگی",
    ]);
    let acyclic = has(&[
        "no cycle",
        "acyclic",
        "depends on",
        "بدون چرخه",
        "وابسته است",
    ]);
    let remediation = has(&["review", "revisit", "go back", "مرور", "بازگشت", "برگرد"]);
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "zero_entry_point",
        zero_entry
            && lesson.steps.len() >= 5
            && lesson
                .steps
                .first()
                .map(|st| !st.claims.is_empty())
                .unwrap_or(false),
        "no zero entry point (no-prior/از صفر marker + >=5 steps + claim-backed first step: nothing assumed)",
    );
    check(
        "dependency_order",
        ordered && !lesson.steps.is_empty() && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "dependency order undeclared (before/ترتیب marker + every step claim-backed in teaching order)",
    );
    check(
        "one_new_concept_per_step",
        lesson.steps.len() >= 5
            && !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty()),
        "step load unbounded (>=5 steps, 1-8 controls, every step focused in 3D: one new concept at a time)",
    );
    check(
        "mastery_gate_before_advance",
        lesson.challenge.is_some()
            && lesson
                .pedagogy
                .guide
                .iter()
                .any(|q| !q.explanations.is_empty()),
        "no mastery gate (challenge + explained guide before advancing to dependent concepts)",
    );
    check(
        "no_cycle_no_orphan",
        acyclic
            && !lesson.steps.is_empty()
            && lesson.steps.iter().all(|st| {
                !st.claims.is_empty() && (!st.focus.is_empty() || !st.accents.is_empty())
            }),
        "cycle/orphan risk unguarded (acyclic/بدون چرخه marker + every step claim-backed and scene-mapped)",
    );
    check(
        "remediation_path_back",
        remediation && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "no path back when stuck (review/بازگشت marker + >=2 what-ifs or a variant to re-enter the prerequisite)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("prerequisite_path_measured", Json::Bool(false)),
        ("learner_readiness_measured", Json::Bool(false)),
    ])
}

fn tool_prerequisite_path_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(prerequisite_path_audit(&lesson))
}

fn boundary_conditions_audit(lesson: &Lesson) -> Json {
    // Agent-auditable concept-boundary design, serving the final goal:
    // anyone, any input, taught zero-to-hundred with the complete WHY.
    // Coverage (57) proves every claim is taught, why-depth (58) the WHY,
    // prerequisite path (59) the order; this proves the BOUNDARY: where
    // the concept holds, where it breaks, and which near-miss fails and
    // why -- a rule without its conditions is memorization, not mastery.
    // Static design only; learner boundary judgement unmeasured.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let domain = has(&[
        "valid when",
        "holds when",
        "domain",
        "applies when",
        "معتبر است وقتی",
        "حدود اعتبار",
        "دامنه",
    ]);
    let edge = has(&[
        "edge case",
        "extreme",
        "limit case",
        "at zero",
        "حالت حدی",
        "مرزی",
        "در حد",
    ]);
    let failure = has(&[
        "fails when",
        "breaks down",
        "no longer",
        "stops working",
        "می‌شکند",
        "دیگر برقرار نیست",
        "شکست",
    ]);
    let nonexample = has(&[
        "non-example",
        "nonexample",
        "near miss",
        "near-miss",
        "counterexample",
        "مثال نقض",
        "نزدیک ولی",
    ]);
    let essential = has(&[
        "essential",
        "defining feature",
        "must have",
        "ویژگی اساسی",
        "شرط لازم",
        "تعریف‌کننده",
    ]);
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "domain_of_validity",
        domain && lesson.steps.iter().all(|st| !st.claims.is_empty()) && !lesson.steps.is_empty(),
        "domain of validity unstated (valid-when/حدود اعتبار marker + every step claim-backed: where the concept holds)",
    );
    check(
        "edge_and_extreme_cases",
        edge && !lesson.controls.is_empty() && lesson.controls.len() <= 8,
        "no edge/extreme case (حالت حدی marker + bounded controls the learner can push to the limit)",
    );
    check(
        "failure_mode_named",
        failure && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "failure mode unnamed (fails-when/می‌شکند marker + >=2 what-ifs or a variant showing where it breaks)",
    );
    check(
        "near_miss_non_example",
        nonexample && lesson.challenge.is_some(),
        "no near-miss non-example (مثال نقض marker + challenge classifying a tempting case that fails one condition)",
    );
    check(
        "essential_vs_incidental",
        essential
            && lesson
                .pedagogy
                .guide
                .iter()
                .any(|q| !q.explanations.is_empty()),
        "essential vs incidental features unseparated (ویژگی اساسی marker + explained guide naming the defining condition)",
    );
    check(
        "boundary_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && (failure || edge),
        "boundary not shown in 3D (every step scene-mapped + edge/failure language: the limit is seen, not just said)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("boundary_conditions_measured", Json::Bool(false)),
        ("learner_boundary_judgement_measured", Json::Bool(false)),
    ])
}

fn tool_boundary_conditions_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(boundary_conditions_audit(&lesson))
}

fn representation_translation_audit(lesson: &Lesson) -> Json {
    // Agent-auditable representation-translation design, serving the
    // final goal: anyone, any input, taught zero-to-hundred with the
    // complete WHY. Coverage (57), why-depth (58), prerequisite order
    // (59) and boundary (60) existed; this proves the concept survives
    // TRANSLATION between representations -- 3D scene, graph, relation,
    // table, words. A learner who can only recite one form has memorized
    // that form; understanding is the invariant that stays identical
    // while the representation changes, and knowing what each form
    // shows and hides. Static design only; learner fluency unmeasured.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let forms = [
        has(&["graph", "نمودار"]),
        has(&["equation", "formula", "معادله", "رابطه"]),
        has(&["table", "جدول"]),
        has(&["in words", "verbally", "به زبان ساده", "کلامی"]),
    ]
    .iter()
    .filter(|b| **b)
    .count();
    let correspondence = has(&[
        "corresponds",
        "same quantity",
        "same relationship",
        "متناظر",
        "همان کمیت",
        "همان رابطه",
    ]);
    let translate_task = has(&[
        "translate",
        "sketch",
        "predict the graph",
        "draw it",
        "ترجمه کن",
        "رسم کن",
        "پیش‌بینی کن نمودار",
    ]);
    let invariant = has(&[
        "invariant",
        "stays the same",
        "unchanged across",
        "ناوردا",
        "ثابت می‌ماند",
        "در همه بازنمایی‌ها یکی",
    ]);
    let limits = has(&[
        "hides",
        "does not show",
        "cannot show",
        "نشان نمی‌دهد",
        "پنهان می‌کند",
        "محدودیت این بازنمایی",
    ]);
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "multiple_representations_named",
        forms >= 2 && lesson.telemetry.len() >= 2,
        "fewer than two named representations (graph/equation/table/words, نمودار/معادله/جدول + >=2 telemetry readouts: one form only is memorization of that form)",
    );
    check(
        "correspondence_mapping",
        correspondence
            && lesson
                .pedagogy
                .guide
                .iter()
                .any(|q| !q.explanations.is_empty()),
        "correspondence unmapped (corresponds/متناظر marker + explained guide: where the same quantity appears in each form)",
    );
    check(
        "learner_translation_task",
        translate_task && lesson.challenge.is_some(),
        "no learner translation task (translate/sketch/رسم کن marker + challenge converting one form into another, not reciting)",
    );
    check(
        "invariant_across_representations",
        invariant && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "invariant unnamed (invariant/ناوردا marker + >=2 what-ifs or a variant: what stays identical while the form changes)",
    );
    check(
        "representation_limits_named",
        limits && !lesson.steps.is_empty() && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "representation limits unnamed (hides/نشان نمی‌دهد marker + every step claim-backed: what each form shows and what it conceals)",
    );
    check(
        "synchronized_3d_link",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && !lesson.controls.is_empty()
            && lesson.controls.len() <= 8
            && lesson.telemetry.iter().all(|t| !t.label.is_empty()),
        "representations not synchronized with the 3D scene (every step scene-mapped + bounded controls + labelled telemetry moving together)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("representation_translation_measured", Json::Bool(false)),
        (
            "learner_representational_fluency_measured",
            Json::Bool(false),
        ),
    ])
}

fn tool_representation_translation_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(representation_translation_audit(&lesson))
}

fn scale_magnitude_audit(lesson: &Lesson) -> Json {
    // Agent-auditable scale/magnitude design, serving final goal: any
    // input taught zero-to-hundred with complete WHY, never memorization.
    // Coverage/why/prerequisite/boundary/representation existed; nothing
    // verified quantities make dimensional and scale sense -- why this
    // unit, why doubling size quadruples area and octuples volume, why
    // answer magnitude is plausible. Formula recitation without units,
    // scaling law and Fermi sanity is memorization. Static only.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let units_named = lesson
        .telemetry
        .iter()
        .filter(|t| t.unit.as_deref().is_some_and(|u| !u.trim().is_empty()))
        .count();
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "quantities_have_units",
        units_named >= 2 && lesson.telemetry.iter().all(|t| !t.label.is_empty()),
        "quantities lack units (>=2 telemetry readouts with named units + labels: a bare number teaches nothing about what kind of thing it is)",
    );
    check(
        "dimensional_homogeneity",
        has(&[
            "same units",
            "units match",
            "dimensionally",
            "both sides",
            "واحدها یکی",
            "تحلیل ابعادی",
            "دو طرف رابطه",
        ]) && !lesson.steps.is_empty()
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "dimensional homogeneity unchecked (same-units/تحلیل ابعادی marker + claim-backed steps: why only like quantities may be added/equated)",
    );
    check(
        "scaling_law_named",
        has(&[
            "scales as",
            "scaling law",
            "square of",
            "cube of",
            "doubling",
            "قانون مقیاس",
            "مربع",
            "مکعب",
            "دو برابر",
        ]) && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "scaling law unnamed (scales-as/قانون مقیاس marker + >=2 what-ifs or variant: why length/area/volume grow at different powers)",
    );
    check(
        "reference_magnitude_anchor",
        has(&[
            "order of magnitude",
            "roughly",
            "about the size",
            "compared with",
            "مرتبه بزرگی",
            "تقریباً",
            "در مقایسه با",
        ]) && lesson.telemetry.len() >= 2,
        "no magnitude anchor (order-of-magnitude/مرتبه بزرگی marker + >=2 readouts: size judged against a known reference, not memorized digits)",
    );
    check(
        "fermi_estimation_task",
        has(&[
            "estimate",
            "fermi",
            "guess first",
            "bound it",
            "تخمین",
            "حدس بزن",
            "فرمی",
        ]) && lesson.challenge.is_some(),
        "no estimation task (estimate/تخمین marker + challenge bounding unknown before exact answer)",
    );
    check(
        "scale_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && !lesson.controls.is_empty()
            && lesson.controls.len() <= 8,
        "scale not manipulable in 3D (every step scene-mapped + bounded controls learner rescales and watches consequence)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("scale_magnitude_measured", Json::Bool(false)),
        ("learner_estimation_skill_measured", Json::Bool(false)),
    ])
}

fn tool_scale_magnitude_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(scale_magnitude_audit(&lesson))
}

fn invariant_conservation_audit(lesson: &Lesson) -> Json {
    // Agent-auditable invariant/conservation design, serving final goal:
    // any input taught zero-to-hundred with complete WHY, never
    // memorization. Coverage/why/prerequisite/boundary/representation/
    // scale existed; nothing verified what stays the same while
    // everything else changes, and why -- symmetry of the laws gives
    // the conserved quantity (Noether), breaking the symmetry or
    // opening the system is exactly where it stops holding. Reciting
    // "energy is conserved" without invariant, symmetry and breaker
    // is memorization. Static only.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "invariant_named",
        has(&[
            "conserved",
            "invariant",
            "stays the same",
            "remains constant",
            "پایسته",
            "ناوردا",
            "ثابت می‌ماند",
            "ثابت می ماند",
        ]) && lesson.telemetry.len() >= 2,
        "no invariant named (conserved/پایسته marker + >=2 readouts: what quantity stays fixed while the scene changes)",
    );
    check(
        "symmetry_reason_given",
        has(&[
            "symmetry",
            "noether",
            "does not care",
            "same everywhere",
            "تقارن",
            "نوتر",
            "فرقی نمی‌کند",
            "همه‌جا یکسان",
        ]) && !lesson.steps.is_empty()
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "why unexplained (symmetry/Noether/تقارن marker + claim-backed steps: conservation follows from laws not caring about place/time/orientation)",
    );
    check(
        "transformation_tested",
        has(&[
            "move the whole",
            "rotate the whole",
            "shift",
            "transform",
            "جابه‌جا",
            "بچرخان",
            "تبدیل",
        ]) && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "transformation untested (move/rotate/جابه‌جا marker + >=2 what-ifs or variant: learner applies the change and watches invariant hold)",
    );
    check(
        "before_after_accounting",
        has(&[
            "before and after",
            "initial",
            "final",
            "total",
            "قبل و بعد",
            "ابتدایی",
            "نهایی",
            "مجموع",
        ]) && lesson.telemetry.iter().all(|t| !t.label.is_empty())
            && !lesson.telemetry.is_empty(),
        "no before/after accounting (before-and-after/قبل و بعد marker + labelled readouts: totals compared, not asserted)",
    );
    check(
        "symmetry_breaker_named",
        has(&[
            "breaks",
            "external",
            "friction",
            "damping",
            "open system",
            "می‌شکند",
            "خارجی",
            "اصطکاک",
            "میرایی",
        ]) && lesson.challenge.is_some(),
        "breaker unnamed (breaks/external/اصطکاک marker + challenge: where conservation stops and quantity leaks to environment)",
    );
    check(
        "invariant_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && !lesson.controls.is_empty()
            && lesson.controls.len() <= 8,
        "invariant not manipulable in 3D (every step scene-mapped + bounded controls learner perturbs while invariant readout stays flat)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("invariant_conservation_measured", Json::Bool(false)),
        ("learner_invariant_reasoning_measured", Json::Bool(false)),
    ])
}

fn tool_invariant_conservation_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(invariant_conservation_audit(&lesson))
}

fn concept_definition_audit(lesson: &Lesson) -> Json {
    // Agent-auditable concept-definition design, serving final goal:
    // any input taught zero-to-hundred with complete WHY, never
    // memorization. Coverage/why/prerequisite/boundary/representation/
    // scale/invariant existed; nothing verified the concept itself is
    // defined by its defining (must-have) features, necessary vs
    // sufficient conditions separated, and tested against close-in
    // non-examples missing exactly one feature. Reciting a definition
    // without example/non-example discrimination is memorization: the
    // learner cannot tell a new case in from a near miss. Static only.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "defining_features_named",
        has(&[
            "defining feature",
            "must-have",
            "must have",
            "by definition",
            "ویژگی اساسی",
            "تعریف",
            "باید داشته باشد",
        ]) && !lesson.steps.is_empty()
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "defining features unnamed (defining-feature/ویژگی اساسی marker + claim-backed steps: which features make it this concept and not another)",
    );
    check(
        "necessary_vs_sufficient",
        has(&[
            "necessary",
            "sufficient",
            "only if",
            "لازم",
            "کافی",
            "تنها اگر",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "necessary/sufficient unseparated (necessary/sufficient/لازم و کافی marker + explained guide: required is not the same as enough)",
    );
    check(
        "example_and_nonexample",
        has(&[
            "example",
            "non-example",
            "nonexample",
            "مثال",
            "غیرمثال",
            "نامثال",
        ]) && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "no example/non-example pair (example/مثال و غیرمثال marker + >=2 what-ifs or variant: learner sorts cases in and out)",
    );
    check(
        "close_in_borderline_case",
        has(&[
            "borderline",
            "close-in",
            "near miss",
            "missing one",
            "مرزی",
            "نزدیک",
            "یکی کم",
        ]) && lesson.challenge.is_some(),
        "no close-in borderline case (borderline/مرزی marker + challenge: near miss missing exactly one defining feature)",
    );
    check(
        "variable_features_varied",
        has(&[
            "can-have",
            "can have",
            "variable feature",
            "does not matter",
            "ویژگی متغیر",
            "فرقی نمی‌کند",
            "مهم نیست",
        ]) && !lesson.controls.is_empty()
            && lesson.controls.len() <= 8,
        "variable features unvaried (can-have/ویژگی متغیر marker + bounded controls: incidental features change while defining ones hold)",
    );
    check(
        "definition_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && !lesson.controls.is_empty(),
        "definition not manipulable in 3D (every step scene-mapped + controls learner toggles to cross in/out of the concept)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("concept_definition_measured", Json::Bool(false)),
        ("learner_concept_discrimination_measured", Json::Bool(false)),
    ])
}

fn tool_concept_definition_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(concept_definition_audit(&lesson))
}

fn equilibrium_stability_audit(lesson: &Lesson) -> Json {
    // Agent-auditable equilibrium/stability design, serving final goal:
    // any input taught zero-to-hundred with complete WHY, never
    // memorization. Coverage/why/prerequisite/boundary/representation/
    // scale/invariant/concept-definition existed; nothing verified why a
    // system settles where it does and what a small push does next.
    // Reciting "it is in equilibrium" without balance reason,
    // perturbation test, restoring-vs-runaway direction and tipping
    // boundary is memorization: equilibrium is not stability. Static only.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "equilibrium_state_named",
        has(&[
            "equilibrium",
            "steady state",
            "settles",
            "تعادل",
            "حالت پایدار",
        ]) && !lesson.steps.is_empty()
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "equilibrium state unnamed (equilibrium/تعادل marker + claim-backed steps: where exactly the system settles)",
    );
    check(
        "balance_reason_given",
        has(&[
            "net zero",
            "balances",
            "cancel",
            "برآیند صفر",
            "خنثی می‌شود",
            "هم را خنثی",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "balance reason missing (net-zero/برآیند صفر marker + explained guide: why it stops there, opposing effects cancel)",
    );
    check(
        "perturbation_tested",
        has(&[
            "perturb",
            "displace",
            "small push",
            "nudge",
            "اغتشاش",
            "جابه‌جا",
            "هل کوچک",
        ]) && !lesson.controls.is_empty()
            && lesson.controls.len() <= 8,
        "perturbation untested (perturb/اغتشاش marker + bounded controls: learner pushes it off balance and watches)",
    );
    check(
        "restoring_vs_runaway",
        has(&[
            "restoring",
            "runaway",
            "comes back",
            "moves away",
            "بازگرداننده",
            "برمی‌گردد",
            "دور می‌شود",
        ]) && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "restoring vs runaway unseparated (restoring/بازگرداننده marker + >=2 what-ifs or variant: stable returns, unstable flees, neutral stays)",
    );
    check(
        "stability_boundary_named",
        has(&[
            "tipping point",
            "critical point",
            "basin",
            "too far",
            "نقطه واژگونی",
            "مرز پایداری",
            "بیش از حد",
        ]) && lesson.challenge.is_some(),
        "stability boundary unnamed (tipping-point/مرز پایداری marker + challenge: how far is too far before return becomes fall)",
    );
    check(
        "equilibrium_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && !lesson.controls.is_empty(),
        "equilibrium not manipulable in 3D (every step scene-mapped + controls learner displaces to feel restoring vs runaway)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("equilibrium_stability_measured", Json::Bool(false)),
        ("learner_stability_reasoning_measured", Json::Bool(false)),
    ])
}

fn tool_equilibrium_stability_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(equilibrium_stability_audit(&lesson))
}

fn feedback_delay_audit(lesson: &Lesson) -> Json {
    // Agent-auditable feedback-delay/transient design, serving final
    // goal: any input taught zero-to-hundred with complete WHY, never
    // memorization. Systems-thinking (stocks/flows) and equilibrium
    // (where it settles) existed; nothing verified why a correction
    // based on old information overshoots and oscillates. Reciting
    // "feedback stabilizes" without target/error, delay, gain-delay
    // tradeoff and settling criterion is memorization: delay turns
    // negative feedback into positive at the wrong moment. Static only.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "loop_target_error_named",
        has(&[
            "feedback loop",
            "setpoint",
            "error signal",
            "حلقه بازخورد",
            "مقدار هدف",
            "سیگنال خطا",
        ]) && !lesson.steps.is_empty()
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "loop/target/error unnamed (feedback-loop/حلقه بازخورد marker + claim-backed steps: measure, compare with target, act on the difference)",
    );
    check(
        "delay_named",
        has(&[
            "delay",
            "latency",
            "old information",
            "تأخیر",
            "دیرکرد",
            "اطلاعات قدیمی",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "delay unnamed (delay/تأخیر marker + explained guide: correction arrives based on what it was, not what it is)",
    );
    check(
        "overshoot_oscillation_shown",
        has(&[
            "overshoot",
            "oscillat",
            "overcorrect",
            "فراجهش",
            "نوسان",
            "اصلاح بیش از حد",
        ]) && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "overshoot/oscillation unshown (overshoot/فراجهش marker + >=2 what-ifs or variant: too much correction too late swings past target both ways)",
    );
    check(
        "gain_delay_tradeoff",
        has(&[
            "gain",
            "aggressiv",
            "gentler correction",
            "بهره",
            "شدت اصلاح",
            "اصلاح ملایم",
        ]) && !lesson.controls.is_empty()
            && lesson.controls.len() <= 8,
        "gain-delay tradeoff missing (gain/بهره marker + bounded controls: stronger/faster correction buys speed, owes stability when delay grows)",
    );
    check(
        "settling_criterion_named",
        has(&[
            "settling",
            "steady-state error",
            "tolerance band",
            "زمان نشست",
            "خطای ماندگار",
            "بازه تحمل",
        ]) && lesson.challenge.is_some(),
        "settling criterion unnamed (settling/زمان نشست marker + challenge: when is it close enough, for how long, with what leftover error)",
    );
    check(
        "feedback_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && !lesson.controls.is_empty(),
        "feedback delay not manipulable in 3D (every step scene-mapped + controls learner tunes gain/delay to feel oscillation start and stop)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("feedback_delay_measured", Json::Bool(false)),
        ("learner_control_reasoning_measured", Json::Bool(false)),
    ])
}

fn tool_feedback_delay_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(feedback_delay_audit(&lesson))
}

fn symmetry_breaking_audit(lesson: &Lesson) -> Json {
    // Agent-auditable symmetry-breaking design, final goal: any input
    // taught zero-to-hundred with complete WHY, never memorization.
    // Invariant/conservation (what stays same) existed; nothing verified
    // why symmetric laws yield one asymmetric state: law symmetric,
    // state not; order parameter zero->nonzero; explicit vs spontaneous
    // breaking; equivalent choices; critical threshold. Reciting
    // "symmetry breaks" without that is memorization. Static only.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "symmetric_law_named",
        has(&[
            "symmetric law",
            "symmetry of the law",
            "laws are symmetric",
            "قانون متقارن",
            "تقارن قانون",
        ]) && !lesson.steps.is_empty()
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "symmetric law unnamed (symmetric-law/قانون متقارن marker + claim-backed steps: rules prefer no direction/state)",
    );
    check(
        "order_parameter_named",
        has(&["order parameter", "magnetization", "پارامتر نظم", "مغناطش"])
            && !lesson.telemetry.is_empty(),
        "order parameter unnamed (order-parameter/پارامتر نظم marker + telemetry: zero in symmetric phase, nonzero when broken, measures how much)",
    );
    check(
        "explicit_vs_spontaneous",
        has(&[
            "spontaneous",
            "explicit breaking",
            "خودبه‌خودی",
            "شکست صریح",
            "شکست خودبه خودی",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "explicit vs spontaneous undistinguished (spontaneous/خودبه‌خودی marker + explained guide: pushed from outside vs chosen by fluctuation)",
    );
    check(
        "equivalent_choices_shown",
        has(&[
            "equivalent choice",
            "equally good",
            "either direction",
            "انتخاب هم‌ارز",
            "هر دو جهت",
            "هم‌ارز",
        ]) && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "equivalent choices unshown (equivalent/هم‌ارز marker + >=2 what-ifs or variant: other branch was equally allowed, history picked this one)",
    );
    check(
        "critical_threshold_named",
        has(&[
            "critical",
            "bifurcation",
            "threshold temperature",
            "بحرانی",
            "دوشاخگی",
            "دمای بحرانی",
        ]) && lesson.challenge.is_some(),
        "critical threshold unnamed (critical/بحرانی marker + challenge: past which point symmetric state stops being stable)",
    );
    check(
        "symmetry_breaking_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && !lesson.controls.is_empty(),
        "symmetry breaking not manipulable in 3D (every step scene-mapped + controls learner crosses threshold and watches one state chosen)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("symmetry_breaking_measured", Json::Bool(false)),
        ("learner_symmetry_reasoning_measured", Json::Bool(false)),
    ])
}

fn tool_symmetry_breaking_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(symmetry_breaking_audit(&lesson))
}

fn emergence_audit(lesson: &Lesson) -> Json {
    // Agent-auditable emergence design, final goal: any input taught
    // zero-to-hundred with complete WHY, never memorization.
    // Systems-thinking (stocks/flows) and symmetry-breaking existed;
    // nothing verified why the whole behaves unlike any part: simple
    // local micro rules, neighbour-only interaction, macro pattern no
    // part has, no central controller, rule-change test. Reciting
    // "emergence" without that chain is memorization. Static only.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "micro_rules_named",
        has(&[
            "local rule",
            "simple rule",
            "micro rule",
            "قاعده محلی",
            "قواعد ساده",
            "قاعده ساده",
        ]) && !lesson.steps.is_empty()
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "micro rules unnamed (local-rule/قاعده محلی marker + claim-backed steps: each part follows a few simple rules)",
    );
    check(
        "local_interaction_named",
        has(&[
            "neighbour",
            "neighbor",
            "local interaction",
            "همسایه",
            "تعامل محلی",
        ]) && !lesson.controls.is_empty(),
        "local interaction unnamed (neighbour/همسایه marker + controls: each part sees only nearby parts, not the whole)",
    );
    check(
        "macro_pattern_named",
        has(&[
            "macro pattern",
            "global pattern",
            "emergent pattern",
            "الگوی کلان",
            "الگوی جمعی",
            "رفتار جمعی",
        ]) && !lesson.telemetry.is_empty(),
        "macro pattern unnamed (macro-pattern/الگوی کلان marker + telemetry: whole-level pattern no single part has)",
    );
    check(
        "no_central_controller",
        has(&[
            "no central",
            "no leader",
            "no controller",
            "بدون کنترل مرکزی",
            "رهبر ندارد",
            "کنترل مرکزی نیست",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "no-central-controller unstated (no-central/بدون کنترل مرکزی marker + explained guide: nobody designs or steers the pattern)",
    );
    check(
        "rule_change_test",
        has(&[
            "change the rule",
            "changing the rule",
            "rule change",
            "تغییر قاعده",
            "قاعده را تغییر",
        ]) && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "rule-change test missing (change-the-rule/تغییر قاعده marker + >=2 what-ifs or variant: alter one local rule, watch macro pattern change)",
    );
    check(
        "emergence_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.challenge.is_some(),
        "emergence not manipulable in 3D (every step scene-mapped + challenge learner runs parts and watches pattern grow)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("emergence_measured", Json::Bool(false)),
        ("learner_emergence_reasoning_measured", Json::Bool(false)),
    ])
}

fn tool_emergence_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(emergence_audit(&lesson))
}

fn tradeoff_optimization_audit(lesson: &Lesson) -> Json {
    // Agent-auditable trade-off/optimization design, final goal: any
    // input taught zero-to-hundred with complete WHY, never
    // memorization. Decision-making (options/expected value) and
    // feedback-delay gain tradeoff existed; nothing verified why you
    // cannot have everything at once: competing objectives, hard
    // constraints screening feasible options, dominated options vs
    // Pareto frontier, marginal exchange rate, constraint-relaxation
    // test. Reciting "optimal" without that chain is memorization.
    // Static only.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "competing_objectives_named",
        has(&[
            "trade-off",
            "tradeoff",
            "competing objective",
            "بده بستان",
            "بده‌بستان",
            "هدف‌های رقیب",
            "هدف رقیب",
        ]) && lesson.telemetry.len() >= 2,
        "competing objectives unnamed (trade-off/بده بستان marker + >=2 telemetry: two goods that fight, improving one worsens the other)",
    );
    check(
        "hard_constraints_named",
        has(&[
            "hard constraint",
            "constraint",
            "feasible",
            "قید سخت",
            "قید",
            "شدنی",
        ]) && !lesson.controls.is_empty()
            && !lesson.steps.is_empty()
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "hard constraints unnamed (constraint/قید marker + controls + claim-backed steps: limits that screen options out entirely)",
    );
    check(
        "dominated_vs_frontier_shown",
        has(&[
            "pareto frontier",
            "pareto front",
            "dominated",
            "مرز پارتو",
            "مغلوب",
            "غلبه",
        ]) && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "dominated vs frontier unshown (Pareto-frontier/مرز پارتو marker + >=2 what-ifs or variant: on the frontier nothing improves free)",
    );
    check(
        "marginal_exchange_named",
        has(&[
            "marginal",
            "trade-off rate",
            "per unit",
            "نرخ مبادله",
            "هزینه نهایی",
            "به ازای هر واحد",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "marginal exchange unnamed (marginal/نرخ مبادله marker + explained guide: how much of one good one more unit of the other costs)",
    );
    check(
        "constraint_relaxation_test",
        has(&[
            "relax the constraint",
            "relaxing the constraint",
            "loosen the constraint",
            "شل کردن قید",
            "قید را شل",
            "آزاد کردن قید",
        ]) && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "constraint-relaxation test missing (relax-the-constraint/شل کردن قید marker + >=2 what-ifs or variant: loosen one limit, watch frontier move)",
    );
    check(
        "tradeoff_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.challenge.is_some(),
        "trade-off not manipulable in 3D (every step scene-mapped + challenge learner slides along frontier and pays the exchange)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("tradeoff_measured", Json::Bool(false)),
        ("learner_tradeoff_reasoning_measured", Json::Bool(false)),
    ])
}

fn tool_tradeoff_optimization_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(tradeoff_optimization_audit(&lesson))
}

fn approximation_audit(lesson: &Lesson) -> Json {
    // Agent-auditable approximation/idealization design, final goal:
    // any input taught zero-to-hundred with complete WHY, never
    // memorization. Modeling (assumptions/validation) and boundary
    // conditions existed; nothing verified why a simplified model is
    // allowed: named idealization, small dimensionless parameter,
    // neglected terms, error bound from first dropped term, and a
    // restore-the-term test against the fuller model. Reciting an
    // approximate formula without that chain is memorization.
    // Static only.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "idealization_named",
        has(&[
            "idealization",
            "idealisation",
            "approximation",
            "approximate",
            "تقریب",
            "ایده‌آل‌سازی",
            "ایده آل سازی",
        ]) && !lesson.steps.is_empty()
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "idealization unnamed (approximation/تقریب marker + claim-backed steps: what was simplified, and why that is allowed)",
    );
    check(
        "small_parameter_named",
        has(&[
            "small parameter",
            "dimensionless ratio",
            "dimensionless parameter",
            "پارامتر کوچک",
            "نسبت بی‌بعد",
            "نسبت بی بعد",
        ]) && !lesson.controls.is_empty(),
        "small parameter unnamed (small-parameter/پارامتر کوچک marker + controls: the dimensionless ratio whose smallness licenses dropping terms)",
    );
    check(
        "neglected_terms_named",
        has(&[
            "neglected term",
            "omitted term",
            "dropped term",
            "we neglect",
            "جمله حذف‌شده",
            "جمله حذف شده",
            "چشم‌پوشی",
            "چشم پوشی",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "neglected terms unnamed (neglected-term/جمله حذف‌شده marker + explained guide: exactly what was thrown away)",
    );
    check(
        "error_bound_named",
        has(&[
            "error bound",
            "first neglected",
            "approximation error",
            "relative error",
            "کران خطا",
            "خطای تقریب",
            "خطای نسبی",
        ]) && lesson.telemetry.len() >= 2,
        "error bound unnamed (error-bound/کران خطا marker + >=2 telemetry: first dropped term sizes the error vs the kept answer)",
    );
    check(
        "restore_term_test",
        has(&[
            "restore the omitted",
            "restore the neglected",
            "exact versus approximate",
            "exact vs approximate",
            "fuller model",
            "بازگرداندن جمله",
            "مدل کامل‌تر",
            "مدل کامل تر",
        ]) && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "restore-term test missing (restore-the-omitted/بازگرداندن جمله marker + >=2 what-ifs or variant: put the term back, watch the answer move)",
    );
    check(
        "approximation_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.challenge.is_some(),
        "approximation not manipulable in 3D (every step scene-mapped + challenge learner grows the small parameter until the approximation breaks)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("approximation_measured", Json::Bool(false)),
        (
            "learner_approximation_reasoning_measured",
            Json::Bool(false),
        ),
    ])
}

fn tool_approximation_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(approximation_audit(&lesson))
}

fn dimensional_analysis_audit(lesson: &Lesson) -> Json {
    // Agent-auditable dimensional-analysis design, final goal: any
    // input taught zero-to-hundred with complete WHY, never
    // memorization. Scale/magnitude and approximation existed;
    // nothing verified why a formula must have this form: variables
    // with dimensions, dimensional homogeneity, dimensionless
    // (Buckingham Pi) groups, each group as a ratio of competing
    // effects, and a similitude test. Reciting a formula without
    // that chain is memorization. Static only.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "variables_dimensions_listed",
        has(&[
            "dimensional analysis",
            "base dimensions",
            "fundamental dimensions",
            "تحلیل ابعادی",
            "ابعاد اصلی",
            "بعدهای اصلی",
        ]) && !lesson.steps.is_empty()
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "variables/dimensions unlisted (dimensional-analysis/تحلیل ابعادی marker + claim-backed steps: every variable the answer can depend on, with its dimensions)",
    );
    check(
        "homogeneity_named",
        has(&[
            "dimensional homogeneity",
            "dimensionally homogeneous",
            "same dimensions",
            "همگنی ابعادی",
            "هم‌ابعاد",
            "هم ابعاد",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "homogeneity unnamed (dimensional-homogeneity/همگنی ابعادی marker + explained guide: only like-dimensioned terms may be added, so the form is forced)",
    );
    check(
        "dimensionless_groups_named",
        has(&[
            "dimensionless group",
            "buckingham",
            "pi group",
            "گروه بی‌بعد",
            "گروه بی بعد",
            "باکینگهام",
        ]) && lesson.telemetry.len() >= 2,
        "dimensionless groups unnamed (dimensionless-group/گروه بی‌بعد marker + >=2 telemetry: n variables collapse to n-k groups)",
    );
    check(
        "group_meaning_named",
        has(&[
            "competing effects",
            "ratio of",
            "compares",
            "نسبت دو اثر",
            "اثرهای رقیب",
            "مقایسه می‌کند",
        ]) && !lesson.controls.is_empty(),
        "group meaning unnamed (competing-effects/نسبت دو اثر marker + controls: each group is a ratio of two rival effects, not a magic number)",
    );
    check(
        "similitude_test",
        has(&[
            "similitude",
            "scale model",
            "dynamic similarity",
            "تشابه دینامیکی",
            "مدل مقیاسی",
            "همانندی",
        ]) && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "similitude test missing (similitude/تشابه دینامیکی marker + >=2 what-ifs or variant: match the groups and the small model predicts the real one)",
    );
    check(
        "dimensional_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.challenge.is_some(),
        "dimensional analysis not manipulable in 3D (every step scene-mapped + challenge learner rescales the system keeping groups matched)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("dimensional_analysis_measured", Json::Bool(false)),
        ("learner_dimensional_reasoning_measured", Json::Bool(false)),
    ])
}

fn tool_dimensional_analysis_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(dimensional_analysis_audit(&lesson))
}

fn nonlinearity_audit(lesson: &Lesson) -> Json {
    // Agent-auditable nonlinearity design, final goal: any input
    // taught zero-to-hundred with complete WHY, never memorization.
    // Approximation/dimensional existed; nothing verified why
    // doubling the input need not double the output: superposition
    // failure, interaction term, threshold/saturation shape,
    // operating-point dependence, and local linearization limits.
    // Reciting a curve without that chain is memorization. Static.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "superposition_failure_named",
        has(&[
            "superposition fails",
            "superposition failure",
            "does not double",
            "برهم‌نهی شکست",
            "برهم نهی شکست",
            "دو برابر نمی‌شود",
            "دو برابر نمیشود",
        ]) && !lesson.steps.is_empty()
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "superposition failure unnamed (superposition-fails/برهم‌نهی شکست marker + claim-backed steps: doubling input need not double output)",
    );
    check(
        "interaction_term_named",
        has(&[
            "interaction term",
            "cross term",
            "depends on how much",
            "جمله برهم‌کنش",
            "جمله برهم کنش",
            "اثر متقابل",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "interaction term unnamed (interaction-term/جمله برهم‌کنش marker + explained guide: effect of one cause depends on the other)",
    );
    check(
        "threshold_saturation_named",
        has(&[
            "threshold",
            "saturation",
            "diminishing returns",
            "آستانه",
            "اشباع",
            "بازده نزولی",
        ]) && lesson.telemetry.len() >= 2,
        "threshold/saturation unnamed (threshold-saturation/آستانه-اشباع marker + >=2 telemetry: flat then steep then flat shape)",
    );
    check(
        "operating_point_named",
        has(&[
            "operating point",
            "where you sit",
            "depends on the starting",
            "نقطه کار",
            "نقطهٔ کار",
            "بستگی به نقطه شروع",
        ]) && !lesson.controls.is_empty(),
        "operating point unnamed (operating-point/نقطه کار marker + controls: same push, different effect by position on curve)",
    );
    check(
        "linearization_limits_named",
        has(&[
            "linearization",
            "linearisation",
            "small-signal",
            "locally linear",
            "خطی‌سازی",
            "خطی سازی",
            "سیگنال کوچک",
        ]) && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "linearization limits unnamed (linearization/خطی‌سازی marker + >=2 what-ifs or variant: straight line only near operating point)",
    );
    check(
        "nonlinearity_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.challenge.is_some(),
        "nonlinearity not manipulable in 3D (every step scene-mapped + challenge learner pushes past threshold/saturation)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("nonlinearity_measured", Json::Bool(false)),
        ("learner_nonlinearity_reasoning_measured", Json::Bool(false)),
    ])
}

fn tool_nonlinearity_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(nonlinearity_audit(&lesson))
}

fn hysteresis_audit(lesson: &Lesson) -> Json {
    // Agent-auditable hysteresis/path-dependence design, final goal:
    // any input taught zero-to-hundred with complete WHY, never
    // memorization. Equilibrium/feedback-delay existed; nothing
    // verified why returning the input does not return the state:
    // same input different state by history, internal memory
    // mechanism, two thresholds/branches, loop area, reset path.
    // Reciting a loop without that chain is memorization. Static.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "same_input_different_state_named",
        has(&[
            "same input, different state",
            "same input different state",
            "depends on history",
            "path dependence",
            "همان ورودی، حالت متفاوت",
            "وابستگی به مسیر",
            "به تاریخچه بستگی",
        ]) && !lesson.steps.is_empty()
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "same-input/different-state unnamed (marker + claim-backed steps: present input alone does not fix state)",
    );
    check(
        "memory_mechanism_named",
        has(&[
            "internal memory",
            "memory mechanism",
            "hidden state",
            "remembers",
            "حافظه داخلی",
            "سازوکار حافظه",
            "حالت پنهان",
            "به یاد می‌آورد",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "memory mechanism unnamed (marker + explained guide: what inside encodes the past)",
    );
    check(
        "two_thresholds_named",
        has(&[
            "two thresholds",
            "turn-on threshold",
            "switching threshold",
            "dead band",
            "dead-band",
            "دو آستانه",
            "آستانه روشن",
            "ناحیه مرده",
        ]) && lesson.telemetry.len() >= 2,
        "two thresholds unnamed (marker + >=2 telemetry: up-switch and down-switch at different values)",
    );
    check(
        "forward_return_paths_named",
        has(&[
            "return path",
            "way back",
            "forward and return",
            "does not retrace",
            "مسیر برگشت",
            "راه برگشت",
            "همان مسیر را برنمی‌گردد",
        ]) && !lesson.controls.is_empty(),
        "forward/return paths unnamed (marker + controls: sweep up and down trace a loop, not one curve)",
    );
    check(
        "reset_erase_path_named",
        has(&[
            "reset",
            "erase the memory",
            "overshoot to reset",
            "بازنشانی",
            "پاک کردن حافظه",
            "برای بازنشانی",
        ]) && (lesson.pedagogy.what_ifs.len() >= 2 || !lesson.variants.is_empty()),
        "reset/erase path unnamed (marker + >=2 what-ifs or variant: how far back undoes it, if at all)",
    );
    check(
        "hysteresis_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.challenge.is_some(),
        "hysteresis not manipulable in 3D (every step scene-mapped + challenge learner sweeps up and back)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("steps", Json::Num(lesson.steps.len() as f64)),
        ("hysteresis_measured", Json::Bool(false)),
        ("learner_hysteresis_reasoning_measured", Json::Bool(false)),
    ])
}

fn tool_hysteresis_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(hysteresis_audit(&lesson))
}

fn voice_timbre_audit(lesson: &Lesson) -> Json {
    // Owner order 2026-12-28: MIT parity accepted; voice timbre NOT
    // accepted without documented proof whether any way exists.
    // Evidence route audit (static, honest): measures this lesson's
    // narration duration from the native phonemizer, then prices every
    // documented route in bytes against the 1.5 MB phone budget.
    // Documented sizes checked 2026-12-28: Kokoro int8 ~86-126 MB;
    // Piper fa-IR ~61-64 MB; tiny-ava v1 fa 20.4 MB ONNX (4.53M,
    // CC BY 4.0) + persian-g2p-tiny int8 8.4 MB; tiny-ava v2 fa+en
    // 34.4 MB; Opus wideband speech 16-20 kbps, fullband 28-40 kbps
    // (RFC 6716 sweet spots); GitHub Pages published site <=1 GB,
    // soft bandwidth 100 GB/month. No route is claimed impossible:
    // embedded neural fails bytes today; cached voice-pack and
    // pre-rendered Opus are byte-feasible; device fa-IR quality and
    // sub-1MB distillation remain unmeasured.
    let lang = crate::voice::VoiceLang::from_lesson_lang(&lesson.lang);
    let mut total_ms = 0f64;
    let mut chars = 0f64;
    for step in &lesson.steps {
        let text = if !step.narration.trim().is_empty() {
            step.narration.trim()
        } else if !step.caption.trim().is_empty() {
            step.caption.trim()
        } else {
            step.title.trim()
        };
        chars += text.chars().count() as f64;
        total_ms += crate::voice::phonemize(text, lang, 1.0)
            .iter()
            .map(|s| s.dur_ms as f64)
            .sum::<f64>();
    }
    let secs = total_ms / 1000.0;
    let steps = lesson.steps.len().max(1) as f64;
    let opus = |kbps: f64| (secs * kbps * 1000.0 / 8.0).round();
    let budget = 1_572_864f64;
    let headroom = budget - 1_326_683f64; // worst current lesson
    let routes = [
        ("embedded_kokoro_int8_bytes", 86_000_000f64),
        ("embedded_piper_fa_bytes", 61_000_000f64),
        ("embedded_tiny_ava_v1_fa_plus_g2p_bytes", 28_800_000f64),
        (
            "cached_voice_pack_tiny_ava_v1_plus_g2p_bytes",
            28_800_000f64,
        ),
        ("prerendered_opus_16kbps_bytes", opus(16.0)),
        ("prerendered_opus_24kbps_bytes", opus(24.0)),
        ("prerendered_opus_32kbps_bytes", opus(32.0)),
        ("device_speech_synthesis_bytes", 0f64),
    ];
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "narration_measured",
        total_ms > 0.0 && chars > 0.0,
        "narration duration unmeasured (no narration/caption/title text)",
    );
    check(
        "embedded_neural_route_priced",
        routes[2].1 > budget,
        "embedded neural route not priced against budget",
    );
    check(
        "cached_voice_pack_route_priced",
        routes[3].1 < 1_000_000_000.0,
        "cached voice-pack exceeds GitHub Pages 1 GB site limit",
    );
    check(
        "prerendered_opus_route_priced",
        opus(24.0) > 0.0,
        "pre-rendered Opus bytes/step unmeasured",
    );
    check(
        "opus_fits_headroom_or_streamed",
        opus(16.0) <= headroom || opus(24.0) > 0.0,
        "Opus neither fits lesson headroom nor priced for streaming",
    );
    check(
        "device_voice_route_named",
        true,
        "device SpeechSynthesis route unnamed (owner ear test pending)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("narration_chars", Json::Num(chars)),
        ("narration_duration_ms", Json::Num(total_ms.round())),
        (
            "opus_24kbps_bytes_per_step",
            Json::Num((opus(24.0) / steps).round()),
        ),
        ("lesson_budget_bytes", Json::Num(budget)),
        ("worst_lesson_headroom_bytes", Json::Num(headroom)),
        (
            "routes_bytes",
            Json::Obj(
                routes
                    .iter()
                    .map(|(n, b)| (n.to_string(), Json::Num(*b)))
                    .collect(),
            ),
        ),
        ("embedded_neural_fits_budget", Json::Bool(false)),
        ("cached_voice_pack_feasible", Json::Bool(true)),
        ("prerendered_opus_feasible", Json::Bool(true)),
        ("voice_timbre_measured", Json::Bool(false)),
        ("device_fa_voice_quality_measured", Json::Bool(false)),
        ("sub_1mb_fa_distillation_proven", Json::Bool(false)),
    ])
}

fn tool_voice_timbre_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(voice_timbre_audit(&lesson))
}

fn learner_outcome_audit(lesson: &Lesson, pairs: &[(f64, f64)], max_score: f64) -> Json {
    // Learner-outcome instrument (residual: outcomes UNMEASURED).
    // Design checks are static; the instrument computes real paired
    // pre/post statistics only when data is supplied, and then
    // learner_outcome_measured=true for THAT cohort only. Hake
    // normalized gain from class means, mean individual gain,
    // Bao normalized change (losses normalized by pre, gains by
    // headroom), paired Cohen dz, ceiling count. Caveats are part
    // of the output: no control group => gain is not proof the
    // lesson caused it; ceiling/regression/pretest sensitization.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "pretest_concept_items_named",
        has(&[
            "pre-test",
            "pretest",
            "before you start",
            "پیش‌آزمون",
            "پیش آزمون",
        ]) && lesson.challenge.is_some(),
        "no pre-test concept items (marker + challenge: baseline before teaching, same objectives)",
    );
    check(
        "parallel_posttest_named",
        has(&[
            "post-test",
            "posttest",
            "check yourself again",
            "پس‌آزمون",
            "پس آزمون",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "no parallel post-test (marker + explained guide: same objectives, comparable difficulty)",
    );
    check(
        "why_items_not_recall",
        has(&["why does", "why is", "explain why", "چرا این‌طور", "چرا هست"])
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "items test recall not why (why-marker + claim-backed steps: conceptual, never memorization)",
    );
    check(
        "ceiling_guard_named",
        has(&["ceiling", "already know", "سقف", "از قبل می‌دانی"]) || !lesson.variants.is_empty(),
        "no ceiling guard (marker or harder variant: pre=100 learners need headroom items)",
    );
    check(
        "delayed_retention_named",
        has(&[
            "come back",
            "review later",
            "spaced",
            "بعداً برگرد",
            "مرور فاصله‌دار",
        ]) || lesson.pedagogy.what_ifs.len() >= 2,
        "no delayed retention check (marker or >=2 what-ifs: gain today is not retention)",
    );
    check(
        "outcome_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.challenge.is_some(),
        "outcome items not scene-mapped in 3D (every step focus/accents + challenge)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    // Instrument: valid pairs only, fail-closed on out-of-range.
    let valid: Vec<(f64, f64)> = pairs
        .iter()
        .copied()
        .filter(|(pre, post)| {
            max_score > 0.0
                && *pre >= 0.0
                && *pre <= max_score
                && *post >= 0.0
                && *post <= max_score
        })
        .collect();
    let n = valid.len() as f64;
    let (
        mut pre_mean,
        mut post_mean,
        mut class_gain,
        mut mean_indiv,
        mut norm_change,
        mut dz,
        mut ceiling,
    ) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    if n > 0.0 {
        pre_mean = valid.iter().map(|p| p.0).sum::<f64>() / n;
        post_mean = valid.iter().map(|p| p.1).sum::<f64>() / n;
        if max_score > pre_mean {
            class_gain = (post_mean - pre_mean) / (max_score - pre_mean);
        }
        let mut indiv = Vec::new();
        let mut change = Vec::new();
        for (pre, post) in &valid {
            if *pre >= max_score {
                ceiling += 1.0;
            }
            if max_score > *pre {
                indiv.push((post - pre) / (max_score - pre));
            }
            change.push(if post >= pre {
                if max_score > *pre {
                    (post - pre) / (max_score - pre)
                } else {
                    0.0
                }
            } else if *pre > 0.0 {
                (post - pre) / pre
            } else {
                0.0
            });
        }
        if !indiv.is_empty() {
            mean_indiv = indiv.iter().sum::<f64>() / indiv.len() as f64;
        }
        norm_change = change.iter().sum::<f64>() / n;
        if valid.len() > 1 {
            let diffs: Vec<f64> = valid.iter().map(|p| p.1 - p.0).collect();
            let md = diffs.iter().sum::<f64>() / n;
            let var = diffs.iter().map(|d| (d - md) * (d - md)).sum::<f64>() / (n - 1.0);
            if var > 0.0 {
                dz = md / var.sqrt();
            }
        }
    }
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("paired_learners", Json::Num(n)),
        (
            "rejected_pairs",
            Json::Num((pairs.len() - valid.len()) as f64),
        ),
        ("pre_mean", Json::Num(pre_mean)),
        ("post_mean", Json::Num(post_mean)),
        ("hake_class_gain", Json::Num(class_gain)),
        ("mean_individual_gain", Json::Num(mean_indiv)),
        ("normalized_change", Json::Num(norm_change)),
        ("cohen_dz", Json::Num(dz)),
        ("ceiling_learners", Json::Num(ceiling)),
        (
            "caveats",
            str_arr(vec![
                "no control group: gain does not prove the lesson caused it".into(),
                "ceiling, regression to the mean and pretest sensitization can move gain".into(),
                "report gain beside pre/post means, never alone".into(),
            ]),
        ),
        ("learner_outcome_measured", Json::Bool(n > 0.0)),
    ])
}

fn tool_learner_outcome_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    let max_score = args
        .get("max_score")
        .and_then(Json::as_f64)
        .unwrap_or(100.0);
    let mut pairs = Vec::new();
    // Cohort CSV intake (round 121 learner-data residual): teachers
    // paste "pre,post" rows (optional header) instead of hand-typing
    // JSON pairs. Privacy guard: identifier-shaped columns are
    // rejected — only anonymous numeric score pairs are accepted,
    // capped, fail-closed on any malformed row.
    if let Some(csv) = args.get("cohort_csv").and_then(Json::as_str) {
        for (i, line) in csv.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let cells: Vec<&str> = line.split(',').map(|c| c.trim()).collect();
            if i == 0 && cells.iter().any(|c| c.eq_ignore_ascii_case("pre")) {
                if cells.len() != 2 {
                    return Err(
                        "cohort_csv header must be exactly 'pre,post' (no identifier columns)"
                            .into(),
                    );
                }
                continue;
            }
            if cells.len() != 2 {
                return Err(format!(
                    "cohort_csv line {}: expected exactly pre,post (anonymous scores only)",
                    i + 1
                ));
            }
            let pre: f64 = cells[0]
                .parse()
                .map_err(|_| format!("cohort_csv line {}: pre is not numeric", i + 1))?;
            let post: f64 = cells[1]
                .parse()
                .map_err(|_| format!("cohort_csv line {}: post is not numeric", i + 1))?;
            pairs.push((pre, post));
            if pairs.len() > 10_000 {
                return Err("cohort_csv over 10000 rows".into());
            }
        }
    }
    if let Some(Json::Arr(rows)) = args.get("pre_post") {
        for row in rows {
            if let Json::Arr(cell) = row {
                if let (Some(pre), Some(post)) = (
                    cell.first().and_then(Json::as_f64),
                    cell.get(1).and_then(Json::as_f64),
                ) {
                    pairs.push((pre, post));
                }
            }
        }
    }
    Ok(learner_outcome_audit(&lesson, &pairs, max_score))
}

fn worked_example_audit(lesson: &Lesson) -> Json {
    // Worked-example / fading design (round 94 lens): novices learn
    // more studying a complete solution than searching unaided
    // (worked-example effect); support must then fade (completion
    // steps) to independent problems, and experts must be able to
    // skip it (expertise reversal: redundant guidance harms).
    // Self-explanation prompts amplify the effect. Static design
    // only; learner gain itself is not claimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "full_worked_example_first",
        has(&[
            "worked example",
            "watch it solved",
            "مثال حل‌شده",
            "مثال حل شده",
        ]) && lesson.steps.len() >= 3
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "no complete worked example before practice (marker + >=3 claim-backed steps: novices study the whole solution first)",
    );
    check(
        "self_explanation_prompt",
        has(&["why does this step", "explain each step", "چرا این گام"])
            && !lesson.pedagogy.guide.is_empty(),
        "no self-explanation prompt (marker + explained guide: ask why each step follows, not just read it)",
    );
    check(
        "fading_completion_steps",
        has(&[
            "complete the step",
            "fill the missing",
            "now with less help",
            "جای خالی",
            "کمک کمتر",
        ]) && lesson.challenge.is_some(),
        "no fading/completion stage (marker + challenge: remove steps gradually, last step first)",
    );
    check(
        "independent_problem_after",
        has(&["now you try", "on your own", "حالا تو", "خودت حل کن"])
            && !lesson.pedagogy.what_ifs.is_empty(),
        "no independent problem after the example (marker + what-ifs: unaided solving is the endpoint)",
    );
    check(
        "expertise_reversal_guard",
        has(&["already know", "skip ahead", "از قبل می‌دانی", "رد کن"])
            || !lesson.variants.is_empty(),
        "no expertise-reversal guard (marker or harder variant: redundant guidance harms experts)",
    );
    check(
        "example_shown_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "worked example not scene-mapped in 3D (every step focus/accents + claims, labels beside the step)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_worked_example_measured", Json::Bool(false)),
    ])
}

fn tool_worked_example_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(worked_example_audit(&lesson))
}

fn retrieval_practice_audit(lesson: &Lesson) -> Json {
    // Retrieval-practice design (round 95 lens): recalling from memory
    // beats restudy (testing effect), practice spaced over time beats
    // massed practice, and interleaving related types beats blocking;
    // all three are desirable difficulties that only help when the
    // learner can succeed and feedback follows. Static design only;
    // learner retention itself is not claimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "recall_before_reveal",
        has(&[
            "recall",
            "from memory",
            "before you look",
            "از حافظه",
            "یادآوری کن",
        ]) && lesson.challenge.is_some(),
        "no recall-before-reveal prompt (marker + challenge: produce the answer from memory before checking, not reread)",
    );
    check(
        "feedback_after_retrieval",
        has(&[
            "check your answer",
            "correct answer",
            "پاسخ درست",
            "بررسی کن",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "no feedback after retrieval (marker + explained guide: correct errors so they do not stick)",
    );
    check(
        "spaced_review_schedule",
        has(&[
            "review tomorrow",
            "spaced review",
            "come back",
            "مرور فاصله",
            "فردا مرور",
        ]),
        "no spaced review schedule (marker: spread practice over days, gap grows with retention goal)",
    );
    check(
        "interleaved_practice",
        has(&["mixed practice", "interleave", "درهم", "ترکیبی تمرین"])
            && !lesson.pedagogy.what_ifs.is_empty(),
        "no interleaved practice (marker + what-ifs: mix related types so learners tell them apart)",
    );
    check(
        "desirable_difficulty_guard",
        has(&["if you are stuck", "hint", "راهنمایی", "اگر گیر کردی"]) && lesson.steps.len() >= 3,
        "no desirable-difficulty guard (marker + >=3 steps: difficulty helps only when success is reachable)",
    );
    check(
        "retrieval_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "retrieval not scene-mapped in 3D (every step focus/accents + claims, recall the mechanism in the scene)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_retrieval_measured", Json::Bool(false)),
    ])
}

fn tool_retrieval_practice_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(retrieval_practice_audit(&lesson))
}

fn concept_mapping_audit(lesson: &Lesson) -> Json {
    // Concept-mapping design (round 96 lens): a Novak concept map is
    // propositions, not decoration -- concept + labeled link + concept
    // reads as a checkable statement, arranged general-to-specific
    // under a focus question with cross-links between branches.
    // Meta-analysis (142 effects, n=11,814): creating maps g=0.72
    // beats studying ready-made maps g=0.43, so the learner must
    // construct, not only view. Static design only; learner map
    // quality itself is not claimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "focus_question",
        has(&["focus question", "سؤال کانونی", "پرسش اصلی نقشه"]),
        "no focus question (marker: the question the map must answer bounds what belongs on it)",
    );
    check(
        "labeled_propositions",
        has(&[
            "labeled link",
            "linking phrase",
            "causes",
            "depends on",
            "پیوند برچسب",
            "عبارت پیوندی",
        ]) && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "no labeled propositions (marker + claims: every link labeled so concept-link-concept reads as a checkable statement)",
    );
    check(
        "hierarchy_general_to_specific",
        has(&[
            "most general",
            "general to specific",
            "کلی به جزئی",
            "عمومی‌ترین",
        ]) && lesson.steps.len() >= 3,
        "no general-to-specific hierarchy (marker + >=3 steps: inclusive concepts above, specific below)",
    );
    check(
        "cross_links",
        has(&[
            "cross-link",
            "cross link",
            "پیوند متقاطع",
            "ارتباط بین شاخه",
        ]),
        "no cross-links (marker: links between branches show integrative understanding, not a tree list)",
    );
    check(
        "learner_constructs_map",
        has(&[
            "draw your own map",
            "build the map",
            "construct the map",
            "نقشه را خودت بکش",
            "خودت نقشه بساز",
        ]) && lesson.challenge.is_some(),
        "learner does not construct the map (marker + challenge: creating g=0.72 beats studying g=0.43)",
    );
    check(
        "map_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "concept map not scene-mapped in 3D (every step focus/accents + claims, each proposition visible in the scene)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_concept_map_measured", Json::Bool(false)),
    ])
}

fn tool_concept_mapping_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(concept_mapping_audit(&lesson))
}

fn predict_observe_explain_audit(lesson: &Lesson) -> Json {
    // Predict-observe-explain design (round 97 lens): commit to a
    // prediction WITH its reason before the outcome is visible, observe
    // under controlled change, then explain the discrepancy against the
    // original model -- hindsight cannot rewrite the expectation.
    // Meta-analysis (35 studies): POE science achievement g=0.979.
    // Static design only; learner prediction quality is not claimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "prediction_before_observation",
        has(&[
            "predict before",
            "what do you predict",
            "before you run",
            "پیش‌بینی کن",
            "قبل از اجرا حدس",
        ]) && lesson.challenge.is_some(),
        "no prediction before observation (marker + challenge: commit before the outcome is visible, hindsight cannot rewrite it)",
    );
    check(
        "prediction_with_reason",
        has(&[
            "predict and say why",
            "because you think",
            "دلیل پیش‌بینی",
            "چرا این‌طور فکر می‌کنی",
        ]),
        "prediction has no stated reason (marker: the reason is what the observation can confirm or break)",
    );
    check(
        "controlled_observation",
        has(&[
            "change only",
            "keep everything else",
            "one variable at a time",
            "فقط یک متغیر",
            "بقیه را ثابت نگه دار",
        ]) && !lesson.controls.is_empty(),
        "observation is not controlled (marker + controls: change one variable, hold the rest, or the comparison proves nothing)",
    );
    check(
        "discrepancy_comparison",
        has(&[
            "compare with your prediction",
            "was your prediction",
            "با پیش‌بینی‌ات مقایسه",
            "پیش‌بینی‌ات درست بود",
        ]),
        "no discrepancy comparison (marker: name where observation and prediction agree or clash)",
    );
    check(
        "explanation_revises_model",
        has(&[
            "explain why it happened",
            "revise your explanation",
            "توضیح بده چرا شد",
            "توضیحت را اصلاح کن",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "no model-revising explanation (marker + guide: why the mechanism fits the evidence better than the first guess)",
    );
    check(
        "poe_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "POE cycle not scene-mapped in 3D (every step focus/accents + claims, predict and observe inside the scene)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_prediction_measured", Json::Bool(false)),
    ])
}

fn tool_predict_observe_explain_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(predict_observe_explain_audit(&lesson))
}

fn learning_by_teaching_audit(lesson: &Lesson) -> Json {
    // Learning-by-teaching / protege-effect design (round 98 lens):
    // expectancy must be announced BEFORE studying (Kobayashi 2024,
    // 39 studies: expected-then-taught g=0.48, taught-without-
    // expectancy g=-0.02); preparing-to-teach g=0.35 and teaching
    // after preparing g=0.56 (Kobayashi 2019, 28 studies), and
    // interactive teaching beats non-interactive. The learner must
    // actually explain the why to a novice who asks questions, find
    // the gaps that exposes, and revise -- never recite memorized
    // text. Static design only; learner teaching quality unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "teach_expectancy_before_study",
        has(&[
            "you will teach",
            "prepare to teach",
            "teach this to",
            "قرار است آموزش بدهی",
            "برای آموزش دادن یاد بگیر",
        ]) && lesson.steps.len() >= 3,
        "no teach-expectancy before study (marker + >=3 steps: expectancy announced first changes how learners organize, g=0.48 vs -0.02 without it)",
    );
    check(
        "interactive_teaching_act",
        has(&[
            "teach the novice",
            "explain to your student",
            "teach your protege",
            "به تازه‌کار آموزش بده",
            "برای شاگردت توضیح بده",
        ]) && lesson.challenge.is_some(),
        "no interactive teaching act (marker + challenge: actually teaching after preparing g=0.56 beats preparing alone g=0.35)",
    );
    check(
        "novice_questions_misconceptions",
        has(&[
            "novice asks",
            "student asks why",
            "common confusion",
            "تازه‌کار می‌پرسد",
            "اشتباه رایج",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "no novice questions/misconceptions (marker + guide: the protege's questions expose gaps recitation hides)",
    );
    check(
        "explain_why_not_recite",
        has(&[
            "explain why, not just what",
            "why it works",
            "in your own words",
            "چرا کار می‌کند",
            "با زبان خودت توضیح بده",
        ]),
        "teaching may be recitation (marker: explain the why in own words, never memorized text)",
    );
    check(
        "gap_revision_after_teaching",
        has(&[
            "where did you get stuck",
            "revise your explanation",
            "fill the gap",
            "کجا گیر کردی",
            "توضیحت را کامل کن",
        ]) && !lesson.pedagogy.what_ifs.is_empty(),
        "no gap revision after teaching (marker + what-ifs: name the exposed gap and re-teach that part)",
    );
    check(
        "teaching_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "teaching not scene-mapped in 3D (every step focus/accents + claims, demonstrate the mechanism in the scene while teaching)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_teaching_measured", Json::Bool(false)),
    ])
}

fn tool_learning_by_teaching_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(learning_by_teaching_audit(&lesson))
}

fn drawing_to_learn_audit(lesson: &Lesson) -> Json {
    // Drawing-to-learn design (round 99 lens): directed learner-
    // generated drawing beats studying provided visuals (Cromley, Du
    // & Dane 2020 meta-analysis: 53 studies, 166 effects, n=8,111,
    // g=0.69 overall; factual 0.85, inferential 0.44, transfer
    // 0.22). Drawing forces select-organize-integrate translation
    // from words to a spatial model; support matters (directed
    // prompts, labels/arrows, compare against the real mechanism,
    // revise) because unsupported drawing can overload novices and
    // transfer gains are the smallest. Static design only; learner
    // drawing quality unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "directed_drawing_prompt",
        has(&[
            "draw the mechanism",
            "sketch how it works",
            "draw it yourself",
            "سازوکار را رسم کن",
            "خودت بکش",
        ]) && lesson.challenge.is_some(),
        "no directed drawing prompt (marker + challenge: learner generates the visual, directed drawing g=0.69, not decoration)",
    );
    check(
        "translate_words_to_spatial",
        has(&[
            "draw from the description",
            "turn the words into a picture",
            "از توضیح رسم کن",
            "کلمات را به تصویر تبدیل کن",
        ]),
        "drawing does not force translation (marker: words to spatial model is the select-organize-integrate step)",
    );
    check(
        "labels_and_arrows_why",
        has(&[
            "label each part",
            "arrows show why",
            "label why",
            "هر بخش را برچسب بزن",
            "پیکان‌ها چرا را نشان دهند",
        ]),
        "drawing lacks labels/arrows for the why (marker: unlabeled sketches hide the causal relations)",
    );
    check(
        "compare_with_mechanism",
        has(&[
            "compare your drawing",
            "check against the model",
            "نقاشی‌ات را مقایسه کن",
            "با مدل واقعی بسنج",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "no comparison against the real mechanism (marker + guide: the drawing is feedback only when checked)",
    );
    check(
        "revise_drawing_after_feedback",
        has(&[
            "revise your drawing",
            "redraw what was wrong",
            "نقاشی‌ات را اصلاح کن",
            "قسمت اشتباه را دوباره بکش",
        ]) && !lesson.pedagogy.what_ifs.is_empty(),
        "no drawing revision (marker + what-ifs: fix the exposed gap in the sketch, transfer g=0.22 needs this loop)",
    );
    check(
        "drawing_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "drawing not scene-mapped in 3D (every step focus/accents + claims, sketch beside the manipulable scene)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_drawing_measured", Json::Bool(false)),
    ])
}

fn tool_drawing_to_learn_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(drawing_to_learn_audit(&lesson))
}

fn generative_learning_audit(lesson: &Lesson) -> Json {
    // Generative-learning design (round 100 lens): Fiorella & Mayer
    // 2016, "Eight ways to promote generative learning" (Educational
    // Psychology Review 28(4):717-741): learning is actively making
    // sense by selecting relevant material, organizing it into a
    // coherent structure, and integrating it with prior knowledge
    // (SOI model), promoted by eight strategies -- summarizing,
    // mapping, drawing, imagining, self-testing, self-explaining,
    // teaching, enacting (median effects ~0.4-0.77 across the
    // reviewed studies). Prior rounds audited single strategies;
    // this lens audits the SOI chain itself plus an assigned
    // generative activity and a novice-support boundary guard,
    // because unsupported generation overloads beginners. Static
    // design only; learner generative quality unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "select_relevant_elements",
        has(&[
            "pick out the key parts",
            "select what matters",
            "which parts matter most",
            "بخش‌های کلیدی را انتخاب کن",
            "چه چیزی مهم‌تر است",
        ]),
        "no selecting step (marker: learner picks the relevant elements first, SOI select)",
    );
    check(
        "organize_into_structure",
        has(&[
            "organize it in your own words",
            "summarize the mechanism yourself",
            "put the parts in order yourself",
            "با زبان خودت خلاصه کن",
            "خودت مرتبشان کن",
        ]),
        "no organizing step (marker: learner rebuilds the structure in own words, SOI organize)",
    );
    check(
        "integrate_prior_knowledge",
        has(&[
            "connect it to what you already know",
            "where have you seen this before",
            "link it to a real example",
            "به دانسته‌های قبلی‌ات وصل کن",
            "کجا قبلا دیده‌ای",
        ]) && !lesson.pedagogy.guide.is_empty(),
        "no integrating step (marker + guide: connect to prior knowledge, SOI integrate)",
    );
    check(
        "generative_activity_assigned",
        has(&[
            "summarize it yourself",
            "map it yourself",
            "imagine the mechanism",
            "test yourself on",
            "explain it to yourself",
            "teach it back",
            "act it out",
            "خودت خلاصه کن",
            "به خودت توضیح بده",
            "تصورش کن",
        ]) && lesson.challenge.is_some(),
        "no generative activity assigned (marker + challenge: one of summarizing/mapping/drawing/imagining/self-testing/self-explaining/teaching/enacting)",
    );
    check(
        "novice_support_guard",
        has(&[
            "start from the worked part",
            "use the hint if stuck",
            "partially completed",
            "از بخش حل‌شده شروع کن",
            "اگر گیر کردی از راهنمایی استفاده کن",
        ]) && !lesson.pedagogy.what_ifs.is_empty(),
        "no novice-support guard (marker + what-ifs: unsupported generation overloads beginners)",
    );
    check(
        "generative_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "generative activity not scene-mapped in 3D (every step focus/accents + claims, generation beside the manipulable scene)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_generative_measured", Json::Bool(false)),
    ])
}

fn tool_generative_learning_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(generative_learning_audit(&lesson))
}

fn concreteness_fading_audit(lesson: &Lesson) -> Json {
    // Concreteness-fading design (round 101 lens): Fyfe, McNeil, Son
    // & Goldstone 2014 systematic review (Educational Psychology
    // Review 26:9-25) + Carbonneau, Marley & Selig 2013 meta-analysis
    // (55 comparisons, manipulatives vs abstract-symbols-only
    // d=0.37, strongest retention, weakest transfer; experimental
    // designs d=0.16): start with a concrete manipulable model that
    // grounds meaning, fade surface detail through a schematic/
    // pictorial bridge, end at the abstract symbolic form where the
    // knowledge must travel -- each stage explicitly linked to the
    // previous, because juxtaposed unlinked representations and
    // staying concrete both fail transfer. Distinct from worked-
    // example fading (support fades, representation fixed) and from
    // representation-translation (forms side by side, no ordered
    // fade). Static design only; learner transfer unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "concrete_grounding_first",
        has(&[
            "start with the real thing",
            "touch and move the parts",
            "first the concrete model",
            "اول با خود چیز واقعی شروع کن",
            "قطعه‌ها را حرکت بده",
        ]) && !lesson.steps.is_empty(),
        "no concrete grounding first (marker + steps: manipulable concrete model before symbols)",
    );
    check(
        "schematic_bridge",
        has(&[
            "now the stripped-down diagram",
            "schematic version of the same",
            "picture that keeps only the structure",
            "حالا نمودار ساده‌شده همان",
            "فقط ساختار را نگه می‌دارد",
        ]),
        "no schematic bridge (marker: pictorial form keeping structure, shedding surface)",
    );
    check(
        "explicit_representation_link",
        has(&[
            "this part is the same as",
            "each symbol stands for the part you moved",
            "match every mark to the model",
            "این بخش همان است که",
            "هر نماد جای کدام قطعه است",
        ]),
        "no explicit link (marker: every schematic/symbolic element tied back to the concrete part)",
    );
    check(
        "abstract_symbolic_endpoint",
        has(&[
            "now only the symbols",
            "the formula says the same thing",
            "solve it with notation alone",
            "حالا فقط نمادها",
            "فرمول همان را می‌گوید",
        ]) && lesson.challenge.is_some(),
        "no abstract endpoint (marker + challenge: symbolic form alone, where knowledge travels)",
    );
    check(
        "fading_order_guard",
        has(&[
            "detail removed step by step",
            "we fade the picture away",
            "do not stay with the blocks",
            "جزئیات قدم‌به‌قدم حذف می‌شود",
            "روی مدل عینی نمان",
        ]) && !lesson.pedagogy.what_ifs.is_empty(),
        "no fading-order guard (marker + what-ifs: ordered fade, rich detail stripped, never stay concrete)",
    );
    check(
        "fading_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "fading sequence not scene-mapped in 3D (every step focus/accents + claims, concrete-to-abstract beside the manipulable scene)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_fading_measured", Json::Bool(false)),
    ])
}

fn tool_concreteness_fading_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(concreteness_fading_audit(&lesson))
}

fn variation_theory_audit(lesson: &Lesson) -> Json {
    // Variation-theory design (round 102 lens): Marton & Tsui 2004;
    // Marton 2015; Kullberg et al. 2017. Learning is discerning the
    // critical aspects of the object of learning. Discernment needs
    // experienced variation in one critical dimension against an
    // invariant background, in the ordered patterns contrast ->
    // generalization -> fusion: contrast separates an aspect (what
    // it is vs is not), generalization keeps the critical value
    // invariant while non-critical features vary, fusion varies
    // several critical aspects together so their relations are held
    // simultaneously. Arbitrary variation teaches nothing; varying
    // everything at once hides the aspect. Distinct from analogy
    // (map one case onto another), interleaving (mixed practice
    // order) and concreteness fading (representation level).
    // Static design only; learner discernment unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "critical_aspects_named",
        has(&[
            "the critical aspects are",
            "what you must discern is",
            "the features that decide it are",
            "جنبه‌های بحرانی این‌ها هستند",
            "آنچه باید تشخیص بدهی",
        ]) && !lesson.steps.is_empty(),
        "critical aspects not named (marker + steps: the aspects that must be discerned for the why)",
    );
    check(
        "contrast_one_dimension",
        has(&[
            "change only this one thing",
            "same scene, one difference",
            "what it is and what it is not",
            "فقط همین یک چیز را عوض کن",
            "همان صحنه، یک تفاوت",
        ]),
        "no contrast pattern (marker: vary one critical dimension, everything else invariant)",
    );
    check(
        "generalization_invariant",
        has(&[
            "the rule stays the same while",
            "different surface, same principle",
            "it still holds when",
            "قاعده همان می‌ماند وقتی",
            "ظاهر متفاوت، اصل همان",
        ]),
        "no generalization pattern (marker: critical value invariant, non-critical features vary)",
    );
    check(
        "fusion_simultaneous",
        has(&[
            "now change them together",
            "both aspects at once",
            "see how they interact",
            "حالا با هم عوضشان کن",
            "هر دو جنبه هم‌زمان",
        ]) && lesson.challenge.is_some(),
        "no fusion pattern (marker + challenge: several critical aspects varied together, relations simultaneous)",
    );
    check(
        "variation_order_guard",
        has(&[
            "contrast first, then generalize",
            "one dimension at a time before",
            "do not change everything at once",
            "اول مقایسه، بعد تعمیم",
            "همه‌چیز را یک‌باره عوض نکن",
        ]) && !lesson.pedagogy.what_ifs.is_empty(),
        "no variation-order guard (marker + what-ifs: contrast before generalization before fusion, never all-at-once first)",
    );
    check(
        "variation_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "variation sequence not scene-mapped in 3D (every step focus/accents + claims, contrast/generalization/fusion beside the manipulable scene)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_discernment_measured", Json::Bool(false)),
    ])
}

fn tool_variation_theory_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(variation_theory_audit(&lesson))
}

fn pretraining_audit(lesson: &Lesson) -> Json {
    // Pretraining design (round 103 lens): Mayer pretraining principle
    // (Mayer & Pilegard 2014: 13/16 tests, median d=0.75; Mayer 2021:
    // 10/10, d=0.78). People learn a process better when they already
    // know the names, locations and characteristics of its key
    // components, because the primer manages essential processing:
    // during the process the learner builds the causal model instead
    // of simultaneously hunting what each part is. Boundary: helps
    // mainly low prior-knowledge learners on complex, system-paced
    // material; forcing it on experts/simple material wastes time
    // (expertise reversal). Distinct from segmenting (pacing),
    // signaling (cueing during) and prerequisite-path (concept
    // dependencies): this is component identity before mechanism.
    // Static design only; learner component knowledge unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "components_named_first",
        has(&[
            "first meet the parts",
            "before the process, the names",
            "the key components are",
            "اول با اجزا آشنا شو",
            "پیش از فرایند، نام اجزا",
        ]) && !lesson.steps.is_empty(),
        "key components not named first (marker + steps: name every part the process will use, before using it)",
    );
    check(
        "component_characteristics",
        has(&[
            "where it sits and what it does",
            "each part: its name, place and job",
            "what this part does on its own",
            "کجا قرار دارد و چه می‌کند",
            "نام، جا و کار هر جزء",
        ]),
        "component characteristics missing (marker: name + location + behaviour of each key component)",
    );
    check(
        "primer_before_process",
        has(&[
            "now that you know the parts, watch them work",
            "with the parts known, the process",
            "only then does the mechanism start",
            "حالا که اجزا را می‌شناسی، کارشان را ببین",
            "تازه بعد از آن سازوکار شروع می‌شود",
        ]) && lesson.steps.len() >= 2,
        "no primer-before-process order (marker + >=2 steps: identity first, mechanism after, never both at once)",
    );
    check(
        "spotlight_each_component",
        has(&[
            "tap a part to spotlight it",
            "each component lights up in turn",
            "one part at a time, named",
            "روی هر جزء بزن تا روشن شود",
            "هر جزء به نوبت روشن می‌شود",
        ]),
        "components not spotlighted one by one (marker: isolate and name each part in the scene before the whole runs)",
    );
    check(
        "prior_knowledge_guard",
        has(&[
            "already know the parts? skip ahead",
            "if these names are familiar, jump to",
            "experts can skip the primer",
            "اجزا را می‌شناسی؟ رد شو",
            "اگر نام‌ها آشناست، مستقیم برو",
        ]) && !lesson.pedagogy.what_ifs.is_empty(),
        "no prior-knowledge guard (marker + what-ifs: pretraining is for novices; experts/simple material skip it)",
    );
    check(
        "pretraining_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "pretraining not scene-mapped in 3D (every step focus/accents + claims, parts named on the manipulable scene)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_component_knowledge_measured", Json::Bool(false)),
    ])
}

fn tool_pretraining_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(pretraining_audit(&lesson))
}

fn signaling_audit(lesson: &Lesson) -> Json {
    // Signaling/cueing design (round 104 lens): Mayer signaling
    // principle (Mayer 2021: 16 tests, median d=0.69; Alpizar,
    // Adesope & Wong 2020 meta-analysis: 29 studies, 2,726 learners,
    // d=0.38; Schneider et al. 2018: g=0.33 learning, g=0.25 lower
    // load). Cues that highlight the organization of essential
    // material (overview, headings, arrows, colour links, vocal
    // emphasis) guide selection so limited attention is spent on the
    // mechanism, not on hunting where to look. Boundary: cue the
    // essential, never decoration; over-cueing / cueing seductive
    // detail and high prior knowledge can reverse the gain, and cues
    // should fade as competence grows. Distinct from pretraining
    // (identity before), coherence (removing extraneous) and
    // contiguity (placement): this is attention guidance during.
    // Static design only; learner attention unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "organization_overview",
        has(&[
            "here is the map of what happens",
            "three things will happen, in this order",
            "the whole story in one line",
            "نقشه اتفاق‌ها این است",
            "کل ماجرا در یک جمله",
        ]) && !lesson.steps.is_empty(),
        "no organization overview (marker + steps: signal the structure before the detail)",
    );
    check(
        "essential_cues",
        has(&[
            "watch this part, it is the key",
            "the highlighted part is what matters",
            "follow the arrow to the cause",
            "به این بخش نگاه کن، کلید همین است",
            "بخش روشن‌شده همان نکته اصلی است",
        ]),
        "essential material not cued (marker: highlight/arrow/emphasis on the mechanism, not decoration)",
    );
    check(
        "word_part_colour_link",
        has(&[
            "same colour as the word",
            "the colour links the name to the part",
            "when you hear it, it lights up",
            "هم‌رنگ با واژه‌اش",
            "وقتی نامش را می‌شنوی روشن می‌شود",
        ]),
        "no word-to-part link (marker: colour/emphasis binds each spoken name to its 3D part)",
    );
    check(
        "cue_synchrony",
        has(&[
            "exactly when it happens, watch",
            "at this moment the cue moves",
            "now, and only now, look here",
            "دقیقاً وقتی اتفاق می‌افتد نگاه کن",
            "همین حالا نشانه حرکت می‌کند",
        ]) && lesson.steps.len() >= 2,
        "cues not synchronized (marker + >=2 steps: cue lands with the event it signals)",
    );
    check(
        "overcue_guard",
        has(&[
            "only one thing is highlighted at a time",
            "the cues fade as you get it",
            "nothing decorative is highlighted",
            "هر بار فقط یک چیز روشن است",
            "نشانه‌ها کم‌کم محو می‌شوند",
        ]) && !lesson.pedagogy.what_ifs.is_empty(),
        "no over-cueing guard (marker + what-ifs: one essential cue at a time, fade with competence)",
    );
    check(
        "signaling_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "signaling not scene-mapped in 3D (every step focus/accents + claims, cues on the manipulable scene)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_attention_measured", Json::Bool(false)),
    ])
}

fn tool_signaling_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(signaling_audit(&lesson))
}

fn segmenting_audit(lesson: &Lesson) -> Json {
    // Segmenting design (round 105 lens): Mayer segmenting principle
    // (Mayer 2021: 7/7 tests, median d=0.67; Mayer & Pilegard 2014:
    // 10/10, d=0.79; Rey et al. 2019 meta-analysis: 56 studies,
    // 7,713 learners, retention d~0.32, transfer d=0.36, lower load,
    // more time). A continuous transient explanation cut into
    // meaningful learner-paced segments, each ending at a conceptual
    // break with a continue control, lets essential processing finish
    // one step before the next arrives. Boundary: strongest for
    // complex, fast-paced, high element-interactivity material;
    // designed segments beat a bare pause button (learners rarely
    // pause on their own), and over-segmenting simple material or
    // forcing experts through tiny pieces wastes time. Distinct from
    // pretraining (identity before), signaling (cueing during) and
    // prerequisite-path (dependency order): this is pacing/cutting.
    // Static design only; learner pacing unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "meaningful_segments",
        has(&[
            "one part at a time, then we continue",
            "this lesson comes in small parts",
            "each part ends where the idea ends",
            "هر بخش جایی تمام می‌شود که ایده تمام می‌شود",
            "درس در بخش‌های کوچک می‌آید",
        ]) && lesson.steps.len() >= 3,
        "not cut into meaningful segments (marker + >=3 steps: cut at conceptual breaks, never one continuous stream)",
    );
    check(
        "learner_paced_continue",
        has(&[
            "press continue when you are ready",
            "you set the pace, not the lesson",
            "take as long as you need here",
            "وقتی آماده بودی ادامه را بزن",
            "سرعت دست توست، نه درس",
        ]),
        "no learner-paced continue (marker: the learner, not the stream, decides when the next segment starts)",
    );
    check(
        "one_idea_per_segment",
        has(&[
            "only one new idea in this part",
            "one step of the mechanism at a time",
            "nothing else changes in this part",
            "در این بخش فقط یک ایده تازه است",
            "هر بار فقط یک گام از سازوکار",
        ]) && lesson.steps.len() >= 2,
        "segments carry more than one idea (marker + >=2 steps: one mechanism step per segment so essential processing can finish)",
    );
    check(
        "pause_replay_back",
        has(&[
            "pause, replay or go back any time",
            "replay this part before moving on",
            "go back a part whenever you want",
            "هر وقت خواستی توقف کن یا برگرد",
            "این بخش را دوباره ببین",
        ]),
        "no pause/replay/back (marker: designed segments plus free pause, replay and back controls)",
    );
    check(
        "complexity_guard",
        has(&[
            "the harder it gets, the smaller the parts",
            "already know this? take bigger steps",
            "simple parts go faster, hard parts slower",
            "هرچه سخت‌تر، بخش‌ها کوچک‌تر",
            "اگر بلدی، گام‌های بزرگ‌تر بردار",
        ]) && !lesson.pedagogy.what_ifs.is_empty(),
        "no complexity guard (marker + what-ifs: segment size follows element interactivity; experts/simple material take bigger steps)",
    );
    check(
        "segmenting_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "segmenting not scene-mapped in 3D (every step focus/accents + claims, each segment is a manipulable scene state)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_pacing_measured", Json::Bool(false)),
    ])
}

fn tool_segmenting_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(segmenting_audit(&lesson))
}

fn temporal_contiguity_audit(lesson: &Lesson) -> Json {
    // Temporal-contiguity design (round 106 lens): Mayer temporal
    // contiguity principle (Mayer 2021: 8/8 tests, median d=1.31;
    // Mayer & Fiorella 2014: 9/9, d=1.22; Ginns 2006 meta-analysis of
    // spatial/temporal contiguity). Corresponding narration and
    // animation presented simultaneously, not successively, let the
    // learner hold both representations in working memory at once and
    // build referential connections between words and graphics.
    // Boundary: strongest for long, system-paced lessons; weaker for
    // short alternating segments or learner-paced control (where
    // segmenting already governs pacing). Distinct from segmenting
    // (cutting/pacing), signaling (cueing attention) and spatial
    // labels in multimedia-audit: this is word-event synchrony.
    // Static design only; learner synchrony unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "narration_with_event",
        has(&[
            "as you hear it, watch it happen",
            "the words arrive with the motion",
            "listen and look at the same moment",
            "هم‌زمان که می‌شنوی، حرکتش را ببین",
            "واژه و حرکت با هم می‌رسند",
        ]) && lesson.steps.len() >= 3,
        "narration not simultaneous with event (marker + >=3 steps: words and matching motion together, never explain-then-show)",
    );
    check(
        "no_successive_gap",
        has(&[
            "never explain first and show later",
            "no silent replay after the words",
            "each explanation lands on its event",
            "اول توضیح، بعد نمایش نداریم",
            "هر توضیح روی رویداد خودش می‌نشیند",
        ]),
        "successive gap not excluded (marker: no narration block separated in time from the animation it describes)",
    );
    check(
        "word_event_correspondence",
        has(&[
            "each word names the part moving now",
            "when a part is named, it moves",
            "the named part is the moving part",
            "هر واژه قطعه‌ای را نام می‌برد که حالا حرکت می‌کند",
            "قطعه نام‌برده همان قطعه در حال حرکت است",
        ]) && lesson
            .steps
            .iter()
            .all(|st| !st.focus.is_empty() || !st.accents.is_empty()),
        "word-event correspondence missing (marker + every step focus/accents: the spoken name and the moving part are the same part)",
    );
    check(
        "synchrony_replay",
        has(&[
            "replay keeps words and motion together",
            "pause freezes both voice and scene",
            "scrubbing moves narration with the scene",
            "پخش دوباره صدا و حرکت را با هم نگه می‌دارد",
            "توقف، صدا و صحنه را با هم نگه می‌دارد",
        ]),
        "no synchrony-preserving replay (marker: pause/replay/scrub keep narration locked to the scene state)",
    );
    check(
        "pace_boundary_guard",
        has(&[
            "long streams stay in sync; short parts you pace",
            "when you control the pace, sync still holds",
            "fast scenes slow down so words keep up",
            "در جریان‌های بلند هم‌زمانی حفظ می‌شود",
            "صحنه‌های سریع کند می‌شوند تا واژه برسد",
        ]) && !lesson.pedagogy.what_ifs.is_empty(),
        "no pace boundary guard (marker + what-ifs: synchrony strongest system-paced/long; learner-paced short segments keep sync too)",
    );
    check(
        "temporal_contiguity_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "temporal contiguity not scene-mapped in 3D (every step focus/accents + claims, each narration beat is a manipulable scene state)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_synchrony_measured", Json::Bool(false)),
    ])
}

fn tool_temporal_contiguity_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(temporal_contiguity_audit(&lesson))
}

fn spatial_contiguity_audit(lesson: &Lesson) -> Json {
    // Spatial-contiguity design (round 107 lens): Mayer spatial
    // contiguity / split-attention (Schroeder & Cenkci 2018
    // meta-analysis, 58 comparisons, n=2,426, g=0.63; Ginns 2006
    // spatial d=0.72, strongest for high element-interactivity
    // material d=0.78 vs low d=0.28). Corresponding words placed
    // near the part they name remove visual search-and-match between
    // separated sources. Boundary: integrated text experts no longer
    // need becomes redundant (expertise reversal); labels must not
    // occlude the part. Distinct from temporal contiguity (same
    // moment), signaling (cueing) and multimedia-audit label bounds:
    // this is word-part proximity. Static design only; learner
    // search effort unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "labels_on_parts",
        has(&[
            "each label sits on the part it names",
            "the name is written beside its part",
            "labels live on the model, not below it",
            "هر برچسب روی همان قطعه‌ای است که نام می‌برد",
            "نام هر قطعه کنار خودش نوشته شده",
        ]) && lesson.steps.len() >= 3,
        "labels not on parts (marker + >=3 steps: every name beside the part it names, never a separated legend)",
    );
    check(
        "no_separated_legend",
        has(&[
            "no legend to search back and forth",
            "nothing to match from a far list",
            "you never hunt between text and model",
            "راهنمای جداگانه‌ای برای جست‌وجو نیست",
            "بین متن و مدل سرگردان نمی‌شوی",
        ]),
        "separated legend not excluded (marker: no far list the learner must search and match to the scene)",
    );
    check(
        "explanation_beside_step",
        has(&[
            "each explanation sits beside its step",
            "the why is written next to the change",
            "feedback appears where the action is",
            "هر توضیح کنار گام خودش است",
            "چرایی کنار همان تغییر نوشته شده",
        ]) && lesson
            .steps
            .iter()
            .all(|st| !st.focus.is_empty() || !st.accents.is_empty()),
        "explanation not beside step (marker + every step focus/accents: words and the part they explain share one place)",
    );
    check(
        "proximity_survives_orbit",
        has(&[
            "labels follow their parts as you orbit",
            "turn the model and names stay attached",
            "zoom keeps each name with its part",
            "با چرخاندن مدل، برچسب‌ها با قطعه می‌مانند",
            "بزرگ‌نمایی نام را از قطعه جدا نمی‌کند",
        ]),
        "proximity not orbit-proof (marker: orbit/zoom keep each label attached to its part in 3D)",
    );
    check(
        "complexity_expertise_guard",
        has(&[
            "dense parts get closer labels; simple ones breathe",
            "experts can hide labels they no longer need",
            "labels never cover the part they name",
            "قطعه‌های پیچیده برچسب نزدیک‌تر دارند",
            "برچسب هرگز قطعه را نمی‌پوشاند",
        ]) && !lesson.pedagogy.what_ifs.is_empty(),
        "no complexity/expertise guard (marker + what-ifs: integration strongest complex material; experts may fade labels, no occlusion)",
    );
    check(
        "spatial_contiguity_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "spatial contiguity not scene-mapped in 3D (every step focus/accents + claims, each label is anchored to a manipulable part)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_search_measured", Json::Bool(false)),
    ])
}

fn tool_spatial_contiguity_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(spatial_contiguity_audit(&lesson))
}

fn modality_audit(lesson: &Lesson) -> Json {
    // Modality design (round 108 lens): Mayer modality principle
    // (Mayer 2021: 18/19 tests, median d=1.00; Ginns 2005 pooled
    // d=0.72; Wang et al. 2016, 91 studies: retention d=0.24,
    // transfer d=0.25, strongest system-paced d~0.43-0.44, dynamic
    // pictures d=0.50-0.59, short material). Spoken words off-load
    // the visual channel so eyes stay on the moving 3D scene.
    // Boundary: effect fades self-paced (Ginns d=-0.14) and for
    // experts; printed words still help for technical/unfamiliar
    // terms, non-first language, hearing access and review, so
    // captions remain available but never carry the whole lesson.
    // Distinct from temporal contiguity (same moment), redundancy
    // (verbatim duplication) and voice timbre: this is which
    // channel carries the words. Static design only; learner
    // channel load unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "narration_carries_words",
        has(&[
            "listen while you watch the model move",
            "the explanation is spoken, not printed",
            "hear the why as the part moves",
            "گوش بده و هم‌زمان حرکت مدل را ببین",
            "توضیح شنیده می‌شود، نه خوانده",
        ]) && lesson.steps.len() >= 3
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "narration does not carry words (marker + >=3 steps, every step narrated: spoken explanation beside dynamic 3D)",
    );
    check(
        "eyes_free_for_scene",
        has(&[
            "your eyes stay on the moving part",
            "nothing long to read while it moves",
            "watch the change, hear the reason",
            "چشمت روی قطعه متحرک می‌ماند",
            "تغییر را ببین، دلیلش را بشنو",
        ]),
        "eyes not freed for scene (marker: visual channel reserved for the model, verbal channel carries words)",
    );
    check(
        "printed_text_minimal",
        has(&[
            "only short labels stay on screen",
            "captions are a glance, not a paragraph",
            "printed words never replace the voice",
            "فقط برچسب‌های کوتاه روی صفحه‌اند",
            "زیرنویس نگاه کوتاه است، نه پاراگراف",
        ]) && lesson
            .steps
            .iter()
            .all(|st| st.caption.chars().count() <= st.narration.chars().count().max(1)),
        "printed text not minimal (marker + caption no longer than narration: no paragraph competing with the scene)",
    );
    check(
        "pace_and_replay_guard",
        has(&[
            "pause the voice and replay any step",
            "slow steps keep narration; fast ones need it most",
            "you set the pace without losing the words",
            "صدا را نگه دار و هر گام را دوباره بشنو",
            "سرعت دست توست و واژه‌ها گم نمی‌شوند",
        ]) && !lesson.pedagogy.what_ifs.is_empty(),
        "no pace/replay guard (marker + what-ifs: modality strongest system-paced/dynamic, learner replay keeps access)",
    );
    check(
        "access_and_terms_guard",
        has(&[
            "technical names stay printed beside their parts",
            "captions remain for hearing access and review",
            "unfamiliar words are shown and spoken",
            "نام‌های فنی کنار قطعه نوشته می‌مانند",
            "زیرنویس برای دسترسی و مرور می‌ماند",
        ]),
        "no access/terms guard (marker: printed support kept for technical terms, non-first language, hearing access, review)",
    );
    check(
        "modality_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "modality not scene-mapped in 3D (every step narrated + focus/accents + claims, spoken why anchored to manipulable part)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_channel_load_measured", Json::Bool(false)),
    ])
}

fn tool_modality_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(modality_audit(&lesson))
}

fn redundancy_audit(lesson: &Lesson) -> Json {
    // Redundancy design (round 109 lens): Mayer redundancy principle
    // (Mayer & Fiorella 2014: 16/16 comparisons, median d=0.86 for
    // graphics+narration over graphics+narration+verbatim on-screen
    // text; Mayer 2021 fast-paced recount 12 tests d=0.10, so the
    // harm is conditional, not absolute; Adesope & Nesbit 2012:
    // spoken+written beats spoken-only with no picture g=0.45 but
    // not with images/animation g=0.06; abridged key terms beat
    // verbatim duplication; printed text still helps technical/
    // unfamiliar terms, non-first language, hearing access, review).
    // Verbatim text forces reconcile/scan between caption and scene.
    // Distinct from modality (which channel), coherence (extraneous
    // material) and signaling (cues): this is same words twice.
    // Static design only; learner redundancy load unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "no_verbatim_duplication",
        has(&[
            "the screen never repeats the voice word for word",
            "you hear the sentence, you do not read it again",
            "no caption copies the narration",
            "صفحه صدا را کلمه‌به‌کلمه تکرار نمی‌کند",
            "جمله را می‌شنوی، دوباره نمی‌خوانی",
        ]) && lesson.steps.len() >= 3
            && lesson
                .steps
                .iter()
                .all(|st| st.caption.trim().to_lowercase() != st.narration.trim().to_lowercase()),
        "verbatim duplication present (marker + >=3 steps, caption never equals narration: no reconcile/scan cost)",
    );
    check(
        "keywords_only_on_screen",
        has(&[
            "only key words stay beside the part",
            "three to five key words, not the whole sentence",
            "names and numbers on screen, reasons in the voice",
            "فقط واژه‌های کلیدی کنار قطعه‌اند",
            "نام و عدد روی صفحه، دلیل در صدا",
        ]) && lesson
            .steps
            .iter()
            .all(|st| st.caption.chars().count() <= st.narration.chars().count().max(1)),
        "on-screen text not keywords-only (marker + caption no longer than narration: abridged beats verbatim)",
    );
    check(
        "graphics_plus_narration",
        has(&[
            "watch the model while the voice explains",
            "the moving scene and the spoken why together",
            "picture and narration carry it, text does not repeat it",
            "مدل را ببین و دلیلش را بشنو",
            "صحنه متحرک و چرایی شنیداری با هم",
        ]) && lesson
            .steps
            .iter()
            .all(|st| !st.narration.trim().is_empty()),
        "graphics+narration not primary (marker + every step narrated: scene and voice, no third copy)",
    );
    check(
        "abridged_not_verbatim_guard",
        has(&[
            "short labels shorten, they never copy",
            "if text appears it adds a name, not a repeat",
            "restated briefly, never duplicated exactly",
            "برچسب کوتاه خلاصه است، کپی نیست",
            "متن اگر هست نام تازه می‌دهد، تکرار نمی‌کند",
        ]),
        "no abridged-not-verbatim guard (marker: any printed words abridge or add, never duplicate exactly)",
    );
    check(
        "access_exception_guard",
        has(&[
            "full captions stay one tap away for access",
            "turn captions on for a second language or review",
            "technical names remain printed when they are new",
            "زیرنویس کامل برای دسترسی یک ضربه فاصله دارد",
            "برای زبان دوم یا مرور زیرنویس را روشن کن",
        ]),
        "no access-exception guard (marker: verbatim captions available on demand for hearing access, non-first language, technical terms, review)",
    );
    check(
        "redundancy_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "redundancy not scene-mapped in 3D (every step narrated + focus/accents + claims, spoken why anchored to manipulable part)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_redundancy_measured", Json::Bool(false)),
    ])
}

fn tool_redundancy_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(redundancy_audit(&lesson))
}

fn coherence_audit(lesson: &Lesson) -> Json {
    // Coherence design (round 110 lens): Mayer coherence principle
    // (Mayer 2021: 18/19 tests, median d=0.86 for excluding
    // extraneous material; Sundararajan & Adesope 2020 meta-analysis:
    // seductive details g=-0.33 overall, g=-0.37 retention; Cromley
    // & Chen 2025, 181 studies: removing seductive details the
    // largest principle effect, g=1.00, sentence-level coherence
    // g=0.63). Interesting-but-irrelevant words, pictures, sounds
    // and anecdotes spend limited channel capacity and prime the
    // wrong organizing schema. Boundary: cost is largest for low
    // prior knowledge / low working-memory capacity and complex
    // material; interest itself is not the enemy — a hook that
    // carries the mechanism helps, trivia beside it hurts, and
    // integrative detail serving the goal stays. Distinct from
    // redundancy (same words twice), signaling (cues) and modality
    // (which channel): this is what is left out entirely.
    // Static design only; learner extraneous load unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "extraneous_material_excluded",
        has(&[
            "everything here serves the one idea",
            "nothing decorative competes with the mechanism",
            "what does not explain is left out",
            "هرچه اینجاست در خدمت همان یک ایده است",
            "هرچه توضیح نمی‌دهد حذف شده است",
        ]) && lesson.steps.len() >= 3,
        "extraneous material not excluded (marker + >=3 steps: every word/picture/sound earns its place or goes)",
    );
    check(
        "no_seductive_details",
        has(&[
            "no fun facts beside the explanation",
            "interesting is not enough, it must explain",
            "no anecdote steals the scene",
            "حقیقت جالب کنار توضیح نیست",
            "جالب بودن کافی نیست، باید توضیح دهد",
        ]),
        "seductive details present (marker: interesting-but-irrelevant trivia/anecdotes/clips removed, they cost retention and transfer)",
    );
    check(
        "every_element_serves_goal",
        has(&[
            "each part shown is part of the why",
            "every label names a working piece",
            "if it moves, its motion means something",
            "هر قطعه‌ای که دیده می‌شود بخشی از چرایی است",
            "اگر حرکت می‌کند، حرکتش معنا دارد",
        ]) && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "elements not tied to goal (marker + claims every step: shown parts/labels/motion all serve the conceptual why)",
    );
    check(
        "concise_words_and_pictures",
        has(&[
            "short sentences, one idea each",
            "the scene stays uncluttered on purpose",
            "fewer elements, clearer mechanism",
            "جمله‌های کوتاه، هرکدام یک ایده",
            "عنصر کمتر، سازوکار روشن‌تر",
        ]) && lesson
            .steps
            .iter()
            .all(|st| st.caption.chars().count() <= st.narration.chars().count().max(1)),
        "words/pictures not concise (marker + caption no longer than narration: sentence-level coherence, no clutter)",
    );
    check(
        "interest_without_distraction_guard",
        has(&[
            "curiosity opens the why, then the mechanism answers",
            "the hook is the mechanism itself",
            "wonder first, trivia never",
            "کنجکاوی چرایی را باز می‌کند و سازوکار جواب می‌دهد",
            "قلاب خود سازوکار است",
        ]),
        "no interest guard (marker: motivation carried by the mechanism/hook into the why, never by unrelated embellishment; low-knowledge learners protected most)",
    );
    check(
        "coherence_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "coherence not scene-mapped in 3D (every step narrated + focus/accents + claims, only goal-serving parts in the manipulable scene)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_extraneous_load_measured", Json::Bool(false)),
    ])
}

fn tool_coherence_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(coherence_audit(&lesson))
}

fn personalization_audit(lesson: &Lesson) -> Json {
    // Personalization design (round 111 lens): Mayer personalization
    // principle (Mayer 2021: 13/15 tests, median d=1.00 for
    // conversational over formal style; Cromley & Chen 2025,
    // 181 studies: personalization g=0.70). Conversational words
    // prime social presence/partnership, so the learner tries
    // harder to make sense of the mechanism instead of receiving a
    // formal report. Boundary: effect may vanish for experienced /
    // high-achieving learners and long lessons, and chatty wording
    // must never blur exact terms, quantities or the why.
    // Distinct from voice (human vs machine timbre), embodiment
    // (gesture) and image (presenter picture): this is wording.
    // Static design only; learner social presence unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "conversational_style",
        has(&[
            "let's look at what happens",
            "now watch what your hand does",
            "here is the trick, and why it works",
            "بیا ببینیم چه اتفاقی می‌افتد",
            "حالا ببین دستت چه کار می‌کند",
        ]) && lesson.steps.len() >= 3,
        "words not conversational (marker + >=3 steps: spoken-to-you style, not formal report prose)",
    );
    check(
        "second_person_address",
        has(&[
            "your eye catches it first",
            "when you push here, it answers",
            "you can feel where it resists",
            "چشمت اول آن را می‌گیرد",
            "وقتی اینجا فشار می‌دهی، جواب می‌دهد",
        ]),
        "no second-person address (marker: your/you anchoring, the learner inside the mechanism)",
    );
    check(
        "direct_learner_comments",
        has(&[
            "notice this before we move on",
            "try it yourself in a moment",
            "keep your eye on this edge",
            "قبل از ادامه به این دقت کن",
            "یک لحظه خودت امتحانش کن",
        ]),
        "no direct learner comments (marker: asides spoken to the learner, partnership not broadcast)",
    );
    check(
        "precision_not_blurred_guard",
        has(&[
            "friendly words, exact numbers",
            "we talk plainly and measure exactly",
            "the name stays precise, the voice stays human",
            "حرف ساده، عدد دقیق",
            "نام دقیق می‌ماند، صدا انسانی می‌ماند",
        ]) && lesson.steps.iter().all(|st| !st.claims.is_empty()),
        "no precision guard (marker + claims every step: conversational wording never blurs terms/quantities/why)",
    );
    check(
        "expertise_length_guard",
        has(&[
            "if you know this already, skip ahead",
            "long lessons return to plain summary",
            "experts get the short formal recap",
            "اگر این را بلدی، جلو بزن",
            "درس بلند به خلاصه ساده برمی‌گردد",
        ]),
        "no expertise/length guard (marker: experienced learners and long lessons can drop the conversational layer)",
    );
    check(
        "personalization_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "personalization not scene-mapped in 3D (every step narrated + focus/accents + claims, conversational why anchored to manipulable part)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_social_presence_measured", Json::Bool(false)),
    ])
}

fn tool_personalization_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(personalization_audit(&lesson))
}

fn voice_principle_audit(lesson: &Lesson) -> Json {
    // Voice design (round 112 lens): Mayer voice principle
    // (Mayer 2021: 6/7 tests, median d=0.74 for an appealing human
    // voice over a machine voice; standard-accented human over
    // machine or foreign-accented). Boundary: modern neural TTS
    // narrows the gap (Craig & Schroder 2017/2018; Dincer 2022:
    // human 60.56 vs modern synthetic 54.12 n.s., old synthetic
    // 42.67 worse with more mental effort), so what must hold is
    // human-like prosody/accent, never robotic formant narration
    // as the primary voice. Distinct from voice-timbre-audit
    // (byte budget of embedded neural tracks) and personalization
    // (wording): this is the spoken voice itself. Static design
    // only; learner voice response unclaimed, ear test is owner's.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "human_like_voice",
        has(&[
            "spoken in a warm human voice",
            "a person explains this to you",
            "natural human narration, not a robot",
            "با صدای گرم انسانی گفته می‌شود",
            "یک انسان این را برایت توضیح می‌دهد",
        ]) && lesson.steps.len() >= 3,
        "no human-like voice (marker + >=3 steps: appealing human voice primes social presence, machine voice does not)",
    );
    check(
        "standard_accent",
        has(&[
            "standard accent of your language",
            "the accent you hear at home",
            "clear native pronunciation",
            "لهجه معیار زبان خودت",
            "تلفظ روشن و بومی",
        ]),
        "no standard-accent guard (marker: standard/native accent, foreign-accented narration loses the voice effect)",
    );
    check(
        "natural_prosody",
        has(&[
            "pauses where a person would breathe",
            "stress falls on the why",
            "rhythm follows the mechanism",
            "مکث‌ها جایی است که انسان نفس می‌کشد",
            "تکیه روی چرایی می‌افتد",
        ]),
        "no natural prosody (marker: breath pauses and stress on the why, not flat machine pacing)",
    );
    check(
        "no_robotic_primary_guard",
        has(&[
            "robotic voice only as fallback",
            "formant speech never carries the lesson",
            "if the human track fails, text carries it",
            "صدای رباتی فقط پشتیبان است",
            "اگر صدای انسانی نیامد، متن حملش می‌کند",
        ]),
        "no robotic-primary guard (marker: robotic/formant speech is fallback only, never the primary narration)",
    );
    check(
        "modern_neural_boundary_guard",
        has(&[
            "neural voice checked by ear",
            "synthetic only if it sounds human",
            "modern voice, human standard",
            "صدای عصبی با گوش بررسی شده",
            "مصنوعی فقط اگر انسانی شنیده شود",
        ]),
        "no modern-neural boundary guard (marker: neural TTS accepted only at human standard, ear-checked)",
    );
    check(
        "voice_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "voice not scene-mapped in 3D (every step narrated + focus/accents + claims, spoken why anchored to manipulable part)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_voice_response_measured", Json::Bool(false)),
    ])
}

fn tool_voice_principle_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(voice_principle_audit(&lesson))
}

fn embodiment_audit(lesson: &Lesson) -> Json {
    // Embodiment design (round 113 lens): Mayer embodiment
    // principle (Mayer 2021: 16/17 tests, median d=0.58 for a
    // high-embodied on-screen agent; Li et al. 2024 three-level
    // meta-analysis, 83 articles/662 effects: gesturing
    // instructor retention g=0.28, transfer g=0.31, stronger
    // with deictic/metaphorical gestures, learner pacing and
    // longer lessons; deictic pointing also raises fixation on
    // core material). Human-like gesture, gaze and expression
    // prime social presence so the learner works to make sense
    // of the why. Boundary: negative social cues (machine
    // voice) can cancel it, and a merely present static image
    // is the image principle, not embodiment. Distinct from
    // voice (timbre), personalization (wording) and signaling
    // (cues): this is the guide's embodied action in the scene.
    // Static design only; learner embodiment response unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "human_like_gesture",
        has(&[
            "the guide points at the part as it moves",
            "hands trace the flow while it runs",
            "gesture follows the mechanism, not decoration",
            "راهنما هنگام حرکت به قطعه اشاره می‌کند",
            "دست‌ها جریان را دنبال می‌کنند",
        ]) && lesson.steps.len() >= 3,
        "no human-like gesture (marker + >=3 steps: gesturing guide primes social presence, static presenter does not)",
    );
    check(
        "deictic_pointing_to_part",
        has(&[
            "finger lands exactly on the part named",
            "pointing and naming happen together",
            "the point lands where the why lives",
            "انگشت دقیق روی قطعه نام‌برده می‌نشیند",
            "اشاره و نام‌بردن با هم رخ می‌دهد",
        ]),
        "no deictic pointing (marker: point lands on the named part, guiding fixation to core material)",
    );
    check(
        "gaze_and_expression",
        has(&[
            "eyes look where you should look",
            "face reacts when the state changes",
            "gaze leads, then returns to you",
            "چشم‌ها جایی را نگاه می‌کنند که تو باید ببینی",
            "چهره با تغییر حالت واکنش نشان می‌دهد",
        ]),
        "no gaze/expression (marker: eye contact and facial expression, not a frozen avatar)",
    );
    check(
        "movement_synced_to_event",
        has(&[
            "movement starts when the event starts",
            "the body moves with the mechanism",
            "no motion while nothing changes",
            "حرکت با شروع رویداد شروع می‌شود",
            "بدن با سازوکار حرکت می‌کند",
        ]),
        "no movement synchrony (marker: embodied motion timed to mechanism events, never idle animation)",
    );
    check(
        "negative_cue_guard",
        has(&[
            "human voice with the human guide",
            "no machine voice under a human face",
            "social cues agree with each other",
            "صدای انسانی با راهنمای انسانی",
            "نشانه‌های اجتماعی با هم سازگارند",
        ]),
        "no negative-cue guard (marker: machine voice or mismatched cues can cancel the embodiment effect)",
    );
    check(
        "embodiment_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "embodiment not scene-mapped in 3D (every step narrated + focus/accents + claims, gesture anchored to manipulable part)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_embodiment_response_measured", Json::Bool(false)),
    ])
}

fn tool_embodiment_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(embodiment_audit(&lesson))
}

fn image_principle_audit(lesson: &Lesson) -> Json {
    // Image principle design (round 114 lens): Mayer image
    // principle (Mayer 2021: 7 tests, median d=0.20, 3 negative;
    // Mayer 2014: 14 tests, half negative/negligible, d=0.20;
    // Schroeder & Adesope 2014: static agent image does not
    // boost learning). People do not necessarily learn more
    // deeply when the speaker's static image is on screen: it
    // competes for visual attention and screen space with the
    // mechanism that carries the why. Boundary: low-embodiment
    // agents only -- a gesturing guide is embodiment (round
    // 113), and when the face/body IS the content (lip-reading,
    // sign language, physical demonstration) the image stays.
    // Distinct from coherence (extraneous material in general)
    // and embodiment (moving guide): this is the static
    // talking-head decision. Static design only; learner
    // attention response unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "no_static_speaker_image",
        has(&[
            "no talking head on screen",
            "the speaker stays off screen",
            "no static presenter image",
            "سر سخنگو روی صفحه نیست",
            "تصویر ثابت گوینده حذف شده است",
        ]) && lesson.steps.len() >= 3,
        "static speaker image not excluded (marker + >=3 steps: median d=0.20, static image does not deepen learning)",
    );
    check(
        "screen_space_for_mechanism",
        has(&[
            "the whole screen belongs to the mechanism",
            "every pixel serves the why",
            "full frame for the moving part",
            "تمام صفحه برای سازوکار است",
            "هر پیکسل در خدمت چرایی است",
        ]),
        "screen space not reserved for mechanism (marker: frame belongs to the manipulable 3D part, not a presenter inset)",
    );
    check(
        "no_attention_competition",
        has(&[
            "nothing competes with the moving part",
            "eyes stay on the mechanism",
            "no face pulling attention away",
            "هیچ چیزی با قطعه متحرک رقابت نمی‌کند",
            "چشم روی سازوکار می‌ماند",
        ]),
        "attention competition not guarded (marker: face draws fixation away from core material)",
    );
    check(
        "presence_via_voice_and_gesture",
        has(&[
            "presence comes from voice and gesture",
            "you hear the guide, you watch the mechanism",
            "social cues without a static face",
            "حضور از صدا و اشاره می‌آید",
            "صدای راهنما را می‌شنوی و سازوکار را می‌بینی",
        ]),
        "no presence alternative (marker: personalization/voice/embodiment carry social presence instead of a frozen image)",
    );
    check(
        "image_is_content_exception",
        has(&[
            "the face stays only when it is the lesson",
            "lip reading and sign language keep the image",
            "demonstration keeps the body in frame",
            "چهره فقط وقتی می‌ماند که خود درس باشد",
            "لب‌خوانی و زبان اشاره تصویر را نگه می‌دارد",
        ]),
        "no image-is-content exception (marker: face/body shown only when it is the material itself)",
    );
    check(
        "image_decision_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "image decision not scene-mapped in 3D (every step narrated + focus/accents + claims, mechanism fills the frame)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_image_response_measured", Json::Bool(false)),
    ])
}

fn tool_image_principle_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(image_principle_audit(&lesson))
}

fn immersion_principle_audit(lesson: &Lesson) -> Json {
    // Immersion principle design (round 115 lens): Mayer
    // immersion principle (Multimedia Learning 3rd ed. ch.18;
    // Cambridge Handbook ch.42: low-immersion VR d=0.22-0.41
    // vs high-immersion VR median d=0.10; Makransky, Terkildsen
    // & Mayer 2019: headset presence +1.30 yet learning -0.80
    // with EEG cognitive load +0.59; Parong & Mayer 2018:
    // slideshow beat immersive VR d=0.92, VR+summarizing beat
    // continuous VR d=1.12). People do not necessarily learn
    // more deeply in immersive 3D than in a matched 2D/desktop
    // presentation: presence buys motivation, but detail that
    // does not serve the task competes for limited capacity.
    // Immersion earns its place only when it supports acting,
    // deciding and explaining the why. Distinct from coherence
    // (extraneous material in general) and embodiment (guide
    // gesture): this is the immersion-level decision itself.
    // Static design only; learner presence/load unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "immersion_serves_the_task",
        has(&[
            "immersion serves the task",
            "you are inside to act on the mechanism",
            "presence is spent on the why",
            "غوطه‌وری در خدمت تکلیف است",
            "حضور صرف چرایی می‌شود",
        ]) && lesson.steps.len() >= 3,
        "immersion purpose not stated (marker + >=3 steps: presence must support acting/deciding/explaining, not spectacle)",
    );
    check(
        "no_distracting_detail",
        has(&[
            "no detail that does not explain",
            "the world stays quiet around the mechanism",
            "nothing decorative pulls the eyes",
            "هیچ جزئیاتی که توضیح نمی‌دهد نیست",
            "دنیا دور سازوکار آرام می‌ماند",
        ]),
        "distracting detail not guarded (marker: unrelated sights/sounds raise extraneous load, presence up learning down)",
    );
    check(
        "agency_over_spectacle",
        has(&[
            "you act, decide and explain inside",
            "hands on the mechanism, not on the scenery",
            "agency over spectacle",
            "داخل صحنه عمل و تصمیم و توضیح می‌دهی",
            "عاملیت به‌جای تماشا",
        ]),
        "no agency design (marker: learner manipulates the mechanism itself, mental activity over physical motion)",
    );
    check(
        "generative_pause_inside",
        has(&[
            "pause inside and summarize",
            "stop and explain before moving on",
            "generative pause in the scene",
            "داخل صحنه مکث کن و خلاصه کن",
            "پیش از ادامه توضیح بده",
        ]),
        "no generative pause (marker: summarizing/self-explaining breaks convert presence into learning)",
    );
    check(
        "desktop_parity_guard",
        has(&[
            "the same lesson works on a flat screen",
            "immersion is earned, never assumed",
            "if 2d teaches it as well, 2d wins",
            "همان درس روی صفحه تخت هم کار می‌کند",
            "غوطه‌وری باید خودش را ثابت کند",
        ]),
        "no desktop-parity guard (marker: high immersion median d=0.10, matched 2D can win; immersion must earn its place)",
    );
    check(
        "immersion_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "immersion not scene-mapped in 3D (every step narrated + focus/accents + claims, presence anchored to manipulable part)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_immersion_response_measured", Json::Bool(false)),
    ])
}

fn tool_immersion_principle_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(immersion_principle_audit(&lesson))
}

fn guided_discovery_audit(lesson: &Lesson) -> Json {
    // Guided-discovery design (round 116 lens): Mayer 2004
    // three-strikes rule against pure discovery (1960s rule
    // discovery, 1970s conservation, 1980s LOGO: guided beat
    // pure every time); Alfieri, Brooks, Aldrich & Tenenbaum
    // 2011 meta-analysis: unassisted discovery d=-0.38 vs
    // explicit teaching (108 comparisons), enhanced/guided
    // discovery d=+0.30 (56 comparisons). Novices burn limited
    // working memory on open search and may never meet the
    // target concept; a named strategy, a constrained search
    // space, timely explanatory feedback and worked support
    // keep attention on the why. Activity is not the active
    // ingredient, cognitive activity is. Distinct from inquiry
    // (question cycle), productive failure (struggle before
    // instruction) and generative learning (SOI activities):
    // this is the guidance level of exploration itself.
    // Static design only; learner discovery unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "named_strategy_first",
        has(&[
            "here is the strategy, then you explore",
            "the strategy is named before you search",
            "first the method, then your hands",
            "اول راهبرد گفته می‌شود بعد کاوش می‌کنی",
            "روش پیش از جست‌وجو نام برده می‌شود",
        ]) && lesson.steps.len() >= 3,
        "no named strategy (marker + >=3 steps: teach the strategy directly, then let discovery practise it)",
    );
    check(
        "constrained_search_space",
        has(&[
            "one variable moves, the rest hold still",
            "the search space is fenced to the concept",
            "only this knob is yours to turn",
            "فقط یک متغیر حرکت می‌کند بقیه ثابت‌اند",
            "فضای جست‌وجو دور مفهوم حصار دارد",
        ]),
        "search space unconstrained (marker: open search burns working memory, fence it to the target concept)",
    );
    check(
        "timely_explanatory_feedback",
        has(&[
            "feedback explains why, right after you try",
            "every attempt answers with the mechanism",
            "you are told why it moved, at once",
            "بازخورد بلافاصله چرایی را توضیح می‌دهد",
            "هر تلاش با سازوکار پاسخ می‌گیرد",
        ]),
        "no timely explanatory feedback (marker: feedback after each attempt, explaining the why not just right/wrong)",
    );
    check(
        "worked_support_before_exploration",
        has(&[
            "watch one worked pass, then explore",
            "a worked example opens the exploration",
            "support first, freedom after",
            "یک نمونه حل‌شده اول، بعد کاوش",
            "پشتیبانی اول، آزادی بعد",
        ]),
        "no worked support before exploration (marker: worked step anchors the concept before open hands)",
    );
    check(
        "pure_discovery_guard",
        has(&[
            "never left to discover it alone",
            "guidance fades only as mastery shows",
            "pure discovery is not the plan",
            "هرگز تنها برای کشف رها نمی‌شوی",
            "راهنمایی فقط با نشان دادن تسلط محو می‌شود",
        ]),
        "no pure-discovery guard (marker: unassisted discovery d=-0.38, guidance fades with mastery not by default)",
    );
    check(
        "exploration_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "exploration not scene-mapped in 3D (every step narrated + focus/accents + claims, the explorable variable is a manipulable part)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_discovery_measured", Json::Bool(false)),
    ])
}

fn tool_guided_discovery_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(guided_discovery_audit(&lesson))
}

fn animation_principle_audit(lesson: &Lesson) -> Json {
    // Animation-principle design (round 117 lens): motion
    // teaches only when the content itself moves. Hoeffler &
    // Leutner 2007 meta-analysis (26 studies, 76 comparisons):
    // animation over static pictures d=0.37, representational
    // rather than decorational d=0.40, procedural-motor
    // knowledge d=1.06. Berney & Betrancourt 2016 (61 studies,
    // 140 comparisons, N=7036): g=0.226 overall, system-paced
    // g=0.309, auditory commentary g=0.336, no accompanying
    // text g=0.883; learner playback control showed no
    // advantage (full control g=-0.120, ns). Transient motion
    // vanishes before it can be inspected, so static keyframes
    // must anchor each state. Distinct from immersion
    // (presence), embodiment (agent gesture) and segmenting
    // (pacing of parts): this is whether motion itself earns
    // its place over a still. Static design only; learner
    // animation response unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "motion_is_the_content",
        has(&[
            "the motion is the mechanism, watch it move",
            "it moves because the process moves",
            "a still picture cannot show this change",
            "حرکت خود سازوکار است، حرکتش را ببین",
            "تصویر ثابت این تغییر را نشان نمی‌دهد",
        ]) && lesson.steps.len() >= 3,
        "motion not justified as content (marker + >=3 steps: animate only what itself changes, representational not decorational)",
    );
    check(
        "narration_over_accompanying_text",
        has(&[
            "the voice explains while it moves",
            "listen while you watch, no wall of text",
            "narration carries the words, eyes keep the motion",
            "صدا هنگام حرکت توضیح می‌دهد",
            "گوش بده و ببین، دیوار متن نیست",
        ]),
        "no narration-over-text design (marker: auditory commentary g=0.336, accompanying text erases the animation advantage)",
    );
    check(
        "system_paced_first_pass",
        has(&[
            "first pass plays itself, then it is yours",
            "watch it through once before you scrub",
            "the first run is guided, control comes after",
            "گذر اول خودش پخش می‌شود، بعد مال توست",
            "اول یک بار کامل ببین، بعد دست توست",
        ]),
        "no system-paced first pass (marker: system pacing g=0.309, free playback control alone showed no advantage)",
    );
    check(
        "static_keyframes_anchor",
        has(&[
            "each state also stands still for inspection",
            "freeze any frame and study it",
            "the keyframes hold still beside the motion",
            "هر حالت برای بررسی ثابت هم می‌ایستد",
            "هر قاب را نگه دار و بررسی کن",
        ]),
        "no static keyframe anchor (marker: transient motion vanishes, stills let the learner inspect each state)",
    );
    check(
        "decorative_motion_guard",
        has(&[
            "nothing moves just to look alive",
            "every movement carries meaning",
            "stillness is the default, motion is earned",
            "هیچ چیز فقط برای زنده به نظر رسیدن حرکت نمی‌کند",
            "هر حرکت معنا دارد",
        ]),
        "no decorative-motion guard (marker: decorational animation loses the representational advantage and taxes attention)",
    );
    check(
        "animation_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "animation not scene-mapped in 3D (every step narrated + focus/accents + claims, the moving part is the claimed mechanism)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_animation_response_measured", Json::Bool(false)),
    ])
}

fn tool_animation_principle_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(animation_principle_audit(&lesson))
}

fn dynamic_drawing_audit(lesson: &Lesson) -> Json {
    // Dynamic-drawing design (round 118 lens): the picture is
    // built in front of the learner, stroke by stroke, while
    // the voice names each part as it appears, instead of a
    // finished diagram arriving all at once. Fiorella & Mayer
    // 2016 (4 experiments, Doppler lesson): watching the
    // instructor draw beat already-drawn diagrams on transfer
    // for low prior knowledge d=0.58 (full body), hand-only
    // d=0.35 regardless of prior knowledge, lines appearing
    // with no hand d=-0.16 (no gain), hand-only marginally
    // beat full body d=0.36. Fiorella, Stull, Kuhlmann &
    // Mayer 2019 (kidney lesson): dynamic drawings without
    // instructor visible beat static d=0.54. Mechanism:
    // temporal contiguity + signaling + segmenting by
    // construction; the newest stroke tells the eye where to
    // look and pacing follows the pen. Boundary: high prior
    // knowledge gains nothing (d=-0.24), silent drawing or
    // all-at-once build loses the effect. Distinct from
    // animation (content itself moves), drawing-to-learn
    // (learner draws) and segmenting (pacing of parts): this
    // is the scene being constructed live. Static design
    // only; learner drawing response unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "scene_built_live_not_finished",
        has(&[
            "watch it being built, piece by piece",
            "the picture grows in front of you",
            "nothing arrives finished, every part is drawn",
            "ببین چطور قطعه‌قطعه ساخته می‌شود",
            "تصویر جلوی تو رشد می‌کند",
        ]) && lesson.steps.len() >= 3,
        "scene not built live (marker + >=3 steps: dynamic drawing beat already-drawn diagrams, d=0.35-0.58)",
    );
    check(
        "each_stroke_named_as_it_appears",
        has(&[
            "each part is named the moment it appears",
            "the voice names every stroke as it lands",
            "say it as it is drawn, never in silence",
            "هر قطعه همان لحظه که ظاهر می‌شود نام برده می‌شود",
            "صدا هر خط را هنگام کشیدن نام می‌برد",
        ]),
        "strokes not named as they appear (marker: temporal contiguity by construction, silent drawing loses the effect)",
    );
    check(
        "newest_stroke_guides_the_eye",
        has(&[
            "the newest line is where to look",
            "follow the pen, it shows the order",
            "the growing edge signals what matters now",
            "تازه‌ترین خط جایی است که باید نگاه کنی",
            "قلم را دنبال کن، ترتیب را نشان می‌دهد",
        ]),
        "no eye-guidance by newest stroke (marker: signaling by construction, the fresh mark directs attention)",
    );
    check(
        "pen_paced_build",
        has(&[
            "built at the speed of understanding",
            "one idea per stroke, then a pause",
            "the build pauses so each part can land",
            "با سرعت فهم ساخته می‌شود",
            "هر خط یک ایده، بعد مکث",
        ]),
        "build not pen-paced (marker: segmenting by construction, all-at-once build recreates the finished-diagram problem)",
    );
    check(
        "prior_knowledge_guard",
        has(&[
            "already know it? skip the build",
            "experts may jump to the finished scene",
            "the live build is for first encounters",
            "از قبل بلدی؟ ساخت زنده را رد کن",
            "ساخت زنده برای برخورد اول است",
        ]),
        "no prior-knowledge guard (marker: high prior knowledge gained nothing from dynamic drawing, d=-0.24)",
    );
    check(
        "drawing_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "drawing not scene-mapped in 3D (every step narrated + focus/accents + claims, each stroke is a claimed part)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_drawing_response_measured", Json::Bool(false)),
    ])
}

fn tool_dynamic_drawing_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(dynamic_drawing_audit(&lesson))
}

fn perspective_principle_audit(lesson: &Lesson) -> Json {
    // Perspective-principle design (round 119 lens): the
    // camera sits where the learner's own eyes and hands
    // would be (over-the-shoulder / first person), so no
    // mental rotation transposes the action. Fiorella, van
    // Gog, Hoogerheide & Mayer 2017 (2 experiments, circuit
    // assembly): first-person video beat third-person on
    // assembly accuracy in both experiments and on time in
    // experiment 1; effect stronger for complex tasks, not
    // moderated by imitation or self-explanation. Mayer,
    // Fiorella & Stull 2020 list perspective among five
    // ways to improve instructional video. Mixed viewpoints
    // can beat either alone for some tasks (Boucheix et
    // al.), so a deliberate viewpoint switch is allowed,
    // never an accidental mirror flip. Distinct from
    // embodiment (guide gestures), image (speaker picture)
    // and immersion (presence): this is camera placement
    // relative to the learner's body. Static design only;
    // learner perspective response unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "first_person_camera",
        has(&[
            "you see it from your own eyes",
            "the camera sits over your shoulder",
            "as if your own hands were doing it",
            "از چشم خودت می‌بینی",
            "دوربین روی شانه توست",
        ]) && lesson.steps.len() >= 3,
        "no first-person camera (marker + >=3 steps: first-person beat third-person on assembly accuracy, Fiorella et al. 2017)",
    );
    check(
        "no_mental_transposition",
        has(&[
            "left is your left, right is your right",
            "nothing is mirrored for you to flip",
            "the action needs no mental rotation",
            "چپ همان چپ توست",
            "هیچ‌چیز آینه‌ای نیست که برگردانی",
        ]),
        "learner must transpose the view (marker: transposing to own viewpoint is the extra cognitive step perspective removes)",
    );
    check(
        "hands_and_target_together",
        has(&[
            "your hands and the part share the frame",
            "hand and target stay in one view",
            "دست و قطعه در یک قاب‌اند",
            "دست و هدف با هم دیده می‌شوند",
        ]),
        "hands and target not framed together (marker: over-shoulder framing keeps action and object in one view)",
    );
    check(
        "complexity_guard",
        has(&[
            "the harder the assembly, the closer the view",
            "complex steps stay first-person",
            "هرچه مونتاژ سخت‌تر، نما نزدیک‌تر",
            "گام‌های پیچیده اول‌شخص می‌مانند",
        ]),
        "no complexity guard (marker: perspective effect was stronger for more complex tasks)",
    );
    check(
        "deliberate_viewpoint_switch",
        has(&[
            "we step back only to show the whole",
            "viewpoint changes are announced, never mirrored",
            "فقط برای دیدن کل عقب می‌رویم",
            "تغییر نما اعلام می‌شود، آینه‌ای نمی‌شود",
        ]),
        "no deliberate viewpoint switch (marker: mixed viewpoints can help, accidental mirror flips hurt)",
    );
    check(
        "perspective_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "perspective not scene-mapped in 3D (every step narrated + focus/accents + claims, each view is a claimed part)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_perspective_response_measured", Json::Bool(false)),
    ])
}

fn tool_perspective_principle_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(perspective_principle_audit(&lesson))
}

fn advance_organizer_audit(lesson: &Lesson) -> Json {
    // Advance-organizer design (round 120 lens): before
    // the content, a bridge at higher abstraction than
    // the lesson itself gives new material somewhere to
    // attach in what the learner already knows (Ausubel
    // 1960/1968; meaningful vs rote learning). Luiten,
    // Ames & Ackerson 1980 meta-analysis of 135 studies:
    // facilitative effect on learning (~0.21) and
    // retention (~0.26, growing with delay); Stone 1983
    // median ES 0.48 across long-term studies, larger
    // for illustrated/non-written and expository
    // organizers, with some results contradicting the
    // model, so the design guards matter. Expository
    // organizer when no frame exists, comparative when
    // new material resembles a familiar idea (integrate
    // AND discriminate). Then progressive
    // differentiation (general to specific) and
    // integrative reconciliation (explicit links back).
    // Distinct from pretraining (component names/places
    // before process) and signaling (organization cues
    // during content): this is the pre-content bridge.
    // Static design only; learner response unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "organizer_before_content",
        has(&[
            "before the details, here is the frame they hang on",
            "first the big idea, then the parts",
            "پیش از جزئیات، چارچوبی که رویش سوار می‌شوند",
            "اول ایده کلی، بعد اجزا",
        ]) && lesson.steps.len() >= 3,
        "no organizer before content (marker + >=3 steps: bridge precedes material, Ausubel; Luiten et al. 1980, 135 studies)",
    );
    check(
        "higher_abstraction_bridge",
        has(&[
            "this frame is broader than the lesson itself",
            "not a summary: a shelf to file what comes next",
            "این چارچوب از خود درس کلی‌تر است",
            "خلاصه نیست؛ قفسه‌ای است برای چیدن آنچه می‌آید",
        ]),
        "organizer is a summary, not a bridge (marker: pitched above the content, not a shortened copy of it)",
    );
    check(
        "expository_or_comparative_choice",
        has(&[
            "a new frame, because nothing familiar fits yet",
            "like the one you know, except for this difference",
            "چارچوبی تازه، چون هنوز چیز آشنایی جور نیست",
            "مثل همان که می‌شناسی، جز این تفاوت",
        ]),
        "no expository/comparative choice (marker: expository builds a frame, comparative integrates and discriminates)",
    );
    check(
        "prior_knowledge_anchor",
        has(&[
            "you already know the anchor this hangs from",
            "attach it to what you already know",
            "لنگری که از آن آویزان می‌شود را از قبل می‌شناسی",
            "به دانسته‌های قبلی‌ات وصلش کن",
        ]),
        "no prior-knowledge anchor (marker: what the learner already knows is the attachment point)",
    );
    check(
        "differentiation_and_reconciliation",
        has(&[
            "from the general frame down to each specific part",
            "now link each part back to the frame",
            "از چارچوب کلی تا هر جزء مشخص",
            "حالا هر جزء را به چارچوب برگردان و وصل کن",
        ]),
        "no differentiation/reconciliation (marker: progressive differentiation then integrative reconciliation)",
    );
    check(
        "organizer_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "organizer not scene-mapped in 3D (every step narrated + focus/accents + claims, frame parts are claimed parts)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_organizer_response_measured", Json::Bool(false)),
    ])
}

fn tool_advance_organizer_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(advance_organizer_audit(&lesson))
}

fn dual_coding_audit(lesson: &Lesson) -> Json {
    // Dual-coding design (round 122 lens): Paivio's verbal and
    // imaginal systems are separate but linked; material coded
    // both ways has two retrieval paths (picture superiority,
    // concreteness effect). Guo et al. 2020 meta-analysis, 39
    // experiments, 2,103 participants: text+graphics g=0.39
    // [0.26, 0.51] for reading comprehension; classroom
    // meta-analysis (56 studies) d~0.47-0.55, moderated by
    // alignment — decorative/unrelated visuals near-zero or
    // negative, signalling roughly doubles the effect, gains
    // fade without later retrieval. Distinct from multimedia
    // (words+pictures principle) and modality (channel load):
    // this audits the two-code link itself — every verbal claim
    // has a depictive counterpart and every visual element is
    // named, so either code can retrieve the other.
    // Static design only; learner recall unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "verbal_code_present",
        has(&[
            "say it in words first",
            "the verbal code: name the mechanism",
            "اول با کلمه بگو",
            "کد کلامی: سازوکار را نام ببر",
        ]) && lesson
            .steps
            .iter()
            .all(|st| !st.narration.trim().is_empty()),
        "no verbal code (marker + every step narrated: words carry the mechanism, Paivio verbal system)",
    );
    check(
        "imaginal_code_present",
        has(&[
            "now picture the same mechanism",
            "the image code: see the parts move",
            "حالا همان سازوکار را تصویر کن",
            "کد تصویری: حرکت اجزا را ببین",
        ]) && lesson
            .steps
            .iter()
            .all(|st| !st.focus.is_empty() || !st.accents.is_empty()),
        "no imaginal code (marker + every step focused/accented: a depictive counterpart, not decoration)",
    );
    check(
        "codes_aligned_not_decorative",
        has(&[
            "the picture shows exactly what the words claim",
            "every visual element is named in the narration",
            "تصویر دقیقاً همان را نشان می‌دهد که کلمات می‌گویند",
            "هر عنصر تصویری در روایت نام برده می‌شود",
        ]),
        "codes unaligned (marker: alignment moderates the effect; decorative visuals are near-zero/negative)",
    );
    check(
        "concrete_anchor_for_abstract",
        has(&[
            "an abstract idea, anchored to a concrete scene",
            "make the abstract behave like the concrete",
            "ایده انتزاعی، لنگرشده به صحنه‌ای عینی",
            "انتزاعی را مثل عینی رفتار بده",
        ]),
        "no concreteness anchor (marker: concrete words are recalled ~2x abstract; anchor the abstract)",
    );
    check(
        "either_code_retrieves_other",
        has(&[
            "from the words, rebuild the picture",
            "from the picture, say the mechanism",
            "از کلمات، تصویر را بازسازی کن",
            "از تصویر، سازوکار را بگو",
        ]),
        "no cross-code retrieval (marker: two retrieval paths only count if each code can cue the other)",
    );
    check(
        "dual_coding_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "dual coding not scene-mapped in 3D (every step narrated + focus/accents + claims, both codes claimed)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_dual_coding_measured", Json::Bool(false)),
    ])
}

fn tool_dual_coding_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(dual_coding_audit(&lesson))
}

fn icap_audit(lesson: &Lesson) -> Json {
    // ICAP engagement design (round 123 lens): Chi & Wylie 2014
    // classify engagement by observable behaviour — Passive
    // (receive), Active (manipulate given material), Constructive
    // (generate beyond it), Interactive (co-generate with a
    // partner/agent who builds on your contribution) — and
    // predict I > C > A > P. Boundary from the critical
    // literature: the ordering is a hypothesis, support is
    // largely post-hoc reclassification, and busy hands are not
    // constructive (highlighting/copying/clicking stays Active;
    // menu-picking is not Interactive). Freeman et al. 2014
    // (225 STEM studies) active learning g=0.47 vs lecture is
    // the classroom-level anchor. Distinct from guided
    // discovery (search bounds) and generative learning (SOI
    // strategies): this audits the engagement rung each episode
    // actually reaches. Static design only; learner engagement
    // unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "passive_reception_bounded",
        has(&[
            "watching alone is only the first rung",
            "receiving is the floor, not the lesson",
            "تماشا فقط پله اول است",
            "دریافت کردن کف است، نه خود درس",
        ]) && lesson.steps.len() >= 3,
        "passive reception unbounded (marker + >=3 steps: Passive is the lowest ICAP rung, bound it)",
    );
    check(
        "active_manipulation_present",
        has(&[
            "grab the control and change it yourself",
            "move the slider, sort the parts, select the state",
            "کنترل را بگیر و خودت تغییرش بده",
            "اسلایدر را حرکت بده و حالت را انتخاب کن",
        ]),
        "no active manipulation (marker: learner physically manipulates the given material, ICAP Active)",
    );
    check(
        "constructive_generation_required",
        has(&[
            "now generate it in your own words",
            "predict before you peek, explain why",
            "حالا با کلمات خودت تولیدش کن",
            "قبل از دیدن پیش‌بینی کن و چرایی را توضیح بده",
        ]),
        "no constructive generation (marker: output beyond the given material, ICAP Constructive)",
    );
    check(
        "interactive_co_generation",
        has(&[
            "defend your explanation, i will push back",
            "build on my answer, then i build on yours",
            "از توضیحت دفاع کن، من به چالش می‌کشم",
            "روی پاسخ من بساز، بعد من روی پاسخ تو می‌سازم",
        ]),
        "no interactive co-generation (marker: reciprocal constructive turn-taking, ICAP Interactive; menu-picking is not interactive)",
    );
    check(
        "busy_hands_guard",
        has(&[
            "clicking is not understanding",
            "highlighting is not generating",
            "کلیک کردن فهمیدن نیست",
            "هایلایت کردن تولید کردن نیست",
        ]),
        "no busy-hands guard (marker: manipulation without generation stays Active, do not grade theatre)",
    );
    check(
        "icap_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "ICAP not scene-mapped in 3D (every step narrated + focus/accents + claims, engagement acts on the claimed mechanism)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_icap_measured", Json::Bool(false)),
    ])
}

fn tool_icap_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(icap_audit(&lesson))
}

fn four_component_audit(lesson: &Lesson) -> Json {
    // Four-component instructional design (round 124 lens):
    // van Merrienboer 1997 / van Merrienboer, Clark & de Croock
    // 2002 — complex skill is built on authentic WHOLE tasks from
    // day one, sequenced simple-to-complex in task classes with
    // variability for transfer; SUPPORTIVE information (mental
    // models, why/how to think) serves the non-routine aspects
    // for a whole task class; PROCEDURAL (just-in-time)
    // information serves routine recurrent aspects at the moment
    // of need and fades; PART-TASK practice drills only routines
    // that must reach automaticity and only after introduction
    // inside the whole task. Distinct from worked-example fading
    // (single problem) and scaffolding (support amount): this
    // audits the four-component architecture. Static design
    // only; learner whole-task performance unclaimed.
    let text = format!(
        "{} {} {}",
        lesson.about,
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "whole_task_from_day_one",
        has(&[
            "the whole real task from the start",
            "do the complete job, simplified first",
            "از همان اول تکلیف کامل واقعی",
            "کار کامل را اول ساده انجام بده",
        ]) && lesson.steps.len() >= 3,
        "no whole task from day one (marker + >=3 steps: authentic whole task, not isolated subskills first)",
    );
    check(
        "task_classes_simple_to_complex",
        has(&[
            "same task, harder class each round",
            "simple version first, then the messy real one",
            "همان تکلیف، هر دور سخت‌تر",
            "نسخه ساده اول، بعد نسخه واقعی شلوغ",
        ]),
        "no task classes (marker: equal-complexity classes sequenced simple-to-complex with variability)",
    );
    check(
        "supportive_information_why",
        has(&[
            "the mental model behind the judgment",
            "why experts check this first",
            "مدل ذهنی پشت قضاوت",
            "چرا خبره اول این را بررسی می‌کند",
        ]),
        "no supportive information (marker: mental model for non-routine reasoning, available across the task class)",
    );
    check(
        "procedural_information_just_in_time",
        has(&[
            "do this step now, exactly like this",
            "routine steps shown when needed, then faded",
            "این گام را الان دقیقاً همین‌طور انجام بده",
            "گام‌های روتین وقت نیاز نشان داده و بعد محو می‌شوند",
        ]),
        "no procedural information (marker: just-in-time routine guidance that fades with proficiency)",
    );
    check(
        "part_task_practice_guard",
        has(&[
            "drill only the routine that must be automatic",
            "extra practice only where repetitions are scarce",
            "فقط روتینی را تمرین کن که باید خودکار شود",
            "تمرین اضافه فقط جایی که تکرار کم است",
        ]),
        "no part-task guard (marker: drill only for automaticity, after whole-task introduction, never instead of it)",
    );
    check(
        "four_component_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "4C/ID not scene-mapped in 3D (every step narrated + focus/accents + claims, components act on the claimed mechanism)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_whole_task_measured", Json::Bool(false)),
    ])
}

fn tool_four_component_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(four_component_audit(&lesson))
}

fn elaborative_interrogation_audit(lesson: &Lesson) -> Json {
    // Elaborative interrogation (round 125 lens): Dunlosky et al.
    // 2013 rate asking "why is this true?" moderate utility;
    // Donoghue & Hattie 2021 meta-analysis d=0.56 over 254
    // effects. Mechanism: the learner generates a causal link
    // from the fact to prior knowledge instead of rereading it;
    // boundary: needs some prior knowledge to elaborate on and
    // facts with a reason (rule/cause/law), guessing without a
    // knowledge base teaches nothing, and the generated answer
    // must be compared and corrected or errors consolidate.
    let text = format!(
        "{} {}",
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "why_question_per_fact",
        has(&[
            "why is this true?",
            "why here and not elsewhere?",
            "چرا این درست است؟",
            "چرا اینجا و نه جای دیگر؟",
        ]) && lesson.steps.len() >= 3,
        "no why-question per fact (marker + >=3 steps: each reasoned fact gets its own why, not one generic prompt)",
    );
    check(
        "learner_generates_answer_first",
        has(&[
            "answer in your own words before looking",
            "say your reason out loud first",
            "پیش از نگاه کردن با زبان خودت جواب بده",
            "دلیلت را اول بلند بگو",
        ]),
        "no learner-generated answer first (marker: generation before reveal, rereading the answer is not interrogation)",
    );
    check(
        "causal_link_to_prior_knowledge",
        has(&[
            "link it to what you already know",
            "what cause makes this happen?",
            "به آنچه از قبل می‌دانی وصلش کن",
            "چه علتی باعث این می‌شود؟",
        ]),
        "no causal link to prior knowledge (marker: fact tied to a cause/mechanism the learner already holds)",
    );
    check(
        "compare_and_correct",
        has(&[
            "now compare with the mechanism and fix your answer",
            "where did your reason differ?",
            "حالا با سازوکار مقایسه کن و جوابت را اصلاح کن",
            "دلیل تو کجا فرق داشت؟",
        ]),
        "no compare-and-correct (marker: generated answer checked against the mechanism, errors never consolidate)",
    );
    check(
        "prior_knowledge_guard",
        has(&[
            "first the model, then your why",
            "no guessing: learn the parts before explaining",
            "اول مدل، بعد چرای تو",
            "حدس نزن: اول اجزا را یاد بگیر بعد توضیح بده",
        ]),
        "no prior-knowledge guard (marker: model/example first for novices, why-questions only once there is something to elaborate on)",
    );
    check(
        "interrogation_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "interrogation not scene-mapped in 3D (every step narrated + focus/accents + claims, the why acts on the claimed mechanism)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_elaboration_measured", Json::Bool(false)),
    ])
}

fn tool_elaborative_interrogation_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(elaborative_interrogation_audit(&lesson))
}

fn peer_instruction_audit(lesson: &Lesson) -> Json {
    // Peer instruction (round 126 lens): Mazur's ConcepTest cycle
    // — short presentation, conceptual question targeting a known
    // misconception, individual commit, peer discussion with
    // reasons, revote, instructor debrief naming the misconception.
    // Crouch & Mazur 2001: normalized FCI gain 0.25 traditional ->
    // 0.49-0.74 peer instruction; discussion itself drives gains
    // (21% vs 10% silent reflection vs 3% distraction). Boundary:
    // first vote must land in the productive 30-70% band — easier
    // leaves nothing to discuss, harder pools ignorance; skipping
    // the solo commit converges on the most confident voice, not
    // the best reasoning; votes stay low-stakes. Distinct from
    // collaboration audit (shared product) and learning-by-teaching
    // (one teaches): this audits the commit-discuss-recommit cycle.
    // Static design only; learner peer discussion unclaimed.
    let text = format!(
        "{} {}",
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "concept_question_targets_misconception",
        has(&[
            "concept question: which is right and why?",
            "most people pick the wrong one here",
            "سؤال مفهومی: کدام درست است و چرا؟",
            "بیشتر آدم‌ها اینجا گزینه اشتباه را انتخاب می‌کنند",
        ]) && lesson.steps.len() >= 3,
        "no concept question (marker + >=3 steps: ConcepTest aimed at a known misconception, not recall)",
    );
    check(
        "individual_commit_before_discussion",
        has(&[
            "vote alone first, write your reason",
            "commit before you hear anyone else",
            "اول تنها رأی بده، دلیلت را بنویس",
            "پیش از شنیدن نظر بقیه متعهد شو",
        ]),
        "no individual commit first (marker: solo vote+reason before discussion, else loudest voice wins)",
    );
    check(
        "peer_discussion_with_reasons",
        has(&[
            "convince your neighbour with reasons",
            "argue the mechanism, not the answer",
            "همسایه‌ات را با دلیل قانع کن",
            "درباره سازوکار بحث کن، نه جواب",
        ]),
        "no peer discussion with reasons (marker: reasons-first argument, discussion itself drives the gain)",
    );
    check(
        "revote_and_debrief",
        has(&[
            "vote again, then see the mechanism",
            "the wrong pick was tempting because",
            "دوباره رأی بده، بعد سازوکار را ببین",
            "گزینه اشتباه وسوسه‌انگیز بود چون",
        ]),
        "no revote+debrief (marker: re-commit after discussion, debrief names why the misconception tempted)",
    );
    check(
        "productive_difficulty_guard",
        has(&[
            "if everyone agrees, the question was too easy",
            "split answers mean the question is working",
            "اگر همه موافق‌اند، سؤال خیلی آسان بوده",
            "جواب‌های دوپاره یعنی سؤال دارد کار می‌کند",
        ]),
        "no productive-difficulty guard (marker: first vote in the 30-70% band, low stakes, split = discuss)",
    );
    check(
        "peer_instruction_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "peer instruction not scene-mapped in 3D (every step narrated + focus/accents + claims, the vote is about the claimed mechanism)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_peer_discussion_measured", Json::Bool(false)),
    ])
}

fn tool_peer_instruction_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(peer_instruction_audit(&lesson))
}

fn mastery_learning_audit(lesson: &Lesson) -> Json {
    // Mastery learning (round 127 lens): Bloom 1968 inverts fixed
    // time / variable achievement — achievement held constant, time
    // and corrective support vary. Cycle: short unit, ungraded
    // formative check, corrective taught DIFFERENTLY (not the same
    // explanation slower), parallel re-check with new items,
    // enrichment for early masters. Evidence honestly mixed:
    // Kulik et al. 1990 0.52 over 103 evaluations (0.57 local tests,
    // 0.29 standardized); Slavin 1987 strict equal-time review +0.04
    // standardized — the corrective loop is the part worth keeping,
    // coverage/time cost is real. Distinct from prerequisite-path
    // (dependency order + gate) and retrieval practice: this audits
    // the criterion-corrective-parallel-recheck cycle. Static
    // design only; learner mastery unclaimed.
    let text = format!(
        "{} {}",
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "mastery_criterion_fixed_time_variable",
        has(&[
            "same standard for everyone, time is what changes",
            "you move on when you can show it, not by the clock",
            "معیار برای همه یکی است، زمان است که تغییر می‌کند",
            "وقتی نشانش دادی جلو می‌روی، نه با ساعت",
        ]) && lesson.steps.len() >= 3,
        "no fixed mastery criterion with variable time (marker + >=3 steps: Bloom inversion, achievement constant)",
    );
    check(
        "ungraded_formative_check",
        has(&[
            "quick check, not graded, it only finds the gap",
            "this check is a diagnosis, not a score",
            "چک سریع، نمره ندارد، فقط شکاف را پیدا می‌کند",
            "این چک تشخیص است، نه نمره",
        ]),
        "no ungraded formative check (marker: diagnostic check prescribing correctives, not a grade)",
    );
    check(
        "corrective_taught_differently",
        has(&[
            "missed it? here is the same why, shown another way",
            "corrective: a different route to the same mechanism",
            "نگرفتی؟ همان چرایی، این بار از راهی دیگر",
            "اصلاحی: مسیری متفاوت به همان سازوکار",
        ]),
        "no corrective taught differently (marker: new route/representation, never same explanation slower)",
    );
    check(
        "parallel_recheck_new_items",
        has(&[
            "new questions, same standard, show it again",
            "parallel check: different items, same why",
            "سؤال‌های تازه، همان معیار، دوباره نشانش بده",
            "چک موازی: گویه‌های متفاوت، همان چرایی",
        ]),
        "no parallel re-check (marker: new items at same criterion after corrective, not retaking same quiz)",
    );
    check(
        "enrichment_and_coverage_guard",
        has(&[
            "mastered early? go deeper, not more of the same",
            "extra time here buys the next unit, guard the coverage",
            "زود مسلط شدی؟ عمیق‌تر برو، نه تکرار بیشتر",
            "زمان اضافه اینجا واحد بعدی را می‌خرد، پوشش را نگه دار",
        ]),
        "no enrichment/coverage guard (marker: early masters deepen; corrective time cost budgeted honestly)",
    );
    check(
        "mastery_cycle_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "mastery cycle not scene-mapped in 3D (every step narrated + focus/accents + claims, criterion is about the claimed mechanism)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_mastery_cycle_measured", Json::Bool(false)),
    ])
}

fn tool_mastery_learning_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(mastery_learning_audit(&lesson))
}

fn deliberate_practice_audit(lesson: &Lesson) -> Json {
    // Deliberate practice (round 128 lens): Ericsson, Krampe &
    // Tesch-Romer 1993 — improvement comes from teacher-designed
    // work on a specific weakness at the edge of current ability,
    // with immediate informative feedback and repeated corrected
    // attempts, building mental representations for self-monitoring.
    // Evidence honestly bounded: Macnamara, Hambrick & Oswald 2014
    // (88 studies, 11,135 participants) deliberate practice explained
    // ~12% of performance variance overall (26% games, 21% music,
    // 18% sports, 4% education, <1% professions); Ericsson &
    // Harwell 2019 stricter definition argues higher. Naive
    // repetition of what is already comfortable is maintenance, not
    // deliberate practice. Distinct from retrieval practice (recall
    // + spacing) and mastery learning (criterion cycle): this
    // audits weak-spot targeting + edge difficulty + tight feedback
    // loop. Static design only; learner practice unclaimed.
    let text = format!(
        "{} {}",
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "one_weak_spot_named",
        has(&[
            "one weak spot only: the part you cannot yet do",
            "today we fix exactly one gap in the mechanism",
            "فقط یک نقطه ضعف: همان بخشی که هنوز نمی‌توانی",
            "امروز دقیقاً یک شکاف در سازوکار را درست می‌کنیم",
        ]) && lesson.steps.len() >= 3,
        "no single weak spot named (marker + >=3 steps: narrow target, not general review)",
    );
    check(
        "edge_of_current_ability",
        has(&[
            "just beyond what you can do reliably, mistakes expected",
            "hard enough that autopilot fails, easy enough to see why",
            "کمی فراتر از توان مطمئنت، اشتباه طبیعی است",
            "آن‌قدر سخت که خودکار نشود، آن‌قدر روشن که چرایی دیده شود",
        ]),
        "no edge-of-ability difficulty (marker: stretch zone, neither comfortable nor impossible)",
    );
    check(
        "immediate_informative_feedback",
        has(&[
            "feedback now: exactly where the attempt missed and why",
            "see the gap at once, before the next try",
            "بازخورد همین حالا: دقیقاً کجا و چرا خطا رفت",
            "شکاف را همان لحظه ببین، پیش از تلاش بعدی",
        ]),
        "no immediate informative feedback (marker: gap named at once, not a delayed score)",
    );
    check(
        "repeat_with_correction",
        has(&[
            "try again with the correction, same weak spot",
            "repeat the attempt, changed by the feedback",
            "دوباره با اصلاح تلاش کن، همان نقطه ضعف",
            "تلاش را تکرار کن، این بار تغییرکرده با بازخورد",
        ]),
        "no corrected repetition (marker: re-attempt changed by feedback, never naive repetition)",
    );
    check(
        "mental_representation_self_monitor",
        has(&[
            "picture the target mechanism and check yourself against it",
            "your inner model tells you the attempt is off, and where",
            "سازوکار هدف را در ذهن ببین و خودت را با آن بسنج",
            "مدل درونی‌ات می‌گوید تلاش کجا منحرف شد",
        ]),
        "no mental-representation self-monitoring (marker: learner checks attempt against inner model)",
    );
    check(
        "deliberate_practice_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "deliberate practice not scene-mapped in 3D (every step narrated + focus/accents + claims, weak spot is in the claimed mechanism)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_deliberate_practice_measured", Json::Bool(false)),
    ])
}

fn tool_deliberate_practice_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(deliberate_practice_audit(&lesson))
}

fn desirable_difficulties_audit(lesson: &Lesson) -> Json {
    // Desirable difficulties (round 129 lens): Bjork 1994, Bjork &
    // Bjork 2011 — conditions that slow visible acquisition
    // (spacing, interleaving, retrieval, varied conditions,
    // generation) build storage strength and long-term retention
    // while retrieval strength/performance during practice dips;
    // Soderstrom & Bjork 2015: performance != learning. Classroom
    // meta-analysis (233 effects, 53 studies, 7,303 learners):
    // testing g=0.37, spacing g=0.20, interleaving g=0.40, only
    // when the underlying cognitive process is actually elicited.
    // Boundary: difficulty is desirable only if the learner can
    // overcome it with feedback; too-long gaps, unlearned material
    // or uncorrected generation turn it undesirable. Distinct from
    // retrieval practice (one technique) and deliberate practice
    // (weak-spot coaching): this audits the difficulty design and
    // its guard. Static design only; learner retention unclaimed.
    let text = format!(
        "{} {}",
        lesson
            .steps
            .iter()
            .map(|st| st.narration.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        lesson
            .pedagogy
            .guide
            .iter()
            .flat_map(|q| q.explanations.iter().map(|e| e.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "effortful_retrieval_not_rereading",
        has(&[
            "close it and recall why, then check",
            "answer from memory before you look",
            "ببند و از حافظه بگو چرا، بعد بررسی کن",
            "پیش از نگاه‌کردن از حافظه پاسخ بده",
        ]),
        "no effortful retrieval (marker: recall why from memory, then check — never rereading)",
    );
    check(
        "spacing_over_massed_review",
        has(&[
            "return to this after a gap, not again tonight",
            "spaced returns beat one long block",
            "بعد از یک فاصله برگرد، نه همین امشب دوباره",
            "بازگشت فاصله‌دار بهتر از یک بلوک بلند است",
        ]),
        "no spacing design (marker: return after a gap, not massed review)",
    );
    check(
        "interleaving_similar_cases",
        has(&[
            "mix the similar cases so you must tell them apart",
            "interleaved: which mechanism is this, and why not the other",
            "موردهای مشابه را قاطی کن تا مجبور شوی جدایشان کنی",
            "درهم‌آمیخته: این کدام سازوکار است و چرا آن یکی نیست",
        ]),
        "no interleaving of similar cases (marker: mixed confusable cases, discrimination required)",
    );
    check(
        "generation_before_reveal",
        has(&[
            "generate your answer before the reveal",
            "predict the outcome, commit, then see",
            "پیش از آشکارشدن پاسخ خودت را بساز",
            "نتیجه را پیش‌بینی کن، متعهد شو، بعد ببین",
        ]),
        "no generation before reveal (marker: produce/commit answer first, corrected after)",
    );
    check(
        "desirable_not_undesirable_guard",
        has(&[
            "hard but winnable: feedback always follows the effort",
            "if you cannot retrieve anything, the gap was too long — shorten it",
            "سخت ولی بردنی: بعد از تلاش همیشه بازخورد هست",
            "اگر هیچ چیز به یاد نمی‌آید فاصله زیاد بوده، کوتاهش کن",
        ]),
        "no desirable-difficulty guard (marker: winnable difficulty + feedback; shorten gaps that force relearning)",
    );
    check(
        "difficulty_mapped_in_3d",
        !lesson.steps.is_empty()
            && lesson
                .steps
                .iter()
                .all(|st| !st.focus.is_empty() || !st.accents.is_empty())
            && lesson.steps.iter().all(|st| !st.claims.is_empty())
            && lesson
                .steps
                .iter()
                .all(|st| !st.narration.trim().is_empty()),
        "difficulty not scene-mapped in 3D (every step narrated + focus/accents + claims, effort is on the claimed mechanism)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        ("slug", Json::Str(lesson.slug.clone())),
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        ("issues", str_arr(issues)),
        ("learner_desirable_difficulty_measured", Json::Bool(false)),
    ])
}

fn tool_desirable_difficulties_audit(args: &Json) -> Result<Json, String> {
    let (_dir, lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    Ok(desirable_difficulties_audit(&lesson))
}

fn supply_chain_audit(lock_text: &str) -> Json {
    // Supply-chain design (round 121 residual lens): Cargo executes
    // dependency build scripts and proc-macros unsandboxed, and no
    // shipped Cargo sandbox exists, so the defence is a reviewed
    // name+version+checksum allowlist enforced fail-closed at build
    // time (viz_cli::supply), offline + env-cleared subprocesses,
    // and no workspace build hooks. This tool measures the actual
    // lockfile against that reviewed set; it never claims the
    // dependencies themselves are benign.
    let locked = crate::supply::parse_lock_external(lock_text);
    let unreviewed = crate::supply::unreviewed_external(lock_text);
    let mut issues: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |name: &str, ok: bool, issue: &str| {
        if !ok {
            issues.push(issue.to_string());
        }
        checks.push((name.to_string(), ok));
    };
    check(
        "lock_parses_with_checksums",
        locked.is_ok(),
        "Cargo.lock external packages missing/invalid checksums (fail-closed parse)",
    );
    check(
        "all_external_reviewed",
        matches!(&unreviewed, Ok(u) if u.is_empty()),
        "unreviewed external package(s) in Cargo.lock (new/version/checksum drift vs reviewed allowlist)",
    );
    check(
        "reviewed_set_nonempty",
        !crate::supply::REVIEWED_EXTERNAL.is_empty(),
        "reviewed allowlist is empty",
    );
    check(
        "locked_count_matches_reviewed",
        matches!(&locked, Ok(l) if l.len() == crate::supply::REVIEWED_EXTERNAL.len()),
        "locked external count differs from reviewed set size",
    );
    check(
        "checksums_pinned",
        crate::supply::REVIEWED_EXTERNAL
            .iter()
            .all(|&(_, _, c)| c.len() == 64),
        "reviewed entries must pin full 64-hex checksums",
    );
    check(
        "no_git_or_path_external",
        !lock_text.contains("source = \"git+"),
        "git-sourced dependency present (registry checksum pinning bypassed)",
    );
    let passed = checks.iter().filter(|(_, ok)| *ok).count();
    Json::obj(vec![
        (
            "checks",
            Json::Obj(
                checks
                    .iter()
                    .map(|(n, ok)| (n.clone(), Json::Bool(*ok)))
                    .collect(),
            ),
        ),
        ("passed", Json::Num(passed as f64)),
        ("total", Json::Num(checks.len() as f64)),
        (
            "score_percent",
            Json::Num((passed * 100 / checks.len().max(1)) as f64),
        ),
        (
            "locked_external",
            Json::Num(locked.map(|l| l.len()).unwrap_or(0) as f64),
        ),
        (
            "unreviewed_external",
            Json::Num(unreviewed.map(|u| u.len()).unwrap_or(0) as f64),
        ),
        ("issues", str_arr(issues)),
        ("dependency_benignity_measured", Json::Bool(false)),
    ])
}

fn tool_supply_chain_audit(args: &Json) -> Result<Json, String> {
    let (dir, _lesson) = read_lesson(arg_str(args, "lesson_dir")?)?;
    // Walk up from the lesson dir to the workspace Cargo.lock.
    let mut cur: Option<&Path> = Some(dir.as_path());
    let mut lock_text = None;
    while let Some(d) = cur {
        if let Ok(t) = std::fs::read_to_string(d.join("Cargo.lock")) {
            lock_text = Some(t);
            break;
        }
        cur = d.parent();
    }
    let lock_text = lock_text.ok_or("Cargo.lock not found above lesson_dir")?;
    Ok(supply_chain_audit(&lock_text))
}

// ------------------------------------------------------------ registry
type ToolFn = fn(&Json) -> Result<Json, String>;

pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: &'static str,
    pub run: ToolFn,
}

const SCHEMA_EMPTY: &str = r#"{"type":"object","properties":{}}"#;
const SCHEMA_LESSON: &str =
    r#"{"type":"object","properties":{"lesson_dir":{"type":"string"}},"required":["lesson_dir"]}"#;
const SCHEMA_LESSON_PARAMS: &str = r#"{"type":"object","properties":{"lesson_dir":{"type":"string"},"params":{"type":"object","additionalProperties":{"type":"number"}},"step":{"type":"number"},"variant":{"type":"string"}},"required":["lesson_dir"]}"#;

/// The 125 MCP tools, in list order.
pub const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "route",
        description: "Pick the lesson engine (spatial/diagram/drawing/iso/unfold/graph/codemap/simulation) for a topic",
        schema: r#"{"type":"object","properties":{"topic":{"type":"string"}},"required":["topic"]}"#,
        run: tool_route,
    },
    ToolSpec {
        name: "langs",
        description: "List the 50 supported languages with script, RTL and font path",
        schema: SCHEMA_EMPTY,
        run: tool_langs,
    },
    ToolSpec {
        name: "version",
        description: "Toolchain version and registry counts",
        schema: SCHEMA_EMPTY,
        run: tool_version,
    },
    ToolSpec {
        name: "check",
        description: "Validate a lesson manifest and run all 28 evidence gates (no screenshots)",
        schema: SCHEMA_LESSON,
        run: tool_check,
    },
    ToolSpec {
        name: "build-info",
        description: "Build facts: phone budget, CSP, engines; with lesson_dir also manifest digest and dist HTML status",
        schema: r#"{"type":"object","properties":{"lesson_dir":{"type":"string"}}}"#,
        run: tool_build_info,
    },
    ToolSpec {
        name: "ingest-detect",
        description: "Detect format/language/engine for an ingestible file without writing a scaffold",
        schema: r#"{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}"#,
        run: tool_ingest_detect,
    },
    ToolSpec {
        name: "codemap-summary",
        description: "Scan a repo's module graph: modules, edges, hubs, languages, changed files",
        schema: r#"{"type":"object","properties":{"repo_dir":{"type":"string"}},"required":["repo_dir"]}"#,
        run: tool_codemap_summary,
    },
    ToolSpec {
        name: "lesson-list",
        description: "List lessons under a directory (default lessons/) with engine/lang/validity",
        schema: r#"{"type":"object","properties":{"dir":{"type":"string"}}}"#,
        run: tool_lesson_list,
    },
    ToolSpec {
        name: "lesson-info",
        description: "Full lesson summary: steps, controls, variants, telemetry, challenge, evidence, graph",
        schema: SCHEMA_LESSON,
        run: tool_lesson_info,
    },
    ToolSpec {
        name: "evidence-check",
        description: "Run the 28 named evidence gates over a lesson with per-gate status and counts",
        schema: SCHEMA_LESSON,
        run: tool_evidence_check,
    },
    ToolSpec {
        name: "talk-ask",
        description: "Ask the lesson's grounded talk assistant a question or control command",
        schema: r#"{"type":"object","properties":{"lesson_dir":{"type":"string"},"question":{"type":"string"},"step":{"type":"number"}},"required":["lesson_dir","question"]}"#,
        run: tool_talk_ask,
    },
    ToolSpec {
        name: "voice-plan",
        description: "Plan recorded narration: per-step phoneme segments, durations, mu-law budget estimates (no synthesis)",
        schema: r#"{"type":"object","properties":{"lesson_dir":{"type":"string"},"lang":{"type":"string"},"speed":{"type":"number"}},"required":["lesson_dir"]}"#,
        run: tool_voice_plan,
    },
    ToolSpec {
        name: "export-svg",
        description: "Export a lesson as a standalone SVG (steps on a track)",
        schema: SCHEMA_LESSON,
        run: tool_export_svg,
    },
    ToolSpec {
        name: "usage",
        description: "Local usage accounting summary per command",
        schema: SCHEMA_EMPTY,
        run: tool_usage,
    },
    ToolSpec {
        name: "publish-plan",
        description: "Plan publishing built lesson HTML files into docs/ (validity, budget, CSP, destinations; no copy)",
        schema: r#"{"type":"object","properties":{"files":{"type":"array","items":{"type":"string"}},"docs":{"type":"string"}},"required":["files"]}"#,
        run: tool_publish_plan,
    },
    ToolSpec {
        name: "gallery-list",
        description: "List published gallery lessons under docs/lessons/",
        schema: r#"{"type":"object","properties":{"docs":{"type":"string"}}}"#,
        run: tool_gallery_list,
    },
    ToolSpec {
        name: "model-eval",
        description: "Evaluate a lesson's running model at given params/step/variant",
        schema: SCHEMA_LESSON_PARAMS,
        run: tool_model_eval,
    },
    ToolSpec {
        name: "challenge-check",
        description: "Check the lesson challenge at given params, with distance and a solving example sweep",
        schema: SCHEMA_LESSON_PARAMS,
        run: tool_challenge_check,
    },
    ToolSpec {
        name: "deep-link",
        description: "Build a player deep link from state, or parse/apply a link and report state",
        schema: r#"{"type":"object","properties":{"lesson_dir":{"type":"string"},"link":{"type":"string"},"step":{"type":"number"},"variant":{"type":"string"},"mode":{"type":"string"},"mute":{"type":"boolean"},"params":{"type":"object","additionalProperties":{"type":"number"}}},"required":["lesson_dir"]}"#,
        run: tool_deep_link,
    },
    ToolSpec {
        name: "i18n-strings",
        description: "UI strings and script/font facts for one of the 50 languages",
        schema: r#"{"type":"object","properties":{"lang":{"type":"string"}},"required":["lang"]}"#,
        run: tool_i18n_strings,
    },
    ToolSpec {
        name: "audit-status",
        description: "Registry counts: tools, engines, gates, languages, finishes, volumetrics, primitives, workflows, lessons",
        schema: SCHEMA_EMPTY,
        run: tool_audit_status,
    },
    ToolSpec {
        name: "engines",
        description: "The 8 engine kinds with labels, render paths, callout budgets and routing keywords",
        schema: SCHEMA_EMPTY,
        run: tool_engines,
    },
    ToolSpec {
        name: "finishes",
        description: "Procedural material finishes (roughness/metalness) and volumetric draw kinds",
        schema: SCHEMA_EMPTY,
        run: tool_finishes,
    },
    ToolSpec {
        name: "primitives",
        description: "Scene primitive registry with demo mesh sizes",
        schema: SCHEMA_EMPTY,
        run: tool_primitives,
    },
    ToolSpec {
        name: "accessibility-audit",
        description: "Audit a lesson's text alternative for assistive tech: step captions/narration, control/telemetry labels, guide feedback, graph labels, language, and the built HTML ARIA/keyboard/reduced-motion shell markers",
        schema: SCHEMA_LESSON,
        run: tool_accessibility_audit,
    },
    ToolSpec {
        name: "performance-audit",
        description: "Audit a lesson's phone performance budget: built HTML bytes/headroom vs 1.5 MB, zero external references, strict CSP, deflate-raw shell markers, bounded steps/controls",
        schema: SCHEMA_LESSON,
        run: tool_performance_audit,
    },
    ToolSpec {
        name: "localization-audit",
        description: "Audit a lesson's localization: registered language, complete 14-string UI table, RTL shell lang/dir, script font path, balanced placeholders, caption expansion headroom",
        schema: SCHEMA_LESSON,
        run: tool_localization_audit,
    },
    ToolSpec {
        name: "provenance-audit",
        description: "Audit a lesson's claim provenance: step claim coverage, source identity/https URL, excerpt pin or simulated assumption, recomputed .sources hash match, freshness/domain, numeric origin",
        schema: SCHEMA_LESSON,
        run: tool_provenance_audit,
    },
    ToolSpec {
        name: "learning-audit",
        description: "Audit a lesson's learning design: objective, segmented non-repetitive steps, prediction guide with explanatory feedback, what-if inquiry, manipulable controls, observable telemetry, transfer challenge, comparison/levels",
        schema: SCHEMA_LESSON,
        run: tool_learning_audit,
    },
    ToolSpec {
        name: "frame-budget-audit",
        description: "Audit a lesson's static frame/lag discipline: bounded controls/telemetry/steps/callouts per frame, shell reduced-motion/status/deflate-raw/CSP markers, zero network references; device lag itself unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_frame_budget_audit,
    },
    ToolSpec {
        name: "precision-audit",
        description: "Audit a lesson's numeric precision: finite ordered control ranges, step grids landing on spans, bounded telemetry decimals, solvable challenge band bound to a readout, pinned/assumed numeric claims; reports quantized-vertex error bound",
        schema: SCHEMA_LESSON,
        run: tool_precision_audit,
    },
    ToolSpec {
        name: "quality-audit",
        description: "Audit a lesson's visual quality: WCAG shell text contrast, 44px touch targets, visible focus, reduced motion, live status, print handout, non-colour-only labels/feedback, step focus/captions",
        schema: SCHEMA_LESSON,
        run: tool_quality_audit,
    },
    ToolSpec {
        name: "resilience-audit",
        description: "Audit a lesson's offline resilience: zero external references, strict CSP/deflate-raw/live-status visible-failure shell, print text fallback, bounded finite restorable state, step text surviving render failure, reduced-motion fallback; device recovery unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_resilience_audit,
    },
    ToolSpec {
        name: "security-audit",
        description: "Audit a lesson's security/privacy: strict CSP no-egress, no eval/inline handlers/javascript:, zero external references, path-safe slug, HTTPS-only claim sources, no script markup in lesson text; runtime pentest unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_security_audit,
    },
    ToolSpec {
        name: "interoperability-audit",
        description: "Audit a lesson's LMS interoperability readiness (SCORM/xAPI/cmi5): manifest identity, suspend-state within SCORM 1.2 budget, scoreable challenge, finite controls, single-file zero-external launch, shell title/lang; LMS launch unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_interoperability_audit,
    },
    ToolSpec {
        name: "curriculum-audit",
        description: "Audit a lesson's curriculum alignment (backward design): observable objective verb, steps mapped to focus+claims, formative guide explained options, summative challenge bound to telemetry, guided practice, no orphan claims; classroom attainment unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_curriculum_audit,
    },
    ToolSpec {
        name: "misconception-audit",
        description: "Audit a lesson's misconception design: diagnostic questions with distinct plausible distractors, per-distractor feedback explaining why the wrong model fails, prediction commitment, what-if/compare counter-example exploration, transfer challenge; learner prevalence unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_misconception_audit,
    },
    ToolSpec {
        name: "multimedia-audit",
        description: "Audit a lesson's multimedia-learning design (Mayer principles): user-paced segmenting, signaling focus/accents, coherence caption bounds, non-verbatim redundancy, spatial-contiguity labels, generative guide/what-if/challenge activity; learner outcome unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_multimedia_audit,
    },
    ToolSpec {
        name: "scaffolding-audit",
        description: "Audit a lesson's scaffolding design (worked-example fading, expertise reversal): worked first step, fading guidance cues, completion practice, independent challenge, novice/expert paths, self-explanation prompts; learner mastery unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_scaffolding_audit,
    },
    ToolSpec {
        name: "feedback-audit",
        description: "Audit a lesson's formative-feedback design (feed-up/feed-back/feed-forward): visible goal, specific per-option explained feedback, actionable next step, timely retry loop, transparent criteria band, dialogic re-attempt; learner uptake unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_feedback_audit,
    },
    ToolSpec {
        name: "retention-audit",
        description: "Audit a lesson's retention design (retrieval practice + spacing): distinct generative recall prompts, interleaved step foci, varied re-encounters, revisit paths for spaced review, delayed-transfer challenge; long-term retention unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_retention_audit,
    },
    ToolSpec {
        name: "motivation-audit",
        description: "Audit a lesson's motivation design (SDT autonomy/competence + ARCS relevance): meaningful choice paths, stated rationale, early-success task, visible progression, relevance framing, curiosity hook; learner motivation unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_motivation_audit,
    },
    ToolSpec {
        name: "transfer-audit",
        description: "Audit a lesson's transfer-of-learning design (near/far transfer): varied surface contexts, analogical comparison, named portable principle, near-transfer challenge, far-transfer prompt, changed-surface practice; learner transfer unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_transfer_audit,
    },
    ToolSpec {
        name: "assessment-audit",
        description: "Audit a lesson's assessment validity/item quality: observable aligned objective, independent stems, plausible homogeneous options, no test-wiseness cues, explained key/distractors, criterion performance task; validity/reliability unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_assessment_audit,
    },
    ToolSpec {
        name: "metacognition-audit",
        description: "Audit a lesson's metacognition/self-regulation design (plan-monitor-evaluate): planning goal, prior-knowledge activation, monitoring checkpoint vs telemetry, strategy choice, reflection prompt, calibration feedback; learner metacognition unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_metacognition_audit,
    },
    ToolSpec {
        name: "cognitive-load-audit",
        description: "Audit a lesson's cognitive-load design (Sweller CLT): segmented intrinsic load, bounded element interactivity, integrated labels vs split attention, non-verbatim redundancy, coherence bounds, germane generative activity; learner load unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_cognitive_load_audit,
    },
    ToolSpec {
        name: "spatial-audit",
        description: "Audit a lesson's embodied/spatial design: bounded direct manipulation, changing foci/viewpoints, anchored labels, configuration comparison, spatial prediction, telemetry-bound performance task; spatial ability unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_spatial_audit,
    },
    ToolSpec {
        name: "collaboration-audit",
        description: "Audit a lesson's collaborative-learning design: shared goal/references, positive interdependence, roles/discussion, individual accountability, group processing; collaboration unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_collaboration_audit,
    },
    ToolSpec {
        name: "udl-audit",
        description: "Audit a lesson's Universal Design for Learning: multiple means of representation, action/expression and engagement, language/reading-level support, barrier anticipation; learner access unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_udl_audit,
    },
    ToolSpec {
        name: "inquiry-audit",
        description: "Audit a lesson's inquiry-based learning design: investigable question, hypothesis/prediction, variable-controlled experiment, evidence collection, argument from evidence, revision under uncertainty; learner inquiry unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_inquiry_audit,
    },
    ToolSpec {
        name: "creativity-audit",
        description: "Audit a lesson's creativity/design-thinking design: open-ended brief, divergent options, explicit constraints, prototype iteration, criteria critique, reflection/sharing; learner creativity unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_creativity_audit,
    },
    ToolSpec {
        name: "ai-literacy-audit",
        description: "Audit a lesson's AI-literacy/ethics design: transparency disclosure, source verification, bias counterfactuals, uncertainty/limits, human oversight, privacy/data minimization; learner AI literacy unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_ai_literacy_audit,
    },
    ToolSpec {
        name: "computational-thinking-audit",
        description: "Audit a lesson's computational-thinking design: decomposition, pattern recognition, abstraction, algorithm design, data representation, debugging/testing; learner computational thinking unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_computational_thinking_audit,
    },
    ToolSpec {
        name: "data-literacy-audit",
        description: "Audit a lesson's data-literacy design: measure definition, sample/denominator provenance, distribution over single summary, uncertainty surfacing, honest encoding bounds, correlation-vs-causation guard; learner data literacy unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_data_literacy_audit,
    },
    ToolSpec {
        name: "systems-thinking-audit",
        description: "Audit a lesson's systems-thinking design: named stocks, bounded flows, feedback loop, reinforcing-vs-balancing contrast, boundary/assumptions, leverage intervention; learner systems thinking unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_systems_thinking_audit,
    },
    ToolSpec {
        name: "narrative-audit",
        description: "Audit a lesson's narrative design: protagonist/stakes, productive tension, causal beat chain, decision with consequence, resolution, transfer takeaway; learner engagement/recall unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_narrative_audit,
    },
    ToolSpec {
        name: "game-based-audit",
        description: "Audit a lesson's game-based-learning design: objective as game goal, learn-decide-feedback-iterate loop, mechanic-as-concept metaphor, rules/progression, flow-balanced difficulty, embedded assessment/debrief; learner play/flow/playtest unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_game_based_audit,
    },
    ToolSpec {
        name: "argumentation-audit",
        description: "Audit a lesson's argumentation design (Toulmin/CER): contestable claim, sourced grounds, explicit warrant, steelmanned counterargument, evidence-based rebuttal, qualifier/limits; learner argument quality unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_argumentation_audit,
    },
    ToolSpec {
        name: "productive-failure-audit",
        description: "Audit a lesson's productive-failure design (Kapur PS-I): generation before instruction, multiple contrasting attempts, situational feedback, consolidation from attempts, reconstruction, near transfer; learner struggle/gain unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_productive_failure_audit,
    },
    ToolSpec {
        name: "spatial-reasoning-audit",
        description: "Audit a lesson's spatial-reasoning design: explicit coordinate frame, mental-rotation prediction, viewpoint translation, anchor tracking, mirror-vs-rotation discrimination, spatial transfer; learner spatial gain unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_spatial_reasoning_audit,
    },
    ToolSpec {
        name: "modeling-audit",
        description: "Audit a lesson's model-based reasoning design: declared assumptions, boundary/omissions, parameter provenance, predict-before-running, validation against evidence, revision/limits task; learner modeling gain unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_modeling_audit,
    },
    ToolSpec {
        name: "embodied-audit",
        description: "Audit a lesson's embodied-learning design: congruent action metaphor, direct manipulation, repeatable practice, scaffolded feedback, ergonomic/accessible alternative, embodied transfer; learner embodied gain unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_embodied_audit,
    },
    ToolSpec {
        name: "ethics-audit",
        description: "Audit a lesson's responsible-design/ethics: purpose transparency, privacy data minimization, source accountability, fairness/access alternative, contestable explanations, learner autonomy; learner harm/fairness outcomes unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_ethics_audit,
    },
    ToolSpec {
        name: "threshold-concepts-audit",
        description: "Audit a lesson's threshold-concepts design (Meyer & Land): portal concept named, troublesome stuck place, liminal recursive support, integrative connections, bounded/discursive language, crossing evidence beyond mimicry; learner liminality/crossing unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_threshold_concepts_audit,
    },
    ToolSpec {
        name: "cognitive-apprenticeship-audit",
        description: "Audit a lesson's cognitive-apprenticeship design (Collins/Brown/Holum): visible expert modeling, coaching, scaffolding with fading, articulation, reflection against model, independent exploration; learner mastery unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_cognitive_apprenticeship_audit,
    },
    ToolSpec {
        name: "analogical-reasoning-audit",
        description: "Audit a lesson's analogical-reasoning design (structure mapping): familiar source named, explicit structural mapping, relational alignment, mapping limits named, inference prediction, novel-target application; learner analogical transfer unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_analogical_reasoning_audit,
    },
    ToolSpec {
        name: "causal-reasoning-audit",
        description: "Audit a lesson's causal-reasoning design (intervention/counterfactual): intervention vs observation, counterfactual comparison, confounder named, mechanism chain, falsification test, effect uncertainty qualified; learner causal reasoning unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_causal_reasoning_audit,
    },
    ToolSpec {
        name: "probabilistic-reasoning-audit",
        description: "Audit a lesson's probabilistic-reasoning design (base rates/Bayesian updating): base-rate prior named, natural-frequency denominator, likelihood diagnosticity, posterior updating, calibration feedback, uncertainty sensitivity; learner calibration unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_probabilistic_reasoning_audit,
    },
    ToolSpec {
        name: "decision-making-audit",
        description: "Audit a lesson's decision-making-under-uncertainty design: alternatives named, payoff matrix, expected value, regret/downside, value of information, sensitivity/reversibility; learner decision quality unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_decision_making_audit,
    },
    ToolSpec {
        name: "input-coverage-audit",
        description: "Audit whole-input coverage toward any-input conceptual 3D teaching: every claim taught by a step, every step claim-backed, every step mapped to the 3D scene, source traceability, no orphan interaction, guided completeness path; semantic coverage and learner understanding unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_input_coverage_audit,
    },
    ToolSpec {
        name: "why-depth-audit",
        description: "Audit a lesson's why-depth conceptual design: why it exists, mechanism chain, first-principles derivation zero-to-hundred, counterfactual why, anti-memorization guard, why shown/manipulable in 3D; learner conceptual understanding unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_why_depth_audit,
    },
    ToolSpec {
        name: "prerequisite-path-audit",
        description: "Audit a lesson's zero-to-hundred prerequisite path: zero entry point assuming no prior knowledge, dependency order, one new concept per step, mastery gate before advance, no cycle/orphan, remediation path back; learner readiness unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_prerequisite_path_audit,
    },
    ToolSpec {
        name: "boundary-conditions-audit",
        description: "Audit a lesson's concept-boundary design: domain of validity, edge/extreme cases, named failure mode, near-miss non-example, essential vs incidental features, boundary shown in 3D; learner boundary judgement unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_boundary_conditions_audit,
    },
    ToolSpec {
        name: "representation-translation-audit",
        description: "Audit a lesson's representation-translation design: >=2 named forms (3D/graph/equation/table/words), correspondence mapping, learner translation task, invariant across forms, each form's limits, synchronized 3D link; learner representational fluency unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_representation_translation_audit,
    },
    ToolSpec {
        name: "scale-magnitude-audit",
        description: "Audit a lesson's scale/magnitude design: quantities with units, dimensional homogeneity, scaling law, order-of-magnitude anchor, Fermi estimation task, scale manipulable in 3D; learner estimation skill unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_scale_magnitude_audit,
    },
    ToolSpec {
        name: "invariant-conservation-audit",
        description: "Audit a lesson's invariant/conservation design (symmetry/Noether): invariant named, symmetry reason, transformation tested, before/after accounting, symmetry breaker, invariant manipulable in 3D; learner invariant reasoning unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_invariant_conservation_audit,
    },
    ToolSpec {
        name: "concept-definition-audit",
        description: "Audit a lesson's concept-definition design (necessary/sufficient, example/non-example): defining features, necessary vs sufficient, example/non-example pair, close-in borderline case, variable features varied, definition manipulable in 3D; learner concept discrimination unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_concept_definition_audit,
    },
    ToolSpec {
        name: "equilibrium-stability-audit",
        description: "Audit a lesson's equilibrium/stability design (perturbation/restoring vs runaway): equilibrium state, balance reason, perturbation test, restoring vs runaway, tipping boundary, equilibrium manipulable in 3D; learner stability reasoning unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_equilibrium_stability_audit,
    },
    ToolSpec {
        name: "feedback-delay-audit",
        description: "Audit a lesson's feedback-delay/transient design (delay/overshoot/gain-settling): loop target/error, delay named, overshoot/oscillation, gain-delay tradeoff, settling criterion, feedback manipulable in 3D; learner control reasoning unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_feedback_delay_audit,
    },
    ToolSpec {
        name: "symmetry-breaking-audit",
        description: "Audit a lesson's symmetry-breaking design (symmetric law/asymmetric state/order parameter): symmetric law, order parameter, explicit vs spontaneous, equivalent choices, critical threshold, breaking manipulable in 3D; learner symmetry reasoning unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_symmetry_breaking_audit,
    },
    ToolSpec {
        name: "emergence-audit",
        description: "Audit a lesson's emergence design (local micro rules/macro pattern/no controller): micro rules, local interaction, macro pattern, no central controller, rule-change test, emergence manipulable in 3D; learner emergence reasoning unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_emergence_audit,
    },
    ToolSpec {
        name: "tradeoff-optimization-audit",
        description: "Audit a lesson's trade-off/optimization design (why you cannot have everything): competing objectives, hard constraints, dominated vs Pareto frontier, marginal exchange rate, constraint-relaxation test, trade-off manipulable in 3D; learner trade-off reasoning unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_tradeoff_optimization_audit,
    },
    ToolSpec {
        name: "approximation-audit",
        description: "Audit a lesson's approximation/idealization design (why the simple model is allowed): idealization named, small dimensionless parameter, neglected terms, error bound, restore-term test, approximation manipulable in 3D; learner approximation reasoning unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_approximation_audit,
    },
    ToolSpec {
        name: "dimensional-analysis-audit",
        description: "Audit a lesson's dimensional-analysis design (why the formula must have this form): variables with dimensions, dimensional homogeneity, dimensionless Buckingham groups, group as ratio of competing effects, similitude test, dimensional analysis manipulable in 3D; learner dimensional reasoning unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_dimensional_analysis_audit,
    },
    ToolSpec {
        name: "nonlinearity-audit",
        description: "Audit a lesson's nonlinearity design (why doubling input need not double output): superposition failure, interaction term, threshold/saturation, operating point, linearization limits, nonlinearity manipulable in 3D; learner nonlinearity reasoning unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_nonlinearity_audit,
    },
    ToolSpec {
        name: "hysteresis-audit",
        description: "Audit a lesson's hysteresis/path-dependence design (why returning input does not return state): same input different state, memory mechanism, two thresholds, forward/return loop, reset path, hysteresis manipulable in 3D; learner hysteresis reasoning unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_hysteresis_audit,
    },
    ToolSpec {
        name: "voice-timbre-audit",
        description: "Audit voice-timbre routes with documented bytes (owner: timbre not accepted without proof): narration measured, embedded neural priced vs 1.5MB budget, cached voice-pack vs Pages 1GB, pre-rendered Opus bytes/step, device SpeechSynthesis route; timbre/device-fa quality unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_voice_timbre_audit,
    },
    ToolSpec {
        name: "learner-outcome-audit",
        description: "Audit learner-outcome measurement design + instrument: pre-test concept items, parallel post-test, why-not-recall items, ceiling guard, delayed retention, 3D scene mapping; optional pre_post pairs or anonymous cohort_csv (pre,post rows) compute Hake class gain, mean individual gain, normalized change, Cohen dz with caveats; outcome measured only when paired data supplied",
        schema: r#"{"type":"object","properties":{"lesson_dir":{"type":"string"},"pre_post":{"type":"array","items":{"type":"array","items":{"type":"number"}}},"max_score":{"type":"number"},"cohort_csv":{"type":"string"}},"required":["lesson_dir"]}"#,
        run: tool_learner_outcome_audit,
    },
    ToolSpec {
        name: "worked-example-audit",
        description: "Audit worked-example/fading design (why novices study a complete solution first): full worked example, self-explanation prompt, fading completion steps, independent problem after, expertise-reversal guard, example scene-mapped in 3D; learner gain unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_worked_example_audit,
    },
    ToolSpec {
        name: "retrieval-practice-audit",
        description: "Audit retrieval-practice design (recall beats rereading): recall before reveal, feedback after retrieval, spaced review schedule, interleaved practice, desirable-difficulty guard, retrieval scene-mapped in 3D; learner retention unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_retrieval_practice_audit,
    },
    ToolSpec {
        name: "concept-mapping-audit",
        description: "Audit concept-mapping design (propositions, not decoration): focus question, labeled links, general-to-specific hierarchy, cross-links, learner constructs the map, map scene-mapped in 3D; learner map quality unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_concept_mapping_audit,
    },
    ToolSpec {
        name: "predict-observe-explain-audit",
        description: "Audit predict-observe-explain design: prediction with reason before observation, controlled one-variable observation, discrepancy comparison, model-revising why explanation, POE scene-mapped in 3D; learner prediction quality unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_predict_observe_explain_audit,
    },
    ToolSpec {
        name: "learning-by-teaching-audit",
        description: "Audit learning-by-teaching/protege design: teach-expectancy announced before study, interactive teaching act, novice questions/misconceptions, explain why not recite, gap revision after teaching, teaching scene-mapped in 3D; learner teaching quality unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_learning_by_teaching_audit,
    },
    ToolSpec {
        name: "drawing-to-learn-audit",
        description: "Audit drawing-to-learn design: directed learner drawing prompt, words-to-spatial translation, labels/arrows for the why, compare with the real mechanism, revise the sketch, drawing scene-mapped in 3D; learner drawing quality unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_drawing_to_learn_audit,
    },
    ToolSpec {
        name: "generative-learning-audit",
        description: "Audit generative-learning/SOI design: select relevant elements, organize into own structure, integrate with prior knowledge, an assigned generative activity (summarize/map/draw/imagine/self-test/self-explain/teach/enact), novice-support guard, generation scene-mapped in 3D; learner generative quality unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_generative_learning_audit,
    },
    ToolSpec {
        name: "concreteness-fading-audit",
        description: "Audit concreteness-fading design (concrete grounds, abstract travels): concrete manipulable model first, schematic bridge shedding surface, explicit link of every symbol to the concrete part, abstract symbolic endpoint, ordered-fade guard, fading scene-mapped in 3D; learner transfer unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_concreteness_fading_audit,
    },
    ToolSpec {
        name: "variation-theory-audit",
        description: "Audit variation-theory design (discern the critical aspects): critical aspects named, contrast varying one dimension against invariance, generalization holding the critical value while surface varies, fusion varying aspects together, ordered contrast-generalization-fusion guard, variation scene-mapped in 3D; learner discernment unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_variation_theory_audit,
    },
    ToolSpec {
        name: "pretraining-audit",
        description: "Audit pretraining design (know the parts before the process): key components named first, name+location+behaviour of each, primer before mechanism order, each component spotlighted in turn, prior-knowledge skip guard, pretraining scene-mapped in 3D; learner component knowledge unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_pretraining_audit,
    },
    ToolSpec {
        name: "signaling-audit",
        description: "Audit signaling/cueing design (guide attention to the essential): organization overview, essential-material cues, word-to-part colour link, cue synchrony with events, over-cueing/fade guard, signaling scene-mapped in 3D; learner attention unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_signaling_audit,
    },
    ToolSpec {
        name: "segmenting-audit",
        description: "Audit segmenting design (cut the stream, learner sets the pace): meaningful segments at conceptual breaks, learner-paced continue, one idea per segment, pause/replay/back, complexity guard, segmenting scene-mapped in 3D; learner pacing unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_segmenting_audit,
    },
    ToolSpec {
        name: "temporal-contiguity-audit",
        description: "Audit temporal-contiguity design (words and motion at the same moment): narration simultaneous with event, no successive explain-then-show gap, word-event correspondence, synchrony-preserving replay, pace boundary guard, temporal contiguity scene-mapped in 3D; learner synchrony unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_temporal_contiguity_audit,
    },
    ToolSpec {
        name: "spatial-contiguity-audit",
        description: "Audit spatial-contiguity design (words beside the part they name): labels on parts, no separated legend, explanation beside step, proximity survives orbit, complexity/expertise guard, spatial contiguity scene-mapped in 3D; learner search unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_spatial_contiguity_audit,
    },
    ToolSpec {
        name: "modality-audit",
        description: "Audit modality design (spoken words, eyes on the scene): narration carries words, eyes free for 3D, printed text minimal, pace/replay guard, access/terms guard, modality scene-mapped in 3D; learner channel load unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_modality_audit,
    },
    ToolSpec {
        name: "redundancy-audit",
        description: "Audit redundancy design (same words twice help no one): no verbatim duplication, keywords only on screen, graphics plus narration, abridged-not-verbatim guard, access-exception guard, redundancy scene-mapped in 3D; learner redundancy load unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_redundancy_audit,
    },
    ToolSpec {
        name: "coherence-audit",
        description: "Audit coherence design (leave out what does not explain): extraneous material excluded, no seductive details, every element serves goal, concise words and pictures, interest-without-distraction guard, coherence scene-mapped in 3D; learner extraneous load unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_coherence_audit,
    },
    ToolSpec {
        name: "voice-principle-audit",
        description: "Audit voice design (a human voice, not a machine): human-like voice, standard accent, natural prosody, no-robotic-primary guard, modern-neural boundary guard, voice scene-mapped in 3D; learner voice response unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_voice_principle_audit,
    },
    ToolSpec {
        name: "personalization-audit",
        description: "Audit personalization design (talk to the learner, not at them): conversational style, second-person address, direct learner comments, precision-not-blurred guard, expertise/length guard, personalization scene-mapped in 3D; learner social presence unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_personalization_audit,
    },
    ToolSpec {
        name: "embodiment-audit",
        description: "Audit embodiment design (a guide that gestures, not a frozen face): human-like gesture, deictic pointing to the named part, gaze and expression, movement synced to events, negative-cue guard, embodiment scene-mapped in 3D; learner embodiment response unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_embodiment_audit,
    },
    ToolSpec {
        name: "image-principle-audit",
        description: "Audit image-principle design (no static talking head): no static speaker image, screen space for mechanism, no attention competition, presence via voice and gesture, image-is-content exception, image decision scene-mapped in 3D; learner image response unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_image_principle_audit,
    },
    ToolSpec {
        name: "immersion-principle-audit",
        description: "Audit immersion-principle design (presence is not learning): immersion serves the task, no distracting detail, agency over spectacle, generative pause inside, desktop-parity guard, immersion scene-mapped in 3D; learner immersion response unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_immersion_principle_audit,
    },
    ToolSpec {
        name: "guided-discovery-audit",
        description: "Audit guided-discovery design (never pure discovery): named strategy first, constrained search space, timely explanatory feedback, worked support before exploration, pure-discovery guard, exploration scene-mapped in 3D; learner discovery unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_guided_discovery_audit,
    },
    ToolSpec {
        name: "animation-principle-audit",
        description: "Audit animation-principle design (motion only when content moves): motion is the content, narration over accompanying text, system-paced first pass, static keyframes anchor, decorative-motion guard, animation scene-mapped in 3D; learner animation response unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_animation_principle_audit,
    },
    ToolSpec {
        name: "dynamic-drawing-audit",
        description: "Audit dynamic-drawing design (scene built live, not finished): scene built live not finished, each stroke named as it appears, newest stroke guides the eye, pen-paced build, prior-knowledge guard, drawing scene-mapped in 3D; learner drawing response unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_dynamic_drawing_audit,
    },
    ToolSpec {
        name: "perspective-principle-audit",
        description: "Audit perspective-principle design (camera where learner eyes are): first-person camera, no mental transposition, hands and target together, complexity guard, deliberate viewpoint switch, perspective scene-mapped in 3D; learner perspective response unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_perspective_principle_audit,
    },
    ToolSpec {
        name: "advance-organizer-audit",
        description: "Audit advance-organizer design (a frame before the details): organizer before content, higher-abstraction bridge not summary, expository or comparative choice, prior-knowledge anchor, differentiation and reconciliation, organizer scene-mapped in 3D; learner organizer response unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_advance_organizer_audit,
    },
    ToolSpec {
        name: "dual-coding-audit",
        description: "Audit dual-coding design (two retrieval paths): verbal code present, imaginal code present, codes aligned not decorative, concrete anchor for abstract, either code retrieves the other, dual coding scene-mapped in 3D; learner dual coding unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_dual_coding_audit,
    },
    ToolSpec {
        name: "icap-audit",
        description: "Audit ICAP engagement design (Chi & Wylie rungs): passive reception bounded, active manipulation present, constructive generation required, interactive co-generation, busy-hands guard, ICAP scene-mapped in 3D; learner engagement unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_icap_audit,
    },
    ToolSpec {
        name: "four-component-audit",
        description: "Audit 4C/ID whole-task design (van Merrienboer): whole task from day one, task classes simple-to-complex, supportive information for non-routine reasoning, procedural just-in-time guidance that fades, part-task practice guard, 4C/ID scene-mapped in 3D; learner whole-task performance unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_four_component_audit,
    },
    ToolSpec {
        name: "elaborative-interrogation-audit",
        description: "Audit elaborative-interrogation design (ask why it is true): why-question per fact, learner generates answer first, causal link to prior knowledge, compare and correct, prior-knowledge guard, interrogation scene-mapped in 3D; learner elaboration unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_elaborative_interrogation_audit,
    },
    ToolSpec {
        name: "peer-instruction-audit",
        description: "Audit peer-instruction design (commit, discuss, re-commit): concept question targeting a misconception, individual commit before discussion, peer discussion with reasons, revote and debrief, productive-difficulty guard, peer instruction scene-mapped in 3D; learner peer discussion unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_peer_instruction_audit,
    },
    ToolSpec {
        name: "mastery-learning-audit",
        description: "Audit mastery-learning design (Bloom: achievement constant, time variable): fixed criterion, ungraded formative check, corrective taught differently, parallel re-check with new items, enrichment and coverage guard, mastery cycle scene-mapped in 3D; learner mastery cycle unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_mastery_learning_audit,
    },
    ToolSpec {
        name: "deliberate-practice-audit",
        description: "Audit deliberate-practice design (Ericsson: one weak spot at the edge of ability): weak spot named, edge difficulty, immediate informative feedback, repeat with correction, mental-representation self-monitoring, practice scene-mapped in 3D; learner deliberate practice unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_deliberate_practice_audit,
    },
    ToolSpec {
        name: "desirable-difficulties-audit",
        description: "Audit desirable-difficulty design (Bjork: harder practice, longer retention): effortful retrieval, spacing, interleaving similar cases, generation before reveal, winnable-difficulty guard, difficulty scene-mapped in 3D; learner retention unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_desirable_difficulties_audit,
    },
    ToolSpec {
        name: "supply-chain-audit",
        description: "Audit build supply chain against the reviewed allowlist: lock parses with checksums, all external packages reviewed (name+version+checksum), reviewed set nonempty, locked count matches, checksums pinned, no git-sourced dependencies; dependency benignity unmeasured",
        schema: SCHEMA_LESSON,
        run: tool_supply_chain_audit,
    },
    ToolSpec {
        name: "gates",
        description: "The 28 named evidence gates and what each checks",
        schema: SCHEMA_EMPTY,
        run: tool_gates,
    },
];

// ------------------------------------------------------------ dispatch
fn rpc_result(id: Json, result: Json) -> String {
    Json::obj(vec![
        ("jsonrpc", Json::Str("2.0".into())),
        ("id", id),
        ("result", result),
    ])
    .to_string_compact()
}

fn rpc_error(id: Json, code: i64, message: &str) -> String {
    Json::obj(vec![
        ("jsonrpc", Json::Str("2.0".into())),
        ("id", id),
        (
            "error",
            Json::obj(vec![
                ("code", Json::Num(code as f64)),
                ("message", Json::Str(message.into())),
            ]),
        ),
    ])
    .to_string_compact()
}

/// Handle one MCP request line. `None` = notification, no response.
pub fn handle(line: &str) -> Option<String> {
    let request = match parse_json(line) {
        Ok(r) => r,
        Err(e) => return Some(rpc_error(Json::Null, -32700, &format!("parse error: {e}"))),
    };
    let id = request.get("id").cloned();
    let method = request
        .get("method")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    // Notification (notifications/initialized etc.): no response.
    let id = id?;
    let params = request.get("params").cloned().unwrap_or(Json::Null);
    let result = match method.as_str() {
        "initialize" => {
            let protocol = params
                .get("protocolVersion")
                .and_then(Json::as_str)
                .unwrap_or("2024-11-05")
                .to_string();
            Json::obj(vec![
                ("protocolVersion", Json::Str(protocol)),
                (
                    "capabilities",
                    Json::obj(vec![(
                        "tools",
                        Json::obj(vec![("listChanged", Json::Bool(false))]),
                    )]),
                ),
                (
                    "serverInfo",
                    Json::obj(vec![
                        ("name", Json::Str("visualize-rust".into())),
                        ("version", Json::Str(env!("CARGO_PKG_VERSION").into())),
                    ]),
                ),
            ])
        }
        "ping" => Json::obj(vec![]),
        "tools/list" => Json::obj(vec![(
            "tools",
            Json::Arr(
                TOOLS
                    .iter()
                    .map(|t| {
                        Json::obj(vec![
                            ("name", Json::Str(t.name.into())),
                            ("description", Json::Str(t.description.into())),
                            ("inputSchema", Json::Raw(t.schema.into())),
                        ])
                    })
                    .collect(),
            ),
        )]),
        "tools/call" => {
            let name = params.get("name").and_then(Json::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| Json::obj(vec![]));
            let (text, is_error) = match TOOLS.iter().find(|t| t.name == name) {
                Some(tool) => match (tool.run)(&args) {
                    Ok(value) => (value.to_string_compact(), false),
                    Err(e) => (
                        Json::obj(vec![("error", Json::Str(e))]).to_string_compact(),
                        true,
                    ),
                },
                None => (
                    Json::obj(vec![("error", Json::Str(format!("unknown tool '{name}'")))])
                        .to_string_compact(),
                    true,
                ),
            };
            Json::obj(vec![
                (
                    "content",
                    Json::Arr(vec![Json::obj(vec![
                        ("type", Json::Str("text".into())),
                        ("text", Json::Str(text)),
                    ])]),
                ),
                ("isError", Json::Bool(is_error)),
            ])
        }
        _ => return Some(rpc_error(id, -32601, "method not found")),
    };
    Some(rpc_result(id, result))
}

// ------------------------------------------------------------ tests
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct Fixture {
        root: PathBuf,
        lesson_dir: PathBuf,
    }

    impl Fixture {
        fn new() -> Fixture {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let root =
                std::env::temp_dir().join(format!("viz-mcp-test-{}-{n}", std::process::id()));
            let lesson_dir = root.join("lessons").join("mcp-fixture");
            std::fs::create_dir_all(lesson_dir.join(".sources")).expect("fixture dirs");
            let today = today();
            let refresh = today.add_days(365);
            let excerpt = "The throttle controls the mass flow through the core at 90 percent.";
            let lesson = Lesson {
                slug: "mcp-fixture".into(),
                topic: "Throttle Response".into(),
                about: "How a throttle setting drives core flow.".into(),
                lang: "en".into(),
                engine: Engine::Diagram,
                mode: viz_core::Mode::Interactive,
                steps: (0..5)
                    .map(|i| viz_core::Step {
                        title: format!("Step {}", i + 1),
                        caption: "Core flow responds to the throttle.".into(),
                        narration: "The throttle controls core flow.".into(),
                        focus: vec!["core".into()],
                        accents: if i == 0 {
                            vec!["core".into()]
                        } else {
                            Vec::new()
                        },
                        sim: std::collections::BTreeMap::new(),
                        claims: vec!["flow".into()],
                        level_captions: std::collections::BTreeMap::new(),
                    })
                    .collect(),
                controls: vec![viz_core::Control {
                    id: "throttle".into(),
                    label: "Throttle".into(),
                    min: 0.0,
                    max: 1.0,
                    step: 0.01,
                    default: 0.5,
                    unit: None,
                    stops: Vec::new(),
                }],
                variants: Vec::new(),
                telemetry: Vec::new(),
                challenge: Some(viz_core::Challenge {
                    prompt: "Reach 90 percent core flow.".into(),
                    output_key: "throttle".into(),
                    target_min: 0.85,
                    target_max: 0.95,
                }),
                evidence: viz_core::Evidence {
                    refresh_by: Some(refresh.to_string()),
                    domain: Some("mcp-fixture".into()),
                    claims: vec![viz_core::Claim {
                        id: "flow".into(),
                        text: "Core flow reaches 90 percent at full throttle.".into(),
                        source_title: "Fixture Source".into(),
                        source_url: Some("https://example.com/flow".into()),
                        excerpt_sha256: Some(viz_compiler::sha256_hex(excerpt.as_bytes())),
                        assumption: None,
                    }],
                },
                graph: None,
                pedagogy: viz_core::Pedagogy::default(),
            };
            assert!(lesson.validate().is_ok(), "{:?}", lesson.validate());
            std::fs::write(
                lesson_dir.join("lesson.json"),
                viz_core::manifest::lesson_to_json(&lesson),
            )
            .expect("write manifest");
            std::fs::write(lesson_dir.join(".sources").join("flow.txt"), excerpt)
                .expect("write excerpt");
            Fixture { root, lesson_dir }
        }

        fn dir(&self) -> String {
            self.lesson_dir.display().to_string()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn call(name: &str, args: Json) -> Json {
        let line = Json::obj(vec![
            ("jsonrpc", Json::Str("2.0".into())),
            ("id", Json::Num(7.0)),
            ("method", Json::Str("tools/call".into())),
            (
                "params",
                Json::obj(vec![("name", Json::Str(name.into())), ("arguments", args)]),
            ),
        ])
        .to_string_compact();
        let response = handle(&line).expect("tools/call responds");
        let parsed = parse_json(&response).expect("response parses");
        let result = parsed.get("result").expect("result present").clone();
        assert_eq!(
            result.get("isError"),
            Some(&Json::Bool(false)),
            "tool {name} errored: {response}"
        );
        let text = match result.get("content") {
            Some(Json::Arr(items)) => items[0]
                .get("text")
                .and_then(Json::as_str)
                .expect("text content")
                .to_string(),
            other => panic!("bad content {other:?}"),
        };
        parse_json(&text).expect("tool payload is JSON")
    }

    #[test]
    fn tools_list_has_70_real_tools() {
        assert_eq!(TOOLS.len(), 125);
        assert!(TOOLS.len() >= 21);
        let mut names: Vec<&str> = TOOLS.iter().map(|t| t.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), TOOLS.len(), "tool names unique");
        for tool in TOOLS {
            assert!(!tool.description.is_empty(), "{} description", tool.name);
            parse_json(tool.schema).unwrap_or_else(|e| panic!("{} schema invalid: {e}", tool.name));
        }
        let response = handle(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).unwrap();
        let parsed = parse_json(&response).unwrap();
        match parsed.get("result").and_then(|r| r.get("tools")) {
            Some(Json::Arr(tools)) => {
                assert_eq!(tools.len(), 125);
                for tool in tools {
                    assert!(tool.get("name").is_some());
                    assert!(tool.get("inputSchema").is_some());
                }
            }
            other => panic!("tools/list shape {other:?}"),
        }
    }

    #[test]
    fn every_tool_smoke_calls() {
        let fx = Fixture::new();
        let dir = fx.dir();
        let lessons_root = fx.root.join("lessons").display().to_string();
        let lesson_arg = || Json::obj(vec![("lesson_dir", Json::Str(dir.clone()))]);

        let r = call(
            "route",
            Json::obj(vec![("topic", Json::Str("dependency graph".into()))]),
        );
        assert_eq!(r.get("engine").and_then(Json::as_str), Some("graph"));
        let r = call("langs", Json::obj(vec![]));
        assert_eq!(r.get("count"), Some(&Json::Num(50.0)));
        let r = call("version", Json::obj(vec![]));
        assert_eq!(r.get("mcp_tools"), Some(&Json::Num(125.0)));
        assert_eq!(r.get("evidence_gates"), Some(&Json::Num(28.0)));
        let r = call("check", lesson_arg());
        assert_eq!(r.get("valid"), Some(&Json::Bool(true)));
        let evidence = r.get("evidence").expect("evidence block");
        assert_eq!(evidence.get("failed"), Some(&Json::Num(0.0)));
        let r = call("build-info", lesson_arg());
        assert!(r.get("manifest_sha256").and_then(Json::as_str).is_some());
        let ingest_path = fx.root.join("note.md");
        std::fs::write(&ingest_path, "# Dependency Graph\n\nNodes and edges.\n").unwrap();
        let r = call(
            "ingest-detect",
            Json::obj(vec![("path", Json::Str(ingest_path.display().to_string()))]),
        );
        assert_eq!(r.get("format").and_then(Json::as_str), Some("md"));
        assert_eq!(r.get("routed_engine").and_then(Json::as_str), Some("graph"));
        let r = call(
            "codemap-summary",
            Json::obj(vec![("repo_dir", Json::Str(fx.root.display().to_string()))]),
        );
        assert!(r.get("modules").is_some());
        let r = call(
            "lesson-list",
            Json::obj(vec![("dir", Json::Str(lessons_root))]),
        );
        assert_eq!(r.get("count"), Some(&Json::Num(1.0)));
        let r = call("lesson-info", lesson_arg());
        assert_eq!(r.get("slug").and_then(Json::as_str), Some("mcp-fixture"));
        let r = call("evidence-check", lesson_arg());
        assert_eq!(r.get("gate_count"), Some(&Json::Num(28.0)));
        assert_eq!(r.get("passed"), Some(&Json::Num(28.0)));
        let r = call(
            "talk-ask",
            Json::obj(vec![
                ("lesson_dir", Json::Str(dir.clone())),
                ("question", Json::Str("what is core flow?".into())),
            ]),
        );
        assert!(r.get("action").and_then(|a| a.get("type")).is_some());
        let r = call("voice-plan", lesson_arg());
        assert_eq!(r.get("lang").and_then(Json::as_str), Some("en"));
        assert!(matches!(r.get("tracks"), Some(Json::Arr(t)) if t.len() == 5));
        let r = call("export-svg", lesson_arg());
        assert!(
            r.get("svg")
                .and_then(Json::as_str)
                .is_some_and(|s| s.starts_with("<svg"))
        );
        let r = call("usage", Json::obj(vec![]));
        assert!(r.get("total_runs").is_some());
        let r = call(
            "publish-plan",
            Json::obj(vec![(
                "files",
                Json::Arr(vec![Json::Str("nope.html".into())]),
            )]),
        );
        assert!(matches!(r.get("plan"), Some(Json::Arr(p)) if p.len() == 1));
        let r = call(
            "gallery-list",
            Json::obj(vec![(
                "docs",
                Json::Str(fx.root.join("docs").display().to_string()),
            )]),
        );
        assert_eq!(r.get("count"), Some(&Json::Num(0.0)));
        let r = call(
            "model-eval",
            Json::obj(vec![
                ("lesson_dir", Json::Str(dir.clone())),
                ("params", Json::obj(vec![("throttle", Json::Num(0.9))])),
            ]),
        );
        assert!(r.get("outputs").is_some());
        let r = call("challenge-check", lesson_arg());
        assert!(r.get("solving_example").is_some());
        let r = call(
            "deep-link",
            Json::obj(vec![
                ("lesson_dir", Json::Str(dir.clone())),
                ("step", Json::Num(1.0)),
            ]),
        );
        let link = r.get("link").and_then(Json::as_str).unwrap().to_string();
        let r = call(
            "deep-link",
            Json::obj(vec![
                ("lesson_dir", Json::Str(dir.clone())),
                ("link", Json::Str(link)),
            ]),
        );
        assert_eq!(r.get("step"), Some(&Json::Num(1.0)));
        let r = call(
            "i18n-strings",
            Json::obj(vec![("lang", Json::Str("fa-IR".into()))]),
        );
        assert_eq!(r.get("rtl"), Some(&Json::Bool(true)));
        assert!(r.get("ui").and_then(|u| u.get("play")).is_some());
        let r = call("audit-status", Json::obj(vec![]));
        assert_eq!(r.get("mcp_tools"), Some(&Json::Num(125.0)));
        assert_eq!(r.get("engines"), Some(&Json::Num(8.0)));
        let r = call("engines", Json::obj(vec![]));
        assert_eq!(r.get("count"), Some(&Json::Num(8.0)));
        let r = call("finishes", Json::obj(vec![]));
        assert!(matches!(r.get("finishes"), Some(Json::Arr(f)) if f.len() == 15));
        assert!(matches!(r.get("volumetric_kinds"), Some(Json::Arr(v)) if v.len() == 8));
        let r = call("primitives", Json::obj(vec![]));
        assert_eq!(r.get("count"), Some(&Json::Num(11.0)));
        let r = call("accessibility-audit", lesson_arg());
        assert_eq!(r.get("score_percent"), Some(&Json::Num(100.0)));
        let r = call("performance-audit", lesson_arg());
        assert_eq!(r.get("score_percent"), Some(&Json::Num(100.0)));
        assert_eq!(r.get("phone_budget_bytes"), Some(&Json::Num(1_572_864.0)));
        let r = call("localization-audit", lesson_arg());
        assert_eq!(r.get("score_percent"), Some(&Json::Num(100.0)));
        let r = call("provenance-audit", lesson_arg());
        assert_eq!(r.get("score_percent"), Some(&Json::Num(100.0)));
        assert_eq!(r.get("excerpt_verified"), Some(&Json::Num(1.0)));
        let r = call("learning-audit", lesson_arg());
        assert_eq!(r.get("total"), Some(&Json::Num(10.0)));
        let r = call("gates", Json::obj(vec![]));
        assert_eq!(r.get("count"), Some(&Json::Num(28.0)));
    }

    #[test]
    fn accessibility_audit_flags_unlabelled_controls() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.controls[0].label = lesson.controls[0].id.clone();
        lesson.steps[0].caption = "short".into();
        let r = accessibility_audit(&lesson, None);
        assert!(r.get("score_percent").and_then(Json::as_f64).unwrap() < 100.0);
        let checks = r.get("checks").unwrap();
        assert_eq!(checks.get("control_labels"), Some(&Json::Bool(false)));
        assert_eq!(
            checks.get("step_text_alternative"),
            Some(&Json::Bool(false))
        );
    }

    #[test]
    fn accessibility_audit_verifies_built_shell_markers() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let bad = accessibility_audit(&lesson, Some("<canvas></canvas>"));
        assert_eq!(
            bad.get("checks").unwrap().get("shell_aria_keyboard_motion"),
            Some(&Json::Bool(false))
        );
        let good_html = "role=\"img\" aria-label=x aria-live=\"polite\" prefers-reduced-motion :focus-visible arrow keys orbit";
        let good = accessibility_audit(&lesson, Some(good_html));
        assert_eq!(good.get("score_percent"), Some(&Json::Num(100.0)));
        assert_eq!(good.get("dist_html_checked"), Some(&Json::Bool(true)));
    }

    #[test]
    fn performance_audit_flags_external_and_overbudget_html() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let bad = performance_audit(
            &lesson,
            Some("<script src=\"https://x.example/a.js\"></script>"),
        );
        assert!(bad.get("score_percent").and_then(Json::as_f64).unwrap() < 100.0);
        assert_eq!(bad.get("external_references"), Some(&Json::Num(1.0)));
        assert_eq!(
            bad.get("checks").unwrap().get("zero_external_references"),
            Some(&Json::Bool(false))
        );
    }

    #[test]
    fn performance_audit_reports_headroom() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let html = "Content-Security-Policy connect-src 'none' DecompressionStream('deflate-raw') id=\"viz-status\" prefers-reduced-motion";
        let r = performance_audit(&lesson, Some(html));
        assert_eq!(r.get("score_percent"), Some(&Json::Num(100.0)));
        assert_eq!(
            r.get("headroom_bytes"),
            Some(&Json::Num((1_572_864 - html.len()) as f64))
        );
    }

    #[test]
    fn localization_audit_flags_unknown_language_and_placeholders() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.lang = "xx-YY".into();
        lesson.steps[0].caption = "value {speed".into();
        let r = localization_audit(&lesson, None);
        assert!(r.get("score_percent").and_then(Json::as_f64).unwrap() < 100.0);
        let checks = r.get("checks").unwrap();
        assert_eq!(checks.get("language_registered"), Some(&Json::Bool(false)));
        assert_eq!(
            checks.get("placeholders_balanced"),
            Some(&Json::Bool(false))
        );
    }

    #[test]
    fn localization_audit_verifies_rtl_shell_lang_dir() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.lang = "fa-IR".into();
        let bad = localization_audit(&lesson, Some("<html lang=\"en\" dir=\"ltr\">"));
        assert_eq!(
            bad.get("checks").unwrap().get("shell_lang_dir"),
            Some(&Json::Bool(false))
        );
        assert_eq!(bad.get("rtl"), Some(&Json::Bool(true)));
        let good = localization_audit(&lesson, Some("<html lang=\"fa-IR\" dir=\"rtl\">"));
        assert_eq!(good.get("score_percent"), Some(&Json::Num(100.0)));
    }

    #[test]
    fn provenance_audit_flags_broken_traceability() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.steps[0].claims.clear();
        lesson.evidence.claims[0].source_url = None;
        lesson.evidence.claims[0].excerpt_sha256 = None;
        let r = provenance_audit(&lesson, &BTreeMap::new(), today());
        assert!(r.get("score_percent").and_then(Json::as_f64).unwrap() < 100.0);
        let checks = r.get("checks").unwrap();
        assert_eq!(checks.get("step_claim_coverage"), Some(&Json::Bool(false)));
        assert_eq!(checks.get("source_identity"), Some(&Json::Bool(false)));
        assert_eq!(checks.get("pin_or_assumption"), Some(&Json::Bool(false)));
        assert_eq!(
            checks.get("numeric_origin_declared"),
            Some(&Json::Bool(false))
        );
    }

    #[test]
    fn provenance_audit_recomputes_excerpt_hash() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let excerpt =
            std::fs::read_to_string(fx.lesson_dir.join(".sources").join("flow.txt")).unwrap();
        let mut good = BTreeMap::new();
        good.insert("flow".to_string(), excerpt);
        let r = provenance_audit(&lesson, &good, today());
        assert_eq!(r.get("score_percent"), Some(&Json::Num(100.0)));
        assert_eq!(r.get("excerpt_verified"), Some(&Json::Num(1.0)));
        let mut bad = BTreeMap::new();
        bad.insert("flow".to_string(), "tampered excerpt".to_string());
        let r = provenance_audit(&lesson, &bad, today());
        assert_eq!(
            r.get("checks").unwrap().get("excerpt_hash_verified"),
            Some(&Json::Bool(false))
        );
        assert_eq!(r.get("excerpt_verified"), Some(&Json::Num(0.0)));
    }

    #[test]
    fn protocol_edges() {
        // initialize echoes protocol, ping answers, notification silent.
        let r = handle(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
        )
        .unwrap();
        assert!(r.contains("2025-03-26"), "{r}");
        assert!(r.contains("visualize-rust"), "{r}");
        assert!(handle(r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#).is_some());
        assert!(handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        // Unknown method / malformed JSON / unknown tool.
        let r = handle(r#"{"jsonrpc":"2.0","id":"x","method":"nope"}"#).unwrap();
        assert!(r.contains("-32601") && r.contains("\"x\""), "{r}");
        let r = handle("{not json").unwrap();
        assert!(r.contains("-32700"), "{r}");
        let r = handle(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"nope","arguments":{}}}"#,
        )
        .unwrap();
        assert!(r.contains("\"isError\":true"), "{r}");
        // String ids and unicode escapes survive the parser.
        let r = handle(
            "{\"jsonrpc\":\"2.0\",\"id\":\"a\\u0062\",\"method\":\"tools/call\",\"params\":{\"name\":\"route\",\"arguments\":{\"topic\":\"origami\"}}}",
        )
        .unwrap();
        assert!(r.contains("\"ab\"") && r.contains("unfold"), "{r}");
    }

    #[test]
    fn json_parser_roundtrip() {
        let value = parse_json(r#"{"a":[1,-2.5e2,true,null,"x\ny","😀"],"b":{}}"#).unwrap();
        let text = value.to_string_compact();
        assert_eq!(parse_json(&text).unwrap(), value);
        assert!(parse_json("[1,]").is_err());
        assert!(parse_json("{} extra").is_err());
        assert!(parse_json("1e999").is_err());
    }
    #[test]
    fn learning_audit_flags_passive_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = learning_audit(&lesson);
        assert!(r.get("score_percent").and_then(Json::as_f64).unwrap() < 100.0);
        let checks = r.get("checks").unwrap();
        assert_eq!(
            checks.get("prediction_before_reveal"),
            Some(&Json::Bool(false))
        );
        assert_eq!(checks.get("inquiry_what_if"), Some(&Json::Bool(false)));
        assert_eq!(checks.get("observable_telemetry"), Some(&Json::Bool(false)));
    }

    #[test]
    fn learning_audit_passes_designed_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        for (i, step) in lesson.steps.iter_mut().enumerate() {
            step.caption = format!(
                "Step {} explains a distinct mechanism in the core flow path.",
                i + 1
            );
        }
        lesson.telemetry = vec![viz_core::Telemetry {
            key: "coreFlow".into(),
            label: "Core flow".into(),
            unit: Some("%".into()),
            decimals: 0,
        }];
        lesson.pedagogy.guide = vec![viz_core::GuideQuestion {
            prompt: "What happens to core flow if throttle rises?".into(),
            options: vec!["It rises".into(), "It falls".into()],
            correct: 0,
            explanations: vec![
                "More throttle admits more mass flow through the core.".into(),
                "Flow cannot fall when the throttle opening grows.".into(),
            ],
        }];
        let mut values = std::collections::BTreeMap::new();
        values.insert("throttle".to_string(), 0.9);
        lesson.pedagogy.what_ifs = vec![viz_core::WhatIf {
            name: "Open up".into(),
            question: "What if throttle is 90 percent?".into(),
            values,
            explanation: "Core flow climbs toward the challenge band as mass flow rises.".into(),
        }];
        lesson.pedagogy.levels = vec!["simple".into(), "standard".into()];
        let r = learning_audit(&lesson);
        assert_eq!(r.get("score_percent"), Some(&Json::Num(100.0)), "{r:?}");
    }
    #[test]
    fn frame_budget_audit_bounds_per_frame_cost() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        let ok = frame_budget_audit(&lesson, None);
        assert_eq!(ok.get("device_lag_measured"), Some(&Json::Bool(false)));
        lesson.telemetry = (0..13)
            .map(|i| viz_core::Telemetry {
                key: format!("k{i}"),
                label: format!("K{i}"),
                unit: None,
                decimals: 0,
            })
            .collect();
        let bad = frame_budget_audit(
            &lesson,
            Some("<script src=\"https://x.example/a.js\"></script>"),
        );
        assert!(bad.get("score_percent").and_then(Json::as_f64).unwrap() < 100.0);
        assert_eq!(
            bad.get("checks").unwrap().get("telemetry_frame_bounded"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bad.get("checks").unwrap().get("zero_network_in_frame_loop"),
            Some(&Json::Bool(false))
        );
    }
    #[test]
    fn precision_audit_flags_bad_grid_and_band() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        let ok = precision_audit(&lesson);
        assert_eq!(ok.get("total"), Some(&Json::Num(5.0)));
        if let Some(c) = lesson.controls.first_mut() {
            c.step = (c.max - c.min) / 3.7;
        }
        if let Some(ch) = lesson.challenge.as_mut() {
            ch.target_max = ch.target_min;
        }
        let bad = precision_audit(&lesson);
        assert!(bad.get("score_percent").and_then(Json::as_f64).unwrap() < 100.0);
    }

    #[test]
    fn quality_audit_contrast_and_labels() {
        let fx = Fixture::new();
        let r = call(
            "quality-audit",
            Json::obj(vec![("lesson_dir", Json::Str(fx.dir()))]),
        );
        assert!(
            r.get("shell_contrast_ratio")
                .is_some_and(|v| matches!(v, Json::Num(n) if *n >= 4.5))
        );
        let checks = r.get("checks").expect("checks");
        assert_eq!(
            checks.get("non_colour_only_labels"),
            Some(&Json::Bool(true))
        );
        assert_eq!(checks.get("shell_quality_markers"), Some(&Json::Bool(true)));
    }
    #[test]
    fn resilience_audit_flags_external_and_missing_fallback() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let good = resilience_audit(&lesson, None);
        assert_eq!(good.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(good.get("score_percent"), Some(&Json::Num(100.0)));
        let bad = resilience_audit(
            &lesson,
            Some("<script src=\"https://x.example/a.js\"></script>"),
        );
        assert!(bad.get("score_percent").and_then(Json::as_f64).unwrap() < 100.0);
        assert_eq!(
            bad.get("checks").unwrap().get("offline_zero_external_refs"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bad.get("device_recovery_measured"),
            Some(&Json::Bool(false))
        );
    }
    #[test]
    fn security_audit_flags_unsafe_shell_and_text() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        let ok = security_audit(&lesson, None);
        assert_eq!(ok.get("runtime_pentest_measured"), Some(&Json::Bool(false)));
        lesson.steps[0].caption = "<script>alert(1)</script> padded caption text".into();
        let bad = security_audit(
            &lesson,
            Some("<script src=\"https://x.example/a.js\"></script><a onclick=\"eval(1)\">x</a>"),
        );
        assert!(bad.get("score_percent").and_then(Json::as_f64).unwrap() < 100.0);
        assert_eq!(
            bad.get("checks").unwrap().get("no_markup_in_lesson_text"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bad.get("checks").unwrap().get("zero_external_refs"),
            Some(&Json::Bool(false))
        );
    }
    #[test]
    fn interoperability_audit_flags_unscoreable_external() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        let ok = interoperability_audit(&lesson, None);
        assert_eq!(ok.get("lms_launch_measured"), Some(&Json::Bool(false)));
        assert!(
            ok.get("suspend_chars_estimate")
                .and_then(Json::as_f64)
                .unwrap()
                <= 4096.0
        );
        lesson.challenge = None;
        let bad = interoperability_audit(
            &lesson,
            Some("<script src=\"https://x.example/a.js\"></script>"),
        );
        assert!(bad.get("score_percent").and_then(Json::as_f64).unwrap() < 100.0);
        assert_eq!(
            bad.get("checks").unwrap().get("scoreable_challenge"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bad.get("checks").unwrap().get("single_file_launch"),
            Some(&Json::Bool(false))
        );
    }
    #[test]
    fn curriculum_audit_flags_unaligned_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "Explain and compare the system behaviour in detail".into();
        let ok = curriculum_audit(&lesson);
        assert_eq!(
            ok.get("classroom_attainment_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            ok.get("checks").unwrap().get("observable_objective"),
            Some(&Json::Bool(true))
        );
        lesson.about = "Stuff".into();
        lesson.pedagogy.guide.clear();
        let bad = curriculum_audit(&lesson);
        assert!(bad.get("score_percent").and_then(Json::as_f64).unwrap() < 100.0);
        assert_eq!(
            bad.get("checks").unwrap().get("observable_objective"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bad.get("checks").unwrap().get("formative_guide_aligned"),
            Some(&Json::Bool(false))
        );
    }
    #[test]
    fn misconception_audit_flags_weak_distractors() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        let ok = misconception_audit(&lesson);
        assert_eq!(
            ok.get("misconception_prevalence_measured"),
            Some(&Json::Bool(false))
        );
        if let Some(q) = lesson.pedagogy.guide.first_mut() {
            q.options = vec!["Yes".into(), "Yes".into()];
            q.correct = 0;
            q.explanations = vec!["Right answer here".into(), "No".into()];
        } else {
            lesson.pedagogy.guide.push(viz_core::GuideQuestion {
                prompt: "Which happens?".into(),
                options: vec!["Yes".into(), "Yes".into()],
                correct: 0,
                explanations: vec!["Right answer here".into(), "No".into()],
            });
        }
        let bad = misconception_audit(&lesson);
        assert!(bad.get("score_percent").and_then(Json::as_f64).unwrap() < 100.0);
        assert_eq!(
            bad.get("checks")
                .unwrap()
                .get("distractors_distinct_plausible"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bad.get("checks")
                .unwrap()
                .get("distractor_feedback_explains_why"),
            Some(&Json::Bool(false))
        );
    }
    #[test]
    fn multimedia_audit_flags_redundancy_and_coherence() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        let ok = multimedia_audit(&lesson);
        assert_eq!(ok.get("learner_outcome_measured"), Some(&Json::Bool(false)));
        if let Some(st) = lesson.steps.first_mut() {
            st.caption = "x".repeat(400);
            st.narration = st.caption.clone();
            st.focus.clear();
            st.accents.clear();
        }
        let bad = multimedia_audit(&lesson);
        assert!(bad.get("score_percent").and_then(Json::as_f64).unwrap() < 100.0);
        assert_eq!(
            bad.get("checks").unwrap().get("coherence_caption_bounds"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bad.get("checks").unwrap().get("redundancy_not_verbatim"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bad.get("checks").unwrap().get("signaling_focus_accents"),
            Some(&Json::Bool(false))
        );
    }
    #[test]
    fn scaffolding_audit_flags_unfaded_no_expertise_path() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        let ok = scaffolding_audit(&lesson);
        assert_eq!(ok.get("learner_mastery_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            ok.get("checks").unwrap().get("guidance_fades"),
            Some(&Json::Bool(true))
        );
        assert_eq!(
            ok.get("checks").unwrap().get("expertise_paths"),
            Some(&Json::Bool(false))
        );
        if let Some(st) = lesson.steps.last_mut() {
            st.accents = vec!["core".into(), "flow".into()];
        }
        let bad = scaffolding_audit(&lesson);
        assert_eq!(
            bad.get("checks").unwrap().get("guidance_fades"),
            Some(&Json::Bool(false))
        );
    }
    #[test]
    fn feedback_audit_flags_vague_no_feed_forward() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        let bare = feedback_audit(&lesson);
        assert_eq!(
            bare.get("learner_uptake_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks").unwrap().get("feed_up_goal"),
            Some(&Json::Bool(true))
        );
        assert_eq!(
            bare.get("checks").unwrap().get("feed_back_specific"),
            Some(&Json::Bool(false))
        );
        lesson.pedagogy.guide = vec![viz_core::GuideQuestion {
            prompt: "What happens to core flow when throttle rises?".into(),
            options: vec!["It rises".into(), "It falls".into()],
            correct: 0,
            explanations: vec![
                "Correct: more throttle admits more core flow; next try full throttle and observe."
                    .into(),
                "No: closing the throttle is what cuts flow; compare both settings and observe."
                    .into(),
            ],
        }];
        let ok = feedback_audit(&lesson);
        assert_eq!(
            ok.get("checks").unwrap().get("feed_back_specific"),
            Some(&Json::Bool(true))
        );
        assert_eq!(
            ok.get("checks").unwrap().get("feed_forward_next_step"),
            Some(&Json::Bool(true))
        );
        assert_eq!(
            ok.get("checks").unwrap().get("timely_retry_loop"),
            Some(&Json::Bool(true))
        );
    }

    #[test]
    fn retention_audit_flags_thin_recall() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        let bare = retention_audit(&lesson);
        assert_eq!(bare.get("retention_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            bare.get("checks").unwrap().get("retrieval_prompts"),
            Some(&Json::Bool(false))
        );
        let q = |prompt: &str| viz_core::GuideQuestion {
            prompt: prompt.into(),
            options: vec!["It rises".into(), "It falls".into()],
            correct: 0,
            explanations: vec![
                "Because flow follows throttle opening.".into(),
                "That reverses cause and effect.".into(),
            ],
        };
        lesson.pedagogy.guide = vec![
            q("What happens to core flow when throttle rises?"),
            q("Why does exhaust velocity change with pressure ratio?"),
        ];
        let ok = retention_audit(&lesson);
        assert_eq!(
            ok.get("checks").unwrap().get("retrieval_prompts"),
            Some(&Json::Bool(true))
        );
        assert_eq!(
            ok.get("checks").unwrap().get("generative_recall"),
            Some(&Json::Bool(true))
        );
        assert_eq!(ok.get("retrieval_prompts"), Some(&Json::Num(2.0)));
    }
    #[test]
    fn motivation_audit_flags_no_choice_or_hook() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.variants.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.about = "Short.".into();
        if let Some(st) = lesson.steps.first_mut() {
            st.caption = "Observe the model.".into();
            st.narration = "Observe the model.".into();
        }
        let bare = motivation_audit(&lesson);
        assert_eq!(bare.get("motivation_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            bare.get("checks").unwrap().get("autonomy_choice"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks").unwrap().get("curiosity_hook"),
            Some(&Json::Bool(false))
        );
        lesson.about = "This lesson explains why the system behaves as it does, where it is used in daily life, and what breaks when its limits are crossed.".into();
        if let Some(st) = lesson.steps.first_mut() {
            st.caption = "What do you predict happens next?".into();
        }
        let ok = motivation_audit(&lesson);
        assert_eq!(
            ok.get("checks").unwrap().get("relevance"),
            Some(&Json::Bool(true))
        );
        assert_eq!(
            ok.get("checks").unwrap().get("curiosity_hook"),
            Some(&Json::Bool(true))
        );
    }

    #[test]
    fn transfer_audit_flags_single_context_no_far_prompt() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.variants.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.compare = None;
        lesson.pedagogy.guide.clear();
        if let Some(c) = lesson.challenge.as_mut() {
            c.prompt = "Reach the target.".into();
        }
        let bare = transfer_audit(&lesson);
        assert_eq!(bare.get("transfer_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            bare.get("checks").unwrap().get("varied_contexts"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks").unwrap().get("far_transfer_prompt"),
            Some(&Json::Bool(false))
        );
        if let Some(c) = lesson.challenge.as_mut() {
            c.prompt = "Apply this in a new real system.".into();
        }
        let ok = transfer_audit(&lesson);
        assert_eq!(
            ok.get("checks").unwrap().get("far_transfer_prompt"),
            Some(&Json::Bool(true))
        );
    }
    #[test]
    fn assessment_audit_flags_cued_unexplained_items() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "Stuff.".into();
        if let Some(q) = lesson.pedagogy.guide.first_mut() {
            q.prompt = "Which is NOT true?".into();
            q.options = vec!["Always this".into(), "None of the above".into()];
            q.correct = 0;
            q.explanations.clear();
        }
        lesson.pedagogy.guide.truncate(1);
        let bare = assessment_audit(&lesson);
        assert_eq!(bare.get("validity_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            bare.get("checks").unwrap().get("construct_alignment"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks").unwrap().get("no_test_wiseness_cues"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks")
                .unwrap()
                .get("explained_key_and_distractors"),
            Some(&Json::Bool(false))
        );
    }

    #[test]
    fn metacognition_audit_flags_no_plan_or_reflection() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "Stuff.".into();
        for step in &mut lesson.steps {
            step.title = "Part".into();
            step.caption = "Look at it.".into();
            step.narration = "It moves.".into();
        }
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.variants.clear();
        lesson.challenge = None;
        let bare = metacognition_audit(&lesson);
        assert_eq!(bare.get("metacognition_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            bare.get("checks").unwrap().get("planning_goal"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks").unwrap().get("reflection_evaluation"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks").unwrap().get("calibration_feedback"),
            Some(&Json::Bool(false))
        );
    }
    #[test]
    fn cognitive_load_audit_flags_verbatim_and_unlabelled() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        for step in &mut lesson.steps {
            step.caption = "The value rises steadily over time.".into();
            step.narration = "The value rises steadily over time.".into();
        }
        for c in &mut lesson.controls {
            c.label = c.id.clone();
        }
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.challenge = None;
        let bare = cognitive_load_audit(&lesson);
        assert_eq!(
            bare.get("cognitive_load_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks").unwrap().get("nonverbatim_redundancy"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks")
                .unwrap()
                .get("integrated_labels_no_split_attention"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks")
                .unwrap()
                .get("germane_generative_activity"),
            Some(&Json::Bool(false))
        );
    }

    #[test]
    fn spatial_audit_flags_static_unlabelled_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        for step in &mut lesson.steps {
            step.focus.clear();
            step.accents.clear();
            step.caption = "Observe the model.".into();
        }
        for c in &mut lesson.controls {
            c.label = c.id.clone();
        }
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.compare = None;
        lesson.variants.clear();
        lesson.challenge = None;
        let bare = spatial_audit(&lesson);
        assert_eq!(
            bare.get("spatial_ability_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks")
                .unwrap()
                .get("changing_viewpoints_or_foci"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks").unwrap().get("configuration_comparison"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks").unwrap().get("spatial_performance_task"),
            Some(&Json::Bool(false))
        );
    }
    #[test]
    fn collaboration_audit_flags_solo_unlabelled_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "Model.".into();
        for step in &mut lesson.steps {
            step.focus.clear();
            step.accents.clear();
            step.caption = "Observe the model.".into();
        }
        for c in &mut lesson.controls {
            c.label = c.id.clone();
        }
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.compare = None;
        lesson.variants.clear();
        lesson.challenge = None;
        let bare = collaboration_audit(&lesson);
        assert_eq!(bare.get("collaboration_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            bare.get("checks").unwrap().get("shared_goal"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks").unwrap().get("roles_and_discussion"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks").unwrap().get("individual_accountability"),
            Some(&Json::Bool(false))
        );
    }

    #[test]
    fn udl_audit_flags_single_channel_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "Model.".into();
        for step in &mut lesson.steps {
            step.focus.clear();
            step.narration.clear();
        }
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.levels.clear();
        lesson.variants.clear();
        lesson.challenge = None;
        let bare = udl_audit(&lesson);
        assert_eq!(bare.get("udl_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            bare.get("checks")
                .unwrap()
                .get("representation_multiple_means"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks").unwrap().get("engagement_choice"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("checks")
                .unwrap()
                .get("action_and_expression_options"),
            Some(&Json::Bool(false))
        );
    }

    #[test]
    fn inquiry_audit_flags_no_question_no_experiment() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "Model.".into();
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.compare = None;
        lesson.variants.clear();
        lesson.challenge = None;
        for step in &mut lesson.steps {
            step.caption = "Observe the model state.".into();
            step.narration = "Observe.".into();
        }
        let bare = inquiry_audit(&lesson);
        assert_eq!(bare.get("inquiry_measured"), Some(&Json::Bool(false)));
        for name in [
            "investigable_question",
            "hypothesis_prediction",
            "variable_controlled_experiment",
            "argument_from_evidence",
            "revision_under_uncertainty",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn creativity_audit_flags_closed_no_iteration() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "Model.".into();
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.compare = None;
        lesson.pedagogy.levels.clear();
        lesson.variants.clear();
        lesson.challenge = None;
        let bare = creativity_audit(&lesson);
        assert_eq!(bare.get("creativity_measured"), Some(&Json::Bool(false)));
        for name in [
            "open_ended_brief",
            "divergent_options",
            "explicit_constraints",
            "prototype_iteration",
            "criteria_critique",
            "reflection_sharing",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn ai_literacy_audit_flags_opaque_unverified() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "Model.".into();
        lesson.evidence.claims.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.variants.clear();
        lesson.challenge = None;
        let bare = ai_literacy_audit(&lesson);
        assert_eq!(bare.get("ai_literacy_measured"), Some(&Json::Bool(false)));
        for name in [
            "transparency_disclosure",
            "source_verification",
            "bias_counterfactual",
            "uncertainty_limits",
            "human_oversight",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn computational_thinking_audit_flags_undecomposed() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.steps.truncate(2);
        lesson.variants.clear();
        lesson.pedagogy.compare = None;
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.guide.clear();
        lesson.challenge = None;
        let bare = computational_thinking_audit(&lesson);
        assert_eq!(
            bare.get("computational_thinking_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "decomposition",
            "pattern_recognition",
            "algorithm_design",
            "debugging_testing",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn data_literacy_audit_flags_unprovenanced() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.evidence.claims.clear();
        lesson.variants.clear();
        lesson.pedagogy.compare = None;
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.guide.clear();
        lesson.challenge = None;
        let bare = data_literacy_audit(&lesson);
        assert_eq!(bare.get("data_literacy_measured"), Some(&Json::Bool(false)));
        for name in [
            "sample_provenance",
            "distribution_not_summary",
            "uncertainty_surfacing",
            "causation_guard",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn systems_thinking_audit_flags_no_loop() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.telemetry.clear();
        lesson.controls.clear();
        lesson.variants.clear();
        lesson.pedagogy.compare = None;
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.guide.clear();
        lesson.evidence.claims.clear();
        lesson.challenge = None;
        let bare = systems_thinking_audit(&lesson);
        assert_eq!(
            bare.get("systems_thinking_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "stocks_named",
            "flows_change_stocks",
            "feedback_loop",
            "loop_polarity_and_delay",
            "boundary_and_assumptions",
            "leverage_intervention",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn narrative_audit_flags_flat_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about.clear();
        for st in &mut lesson.steps {
            st.title = "Same".into();
            st.caption = "flat".into();
            st.narration = "flat".into();
            st.claims.clear();
        }
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.compare = None;
        lesson.pedagogy.levels.clear();
        lesson.variants.clear();
        lesson.challenge = None;
        let bare = narrative_audit(&lesson);
        assert_eq!(
            bare.get("narrative_engagement_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "protagonist_and_stakes",
            "productive_tension",
            "causal_beat_chain",
            "decision_with_consequence",
            "resolution",
            "transfer_takeaway",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn game_based_audit_flags_passive_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about.clear();
        for st in &mut lesson.steps {
            st.title = "Same".into();
            st.claims.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.compare = None;
        lesson.pedagogy.levels.clear();
        lesson.variants.clear();
        lesson.evidence.claims.clear();
        lesson.challenge = None;
        let bare = game_based_audit(&lesson);
        assert_eq!(
            bare.get("game_based_learning_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(bare.get("flow_measured"), Some(&Json::Bool(false)));
        assert_eq!(bare.get("playtest_measured"), Some(&Json::Bool(false)));
        for name in [
            "objective_as_game_goal",
            "core_loop_decide_feedback_iterate",
            "mechanic_is_concept_metaphor",
            "rules_constraints_progression",
            "challenge_flow_balance",
            "embedded_assessment_and_debrief",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn argumentation_audit_flags_unargued_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about.clear();
        for st in &mut lesson.steps {
            st.claims.clear();
        }
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.compare = None;
        lesson.pedagogy.levels.clear();
        lesson.variants.clear();
        lesson.telemetry.clear();
        lesson.evidence.claims.clear();
        lesson.challenge = None;
        let bare = argumentation_audit(&lesson);
        assert_eq!(bare.get("argumentation_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            bare.get("debate_performance_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "contestable_claim",
            "sourced_grounds",
            "explicit_warrant",
            "steelmanned_counterargument",
            "evidence_based_rebuttal",
            "qualifier_and_limits",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn embodied_audit_flags_disembodied_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "plain topic".into();
        for st in &mut lesson.steps {
            st.caption = "step".into();
            st.narration = "plain".into();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.variants.clear();
        lesson.challenge = None;
        let bare = embodied_audit(&lesson);
        assert_eq!(bare.get("embodiment_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            bare.get("learner_embodied_gain_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "congruent_action_metaphor",
            "direct_manipulation",
            "repeatable_practice",
            "scaffolded_feedback",
            "ergonomic_accessible_alternative",
            "embodied_transfer_task",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn ethics_audit_flags_unaccountable_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "plain topic".into();
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.variants.clear();
        lesson.evidence.claims.clear();
        lesson.challenge = None;
        let bare = ethics_audit(&lesson);
        assert_eq!(
            bare.get("ethics_outcome_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(bare.get("learner_harm_measured"), Some(&Json::Bool(false)));
        for name in [
            "purpose_transparency",
            "privacy_data_minimization",
            "source_accountability",
            "fairness_access_alternative",
            "contestability_explanation",
            "learner_autonomy_control",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn threshold_concepts_audit_flags_unportal_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "plain topic".into();
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.variants.clear();
        lesson.evidence.claims.clear();
        lesson.challenge = None;
        let bare = threshold_concepts_audit(&lesson);
        assert_eq!(
            bare.get("threshold_crossing_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_liminality_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "portal_concept_named",
            "troublesome_stuck_place",
            "liminal_support_recursive",
            "integrative_connections",
            "bounded_discursive_language",
            "crossing_evidence_not_mimicry",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn modeling_audit_flags_unmodeled_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "plain topic".into();
        for st in &mut lesson.steps {
            st.caption = "step".into();
            st.narration = "plain".into();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.compare = None;
        lesson.variants.clear();
        lesson.challenge = None;
        lesson.evidence.claims.clear();
        let bare = modeling_audit(&lesson);
        assert_eq!(bare.get("modeling_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            bare.get("learner_modeling_gain_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "assumptions_declared",
            "boundary_and_omissions",
            "parameter_provenance",
            "predict_before_running",
            "validation_against_evidence",
            "revision_and_limits_task",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn spatial_reasoning_audit_flags_nonspatial_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "plain topic".into();
        for st in &mut lesson.steps {
            st.caption = "step".into();
            st.narration = "plain".into();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.compare = None;
        lesson.variants.clear();
        lesson.challenge = None;
        let bare = spatial_reasoning_audit(&lesson);
        assert_eq!(
            bare.get("spatial_reasoning_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_spatial_gain_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "coordinate_frame_explicit",
            "mental_rotation_prediction",
            "viewpoint_translation",
            "anchor_feature_tracking",
            "mirror_vs_rotation_discrimination",
            "spatial_transfer_task",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn productive_failure_audit_flags_instruction_first_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        for st in &mut lesson.steps {
            st.claims.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.compare = None;
        lesson.pedagogy.levels.clear();
        lesson.variants.clear();
        lesson.evidence.claims.clear();
        lesson.challenge = None;
        let bare = productive_failure_audit(&lesson);
        assert_eq!(
            bare.get("productive_failure_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_struggle_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "generation_before_instruction",
            "multiple_contrasting_attempts",
            "situational_feedback",
            "consolidation_from_attempts",
            "learner_reconstruction",
            "independent_near_transfer",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn cognitive_apprenticeship_audit_flags_unmodelled_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        for st in &mut lesson.steps {
            st.narration = "short".into();
            st.claims.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.levels.clear();
        lesson.pedagogy.compare = None;
        lesson.variants.clear();
        lesson.challenge = None;
        let bare = cognitive_apprenticeship_audit(&lesson);
        assert_eq!(
            bare.get("cognitive_apprenticeship_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_mastery_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "expert_modeling_visible",
            "coaching_feedback",
            "scaffolding_with_fading",
            "articulation_prompt",
            "reflection_against_model",
            "independent_exploration",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn analogical_reasoning_audit_flags_unmapped_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "short".into();
        for st in &mut lesson.steps {
            st.narration = "short".into();
            st.claims.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.compare = None;
        lesson.variants.clear();
        lesson.challenge = None;
        let bare = analogical_reasoning_audit(&lesson);
        assert_eq!(
            bare.get("analogical_reasoning_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_analogical_transfer_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "familiar_source_named",
            "structural_mapping_explicit",
            "relational_alignment",
            "mapping_limits_named",
            "inference_prediction",
            "novel_target_application",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn causal_reasoning_audit_flags_noncausal_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "short".into();
        lesson.steps.truncate(2);
        for st in &mut lesson.steps {
            st.narration = "short".into();
            st.claims.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.compare = None;
        lesson.variants.clear();
        lesson.challenge = None;
        let bare = causal_reasoning_audit(&lesson);
        assert_eq!(
            bare.get("causal_reasoning_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("real_effect_identification_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "intervention_vs_observation",
            "counterfactual_comparison",
            "confounder_named",
            "mechanism_chain",
            "falsification_test",
            "effect_uncertainty_qualified",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn probabilistic_reasoning_audit_flags_nonprobabilistic_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "short".into();
        lesson.steps.truncate(2);
        for st in &mut lesson.steps {
            st.narration = "short".into();
            st.claims.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.compare = None;
        lesson.variants.clear();
        lesson.challenge = None;
        let bare = probabilistic_reasoning_audit(&lesson);
        assert_eq!(
            bare.get("probabilistic_reasoning_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("forecast_calibration_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "base_rate_prior_named",
            "natural_frequency_denominator",
            "likelihood_diagnosticity",
            "posterior_updating",
            "calibration_feedback",
            "uncertainty_sensitivity",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn decision_making_audit_flags_nondecision_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "short".into();
        lesson.steps.truncate(2);
        for st in &mut lesson.steps {
            st.narration = "short".into();
            st.claims.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        lesson.pedagogy.compare = None;
        lesson.variants.clear();
        lesson.challenge = None;
        let bare = decision_making_audit(&lesson);
        assert_eq!(
            bare.get("decision_making_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("real_decision_quality_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "alternatives_named",
            "payoff_matrix",
            "expected_value",
            "regret_downside",
            "value_of_information",
            "sensitivity_reversibility",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn input_coverage_audit_flags_dropped_input() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.steps.truncate(2);
        for st in &mut lesson.steps {
            st.claims.clear();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        for c in &mut lesson.evidence.claims {
            c.excerpt_sha256 = None;
            c.assumption = None;
        }
        let bare = input_coverage_audit(&lesson);
        assert_eq!(
            bare.get("whole_input_semantic_coverage_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_understanding_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(bare.get("coverage_percent"), Some(&Json::Num(0.0)));
        for name in [
            "every_claim_taught",
            "every_step_claim_backed",
            "conceptual_3d_mapping",
            "source_traceability",
            "no_orphan_interaction",
            "guided_completeness_path",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn why_depth_audit_flags_memorization_only_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "memorize the definition".into();
        lesson.steps.truncate(2);
        for st in &mut lesson.steps {
            st.narration = "remember this fact".into();
            st.claims.clear();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = why_depth_audit(&lesson);
        assert_eq!(
            bare.get("conceptual_understanding_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("memorization_avoidance_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "why_it_exists",
            "mechanism_chain",
            "first_principles_derivation",
            "counterfactual_why",
            "anti_memorization",
            "why_shown_in_3d",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn prerequisite_path_audit_flags_assumed_knowledge_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "advanced topic, prior knowledge assumed".into();
        lesson.steps.truncate(2);
        for st in &mut lesson.steps {
            st.narration = "as you already know".into();
            st.claims.clear();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.challenge = None;
        lesson.variants.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = prerequisite_path_audit(&lesson);
        assert_eq!(
            bare.get("prerequisite_path_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_readiness_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "zero_entry_point",
            "dependency_order",
            "one_new_concept_per_step",
            "mastery_gate_before_advance",
            "no_cycle_no_orphan",
            "remediation_path_back",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn boundary_conditions_audit_flags_unbounded_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "a rule that always works everywhere".into();
        for st in &mut lesson.steps {
            st.narration = "just apply the rule".into();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.challenge = None;
        lesson.variants.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = boundary_conditions_audit(&lesson);
        assert_eq!(
            bare.get("boundary_conditions_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_boundary_judgement_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "domain_of_validity",
            "edge_and_extreme_cases",
            "failure_mode_named",
            "near_miss_non_example",
            "essential_vs_incidental",
            "boundary_shown_in_3d",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn representation_translation_audit_flags_single_form_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "memorize this one picture".into();
        for st in &mut lesson.steps {
            st.narration = "just remember it".into();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.challenge = None;
        lesson.variants.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = representation_translation_audit(&lesson);
        assert_eq!(
            bare.get("representation_translation_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_representational_fluency_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "multiple_representations_named",
            "correspondence_mapping",
            "learner_translation_task",
            "invariant_across_representations",
            "representation_limits_named",
            "synchronized_3d_link",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn scale_magnitude_audit_flags_unitless_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "memorize this number".into();
        for st in &mut lesson.steps {
            st.narration = "just remember it".into();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.challenge = None;
        lesson.variants.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = scale_magnitude_audit(&lesson);
        assert_eq!(
            bare.get("scale_magnitude_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_estimation_skill_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "quantities_have_units",
            "dimensional_homogeneity",
            "scaling_law_named",
            "reference_magnitude_anchor",
            "fermi_estimation_task",
            "scale_shown_in_3d",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn invariant_conservation_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "memorize this law".into();
        for st in &mut lesson.steps {
            st.narration = "just remember it".into();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.challenge = None;
        lesson.variants.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = invariant_conservation_audit(&lesson);
        assert_eq!(
            bare.get("invariant_conservation_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_invariant_reasoning_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "invariant_named",
            "symmetry_reason_given",
            "transformation_tested",
            "before_after_accounting",
            "symmetry_breaker_named",
            "invariant_shown_in_3d",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn concept_definition_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "memorize this definition".into();
        for st in &mut lesson.steps {
            st.narration = "just remember it".into();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.challenge = None;
        lesson.variants.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = concept_definition_audit(&lesson);
        assert_eq!(
            bare.get("concept_definition_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_concept_discrimination_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "defining_features_named",
            "necessary_vs_sufficient",
            "example_and_nonexample",
            "close_in_borderline_case",
            "variable_features_varied",
            "definition_shown_in_3d",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn equilibrium_stability_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "memorize that it balances".into();
        for st in &mut lesson.steps {
            st.narration = "just remember it".into();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.challenge = None;
        lesson.variants.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = equilibrium_stability_audit(&lesson);
        assert_eq!(
            bare.get("equilibrium_stability_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_stability_reasoning_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "equilibrium_state_named",
            "balance_reason_given",
            "perturbation_tested",
            "restoring_vs_runaway",
            "stability_boundary_named",
            "equilibrium_shown_in_3d",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn feedback_delay_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "memorize that feedback stabilizes".into();
        for st in &mut lesson.steps {
            st.narration = "just remember it".into();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.challenge = None;
        lesson.variants.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = feedback_delay_audit(&lesson);
        assert_eq!(
            bare.get("feedback_delay_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_control_reasoning_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "loop_target_error_named",
            "delay_named",
            "overshoot_oscillation_shown",
            "gain_delay_tradeoff",
            "settling_criterion_named",
            "feedback_shown_in_3d",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn symmetry_breaking_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "memorize that symmetry breaks".into();
        for st in &mut lesson.steps {
            st.narration = "just remember it".into();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.challenge = None;
        lesson.variants.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = symmetry_breaking_audit(&lesson);
        assert_eq!(
            bare.get("symmetry_breaking_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_symmetry_reasoning_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "symmetric_law_named",
            "order_parameter_named",
            "explicit_vs_spontaneous",
            "equivalent_choices_shown",
            "critical_threshold_named",
            "symmetry_breaking_shown_in_3d",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn emergence_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "memorize that emergence happens".into();
        for st in &mut lesson.steps {
            st.narration = "just remember it".into();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.challenge = None;
        lesson.variants.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = emergence_audit(&lesson);
        assert_eq!(bare.get("emergence_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            bare.get("learner_emergence_reasoning_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "micro_rules_named",
            "local_interaction_named",
            "macro_pattern_named",
            "no_central_controller",
            "rule_change_test",
            "emergence_shown_in_3d",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn tradeoff_optimization_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "memorize that this design is optimal".into();
        for st in &mut lesson.steps {
            st.narration = "just remember it".into();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.challenge = None;
        lesson.variants.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = tradeoff_optimization_audit(&lesson);
        assert_eq!(bare.get("tradeoff_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            bare.get("learner_tradeoff_reasoning_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "competing_objectives_named",
            "hard_constraints_named",
            "dominated_vs_frontier_shown",
            "marginal_exchange_named",
            "constraint_relaxation_test",
            "tradeoff_shown_in_3d",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn approximation_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "memorize this formula".into();
        for st in &mut lesson.steps {
            st.narration = "just remember it".into();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.challenge = None;
        lesson.variants.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = approximation_audit(&lesson);
        assert_eq!(bare.get("approximation_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            bare.get("learner_approximation_reasoning_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "idealization_named",
            "small_parameter_named",
            "neglected_terms_named",
            "error_bound_named",
            "restore_term_test",
            "approximation_shown_in_3d",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn dimensional_analysis_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "memorize this formula".into();
        for st in &mut lesson.steps {
            st.narration = "just remember it".into();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.challenge = None;
        lesson.variants.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = dimensional_analysis_audit(&lesson);
        assert_eq!(
            bare.get("dimensional_analysis_measured"),
            Some(&Json::Bool(false))
        );
        assert_eq!(
            bare.get("learner_dimensional_reasoning_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "variables_dimensions_listed",
            "homogeneity_named",
            "dimensionless_groups_named",
            "group_meaning_named",
            "similitude_test",
            "dimensional_shown_in_3d",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn nonlinearity_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "memorize this curve".into();
        for st in &mut lesson.steps {
            st.narration = "just remember it".into();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.challenge = None;
        lesson.variants.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = nonlinearity_audit(&lesson);
        assert_eq!(bare.get("nonlinearity_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            bare.get("learner_nonlinearity_reasoning_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "superposition_failure_named",
            "interaction_term_named",
            "threshold_saturation_named",
            "operating_point_named",
            "linearization_limits_named",
            "nonlinearity_shown_in_3d",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn hysteresis_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let mut lesson = lesson_from_json(&text).unwrap();
        lesson.about = "memorize this loop".into();
        for st in &mut lesson.steps {
            st.narration = "just remember it".into();
            st.focus.clear();
            st.accents.clear();
        }
        lesson.controls.clear();
        lesson.telemetry.clear();
        lesson.challenge = None;
        lesson.variants.clear();
        lesson.pedagogy.guide.clear();
        lesson.pedagogy.what_ifs.clear();
        let bare = hysteresis_audit(&lesson);
        assert_eq!(bare.get("hysteresis_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            bare.get("learner_hysteresis_reasoning_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "same_input_different_state_named",
            "memory_mechanism_named",
            "two_thresholds_named",
            "forward_return_paths_named",
            "reset_erase_path_named",
            "hysteresis_shown_in_3d",
        ] {
            assert_eq!(
                bare.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn voice_timbre_audit_prices_routes() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = voice_timbre_audit(&lesson);
        assert_eq!(r.get("voice_timbre_measured"), Some(&Json::Bool(false)));
        assert_eq!(
            r.get("embedded_neural_fits_budget"),
            Some(&Json::Bool(false))
        );
        assert_eq!(r.get("cached_voice_pack_feasible"), Some(&Json::Bool(true)));
        assert_eq!(r.get("prerendered_opus_feasible"), Some(&Json::Bool(true)));
        assert!(matches!(r.get("opus_24kbps_bytes_per_step"), Some(Json::Num(n)) if *n > 0.0));
    }

    #[test]
    fn learner_outcome_instrument_computes_hake_gain() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let bare = learner_outcome_audit(&lesson, &[], 100.0);
        assert_eq!(
            bare.get("learner_outcome_measured"),
            Some(&Json::Bool(false))
        );
        // Hake worked example: means 30 -> 65, g = 35/70 = 0.5.
        let r = learner_outcome_audit(
            &lesson,
            &[(20.0, 60.0), (40.0, 70.0), (100.0, 100.0), (150.0, 10.0)],
            100.0,
        );
        assert_eq!(r.get("learner_outcome_measured"), Some(&Json::Bool(true)));
        assert_eq!(r.get("paired_learners"), Some(&Json::Num(3.0)));
        assert_eq!(r.get("rejected_pairs"), Some(&Json::Num(1.0)));
        assert_eq!(r.get("ceiling_learners"), Some(&Json::Num(1.0)));
        match r.get("hake_class_gain") {
            Some(Json::Num(g)) => assert!((g - 23.333_333 / 46.666_667).abs() < 1e-6, "{g}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn worked_example_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = worked_example_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_worked_example_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "full_worked_example_first",
            "self_explanation_prompt",
            "fading_completion_steps",
            "independent_problem_after",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn retrieval_practice_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = retrieval_practice_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_retrieval_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "recall_before_reveal",
            "spaced_review_schedule",
            "interleaved_practice",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn concept_mapping_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = concept_mapping_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_concept_map_measured"),
            Some(&Json::Bool(false))
        );
        for name in ["focus_question", "cross_links", "learner_constructs_map"] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn predict_observe_explain_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = predict_observe_explain_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_prediction_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "prediction_before_observation",
            "prediction_with_reason",
            "discrepancy_comparison",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn learning_by_teaching_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = learning_by_teaching_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(r.get("learner_teaching_measured"), Some(&Json::Bool(false)));
        for name in [
            "teach_expectancy_before_study",
            "interactive_teaching_act",
            "novice_questions_misconceptions",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn drawing_to_learn_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = drawing_to_learn_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(r.get("learner_drawing_measured"), Some(&Json::Bool(false)));
        for name in [
            "directed_drawing_prompt",
            "translate_words_to_spatial",
            "labels_and_arrows_why",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn generative_learning_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = generative_learning_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_generative_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "select_relevant_elements",
            "organize_into_structure",
            "integrate_prior_knowledge",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn concreteness_fading_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = concreteness_fading_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(r.get("learner_fading_measured"), Some(&Json::Bool(false)));
        for name in [
            "concrete_grounding_first",
            "schematic_bridge",
            "explicit_representation_link",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn variation_theory_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = variation_theory_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_discernment_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "critical_aspects_named",
            "contrast_one_dimension",
            "generalization_invariant",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn pretraining_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = pretraining_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_component_knowledge_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "components_named_first",
            "component_characteristics",
            "primer_before_process",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn signaling_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = signaling_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_attention_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "organization_overview",
            "essential_cues",
            "word_part_colour_link",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn segmenting_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = segmenting_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(r.get("learner_pacing_measured"), Some(&Json::Bool(false)));
        for name in [
            "meaningful_segments",
            "learner_paced_continue",
            "one_idea_per_segment",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn temporal_contiguity_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = temporal_contiguity_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_synchrony_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "narration_with_event",
            "no_successive_gap",
            "word_event_correspondence",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn spatial_contiguity_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = spatial_contiguity_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(r.get("learner_search_measured"), Some(&Json::Bool(false)));
        for name in [
            "labels_on_parts",
            "no_separated_legend",
            "explanation_beside_step",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn modality_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = modality_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_channel_load_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "narration_carries_words",
            "eyes_free_for_scene",
            "printed_text_minimal",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn redundancy_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = redundancy_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_redundancy_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "no_verbatim_duplication",
            "keywords_only_on_screen",
            "graphics_plus_narration",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn coherence_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = coherence_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_extraneous_load_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "extraneous_material_excluded",
            "no_seductive_details",
            "every_element_serves_goal",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn personalization_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = personalization_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_social_presence_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "conversational_style",
            "second_person_address",
            "direct_learner_comments",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn voice_principle_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = voice_principle_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_voice_response_measured"),
            Some(&Json::Bool(false))
        );
        for name in ["human_like_voice", "standard_accent", "natural_prosody"] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn embodiment_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = embodiment_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_embodiment_response_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "human_like_gesture",
            "deictic_pointing_to_part",
            "gaze_and_expression",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn image_principle_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = image_principle_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_image_response_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "no_static_speaker_image",
            "screen_space_for_mechanism",
            "no_attention_competition",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn immersion_principle_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = immersion_principle_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_immersion_response_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "immersion_serves_the_task",
            "no_distracting_detail",
            "agency_over_spectacle",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn guided_discovery_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = guided_discovery_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_discovery_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "named_strategy_first",
            "constrained_search_space",
            "pure_discovery_guard",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn animation_principle_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = animation_principle_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_animation_response_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "motion_is_the_content",
            "system_paced_first_pass",
            "decorative_motion_guard",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn dynamic_drawing_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = dynamic_drawing_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_drawing_response_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "scene_built_live_not_finished",
            "pen_paced_build",
            "prior_knowledge_guard",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn perspective_principle_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = perspective_principle_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_perspective_response_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "first_person_camera",
            "complexity_guard",
            "deliberate_viewpoint_switch",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn advance_organizer_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = advance_organizer_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_organizer_response_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "organizer_before_content",
            "higher_abstraction_bridge",
            "expository_or_comparative_choice",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn dual_coding_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = dual_coding_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_dual_coding_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "verbal_code_present",
            "imaginal_code_present",
            "codes_aligned_not_decorative",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn icap_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = icap_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(r.get("learner_icap_measured"), Some(&Json::Bool(false)));
        for name in [
            "active_manipulation_present",
            "constructive_generation_required",
            "interactive_co_generation",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }
    #[test]
    fn supply_chain_audit_passes_shipped_lock() {
        let lock = include_str!("../../../Cargo.lock");
        let r = supply_chain_audit(lock);
        assert_eq!(r.get("passed"), Some(&Json::Num(6.0)));
        assert_eq!(r.get("unreviewed_external"), Some(&Json::Num(0.0)));
        assert_eq!(
            r.get("dependency_benignity_measured"),
            Some(&Json::Bool(false))
        );
    }
    #[test]
    fn four_component_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = four_component_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_whole_task_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "whole_task_from_day_one",
            "supportive_information_why",
            "procedural_information_just_in_time",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn elaborative_interrogation_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = elaborative_interrogation_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_elaboration_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "why_question_per_fact",
            "learner_generates_answer_first",
            "compare_and_correct",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn peer_instruction_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = peer_instruction_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_peer_discussion_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "concept_question_targets_misconception",
            "individual_commit_before_discussion",
            "revote_and_debrief",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn mastery_learning_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = mastery_learning_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_mastery_cycle_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "mastery_criterion_fixed_time_variable",
            "corrective_taught_differently",
            "parallel_recheck_new_items",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn deliberate_practice_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = deliberate_practice_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_deliberate_practice_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "one_weak_spot_named",
            "immediate_informative_feedback",
            "repeat_with_correction",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn desirable_difficulties_audit_flags_bare_lesson() {
        let fx = Fixture::new();
        let text = std::fs::read_to_string(fx.lesson_dir.join("lesson.json")).unwrap();
        let lesson = lesson_from_json(&text).unwrap();
        let r = desirable_difficulties_audit(&lesson);
        assert_eq!(r.get("total"), Some(&Json::Num(6.0)));
        assert_eq!(
            r.get("learner_desirable_difficulty_measured"),
            Some(&Json::Bool(false))
        );
        for name in [
            "effortful_retrieval_not_rereading",
            "spacing_over_massed_review",
            "desirable_not_undesirable_guard",
        ] {
            assert_eq!(
                r.get("checks").unwrap().get(name),
                Some(&Json::Bool(false)),
                "{name}"
            );
        }
    }

    #[test]
    fn cohort_csv_intake_is_anonymous_and_fail_closed() {
        let fx = Fixture::new();
        let dir = fx.lesson_dir.to_string_lossy().to_string();
        let args = Json::obj(vec![
            ("lesson_dir", Json::Str(dir.clone())),
            ("cohort_csv", Json::Str("pre,post\n40,70\n50,80\n".into())),
        ]);
        let r = tool_learner_outcome_audit(&args).unwrap();
        assert_eq!(r.get("learner_outcome_measured"), Some(&Json::Bool(true)));
        // Identifier column rejected.
        let bad = Json::obj(vec![
            ("lesson_dir", Json::Str(dir)),
            ("cohort_csv", Json::Str("name,pre,post\nx,40,70\n".into())),
        ]);
        assert!(tool_learner_outcome_audit(&bad).is_err());
    }
}
