//! viz-core — lesson contracts for Visualize-Rust.
//!
//! Port of the TypeScript/JavaScript Visualize skill (v4.0.0, commit b4811cf)
//! to 100% Rust application code. The browser shell is a generated HTML file
//! whose only non-Rust parts are the unavoidable wasm-bindgen glue and WGSL
//! shaders; every line of application logic is Rust compiled to WebAssembly,
//! rendered with wgpu (WebGPU, WebGL2 fallback).

use std::collections::BTreeMap;
use std::fmt;

pub mod evidence;
pub mod i18n;
pub mod manifest;

/// Which rendering engine a lesson uses. Eight kinds, each with its own
/// routing keywords ([`route`]), manifest name, validation rules
/// ([`Lesson::validate`]) and player render path
/// (`viz_player::diagram::engine_items` for the HUD engines, the wgpu
/// scene for [`Engine::Spatial`]). Physical subjects route spatial and
/// abstract subjects diagram unless a more specific engine family
/// (drawing / iso / unfold / graph / codemap / simulation) matches the
/// topic phrases; the author can always override explicitly, recorded
/// in the lesson manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Engine {
    /// Engine A — spatial: machines, organs, vehicles, phenomena.
    /// wgpu PBR CAD, volumetric WGSL (air, plume, combustor, mist, ribbons).
    Spatial,
    /// Engine C — diagram: algorithms, protocols, math, data flow.
    /// Braun/Rams tactile instruments (strip, track, arc-link, flow-pipe).
    Diagram,
    /// Drawing: sketching, stroke order, calligraphy, figure drawing.
    /// HUD stroke ribbons revealed step by step.
    Drawing,
    /// Iso: isometric / axonometric projection of a solid.
    /// HUD isometric faces (viz-geometry unfold::iso_project math).
    Iso,
    /// Unfold: nets of solids, origami, paper folding.
    /// HUD cube net whose flaps fold with the step/control.
    Unfold,
    /// Graph: graph theory, nodes and edges, dependency/knowledge graphs.
    /// HUD graph scene (nodes/edges carried in the manifest).
    Graph,
    /// Codemap: a codebase's module/import graph (PR map).
    /// HUD graph scene with hub/changed highlighting.
    Codemap,
    /// Simulation: Monte Carlo, agent-based and cellular models.
    /// HUD plot sweeping the running model over its first control.
    Simulation,
}

impl Engine {
    /// Every engine kind, in manifest/routing order.
    pub const ALL: [Engine; 8] = [
        Engine::Spatial,
        Engine::Diagram,
        Engine::Drawing,
        Engine::Iso,
        Engine::Unfold,
        Engine::Graph,
        Engine::Codemap,
        Engine::Simulation,
    ];

    /// Stable manifest name (`"engine": "spatial"` etc.).
    pub fn name(self) -> &'static str {
        match self {
            Engine::Spatial => "spatial",
            Engine::Diagram => "diagram",
            Engine::Drawing => "drawing",
            Engine::Iso => "iso",
            Engine::Unfold => "unfold",
            Engine::Graph => "graph",
            Engine::Codemap => "codemap",
            Engine::Simulation => "simulation",
        }
    }

    /// Human label for CLI/gallery output.
    pub fn label(self) -> &'static str {
        match self {
            Engine::Spatial => "Engine A · 3D spatial",
            Engine::Diagram => "Engine C · diagram",
            Engine::Drawing => "Drawing · stroke ribbons",
            Engine::Iso => "Iso · isometric projection",
            Engine::Unfold => "Unfold · solid nets",
            Engine::Graph => "Graph · nodes and edges",
            Engine::Codemap => "Codemap · module graph",
            Engine::Simulation => "Simulation · model sweep plot",
        }
    }

    /// Parse a manifest/CLI engine name. `code-map` is accepted as an
    /// alias of `codemap`; everything else must match [`Engine::name`].
    pub fn from_name(s: &str) -> Option<Engine> {
        match s {
            "code-map" => Some(Engine::Codemap),
            _ => Engine::ALL.into_iter().find(|e| e.name() == s),
        }
    }

    /// How the player renders this engine: the wgpu 3D scene, or a HUD
    /// item builder in `viz_player::diagram::engine_items`.
    pub fn render_path(self) -> &'static str {
        match self {
            Engine::Spatial => "wgpu-3d-scene",
            Engine::Diagram => "hud-diagram",
            Engine::Drawing => "hud-drawing-strokes",
            Engine::Iso => "hud-isometric",
            Engine::Unfold => "hud-unfold-net",
            Engine::Graph => "hud-graph",
            Engine::Codemap => "hud-codemap-graph",
            Engine::Simulation => "hud-simulation-plot",
        }
    }

    /// Callout (accent) budget per step: spatial-family views may point
    /// at two parts at once; flat instruments get one focus accent.
    pub fn max_callouts(self) -> usize {
        match self {
            Engine::Spatial | Engine::Iso | Engine::Simulation => 2,
            Engine::Diagram
            | Engine::Drawing
            | Engine::Unfold
            | Engine::Graph
            | Engine::Codemap => 1,
        }
    }

    /// True when the lesson must carry a graph scene in the manifest.
    pub fn needs_graph_scene(self) -> bool {
        matches!(self, Engine::Graph | Engine::Codemap)
    }
}

