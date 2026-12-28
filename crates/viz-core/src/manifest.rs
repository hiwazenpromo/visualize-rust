//! Lesson manifest: `lesson.json` <-> [`Lesson`], hand-rolled JSON.
//!
//! The manifest is the skill's interchange format: the agent authors it,
//! `visualize new/build/check/review/publish` read it, and the compiler
//! embeds it verbatim into the single-file HTML where viz-web parses it
//! back into a `Lesson`. No serde: the schema is small, fixed, and must
//! not grow the phone WASM. Unknown fields are ignored; missing required
//! fields and wrong-typed fields are hard errors naming the field.

use crate::{
    Challenge, Claim, Compare, Control, Engine, Evidence, GraphEdge, GraphNode, GraphScene,
    GuideQuestion, Lesson, Mode, Pedagogy, Step, Telemetry, Variant, WhatIf,
};
use std::collections::BTreeMap;

// ------------------------------------------------------------------ JSON value

#[derive(Debug, Clone, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

/// Max JSON nesting: hostile manifests must error, not stack-overflow.
const MAX_DEPTH: usize = 128;

impl<'a> Parser<'a> {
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
        if self.depth > MAX_DEPTH {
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
                        _ => return Err(format!("object key must be string at {}", self.pos)),
                    };
                    self.expect(b':')?;
                    let val = self.value()?;
                    if pairs.iter().any(|(k, _)| *k == key) {
                        return Err(format!("duplicate key {key:?}"));
                    }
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
    fn literal(&mut self, word: &str, val: Json) -> Result<Json, String> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(val)
        } else {
            Err(format!("bad literal at byte {}", self.pos))
        }
    }
    fn number(&mut self) -> Result<Json, String> {
        let start = self.pos;
        while self.pos < self.bytes.len()
            && matches!(
                self.bytes[self.pos],
                b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E'
            )
        {
            self.pos += 1;
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "bad number".to_string())?;
        let n: f64 = text.parse().map_err(|_| format!("bad number '{text}'"))?;
        if !n.is_finite() {
            return Err(format!("non-finite number '{text}'"));
        }
        Ok(Json::Num(n))
    }
    fn string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let b = *self
                .bytes
                .get(self.pos)
                .ok_or_else(|| "unterminated string".to_string())?;
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                0x00..=0x1F => return Err("unescaped control character in string".into()),
                b'\\' => {
                    let e = *self
                        .bytes
                        .get(self.pos)
                        .ok_or_else(|| "unterminated escape".to_string())?;
                    self.pos += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b't' => out.push('\t'),
                        b'r' => out.push('\r'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'u' => {
                            let hex = |p: &mut Parser| -> Result<u32, String> {
                                let s = p
                                    .bytes
                                    .get(p.pos..p.pos + 4)
                                    .ok_or_else(|| "bad \\u escape".to_string())?;
                                p.pos += 4;
                                let hex_str = std::str::from_utf8(s).map_err(|_| "bad \\u")?;
                                if !hex_str.bytes().all(|b| b.is_ascii_hexdigit()) {
                                    return Err("bad \\u escape".into());
                                }
                                u32::from_str_radix(hex_str, 16)
                                    .map_err(|_| "bad \\u escape".to_string())
                            };
                            let mut cp = hex(self)?;
                            if (0xD800..0xDC00).contains(&cp) {
                                if self.bytes.get(self.pos..self.pos + 2) == Some(b"\\u") {
                                    self.pos += 2;
                                    let lo = hex(self)?;
                                    if !(0xDC00..0xE000).contains(&lo) {
                                        return Err("invalid low surrogate".into());
                                    }
                                    cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                } else {
                                    cp = 0xFFFD; // lone high surrogate
                                }
                            } else if (0xDC00..0xE000).contains(&cp) {
                                cp = 0xFFFD; // lone low surrogate
                            }
                            out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                        }
                        _ => return Err(format!("bad escape '\\{}'", e as char)),
                    }
                }
                _ => {
                    // Copy the full UTF-8 sequence for this lead byte.
                    let start = self.pos - 1;
                    let extra = if b >= 0xF0 {
                        3
                    } else if b >= 0xE0 {
                        2
                    } else if b >= 0xC0 {
                        1
                    } else {
                        0
                    };
                    self.pos += extra;
                    let s = std::str::from_utf8(&self.bytes[start..self.pos.min(self.bytes.len())])
                        .map_err(|_| "invalid UTF-8 in string".to_string())?;
                    out.push_str(s);
                }
            }
        }
    }
}

fn parse_json(text: &str) -> Result<Json, String> {
    if text.len() > 8 * 1024 * 1024 {
        return Err("manifest JSON over 8 MB cap".into());
    }
    let mut p = Parser {
        bytes: text.as_bytes(),
        pos: 0,
        depth: 0,
    };
    let v = p.value()?;
    p.ws();
    if p.pos != p.bytes.len() {
        return Err(format!("trailing bytes at {}", p.pos));
    }
    Ok(v)
}

// ------------------------------------------------------------------ writing

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn num(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    if v == v.trunc() && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn opt_str(v: &Option<String>) -> String {
    match v {
        Some(s) => esc(s),
        None => "null".into(),
    }
}

fn str_arr(v: &[String]) -> String {
    format!(
        "[{}]",
        v.iter().map(|s| esc(s)).collect::<Vec<_>>().join(",")
    )
}

fn str_map(m: &BTreeMap<String, String>) -> String {
    format!(
        "{{{}}}",
        m.iter()
            .map(|(k, v)| format!("{}:{}", esc(k), esc(v)))
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn num_map(m: &BTreeMap<String, f64>) -> String {
    format!(
        "{{{}}}",
        m.iter()
            .map(|(k, v)| format!("{}:{}", esc(k), num(*v)))
            .collect::<Vec<_>>()
            .join(",")
    )
}

/// Serialize a lesson to the manifest JSON embedded in the HTML file and
/// written by `visualize new` as `lesson.json` (pretty-printed by caller
/// if wanted; this form is compact and deterministic).
pub fn lesson_to_json(lesson: &Lesson) -> String {
    let controls: Vec<String> = lesson
        .controls
        .iter()
        .map(|c| {
            format!(
                "{{\"id\":{},\"label\":{},\"min\":{},\"max\":{},\"step\":{},\"default\":{},\"unit\":{},\"stops\":{}}}",
                esc(&c.id),
                esc(&c.label),
                num(c.min),
                num(c.max),
                num(c.step),
                num(c.default),
                opt_str(&c.unit),
                str_arr(&c.stops)
            )
        })
        .collect();
    let variants: Vec<String> = lesson
        .variants
        .iter()
        .map(|v| {
            format!(
                "{{\"name\":{},\"values\":{}}}",
                esc(&v.name),
                num_map(&v.values)
            )
        })
        .collect();
    let steps: Vec<String> = lesson
        .steps
        .iter()
        .map(|s| {
            format!(
                "{{\"title\":{},\"caption\":{},\"narration\":{},\"focus\":{},\"accents\":{},\"sim\":{},\"claims\":{},\"level_captions\":{}}}",
                esc(&s.title),
                esc(&s.caption),
                esc(&s.narration),
                str_arr(&s.focus),
                str_arr(&s.accents),
                num_map(&s.sim),
                str_arr(&s.claims),
                str_map(&s.level_captions)
            )
        })
        .collect();
    let telemetry: Vec<String> = lesson
        .telemetry
        .iter()
        .map(|t| {
            format!(
                "{{\"key\":{},\"label\":{},\"unit\":{},\"decimals\":{}}}",
                esc(&t.key),
                esc(&t.label),
                opt_str(&t.unit),
                t.decimals
            )
        })
        .collect();
    let challenge = match &lesson.challenge {
        Some(c) => format!(
            "{{\"prompt\":{},\"output_key\":{},\"target_min\":{},\"target_max\":{}}}",
            esc(&c.prompt),
            esc(&c.output_key),
            num(c.target_min),
            num(c.target_max)
        ),
        None => "null".into(),
    };
    let claims: Vec<String> = lesson
        .evidence
        .claims
        .iter()
        .map(|c| {
            format!(
                "{{\"id\":{},\"text\":{},\"source_title\":{},\"source_url\":{},\"excerpt_sha256\":{},\"assumption\":{}}}",
                esc(&c.id),
                esc(&c.text),
                esc(&c.source_title),
                opt_str(&c.source_url),
                opt_str(&c.excerpt_sha256),
                opt_str(&c.assumption)
            )
        })
        .collect();
    let what_ifs: Vec<String> = lesson
        .pedagogy
        .what_ifs
        .iter()
        .map(|w| {
            format!(
                "{{\"name\":{},\"question\":{},\"values\":{},\"explanation\":{}}}",
                esc(&w.name),
                esc(&w.question),
                num_map(&w.values),
                esc(&w.explanation)
            )
        })
        .collect();
    let compare = match &lesson.pedagogy.compare {
        Some(c) => format!(
            "{{\"title\":{},\"left\":{},\"right\":{}}}",
            esc(&c.title),
            esc(&c.left),
            esc(&c.right)
        ),
        None => "null".into(),
    };
    let guide: Vec<String> = lesson
        .pedagogy
        .guide
        .iter()
        .map(|g| {
            format!(
                "{{\"prompt\":{},\"options\":{},\"correct\":{},\"explanations\":{}}}",
                esc(&g.prompt),
                str_arr(&g.options),
                g.correct,
                str_arr(&g.explanations)
            )
        })
        .collect();
    let pedagogy = format!(
        "{{\"what_ifs\":[{}],\"compare\":{},\"guide\":[{}],\"levels\":{}}}",
        what_ifs.join(","),
        compare,
        guide.join(","),
        str_arr(&lesson.pedagogy.levels)
    );
    let graph = match &lesson.graph {
        Some(g) => {
            let nodes: Vec<String> = g
                .nodes
                .iter()
                .map(|n| {
                    format!(
                        "{{\"id\":{},\"label\":{},\"x\":{},\"y\":{},\"changed\":{},\"hub\":{},\"weight\":{}}}",
                        esc(&n.id),
                        esc(&n.label),
                        num(n.x),
                        num(n.y),
                        n.changed,
                        n.hub,
                        num(n.weight)
                    )
                })
                .collect();
            let edges: Vec<String> = g
                .edges
                .iter()
                .map(|e| format!("{{\"from\":{},\"to\":{}}}", e.from, e.to))
                .collect();
            format!(
                "{{\"nodes\":[{}],\"edges\":[{}]}}",
                nodes.join(","),
                edges.join(",")
            )
        }
        None => "null".into(),
    };
    format!(
        "{{\"slug\":{},\"lang\":{},\"topic\":{},\"about\":{},\"engine\":{},\"mode\":{},\
         \"controls\":[{}],\"variants\":[{}],\"steps\":[{}],\"telemetry\":[{}],\
         \"challenge\":{},\"evidence\":{{\"claims\":[{}],\"refresh_by\":{},\"domain\":{}}},\"pedagogy\":{},\"graph\":{}}}",
        esc(&lesson.slug),
        esc(&lesson.lang),
        esc(&lesson.topic),
        esc(&lesson.about),
        esc(lesson.engine.name()),
        esc(match lesson.mode {
            Mode::Interactive => "interactive",
            Mode::Studio => "studio",
        }),
        controls.join(","),
        variants.join(","),
        steps.join(","),
        telemetry.join(","),
        challenge,
        claims.join(","),
        opt_str(&lesson.evidence.refresh_by),
        opt_str(&lesson.evidence.domain),
        pedagogy,
        graph
    )
}

// ------------------------------------------------------------------ reading
// Strict typed parsing (audit residual): a present field with the wrong
// JSON type is a hard error naming the field — never silently defaulted,
// filtered, or coerced. Unknown fields are ignored for forward compat.

fn type_name(v: &Json) -> &'static str {
    match v {
        Json::Null => "null",
        Json::Bool(_) => "bool",
        Json::Num(_) => "number",
        Json::Str(_) => "string",
        Json::Arr(_) => "array",
        Json::Obj(_) => "object",
    }
}
fn req_str(obj: &Json, key: &str) -> Result<String, String> {
    match obj.get(key) {
        Some(Json::Str(s)) => Ok(s.clone()),
        Some(v) => Err(format!(
            "manifest field '{key}' must be string, got {}",
            type_name(v)
        )),
        None => Err(format!("manifest missing string field '{key}'")),
    }
}
fn opt_field_str(obj: &Json, key: &str) -> Result<Option<String>, String> {
    match obj.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Str(s)) => Ok(Some(s.clone())),
        Some(v) => Err(format!(
            "manifest field '{key}' must be string, got {}",
            type_name(v)
        )),
    }
}
fn req_num(obj: &Json, key: &str) -> Result<f64, String> {
    match obj.get(key) {
        Some(Json::Num(n)) => Ok(*n),
        Some(v) => Err(format!(
            "manifest field '{key}' must be number, got {}",
            type_name(v)
        )),
        None => Err(format!("manifest missing number field '{key}'")),
    }
}
fn opt_num(obj: &Json, key: &str) -> Result<Option<f64>, String> {
    match obj.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Num(n)) => Ok(Some(*n)),
        Some(v) => Err(format!(
            "manifest field '{key}' must be number, got {}",
            type_name(v)
        )),
    }
}
fn arr_of<'a>(obj: &'a Json, key: &str) -> Result<&'a [Json], String> {
    match obj.get(key) {
        None => Ok(&[]),
        Some(Json::Arr(a)) => Ok(a),
        Some(v) => Err(format!(
            "manifest field '{key}' must be array, got {}",
            type_name(v)
        )),
    }
}
fn strings(obj: &Json, key: &str) -> Result<Vec<String>, String> {
    arr_of(obj, key)?
        .iter()
        .map(|v| match v {
            Json::Str(s) => Ok(s.clone()),
            other => Err(format!(
                "manifest field '{key}' must contain only strings, got {}",
                type_name(other)
            )),
        })
        .collect()
}
fn numbers_map(obj: &Json, key: &str) -> Result<BTreeMap<String, f64>, String> {
    match obj.get(key) {
        None => Ok(BTreeMap::new()),
        Some(Json::Obj(pairs)) => pairs
            .iter()
            .map(|(k, v)| match v {
                Json::Num(n) => Ok((k.clone(), *n)),
                other => Err(format!(
                    "manifest field '{key}.{k}' must be number, got {}",
                    type_name(other)
                )),
            })
            .collect(),
        Some(v) => Err(format!(
            "manifest field '{key}' must be object, got {}",
            type_name(v)
        )),
    }
}
fn strings_map(obj: &Json, key: &str) -> Result<BTreeMap<String, String>, String> {
    match obj.get(key) {
        None => Ok(BTreeMap::new()),
        Some(Json::Obj(pairs)) => pairs
            .iter()
            .map(|(k, v)| match v {
                Json::Str(s) => Ok((k.clone(), s.clone())),
                other => Err(format!(
                    "manifest field '{key}.{k}' must be string, got {}",
                    type_name(other)
                )),
            })
            .collect(),
        Some(v) => Err(format!(
            "manifest field '{key}' must be object, got {}",
            type_name(v)
        )),
    }
}
fn ensure_obj<'a>(v: &'a Json, ctx: &str) -> Result<&'a Json, String> {
    match v {
        Json::Obj(_) => Ok(v),
        other => Err(format!(
            "manifest {ctx} must be object, got {}",
            type_name(other)
        )),
    }
}