/// Opening view of a lesson. Both views share one scene and one model;
/// switching preserves inputs, step, variant and camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    Interactive,
    Studio,
}

/// A user-adjustable input. `id` is stable across builds (deep links use it).
#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    pub id: String,
    pub label: String,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub default: f64,
    pub unit: Option<String>,
    /// Named stops (v5 parity): e.g. ["Closed", "Open"] instead of 0/1.
    pub stops: Vec<String>,
}

impl Control {
    /// Label for the nearest named stop, if stops are defined.
    pub fn stop_label(&self, v: f64) -> Option<&str> {
        if self.stops.len() < 2 || !v.is_finite() {
            return None;
        }
        let span = (self.max - self.min).abs();
        let frac = if span > 0.0 {
            ((v - self.min) / (self.max - self.min)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let idx = (frac * (self.stops.len() - 1) as f64).round() as usize;
        self.stops.get(idx).map(|s| s.as_str())
    }

    /// Total clamp: never panics, always finite. Hostile bounds (NaN,
    /// inverted, infinite) are sanitized; NaN input falls back to the
    /// (sanitized) default. Audit H-class: f64::clamp panics on
    /// min>max / NaN bounds and passes NaN through.
    pub fn clamp(&self, v: f64) -> f64 {
        let (mut lo, mut hi) = (self.min, self.max);
        if !lo.is_finite() {
            lo = if lo == f64::INFINITY { 1e15 } else { -1e15 };
        }
        if !hi.is_finite() {
            hi = if hi == f64::NEG_INFINITY { -1e15 } else { 1e15 };
        }
        if lo > hi {
            std::mem::swap(&mut lo, &mut hi);
        }
        let fallback = if self.default.is_finite() {
            self.default.clamp(lo, hi)
        } else {
            lo
        };
        let v = if v.is_nan() {
            fallback
        } else {
            v.clamp(lo, hi)
        };
        if self.step.is_finite() && self.step > 0.0 {
            let n = ((v - lo) / self.step).round();
            let snapped = lo + n * self.step;
            if snapped.is_finite() {
                snapped.clamp(lo, hi)
            } else {
                v
            }
        } else {
            v
        }
    }
}

/// A named preset that owns a set of control values. Steps may never
/// override variant-owned keys (enforced in `Lesson::validate`).
#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
    pub name: String,
    pub values: BTreeMap<String, f64>,
}

/// One guided step: caption + narration + which parts are accented/focused.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub title: String,
    pub caption: String,
    pub narration: String,
    pub focus: Vec<String>,
    pub accents: Vec<String>,
    /// Control overrides for this step; must not touch variant-owned keys.
    pub sim: BTreeMap<String, f64>,
    /// Claim ids (into `Evidence::claims`) this step relies on.
    pub claims: Vec<String>,
    /// Reading-level captions (v5 depths parity): level name -> caption.
    pub level_captions: BTreeMap<String, String>,
}

/// A what-if preset (v5 parity): question + control values + causal
/// explanation, applied to the running model.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WhatIf {
    pub name: String,
    pub question: String,
    pub values: BTreeMap<String, f64>,
    pub explanation: String,
}

/// Side-by-side comparison of two variants (v5 parity).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Compare {
    pub title: String,
    pub left: String,
    pub right: String,
}

/// Guide/prediction question with per-option feedback (v5 parity).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GuideQuestion {
    pub prompt: String,
    pub options: Vec<String>,
    pub correct: usize,
    pub explanations: Vec<String>,
}

/// Pedagogy layer added for v5 parity; empty = plain lesson.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Pedagogy {
    pub what_ifs: Vec<WhatIf>,
    pub compare: Option<Compare>,
    pub guide: Vec<GuideQuestion>,
    /// Reading level names, e.g. ["simple", "standard", "engineer"].
    pub levels: Vec<String>,
}

/// A live readout bound to a model output key.
#[derive(Debug, Clone, PartialEq)]
pub struct Telemetry {
    pub key: String,
    pub label: String,
    pub unit: Option<String>,
    pub decimals: u8,
}

/// "Now you try" challenge, verified against the running model.
#[derive(Debug, Clone, PartialEq)]
pub struct Challenge {
    pub prompt: String,
    pub output_key: String,
    pub target_min: f64,
    pub target_max: f64,
}

impl Challenge {
    pub fn solved_by(&self, value: f64) -> bool {
        value >= self.target_min && value <= self.target_max
    }
}

/// One sourced claim. Every material number in a lesson maps to a claim
/// whose excerpt is pinned by hash in the private `.sources/` folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Claim {
    pub id: String,
    pub text: String,
    pub source_title: String,
    pub source_url: Option<String>,
    /// SHA-256 hex of the saved source excerpt; `None` = draft, blocks release.
    pub excerpt_sha256: Option<String>,
    pub assumption: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Evidence {
    pub claims: Vec<Claim>,
    /// ISO date after which sources must be re-checked.
    pub refresh_by: Option<String>,
    pub domain: Option<String>,
}

impl Evidence {
    pub fn is_release_ready(&self) -> bool {
        !self.claims.is_empty()
            && self.claims.iter().all(|c| c.excerpt_sha256.is_some())
            && self.refresh_by.is_some()
    }
}

/// One node of a graph scene (codemap module graph): position is
/// normalized to [0,1]x[0,1] by the deterministic layout at scaffold
/// time, so the phone player only scales, never lays out per frame.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphNode {
    pub id: String,
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub changed: bool,
    pub hub: bool,
    /// Relative importance (indegree share), 0..=1; drives node size.
    pub weight: f64,
}

/// One directed edge between graph node indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphEdge {
    pub from: usize,
    pub to: usize,
}

/// Graph scene data carried in the manifest (Engine C). Caps are phone
/// budgets: at most 160 nodes / 640 edges render as HUD items.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GraphScene {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

pub const GRAPH_MAX_NODES: usize = 160;
pub const GRAPH_MAX_EDGES: usize = 640;

/// The full lesson contract — the single source of truth the compiler,
/// player, checker and reviewer all read. Mirrors `studioPage()` in the
/// original, with the invariants moved from convention into `validate()`.
#[derive(Debug, Clone, PartialEq)]
pub struct Lesson {
    pub slug: String,
    /// BCP-47-ish code from the 50-language registry (i18n::LANGUAGES);
    /// Persian is Iranian Persian `fa-IR`. Drives UI strings + RTL layout.
    pub lang: String,
    pub topic: String,
    pub about: String,
    pub engine: Engine,
    pub mode: Mode,
    pub controls: Vec<Control>,
    pub variants: Vec<Variant>,
    pub steps: Vec<Step>,
    pub telemetry: Vec<Telemetry>,
    pub challenge: Option<Challenge>,
    pub evidence: Evidence,
    pub pedagogy: Pedagogy,
    /// Optional graph scene (codemap); `None` for ordinary lessons.
    pub graph: Option<GraphScene>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LessonError {
    StepCount(usize),
    DuplicateControl(String),
    UnknownControlInVariant {
        variant: String,
        control: String,
    },
    StepOverridesVariantKey {
        step: usize,
        control: String,
    },
    TooManyCallouts {
        step: usize,
        count: usize,
        max: usize,
    },
    UnknownClaim {
        step: usize,
        claim: String,
    },
    EmptyNarration(usize),
    BadSlug(String),
    UnknownLanguage(String),
    EmptyTopic,
    BadControl {
        id: String,
        why: &'static str,
    },
    DuplicateVariant(String),
    DuplicateTelemetry(String),
    DuplicateClaim(String),
    UnknownControlInStep {
        step: usize,
        control: String,
    },
    NonFiniteValue {
        where_: String,
    },
    BadChallenge(&'static str),
    BadPedagogy(String),
    BadGraph(String),
    /// Engine/scene inconsistency (graph engine without a graph scene,
    /// simulation without controls, graph scene on a spatial lesson).
    BadEngine(String),
}

impl fmt::Display for LessonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StepCount(n) => write!(f, "lesson must have 5-7 steps, has {n}"),
            Self::DuplicateControl(id) => write!(f, "duplicate control id: {id}"),
            Self::UnknownControlInVariant { variant, control } => {
                write!(f, "variant {variant} sets unknown control {control}")
            }
            Self::StepOverridesVariantKey { step, control } => {
                write!(f, "step {step} overrides variant-owned control {control}")
            }
            Self::TooManyCallouts { step, count, max } => {
                write!(f, "step {step} has {count} callouts, max {max}")
            }
            Self::UnknownClaim { step, claim } => {
                write!(f, "step {step} cites unknown claim {claim}")
            }
            Self::EmptyNarration(step) => write!(f, "step {step} has empty narration"),
            Self::BadSlug(s) => write!(f, "slug must match ^[a-z0-9][a-z0-9-]{{0,63}}$: {s:?}"),
            Self::UnknownLanguage(l) => write!(f, "language not in the 50-language registry: {l}"),
            Self::EmptyTopic => write!(f, "topic is empty"),
            Self::BadControl { id, why } => write!(f, "control {id}: {why}"),
            Self::DuplicateVariant(n) => write!(f, "duplicate variant name: {n}"),
            Self::DuplicateTelemetry(k) => write!(f, "duplicate telemetry key: {k}"),
            Self::DuplicateClaim(id) => write!(f, "duplicate claim id: {id}"),
            Self::UnknownControlInStep { step, control } => {
                write!(f, "step {step} sets unknown control {control}")
            }
            Self::NonFiniteValue { where_ } => write!(f, "non-finite value in {where_}"),
            Self::BadChallenge(why) => write!(f, "challenge: {why}"),
            Self::BadPedagogy(why) => write!(f, "pedagogy: {why}"),
            Self::BadGraph(why) => write!(f, "graph: {why}"),
            Self::BadEngine(why) => write!(f, "engine: {why}"),
        }
    }
}
impl std::error::Error for LessonError {}