/// Parse a manifest (`lesson.json` or the JSON embedded in a built HTML
/// file) back into a [`Lesson`]. Validation is the caller's job
/// (`Lesson::validate`); wrong-typed fields are hard errors here.
pub fn lesson_from_json(text: &str) -> Result<Lesson, String> {
    let root = parse_json(text)?;
    ensure_obj(&root, "root")?;
    let engine_raw = req_str(&root, "engine")?;
    let engine = Engine::from_name(&engine_raw).ok_or_else(|| {
        format!(
            "unknown engine '{engine_raw}' (spatial|diagram|drawing|iso|unfold|graph|codemap|simulation)"
        )
    })?;
    let mode = match opt_field_str(&root, "mode")?.as_deref() {
        None | Some("studio") => Mode::Studio,
        Some("interactive") => Mode::Interactive,
        Some(other) => return Err(format!("unknown mode '{other}' (studio|interactive)")),
    };
    let controls = arr_of(&root, "controls")?
        .iter()
        .map(|c| {
            ensure_obj(c, "control")?;
            Ok(Control {
                id: req_str(c, "id")?,
                label: req_str(c, "label")?,
                min: req_num(c, "min")?,
                max: req_num(c, "max")?,
                step: opt_num(c, "step")?.unwrap_or(1.0),
                default: req_num(c, "default")?,
                unit: opt_field_str(c, "unit")?,
                stops: strings(c, "stops")?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let variants = arr_of(&root, "variants")?
        .iter()
        .map(|v| {
            ensure_obj(v, "variant")?;
            Ok(Variant {
                name: req_str(v, "name")?,
                values: numbers_map(v, "values")?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let steps = arr_of(&root, "steps")?
        .iter()
        .map(|s| {
            ensure_obj(s, "step")?;
            Ok(Step {
                title: req_str(s, "title")?,
                caption: opt_field_str(s, "caption")?.unwrap_or_default(),
                narration: req_str(s, "narration")?,
                focus: strings(s, "focus")?,
                accents: strings(s, "accents")?,
                sim: numbers_map(s, "sim")?,
                claims: strings(s, "claims")?,
                level_captions: strings_map(s, "level_captions")?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let telemetry = arr_of(&root, "telemetry")?
        .iter()
        .map(|t| {
            ensure_obj(t, "telemetry")?;
            let decimals = opt_num(t, "decimals")?.unwrap_or(0.0);
            if decimals.fract() != 0.0 || !(0.0..=10.0).contains(&decimals) {
                return Err(format!(
                    "manifest field 'decimals' must be integer 0..=10, got {decimals}"
                ));
            }
            Ok(Telemetry {
                key: req_str(t, "key")?,
                label: req_str(t, "label")?,
                unit: opt_field_str(t, "unit")?,
                decimals: decimals as u8,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let challenge = match root.get("challenge") {
        None | Some(Json::Null) => None,
        Some(c) => {
            ensure_obj(c, "challenge")?;
            Some(Challenge {
                prompt: req_str(c, "prompt")?,
                output_key: req_str(c, "output_key")?,
                target_min: req_num(c, "target_min")?,
                target_max: req_num(c, "target_max")?,
            })
        }
    };
    let ev = match root.get("evidence") {
        None => Json::Null,
        Some(e) => ensure_obj(e, "evidence")?.clone(),
    };
    let claims = arr_of(&ev, "claims")?
        .iter()
        .map(|c| {
            ensure_obj(c, "claim")?;
            Ok(Claim {
                id: req_str(c, "id")?,
                text: req_str(c, "text")?,
                source_title: opt_field_str(c, "source_title")?.unwrap_or_default(),
                source_url: opt_field_str(c, "source_url")?,
                excerpt_sha256: opt_field_str(c, "excerpt_sha256")?,
                assumption: opt_field_str(c, "assumption")?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let pedagogy = match root.get("pedagogy") {
        None | Some(Json::Null) => Pedagogy::default(),
        Some(p) => {
            ensure_obj(p, "pedagogy")?;
            let what_ifs = arr_of(p, "what_ifs")?
                .iter()
                .map(|w| {
                    ensure_obj(w, "what_if")?;
                    Ok(WhatIf {
                        name: req_str(w, "name")?,
                        question: opt_field_str(w, "question")?.unwrap_or_default(),
                        values: numbers_map(w, "values")?,
                        explanation: opt_field_str(w, "explanation")?.unwrap_or_default(),
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            let compare = match p.get("compare") {
                None | Some(Json::Null) => None,
                Some(c) => {
                    ensure_obj(c, "compare")?;
                    Some(Compare {
                        title: opt_field_str(c, "title")?.unwrap_or_default(),
                        left: req_str(c, "left")?,
                        right: req_str(c, "right")?,
                    })
                }
            };
            let guide = arr_of(p, "guide")?
                .iter()
                .map(|g| {
                    ensure_obj(g, "guide")?;
                    let correct = opt_num(g, "correct")?.unwrap_or(0.0);
                    if correct.fract() != 0.0 || correct < 0.0 || correct > 1000.0 {
                        return Err(format!("manifest guide.correct invalid: {correct}"));
                    }
                    Ok(GuideQuestion {
                        prompt: req_str(g, "prompt")?,
                        options: strings(g, "options")?,
                        correct: correct as usize,
                        explanations: strings(g, "explanations")?,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            Pedagogy {
                what_ifs,
                compare,
                guide,
                levels: strings(p, "levels")?,
            }
        }
    };
    let graph = match root.get("graph") {
        None | Some(Json::Null) => None,
        Some(g) => {
            ensure_obj(g, "graph")?;
            let bool_field = |obj: &Json, key: &str| -> Result<bool, String> {
                match obj.get(key) {
                    None | Some(Json::Null) => Ok(false),
                    Some(Json::Bool(b)) => Ok(*b),
                    Some(v) => Err(format!(
                        "manifest field 'graph.{key}' must be bool, got {}",
                        type_name(v)
                    )),
                }
            };
            let idx_field = |obj: &Json, key: &str| -> Result<usize, String> {
                let n = req_num(obj, key)?;
                if n.fract() != 0.0 || n < 0.0 || n > 100_000.0 {
                    return Err(format!("manifest field 'graph.{key}' invalid index: {n}"));
                }
                Ok(n as usize)
            };
            let nodes = arr_of(g, "nodes")?
                .iter()
                .map(|n| {
                    ensure_obj(n, "graph node")?;
                    Ok(GraphNode {
                        id: req_str(n, "id")?,
                        label: opt_field_str(n, "label")?.unwrap_or_default(),
                        x: req_num(n, "x")?,
                        y: req_num(n, "y")?,
                        changed: bool_field(n, "changed")?,
                        hub: bool_field(n, "hub")?,
                        weight: opt_num(n, "weight")?.unwrap_or(0.0),
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            let edges = arr_of(g, "edges")?
                .iter()
                .map(|e| {
                    ensure_obj(e, "graph edge")?;
                    Ok(GraphEdge {
                        from: idx_field(e, "from")?,
                        to: idx_field(e, "to")?,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            Some(GraphScene { nodes, edges })
        }
    };
    Ok(Lesson {
        slug: req_str(&root, "slug")?,
        lang: opt_field_str(&root, "lang")?.unwrap_or_else(|| "en".into()),
        topic: req_str(&root, "topic")?,
        about: opt_field_str(&root, "about")?.unwrap_or_default(),
        engine,
        mode,
        controls,
        variants,
        steps,
        telemetry,
        challenge,
        evidence: Evidence {
            claims,
            refresh_by: opt_field_str(&ev, "refresh_by")?,
            domain: opt_field_str(&ev, "domain")?,
        },
        pedagogy,
        graph,
    })
}

/// Pretty-print manifest JSON for `lesson.json` on disk (2-space indent).
/// Re-parses first, so a malformed manifest is never written pretty.
pub fn pretty_json(text: &str) -> Result<String, String> {
    fn write(v: &Json, indent: usize, out: &mut String) {
        match v {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) => out.push_str(&num(*n)),
            Json::Str(s) => out.push_str(&esc(s)),
            Json::Arr(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                    return;
                }
                out.push_str("[\n");
                for (i, item) in items.iter().enumerate() {
                    out.push_str(&"  ".repeat(indent + 1));
                    write(item, indent + 1, out);
                    if i + 1 < items.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push_str(&"  ".repeat(indent));
                out.push(']');
            }
            Json::Obj(pairs) => {
                if pairs.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push_str("{\n");
                for (i, (k, val)) in pairs.iter().enumerate() {
                    out.push_str(&"  ".repeat(indent + 1));
                    out.push_str(&esc(k));
                    out.push_str(": ");
                    write(val, indent + 1, out);
                    if i + 1 < pairs.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push_str(&"  ".repeat(indent));
                out.push('}');
            }
        }
    }
    let v = parse_json(text)?;
    let mut out = String::new();
    write(&v, 0, &mut out);
    out.push('\n');
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Lesson {
        Lesson {
            slug: "lru-cache".into(),
            lang: "fa-IR".into(),
            topic: "How an LRU cache evicts".into(),
            about: "مثال \"quoted\" \\ test".into(),
            engine: Engine::Diagram,
            mode: Mode::Interactive,
            controls: vec![Control {
                id: "capacity".into(),
                label: "Capacity".into(),
                min: 2.0,
                max: 8.0,
                step: 1.0,
                default: 4.0,
                unit: None,
                stops: vec![],
            }],
            variants: vec![Variant {
                name: "Tight".into(),
                values: [("capacity".into(), 3.0)].into(),
            }],
            steps: (0..5)
                .map(|i| Step {
                    title: format!("Step {i}"),
                    caption: "c".into(),
                    narration: "n".into(),
                    focus: vec!["strip".into()],
                    accents: vec![],
                    sim: BTreeMap::new(),
                    claims: vec!["c1".into()],
                    level_captions: Default::default(),
                })
                .collect(),
            telemetry: vec![Telemetry {
                key: "hitRate".into(),
                label: "Hit rate".into(),
                unit: Some("%".into()),
                decimals: 0,
            }],
            challenge: Some(Challenge {
                prompt: "Reach 70% hits".into(),
                output_key: "hitRate".into(),
                target_min: 70.0,
                target_max: 100.0,
            }),
            evidence: Evidence {
                claims: vec![Claim {
                    id: "c1".into(),
                    text: "LRU evicts least recently used".into(),
                    source_title: "docs".into(),
                    source_url: None,
                    excerpt_sha256: None,
                    assumption: Some("teaching trace".into()),
                }],
                refresh_by: None,
                domain: None,
            },
            pedagogy: Default::default(),
            graph: None,
        }
    }

    #[test]
    fn manifest_roundtrips_exactly() {
        let lesson = sample();
        let json = lesson_to_json(&lesson);
        let back = lesson_from_json(&json).expect("parse");
        assert_eq!(lesson, back);
        // Pretty form parses to the same lesson.
        let pretty = pretty_json(&json).expect("pretty");
        assert_eq!(lesson_from_json(&pretty).unwrap(), lesson);
    }

    #[test]
    fn audit_manifest_hostile_json() {
        // Deep nesting errors instead of stack-overflow abort.
        assert!(lesson_from_json(&"[".repeat(500)).is_err());
        // Non-finite numbers rejected.
        assert!(parse_json("1e999").is_err());
        // Lone/invalid surrogates never panic or underflow.
        assert!(parse_json(r#""\ud800\u0041""#).is_err());
        assert!(parse_json(r#""\ud800x""#).is_ok());
        assert!(parse_json(r#""\udc00""#).is_ok());
        // Unescaped control characters rejected.
        assert!(parse_json("\"a\u{1}b\"").is_err());
    }

    #[test]
    fn manifest_errors_name_the_field() {
        assert!(lesson_from_json("{}").unwrap_err().contains("engine"));
        assert!(
            lesson_from_json("{\"engine\":\"bogus\"}")
                .unwrap_err()
                .contains("bogus")
        );
        assert!(lesson_from_json("not json").is_err());
    }

    #[test]
    fn all_eight_engines_roundtrip_manifest() {
        for engine in Engine::ALL {
            let mut lesson = sample();
            lesson.engine = engine;
            let json = lesson_to_json(&lesson);
            assert!(json.contains(&format!("\"engine\":\"{}\"", engine.name())));
            assert_eq!(lesson_from_json(&json).unwrap().engine, engine);
        }
        // Alias + unknown names.
        let json =
            lesson_to_json(&sample()).replace("\"engine\":\"diagram\"", "\"engine\":\"code-map\"");
        assert_eq!(lesson_from_json(&json).unwrap().engine, Engine::Codemap);
        let bad =
            lesson_to_json(&sample()).replace("\"engine\":\"diagram\"", "\"engine\":\"hologram\"");
        assert!(lesson_from_json(&bad).unwrap_err().contains("hologram"));
    }

    #[test]
    fn wrong_typed_fields_are_hard_errors() {
        let base = lesson_to_json(&sample());
        assert!(lesson_from_json(&base).is_ok());
        for (bad, field) in [
            (base.replace("\"slug\":\"lru-cache\"", "\"slug\":7"), "slug"),
            (base.replace("\"lang\":\"fa-IR\"", "\"lang\":true"), "lang"),
            (
                base.replace("\"mode\":\"interactive\"", "\"mode\":\"party\""),
                "mode",
            ),
            (
                base.replace("\"controls\":[", "\"controls\":0,\"x\":["),
                "controls",
            ),
            (base.replace("\"min\":2", "\"min\":\"2\""), "min"),
            (base.replace("\"step\":1", "\"step\":\"one\""), "step"),
            (
                base.replace("\"capacity\":3", "\"capacity\":\"3\""),
                "capacity",
            ),
            (
                base.replace("\"focus\":[\"strip\"]", "\"focus\":[3]"),
                "focus",
            ),
            (
                base.replace("\"prompt\":\"Reach 70% hits\"", "\"prompt\":7"),
                "prompt",
            ),
            (
                base.replace("\"evidence\":{", "\"evidence\":0,\"x\":{"),
                "evidence",
            ),
        ] {
            let err = lesson_from_json(&bad).unwrap_err();
            assert!(err.contains(field), "{field}: {err}");
        }
    }
}