impl Lesson {
    /// Guardrails that were prose in SKILL.md are hard errors here.
    pub fn validate(&self) -> Result<(), Vec<LessonError>> {
        let mut errs = Vec::new();
        // Slug is used as a filesystem path component by build/check/publish:
        // a crafted lesson.json must never traverse (audit H3).
        let slug_ok = !self.slug.is_empty()
            && self.slug.len() <= 64
            && self
                .slug
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && self
                .slug
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !self.slug.ends_with('-');
        if !slug_ok {
            errs.push(LessonError::BadSlug(self.slug.clone()));
        }
        if crate::i18n::language(&self.lang).is_none() {
            errs.push(LessonError::UnknownLanguage(self.lang.clone()));
        }
        if self.topic.trim().is_empty() {
            errs.push(LessonError::EmptyTopic);
        }
        for c in &self.controls {
            if !c.min.is_finite()
                || !c.max.is_finite()
                || !c.default.is_finite()
                || !c.step.is_finite()
            {
                errs.push(LessonError::BadControl {
                    id: c.id.clone(),
                    why: "non-finite bound/default/step",
                });
            } else if c.min > c.max {
                errs.push(LessonError::BadControl {
                    id: c.id.clone(),
                    why: "min > max",
                });
            } else if c.step < 0.0 {
                errs.push(LessonError::BadControl {
                    id: c.id.clone(),
                    why: "negative step",
                });
            } else if c.default < c.min || c.default > c.max {
                errs.push(LessonError::BadControl {
                    id: c.id.clone(),
                    why: "default outside [min,max]",
                });
            }
        }
        {
            let mut names = std::collections::BTreeSet::new();
            for v in &self.variants {
                if !names.insert(v.name.clone()) {
                    errs.push(LessonError::DuplicateVariant(v.name.clone()));
                }
                for (k, val) in &v.values {
                    if !val.is_finite() {
                        errs.push(LessonError::NonFiniteValue {
                            where_: format!("variant {} control {k}", v.name),
                        });
                    }
                }
            }
            let mut keys = std::collections::BTreeSet::new();
            for t in &self.telemetry {
                if !keys.insert(t.key.clone()) {
                    errs.push(LessonError::DuplicateTelemetry(t.key.clone()));
                }
            }
            let mut ids = std::collections::BTreeSet::new();
            for cl in &self.evidence.claims {
                if !ids.insert(cl.id.clone()) {
                    errs.push(LessonError::DuplicateClaim(cl.id.clone()));
                }
            }
        }
        if let Some(ch) = &self.challenge {
            if !ch.target_min.is_finite() || !ch.target_max.is_finite() {
                errs.push(LessonError::BadChallenge("non-finite target"));
            } else if ch.target_min > ch.target_max {
                errs.push(LessonError::BadChallenge("target_min > target_max"));
            }
        }
        if !(5..=7).contains(&self.steps.len()) {
            errs.push(LessonError::StepCount(self.steps.len()));
        }
        let mut seen = std::collections::BTreeSet::new();
        for c in &self.controls {
            if !seen.insert(c.id.clone()) {
                errs.push(LessonError::DuplicateControl(c.id.clone()));
            }
        }
        let variant_keys: std::collections::BTreeSet<&str> = self
            .variants
            .iter()
            .flat_map(|v| v.values.keys().map(String::as_str))
            .collect();
        for v in &self.variants {
            for k in v.values.keys() {
                if !seen.contains(k) {
                    errs.push(LessonError::UnknownControlInVariant {
                        variant: v.name.clone(),
                        control: k.clone(),
                    });
                }
            }
        }
        let claim_ids: std::collections::BTreeSet<&str> =
            self.evidence.claims.iter().map(|c| c.id.as_str()).collect();
        let max_callouts = self.engine.max_callouts();
        for (i, s) in self.steps.iter().enumerate() {
            for (k, val) in &s.sim {
                if !seen.contains(k) {
                    errs.push(LessonError::UnknownControlInStep {
                        step: i,
                        control: k.clone(),
                    });
                }
                if !val.is_finite() {
                    errs.push(LessonError::NonFiniteValue {
                        where_: format!("step {i} control {k}"),
                    });
                }
                if variant_keys.contains(k.as_str()) {
                    errs.push(LessonError::StepOverridesVariantKey {
                        step: i,
                        control: k.clone(),
                    });
                }
            }
            if s.accents.len() > max_callouts {
                errs.push(LessonError::TooManyCallouts {
                    step: i,
                    count: s.accents.len(),
                    max: max_callouts,
                });
            }
            for cl in &s.claims {
                if !claim_ids.contains(cl.as_str()) {
                    errs.push(LessonError::UnknownClaim {
                        step: i,
                        claim: cl.clone(),
                    });
                }
            }
            if s.narration.trim().is_empty() {
                errs.push(LessonError::EmptyNarration(i));
            }
        }
        // Pedagogy layer (v5 parity): what-ifs/compare/guide/levels/stops.
        for c in &self.controls {
            if c.stops.len() == 1 {
                errs.push(LessonError::BadPedagogy(format!(
                    "control {} has 1 stop, need 0 or >=2",
                    c.id
                )));
            }
        }
        for w in &self.pedagogy.what_ifs {
            for (k, val) in &w.values {
                if !seen.contains(k) {
                    errs.push(LessonError::BadPedagogy(format!(
                        "what-if {} sets unknown control {k}",
                        w.name
                    )));
                }
                if !val.is_finite() {
                    errs.push(LessonError::NonFiniteValue {
                        where_: format!("what-if {} control {k}", w.name),
                    });
                }
            }
        }
        if let Some(cmp) = &self.pedagogy.compare {
            let names: Vec<&str> = self.variants.iter().map(|v| v.name.as_str()).collect();
            if cmp.left == cmp.right
                || !names.contains(&cmp.left.as_str())
                || !names.contains(&cmp.right.as_str())
            {
                errs.push(LessonError::BadPedagogy(format!(
                    "compare {} vs {} must name two distinct variants",
                    cmp.left, cmp.right
                )));
            }
        }
        for (i, g) in self.pedagogy.guide.iter().enumerate() {
            if g.options.len() < 2 || g.correct >= g.options.len() {
                errs.push(LessonError::BadPedagogy(format!(
                    "guide question {i} needs >=2 options and correct in range"
                )));
            }
            if !g.explanations.is_empty() && g.explanations.len() != g.options.len() {
                errs.push(LessonError::BadPedagogy(format!(
                    "guide question {i} explanations must match options"
                )));
            }
        }
        {
            let mut levels_seen = std::collections::BTreeSet::new();
            for l in &self.pedagogy.levels {
                if !levels_seen.insert(l.as_str()) {
                    errs.push(LessonError::BadPedagogy(format!("duplicate level {l}")));
                }
            }
            for (i, s) in self.steps.iter().enumerate() {
                for l in s.level_captions.keys() {
                    if !levels_seen.contains(l.as_str()) {
                        errs.push(LessonError::BadPedagogy(format!(
                            "step {i} caption for unknown level {l}"
                        )));
                    }
                }
            }
        }
        if let Some(g) = &self.graph {
            if g.nodes.len() > GRAPH_MAX_NODES {
                errs.push(LessonError::BadGraph(format!(
                    "{} nodes exceeds phone cap {GRAPH_MAX_NODES}",
                    g.nodes.len()
                )));
            }
            if g.edges.len() > GRAPH_MAX_EDGES {
                errs.push(LessonError::BadGraph(format!(
                    "{} edges exceeds phone cap {GRAPH_MAX_EDGES}",
                    g.edges.len()
                )));
            }
            let mut ids = std::collections::BTreeSet::new();
            for n in &g.nodes {
                if !ids.insert(n.id.as_str()) {
                    errs.push(LessonError::BadGraph(format!("duplicate node id {}", n.id)));
                }
                if n.id.is_empty() || n.id.len() > 256 || n.label.len() > 128 {
                    errs.push(LessonError::BadGraph(format!(
                        "node id/label length out of bounds: {:?}",
                        n.id
                    )));
                }
                if !n.x.is_finite()
                    || !n.y.is_finite()
                    || !(0.0..=1.0).contains(&n.x)
                    || !(0.0..=1.0).contains(&n.y)
                    || !n.weight.is_finite()
                    || !(0.0..=1.0).contains(&n.weight)
                {
                    errs.push(LessonError::BadGraph(format!(
                        "node {} position/weight not normalized finite",
                        n.id
                    )));
                }
            }
            for e in &g.edges {
                if e.from >= g.nodes.len() || e.to >= g.nodes.len() || e.from == e.to {
                    errs.push(LessonError::BadGraph(format!(
                        "edge {}->{} out of range or self-loop",
                        e.from, e.to
                    )));
                }
            }
        }
        // Engine/scene consistency: each engine renders from specific
        // manifest data, so a mismatch is a hard error here instead of
        // a blank canvas on the phone.
        if self.engine.needs_graph_scene() {
            match &self.graph {
                None => errs.push(LessonError::BadEngine(format!(
                    "{} lesson needs a graph scene (nodes/edges) in the manifest",
                    self.engine.name()
                ))),
                Some(g) if g.nodes.is_empty() => errs.push(LessonError::BadEngine(format!(
                    "{} lesson graph scene has no nodes",
                    self.engine.name()
                ))),
                Some(_) => {}
            }
        }
        if self.engine == Engine::Spatial && self.graph.is_some() {
            errs.push(LessonError::BadEngine(
                "spatial lesson carries a graph scene it never renders; use graph/codemap/diagram"
                    .into(),
            ));
        }
        if self.engine == Engine::Simulation && self.controls.is_empty() {
            errs.push(LessonError::BadEngine(
                "simulation lesson needs at least one control to sweep".into(),
            ));
        }
        if errs.is_empty() { Ok(()) } else { Err(errs) }
    }

    /// Resolve effective control values: defaults <- variant <- step.
    pub fn resolve(&self, variant: Option<&str>, step: usize) -> BTreeMap<String, f64> {
        let mut out: BTreeMap<String, f64> = self
            .controls
            .iter()
            .map(|c| (c.id.clone(), c.default))
            .collect();
        if let Some(v) = self
            .variants
            .iter()
            .find(|v| Some(v.name.as_str()) == variant)
        {
            for (k, val) in &v.values {
                if out.contains_key(k) {
                    out.insert(k.clone(), *val);
                }
            }
        }
        if let Some(s) = self.steps.get(step) {
            for (k, val) in &s.sim {
                if out.contains_key(k) {
                    out.insert(k.clone(), *val);
                }
            }
        }
        for c in &self.controls {
            if let Some(v) = out.get_mut(&c.id) {
                *v = c.clamp(*v);
            }
        }
        out
    }
}

/// Pure simulation model: same inputs, same outputs, on native and WASM.
/// Drives animation, telemetry and challenge checks from one place.
pub trait SimModel {
    fn evaluate(&self, params: &BTreeMap<String, f64>, t: f64) -> BTreeMap<String, f64>;
}

/// Routing keyword tables, one per engine. Generic families
/// (spatial/diagram) score 1 point per keyword; the six specific
/// families use distinctive phrases and score 2, so "dependency
/// graph" routes Graph (2) over Diagram's bare "graph" (1), while
/// "graph traversal" still routes Diagram. Exposed for the MCP
/// `engines` tool and audits; [`route`] is the only scorer.
const DRAWING_KEYWORDS: &[&str] = &[
    "drawing",
    "sketch",
    "doodle",
    "calligraphy",
    "handwriting",
    "stroke order",
    "figure drawing",
    "perspective drawing",
    "how to draw",
    "نقاشی",
    "خوشنویسی",
];
const ISO_KEYWORDS: &[&str] = &["isometric", "axonometric", "iso view", "ایزومتریک"];
const UNFOLD_KEYWORDS: &[&str] = &[
    "unfold",
    "origami",
    "paper folding",
    "cube net",
    "net of a",
    "solid net",
    "گسترده مکعب",
];
const GRAPH_KEYWORDS: &[&str] = &[
    "graph theory",
    "nodes and edges",
    "dependency graph",
    "knowledge graph",
    "social graph",
    "network graph",
    "genealogy graph",
    "نظریه گراف",
];
const CODEMAP_KEYWORDS: &[&str] = &[
    "codebase",
    "codemap",
    "code map",
    "module graph",
    "import graph",
    "repository map",
    "نقشه کد",
];
const SIMULATION_KEYWORDS: &[&str] = &[
    "simulation",
    "simulate",
    "monte carlo",
    "agent-based",
    "cellular automaton",
    "شبیه‌سازی",
    "شبیه سازی",
];

const SPATIAL_KEYWORDS: &[&str] = &[
    // machines / engineering / trades / everyday mechanisms
    "engine",
    "motor",
    "pump",
    "turbine",
    "piano",
    "watch",
    "rocket",
    "aircraft",
    "vehicle",
    "machine",
    "atomizer",
    "battery",
    "gearbox",
    "bridge",
    "truss",
    "wing",
    "nozzle",
    "heat exchanger",
    "welding",
    "plumbing",
    "wiring",
    "carpentry",
    "hvac",
    "escapement",
    "sewing",
    "bicycle",
    "washing machine",
    "refrigerator",
    "toilet",
    "zipper",
    "umbrella",
    "lock and key",
    "espresso",
    "violin",
    "organ pipe",
    "drum",
    "guitar",
    "trumpet",
    "harp",
    "flute",
    "instrument",
    // body / biology / medicine (spatial anatomy)
    "heart",
    "lung",
    "neuron",
    "synapse",
    "alveoli",
    "eye",
    "bone",
    "kidney",
    "dna",
    "mitosis",
    "enzyme",
    "leaf",
    "photosynthesis",
    "anatomy",
    "muscle",
    "skeleton",
    "brain structure",
    // physics / earth / astronomy phenomena
    "pendulum",
    "lens",
    "refraction",
    "wave",
    "orbit",
    "lever",
    "pulley",
    "magnetic",
    "thermodynamic",
    "eclipse",
    "telescope",
    "black hole",
    "planet",
    "star ",
    "moon",
    "galaxy",
    "comet",
    "volcano",
    "tectonic",
    "distillation",
    "electrolysis",
    // Persian physical
    "موتور",
    "قلب",
    "ماشین",
    "هواپیما",
    "موشک",
    "ساعت",
    "ریه",
    "چشم",
    "دوچرخه",
    "پل",
    "توربین",
    "پمپ",
];

const DIAGRAM_KEYWORDS: &[&str] = &[
    // CS / math
    "cache",
    "algorithm",
    "protocol",
    "tcp",
    "attention",
    "queue",
    "sort",
    "database",
    "compiler",
    "network",
    "transformer",
    "lru",
    "derivative",
    "fourier",
    "matrix",
    "probability",
    "limit",
    "graph",
    "modular",
    "bayes",
    "binary search",
    "index",
    "scheduling",
    "recursion",
    "encryption",
    "hash",
    "stack",
    "linked list",
    // humanities / social / language / arts-theory
    "timeline",
    "empire",
    "dynasty",
    "revolution",
    "supply",
    "demand",
    "inflation",
    "interest",
    "equilibrium",
    "monopoly",
    "gdp",
    "exchange rate",
    "cash flow",
    "funnel",
    "inventory",
    "break even",
    "gantt",
    "contract",
    "court",
    "copyright",
    "trial",
    "constitutional",
    "tort",
    "appeal",
    "trolley",
    "plato",
    "syllogism",
    "ethics",
    "free will",
    "epistemology",
    "existentialism",
    "utilitarian",
    "religion",
    "pilgrimage",
    "sacred",
    "ritual",
    "meditation",
    "festival",
    "conjugation",
    "sentence structure",
    "phonetic",
    "writing system",
    "language family",
    "grammar",
    "vocabulary",
    "conditioning",
    "memory consolidation",
    "cognitive",
    "maslow",
    "learning curve",
    "habit",
    "sleep stages",
    "trade",
    "migration",
    "color theory",
    "chord progression",
    "harmony",
    "pricing",
    "customer",
    "org chart",
    "printing press",
    "silk road",
    "industrial",
    "world war",
    "cold war",
    "ancient",
    "minimal pairs",
    "pronunciation",
    "evidence chain",
    "temple",
    "prophet",
    "narrative",
    "journey",
    "turnover",
    "hierarchy",
    "procedure",
    "negligence",
    "framework",
    "debate",
    "themes",
    "calculus",
    "roots",
    "cases",
    "structure",
    "spread",
    "fronts",
    "crises",
    // Persian abstract
    "الگوریتم",
    "شبکه",
    "داده",
    "حافظه",
    "اقتصاد",
    "تاریخ",
    "گرامر",
    "فلسفه",
    "حقوق",
    "روانشناسی",
];

/// The routing keywords for one engine (see the tables above).
pub fn route_keywords(engine: Engine) -> &'static [&'static str] {
    match engine {
        Engine::Spatial => SPATIAL_KEYWORDS,
        Engine::Diagram => DIAGRAM_KEYWORDS,
        Engine::Drawing => DRAWING_KEYWORDS,
        Engine::Iso => ISO_KEYWORDS,
        Engine::Unfold => UNFOLD_KEYWORDS,
        Engine::Graph => GRAPH_KEYWORDS,
        Engine::Codemap => CODEMAP_KEYWORDS,
        Engine::Simulation => SIMULATION_KEYWORDS,
    }
}

/// Topic router: scored keyword routing across all eight engine
/// families. The unique highest score wins; a tie or no signal is
/// ambiguous (`None`) and the scaffolder asks explicitly.
pub fn route(topic: &str) -> Option<Engine> {
    let t = topic.to_lowercase();
    let mut best: Option<(Engine, usize)> = None;
    let mut tied = false;
    for engine in Engine::ALL {
        let weight = match engine {
            Engine::Spatial | Engine::Diagram => 1,
            _ => 2,
        };
        let score = weight
            * route_keywords(engine)
                .iter()
                .filter(|k| t.contains(*k))
                .count();
        if score == 0 {
            continue;
        }
        match best {
            None => {
                best = Some((engine, score));
                tied = false;
            }
            Some((_, b)) if score > b => {
                best = Some((engine, score));
                tied = false;
            }
            Some((_, b)) if score == b => tied = true,
            _ => {}
        }
    }
    if tied { None } else { best.map(|(e, _)| e) }
}

/// Locked palette. Structural surfaces are monochrome; saturated accents are
/// reserved for focus and invisible forces. Enforced by the renderer taking
/// only these tokens for structure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba(pub f32, pub f32, pub f32, pub f32);

pub mod palette {
    use super::Rgba;
    pub const CLAY_LIGHT: Rgba = Rgba(0.85, 0.83, 0.79, 1.0);
    pub const CLAY_MID: Rgba = Rgba(0.62, 0.60, 0.56, 1.0);
    pub const CLAY_DARK: Rgba = Rgba(0.38, 0.37, 0.35, 1.0);
    pub const GRAPHITE: Rgba = Rgba(0.16, 0.17, 0.19, 1.0);
    pub const PAPER: Rgba = Rgba(0.965, 0.961, 0.941, 1.0); // #f6f5f0
    pub const OBSIDIAN: Rgba = Rgba(0.067, 0.075, 0.090, 1.0); // #111317
    pub const ORANGE: Rgba = Rgba(0.93, 0.45, 0.13, 1.0);
    pub const COBALT: Rgba = Rgba(0.10, 0.32, 0.85, 1.0);
    pub const EMBER: Rgba = Rgba(0.90, 0.25, 0.10, 1.0);
    pub const TEAL: Rgba = Rgba(0.05, 0.62, 0.60, 1.0);
    pub const GOLD: Rgba = Rgba(0.85, 0.65, 0.15, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lesson() -> Lesson {
        Lesson {
            slug: "jet".into(),
            lang: "en".into(),
            topic: "how a jet engine works".into(),
            about: "turbofan".into(),
            engine: Engine::Spatial,
            mode: Mode::Studio,
            controls: vec![Control {
                id: "bypass".into(),
                label: "Bypass ratio".into(),
                min: 1.0,
                max: 12.0,
                step: 0.5,
                default: 8.0,
                unit: None,
                stops: vec![],
            }],
            variants: vec![Variant {
                name: "Airliner".into(),
                values: [("bypass".into(), 8.0)].into(),
            }],
            steps: (0..7)
                .map(|i| Step {
                    title: format!("Step {i}"),
                    caption: "c".into(),
                    narration: "n".into(),
                    focus: vec![],
                    accents: vec![],
                    sim: BTreeMap::new(),
                    claims: vec!["c1".into()],
                    level_captions: Default::default(),
                })
                .collect(),
            telemetry: vec![],
            challenge: None,
            evidence: Evidence {
                claims: vec![Claim {
                    id: "c1".into(),
                    text: "x".into(),
                    source_title: "s".into(),
                    source_url: None,
                    excerpt_sha256: Some("ab".into()),
                    assumption: None,
                }],
                refresh_by: Some("2027-01-01".into()),
                domain: None,
            },
            pedagogy: Default::default(),
            graph: None,
        }
    }

    #[test]
    fn valid_lesson_passes_and_resolves() {
        let l = lesson();
        assert!(l.validate().is_ok());
        assert!(l.evidence.is_release_ready());
        assert_eq!(l.resolve(Some("Airliner"), 0)["bypass"], 8.0);
    }

    #[test]
    fn step_cannot_override_variant_key() {
        let mut l = lesson();
        l.steps[0].sim.insert("bypass".into(), 1.0);
        assert!(l.validate().is_err());
    }

    #[test]
    fn router_splits_engines() {
        assert_eq!(route("how a jet engine works"), Some(Engine::Spatial));
        assert_eq!(route("how an LRU cache evicts"), Some(Engine::Diagram));
        assert_eq!(route("something entirely else"), None);
        assert_eq!(route("موتور جت چطور کار می‌کند"), Some(Engine::Spatial));
    }

    #[test]
    fn audit_clamp_is_total() {
        // f64::clamp panics on inverted/NaN bounds; ours must not.
        let mut c = lesson().controls[0].clone();
        c.min = 12.0;
        c.max = 1.0;
        assert!(c.clamp(f64::NAN).is_finite());
        c.min = f64::NAN;
        c.max = f64::INFINITY;
        c.default = f64::NAN;
        assert!(c.clamp(f64::INFINITY).is_finite());
        assert!(c.clamp(f64::NAN).is_finite());
    }

    #[test]
    fn audit_validate_rejects_hostile_lessons() {
        let mut l = lesson();
        l.slug = "../../../tmp/pwn".into();
        assert!(l.validate().is_err());
        let mut l = lesson();
        l.lang = "xx-YY".into();
        assert!(l.validate().is_err());
        let mut l = lesson();
        l.steps[0].sim.insert("ghost".into(), 1.0);
        assert!(l.validate().is_err());
        let mut l = lesson();
        l.controls[0].default = f64::NAN;
        assert!(l.validate().is_err());
        let mut l = lesson();
        l.challenge = Some(Challenge {
            prompt: "x".into(),
            output_key: "o".into(),
            target_min: 9.0,
            target_max: 1.0,
        });
        assert!(l.validate().is_err());
    }

    #[test]
    fn audit_route_topic_families() {
        assert_eq!(route("supply demand curve"), Some(Engine::Diagram));
        assert_eq!(route("human heart valves"), Some(Engine::Spatial));
        assert_eq!(route("verb conjugation patterns"), Some(Engine::Diagram));
        assert_eq!(route("pendulum motion"), Some(Engine::Spatial));
        assert_eq!(route("roman empire timeline"), Some(Engine::Diagram));
    }

    #[test]
    fn router_reaches_all_eight_engines() {
        assert_eq!(Engine::ALL.len(), 8);
        for (topic, want) in [
            ("how a jet engine works", Engine::Spatial),
            ("how an LRU cache evicts", Engine::Diagram),
            ("perspective drawing and sketching basics", Engine::Drawing),
            ("خوشنویسی و نقاشی", Engine::Drawing),
            ("isometric projection of a cube", Engine::Iso),
            ("unfolding a cube net and origami folds", Engine::Unfold),
            ("graph theory: nodes and edges", Engine::Graph),
            ("dependency graph of a build", Engine::Graph),
            // Bare "graph" stays diagram (algorithm lesson, not a graph scene).
            ("graph traversal", Engine::Diagram),
            ("codebase module graph tour", Engine::Codemap),
            ("monte carlo simulation of queues", Engine::Simulation),
            ("شبیه‌سازی صف", Engine::Simulation),
        ] {
            assert_eq!(route(topic), Some(want), "{topic}");
        }
        // Names round-trip and every engine has routing keywords.
        for e in Engine::ALL {
            assert_eq!(Engine::from_name(e.name()), Some(e));
            assert!(!route_keywords(e).is_empty(), "{}", e.name());
            assert!(!e.render_path().is_empty());
        }
        assert_eq!(Engine::from_name("code-map"), Some(Engine::Codemap));
        assert_eq!(Engine::from_name("hologram"), None);
    }

    #[test]
    fn engine_validation_rules() {
        // Graph/codemap need a graph scene; simulation needs a control;
        // spatial must not carry a graph scene it never renders.
        let mut l = lesson();
        l.engine = Engine::Graph;
        assert!(l.validate().is_err());
        l.graph = Some(GraphScene {
            nodes: vec![GraphNode {
                id: "a".into(),
                label: "a".into(),
                x: 0.5,
                y: 0.5,
                changed: false,
                hub: true,
                weight: 1.0,
            }],
            edges: vec![],
        });
        assert!(l.validate().is_ok());
        l.engine = Engine::Codemap;
        assert!(l.validate().is_ok());
        l.engine = Engine::Spatial;
        assert!(l.validate().is_err(), "spatial + graph scene");
        let mut l = lesson();
        l.engine = Engine::Simulation;
        assert!(l.validate().is_ok());
        l.controls.clear();
        l.variants.clear();
        assert!(l.validate().is_err(), "simulation without controls");
        for e in [Engine::Drawing, Engine::Iso, Engine::Unfold] {
            let mut l = lesson();
            l.engine = e;
            assert!(l.validate().is_ok(), "{}", e.name());
        }
        // Callout budgets follow the engine.
        let mut l = lesson();
        l.engine = Engine::Drawing;
        l.steps[0].accents = vec!["a".into(), "b".into()];
        assert!(l.validate().is_err());
        l.engine = Engine::Iso;
        assert!(l.validate().is_ok());
    }

    #[test]
    fn control_clamps_and_snaps() {
        let c = &lesson().controls[0];
        assert_eq!(c.clamp(99.0), 12.0);
        assert_eq!(c.clamp(8.26), 8.5);
    }
}
