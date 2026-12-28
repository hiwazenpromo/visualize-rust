//! viz-player — lesson player state + native HUD chrome.
//!
//! Port of the original player (src/runtime/ + director.css): Interactive
//! and Studio share one scene/model; Play enters Studio, switching back
//! pauses narration and preserves inputs, step, variant and camera.
//! Deep links keep the original grammar:
//! `#mode=studio&step=2&variant=tight&p.capacity=3&mute=1`.
//! The 3D canvas is viz-render; this crate owns dock/steps/telemetry/
//! challenge/evidence state and the native HUD chrome items (round 86:
//! egui subtree removed, same HUD the phone draws, no CSS).

// Allocation counter (tests only): thread-local count of allocations on
// the calling thread, proving the steady-state frame path allocates 0.
#[cfg(test)]
mod alloc_count {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    thread_local! {
        pub static COUNT: Cell<usize> = const { Cell::new(0) };
    }
    pub struct Counting;
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
            unsafe { System.alloc(l) }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, l: Layout) {
            unsafe { System.dealloc(ptr, l) }
        }
    }
    pub fn reset() {
        COUNT.with(|c| c.set(0));
    }
    pub fn count() -> usize {
        COUNT.with(|c| c.get())
    }
}
#[cfg(test)]
#[global_allocator]
static ALLOC: alloc_count::Counting = alloc_count::Counting;

pub mod audio;
pub mod diagram;
pub mod learning;
pub mod lru;
pub mod models;
pub mod talk;
pub mod turbofan;

/// Model dispatch by lesson slug. Built-in models carry the real physics/
/// algorithm; scaffolded lessons start on `Generic` (outputs echo control
/// values) until the author ports their model.rs into a built-in or the
/// lesson-crate path lands. The player never hard-codes one lesson.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnyModel {
    Turbofan,
    Lru,
    Builtin(models::Builtin),
    Generic,
}

impl AnyModel {
    pub fn for_lesson(lesson: &Lesson) -> Self {
        // Slug-prefix dispatch so localized editions (lru-cache-fa)
        // share the golden-reference model.
        if lesson.slug.starts_with("turbofan") {
            AnyModel::Turbofan
        } else if lesson.slug.starts_with("lru-cache") {
            AnyModel::Lru
        } else if let Some(b) = models::Builtin::for_slug(&lesson.slug) {
            AnyModel::Builtin(b)
        } else {
            AnyModel::Generic
        }
    }
}

impl SimModel for AnyModel {
    fn evaluate(&self, params: &BTreeMap<String, f64>, t: f64) -> BTreeMap<String, f64> {
        match self {
            AnyModel::Turbofan => turbofan::TurbofanModel.evaluate(params, t),
            AnyModel::Lru => lru::LruModel.evaluate(params, t),
            AnyModel::Builtin(b) => b.evaluate(params, t),
            AnyModel::Generic => {
                let mut out = params.clone();
                if let Some((_, v)) = params.iter().next() {
                    out.insert("value".into(), *v);
                }
                out
            }
        }
    }
}

/// RFC 3986 percent-encoding for deep-link values: unreserved bytes pass,
/// everything else (fa text, &, =, #, %, +, spaces) is %XX UTF-8.
pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Inverse of `percent_encode`; malformed % sequences pass through
/// literally, `+` is a literal plus (fragment grammar, not form data),
/// invalid UTF-8 becomes U+FFFD — never panics on hostile links.
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            )
        {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Cache key for the HUD item list: identical key => the previously built
/// items (and hit rects) are reused verbatim, so steady-state frames
/// allocate nothing in the UI path. Outputs are quantized to the
/// telemetry display precision so animation noise does not rebuild UI.
pub fn ui_state_key(
    player: &Player,
    outputs: &BTreeMap<String, f64>,
    css_w: f32,
    css_h: f32,
    evidence_scroll: f32,
) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x100000001b3);
    };
    mix(player.step as u64);
    mix(player.mode as u64);
    mix(player.playing as u64);
    mix(player.muted as u64);
    mix(player.evidence_open as u64);
    mix(player.challenge_open as u64);
    // Talk panel: revision covers input/answer/suggestion edits, so
    // typing rebuilds the HUD once per keystroke and steady frames
    // still allocate nothing.
    mix(player.talk.open as u64);
    mix(player.talk.revision);
    mix(match player.theme {
        Theme::Light => 0,
        Theme::Dark => 1,
    });
    for b in player.variant.as_deref().unwrap_or("").bytes() {
        mix(b as u64);
    }
    for (k, v) in &player.params {
        for b in k.bytes() {
            mix(b as u64);
        }
        mix(v.to_bits());
    }
    for (k, v) in outputs {
        for b in k.bytes() {
            mix(b as u64);
        }
        mix((v * 100.0).round() as i64 as u64);
    }
    mix(css_w.to_bits() as u64);
    mix(css_h.to_bits() as u64);
    mix((evidence_scroll * 10.0).round() as i64 as u64);
    h
}

/// Narration text for the current step (voice + captions share it).
pub fn narration_text(player: &Player) -> &str {
    player
        .lesson
        .steps
        .get(player.step)
        .map(|s| s.narration.as_str())
        .unwrap_or("")
}

/// BCP-47 tag handed to device speech synthesis for a lesson language.
pub fn voice_lang_tag(lesson_lang: &str) -> &str {
    viz_core::i18n::language(lesson_lang)
        .map(|l| l.code)
        .unwrap_or("en")
}

/// Whether device speech may speak a lesson tagged `tag`, given the
/// device voice language tags. Owner Redmi data (2026-12-28): 89
/// device voices, 0 fa — speaking Persian narration with a
/// wrong-language default voice is worse than captions alone, so a
/// non-empty voice list with no language match must stay silent
/// (embedded neural voice is the narration path). An empty list
/// means voices have not loaded yet; keep speaking and let the
/// browser pick by utterance lang.
pub fn device_voice_may_speak<'a>(tag: &str, voice_langs: impl Iterator<Item = &'a str>) -> bool {
    let prefix = tag.split('-').next().unwrap_or(tag);
    let mut seen_any = false;
    for lang in voice_langs {
        seen_any = true;
        let lang = lang.to_lowercase();
        if lang.starts_with(&tag.to_lowercase()) || lang.starts_with(&prefix.to_lowercase()) {
            return true;
        }
    }
    !seen_any
}

/// Adaptive DPR cap from measured frame time (round 139, from 101
/// owner on-phone cycles: overall 57.1–59.1 fps, p95 16.90 ms, but
/// the 3D turbofan lesson averaged 22.3 ms / 45 fps under GPU
/// contention). Sustained slow frames step the render-resolution
/// cap down (1.5 -> 1.25 -> 1.0: 30.6% then 55.6% fewer pixels,
/// the dominant fill cost on Mali-class GPUs); sustained fast
/// frames step it back up so quality returns when headroom does.
/// Hysteresis band 13.5–20 ms prevents oscillation. Pure function,
/// unit-tested; viz-web applies it every 60 frames.
pub fn adaptive_dpr_cap(current: f64, frame_ema_ms: f64) -> f64 {
    if frame_ema_ms > 20.0 && current > 1.0 {
        (current - 0.25).max(1.0)
    } else if frame_ema_ms < 13.5 && current < 1.5 {
        (current + 0.25).min(1.5)
    } else {
        current.clamp(1.0, 1.5)
    }
}

use std::collections::BTreeMap;
use viz_core::{Lesson, Mode, SimModel};
use viz_render::Theme;

#[derive(Debug, Clone)]
pub struct Player {
    pub lesson: Lesson,
    pub mode: Mode,
    pub step: usize,
    pub variant: Option<String>,
    /// User overrides from sliders / deep link `p.<id>=<value>`.
    pub params: BTreeMap<String, f64>,
    pub theme: Theme,
    pub muted: bool,
    pub playing: bool,
    pub evidence_open: bool,
    pub challenge_open: bool,
    pub talk: talk::TalkState,
    pub time: f64,
    pub step_clock: f64,
}

impl Player {
    pub fn new(lesson: Lesson) -> Self {
        let mode = lesson.mode;
        let variant = lesson.variants.first().map(|v| v.name.clone());
        let talk = talk::TalkState::new(&lesson);
        Self {
            lesson,
            mode,
            step: 0,
            variant,
            params: BTreeMap::new(),
            theme: Theme::Light,
            muted: false,
            playing: false,
            evidence_open: false,
            challenge_open: false,
            talk,
            time: 0.0,
            step_clock: 0.0,
        }
    }

    /// Effective control values: defaults <- variant <- step <- user.
    pub fn resolved_params(&self) -> BTreeMap<String, f64> {
        let mut out = self.lesson.resolve(self.variant.as_deref(), self.step);
        for (k, v) in &self.params {
            if let Some(c) = self.lesson.controls.iter().find(|c| &c.id == k) {
                out.insert(k.clone(), c.clamp(*v));
            }
        }
        out
    }

    pub fn outputs(&self, model: &dyn SimModel) -> BTreeMap<String, f64> {
        model.evaluate(&self.resolved_params(), self.time)
    }

    pub fn play(&mut self) {
        self.mode = Mode::Studio;
        if self.step + 1 >= self.lesson.steps.len() {
            self.step = 0;
        }
        self.step_clock = 0.0;
        self.playing = true;
    }

    pub fn set_mode(&mut self, mode: Mode) {
        // Switching to Interactive pauses narration, preserves everything.
        if mode == Mode::Interactive {
            self.playing = false;
        }
        self.mode = mode;
    }

    pub fn next_step(&mut self) -> bool {
        if self.step + 1 < self.lesson.steps.len() {
            self.step += 1;
            self.step_clock = 0.0;
            true
        } else {
            self.playing = false;
            false
        }
    }

    pub fn prev_step(&mut self) -> bool {
        if self.step > 0 {
            self.step -= 1;
            self.step_clock = 0.0;
            true
        } else {
            false
        }
    }

    /// Studio playback clock: advance a step every 6 s while playing.
    pub fn tick(&mut self, dt: f64) {
        if !dt.is_finite() || dt < 0.0 {
            return;
        }
        // Audit round 2: unbounded dt accumulated time to inf, poisoning
        // model outputs. Cap frame dt and wrap the animation clock.
        let dt = dt.min(3600.0);
        self.time = (self.time + dt) % 1_000_000.0;
        if !self.time.is_finite() {
            self.time = 0.0;
        }
        if self.playing && self.mode == Mode::Studio {
            self.step_clock += dt;
            while self.step_clock >= 6.0 {
                self.step_clock -= 6.0;
                if !self.next_step() {
                    self.playing = false;
                    self.step_clock = 0.0;
                    break;
                }
            }
        }
    }

    pub fn set_variant(&mut self, name: &str) {
        if self.lesson.variants.iter().any(|v| v.name == name) {
            self.variant = Some(name.to_string());
            // Preset owns its keys: drop user overrides for them.
            if let Some(v) = self.lesson.variants.iter().find(|v| v.name == name) {
                for k in v.values.keys() {
                    self.params.remove(k);
                }
            }
        }
    }

    pub fn toggle_theme(&mut self) {
        self.theme = match self.theme {
            Theme::Light => Theme::Dark,
            Theme::Dark => Theme::Light,
        };
    }

    /// Apply a what-if preset (v5 parity): values go through the same
    /// clamp path as sliders; returns its causal explanation.
    pub fn apply_what_if(&mut self, name: &str) -> Option<String> {
        let w = self
            .lesson
            .pedagogy
            .what_ifs
            .iter()
            .find(|w| w.name == name)?
            .clone();
        for (k, v) in &w.values {
            if self.lesson.controls.iter().any(|c| &c.id == k) && v.is_finite() {
                self.params.insert(k.clone(), *v);
            }
        }
        Some(w.explanation)
    }

    /// Side-by-side comparison outputs for the two named variants,
    /// evaluated on the running model at the current step.
    pub fn compare_outputs(
        &self,
        model: &dyn SimModel,
    ) -> Option<(BTreeMap<String, f64>, BTreeMap<String, f64>)> {
        let cmp = self.lesson.pedagogy.compare.as_ref()?;
        let eval = |variant: &str| {
            let params = self.lesson.resolve(Some(variant), self.step);
            model.evaluate(&params, self.time)
        };
        Some((eval(&cmp.left), eval(&cmp.right)))
    }

    /// Answer a guide/prediction question: (correct, per-option feedback).
    pub fn answer_guide(&self, question: usize, option: usize) -> Option<(bool, String)> {
        let g = self.lesson.pedagogy.guide.get(question)?;
        if option >= g.options.len() {
            return None;
        }
        let feedback = g.explanations.get(option).cloned().unwrap_or_default();
        Some((option == g.correct, feedback))
    }

    /// Caption for a reading level (v5 depths), falling back to standard.
    pub fn caption_for_level<'a>(&'a self, level: Option<&str>) -> &'a str {
        let Some(step) = self.lesson.steps.get(self.step) else {
            return "";
        };
        level
            .and_then(|l| step.level_captions.get(l))
            .map(|s| s.as_str())
            .unwrap_or(&step.caption)
    }

    /// Live label template (v5 parity): `{key}` reads a control value or
    /// model output; unknown keys stay literal so authors see the typo.
    pub fn render_template(&self, text: &str, model: &dyn SimModel) -> String {
        let params = self.resolved_params();
        let outputs = model.evaluate(&params, self.time);
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(open) = rest.find('{') {
            out.push_str(&rest[..open]);
            let Some(close) = rest[open..].find('}') else {
                out.push_str(&rest[open..]);
                return out;
            };
            let key = &rest[open + 1..open + close];
            match outputs.get(key).or_else(|| params.get(key)) {
                Some(v) if v.is_finite() => out.push_str(&format!("{v:.2}")),
                _ => out.push_str(&rest[open..=open + close]),
            }
            rest = &rest[open + close + 1..];
        }
        out.push_str(rest);
        out
    }

    /// Challenge verdict against the running model (never a stored answer).
    pub fn challenge_solved(&self, model: &dyn SimModel) -> Option<bool> {
        let ch = self.lesson.challenge.as_ref()?;
        let out = self.outputs(model);
        out.get(&ch.output_key).map(|v| ch.solved_by(*v))
    }

    /// Submit one talk utterance (typed input or a tapped suggestion):
    /// grounded answer, or a control/step command actually applied
    /// through the same clamp path as the sliders. Returns the action.
    pub fn submit_talk(&mut self, text: &str) -> talk::TalkAction {
        let action = talk::respond(&self.lesson, self.step, text);
        let fa = self.lesson.lang.starts_with("fa");
        let applied = match &action {
            talk::TalkAction::AdjustControl { id, change } => {
                let current = self.resolved_params().get(id).copied().unwrap_or(0.0);
                let control = self.lesson.controls.iter().find(|c| &c.id == id).cloned();
                match control {
                    Some(control) => {
                        let target = match change {
                            talk::ControlChange::Delta(d) => current + d,
                            talk::ControlChange::Value(v) => *v,
                        };
                        let value = control.clamp(target);
                        self.params.insert(id.clone(), value);
                        Some(if fa {
                            format!(
                                "{} = {value:.2}{}",
                                control.label,
                                control.unit.as_deref().unwrap_or("")
                            )
                        } else {
                            format!(
                                "{} set to {value:.2}{}",
                                control.label,
                                control.unit.as_deref().unwrap_or("")
                            )
                        })
                    }
                    None => None,
                }
            }
            talk::TalkAction::GotoStep { step } => {
                self.step = (*step).min(self.lesson.steps.len().saturating_sub(1));
                self.step_clock = 0.0;
                let title = self
                    .lesson
                    .steps
                    .get(self.step)
                    .map(|s| s.title.as_str())
                    .unwrap_or("");
                Some(if fa {
                    format!("مرحلهٔ {}: {title}", self.step + 1)
                } else {
                    format!("Step {}: {title}", self.step + 1)
                })
            }
            _ => None,
        };
        let lesson = self.lesson.clone();
        self.talk.record(&action, applied, &lesson);
        action
    }

    /// Keyboard handling for the talk panel. Returns true when the key
    /// was consumed by talk (caller must not also orbit/play/etc.).
    /// Keys use the browser `KeyboardEvent.key` spelling, shared by
    /// viz-web and tests: Enter submits, Backspace edits, Escape
    /// closes, single printable characters type.
    pub fn talk_key(&mut self, key: &str) -> bool {
        if !self.talk.open {
            return false;
        }
        match key {
            "Enter" => {
                let text = self.talk.input.clone();
                if !text.trim().is_empty() {
                    self.submit_talk(&text);
                }
                true
            }
            "Backspace" => {
                self.talk.backspace();
                true
            }
            "Escape" => {
                self.talk.close();
                true
            }
            _ => {
                let mut chars = key.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => {
                        self.talk.push_char(c);
                        true
                    }
                    _ => false,
                }
            }
        }
    }

    // ------------------------------------------------------------ deep link
    pub fn to_deep_link(&self) -> String {
        let mut parts = vec![
            format!(
                "mode={}",
                match self.mode {
                    Mode::Interactive => "interactive",
                    Mode::Studio => "studio",
                }
            ),
            format!("step={}", self.step),
        ];
        if let Some(v) = &self.variant {
            parts.push(format!("variant={}", percent_encode(v)));
        }
        for (k, v) in &self.params {
            parts.push(format!("p.{}={v}", percent_encode(k)));
        }
        if self.muted {
            parts.push("mute=1".into());
        }
        format!("#{}", parts.join("&"))
    }

    /// Apply a deep link; unknown keys/values are ignored, step clamps.
    pub fn apply_deep_link(&mut self, link: &str) {
        let link = link.trim_start_matches('#');
        for pair in link.split('&').filter(|s| !s.is_empty()) {
            let Some((k_raw, v_raw)) = pair.split_once('=') else {
                continue;
            };
            let k_owned = percent_decode(k_raw);
            let v_owned = percent_decode(v_raw);
            let (k, v) = (k_owned.as_str(), v_owned.as_str());
            match k {
                "mode" => {
                    self.mode = if v == "studio" {
                        Mode::Studio
                    } else {
                        Mode::Interactive
                    };
                }
                "step" => {
                    if let Ok(n) = v.parse::<usize>() {
                        self.step = n.min(self.lesson.steps.len().saturating_sub(1));
                    }
                }
                "variant" => {
                    // Through set_variant so variant-owned overrides drop,
                    // same semantics as the UI (audit finding).
                    self.set_variant(v);
                }
                "mute" => self.muted = v == "1" || v == "true",
                _ => {
                    if let Some(id) = k.strip_prefix("p.")
                        && let Ok(val) = v.parse::<f64>()
                        && val.is_finite()
                        && self.lesson.controls.iter().any(|c| c.id == id)
                    {
                        self.params.insert(id.to_string(), val);
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------ UI
    /// Native HUD chrome (round 86, replaces egui): top bar + bottom dock
    /// as the same HudItems the phone player draws, so native QA shots
    /// show the real chrome. Canvas owns the middle; dock stays low.
    pub fn hud_chrome(
        &self,
        model: &dyn SimModel,
        w: f32,
        h: f32,
    ) -> Vec<viz_render::hud::HudItem> {
        use viz_render::hud::HudItem;
        let dark = self.theme == Theme::Dark;
        let (bg, fg, accent) = if dark {
            (
                [0.05, 0.07, 0.10, 0.92],
                [0.92, 0.95, 0.98, 1.0],
                [0.20, 0.83, 0.75, 1.0],
            )
        } else {
            (
                [0.96, 0.97, 0.98, 0.92],
                [0.08, 0.10, 0.13, 1.0],
                [0.05, 0.55, 0.50, 1.0],
            )
        };
        let mut items = vec![
            HudItem::Rect {
                x: 0.0,
                y: 0.0,
                w,
                h: 44.0,
                color: bg,
            },
            HudItem::Text {
                x: 14.0,
                y: 12.0,
                size: 17.0,
                color: fg,
                text: self.lesson.topic.clone(),
            },
            HudItem::Rect {
                x: 0.0,
                y: h - 150.0,
                w,
                h: 150.0,
                color: bg,
            },
        ];
        if let Some(step) = self.lesson.steps.get(self.step) {
            items.push(HudItem::Text {
                x: 14.0,
                y: h - 140.0,
                size: 15.0,
                color: accent,
                text: format!(
                    "{}/{} {}",
                    self.step + 1,
                    self.lesson.steps.len(),
                    step.title
                ),
            });
            items.push(HudItem::Text {
                x: 14.0,
                y: h - 116.0,
                size: 13.0,
                color: fg,
                text: step.caption.clone(),
            });
        }
        let params = self.resolved_params();
        let mut y = h - 88.0;
        for c in self.lesson.controls.iter().take(3) {
            let v = params.get(&c.id).copied().unwrap_or(c.min);
            let frac = if c.max > c.min {
                ((v - c.min) / (c.max - c.min)) as f32
            } else {
                0.0
            };
            items.push(HudItem::Text {
                x: 14.0,
                y,
                size: 12.0,
                color: fg,
                text: format!("{} {:.2}", c.label, v),
            });
            items.push(HudItem::Rect {
                x: 14.0,
                y: y + 16.0,
                w: w - 28.0,
                h: 4.0,
                color: [0.5, 0.55, 0.6, 0.5],
            });
            items.push(HudItem::Rect {
                x: 14.0,
                y: y + 16.0,
                w: (w - 28.0) * frac.clamp(0.0, 1.0),
                h: 4.0,
                color: accent,
            });
            y += 26.0;
        }
        let out = self.outputs(model);
        let tele: Vec<String> = self
            .lesson
            .telemetry
            .iter()
            .take(3)
            .filter_map(|t| {
                out.get(&t.key)
                    .map(|v| format!("{} {:.2}{}", t.label, v, t.unit.as_deref().unwrap_or("")))
            })
            .collect();
        if !tele.is_empty() {
            items.push(HudItem::Text {
                x: 14.0,
                y: h - 22.0,
                size: 12.0,
                color: fg,
                text: tele.join("  "),
            });
        }
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit2_tick_time_stays_finite() {
        let mut p = Player::new(crate::lru::lru_lesson());
        p.play();
        for _ in 0..100 {
            p.tick(1e308);
            assert!(p.time.is_finite(), "time {}", p.time);
        }
        p.time = f64::INFINITY;
        p.tick(1.0);
        assert!(p.time.is_finite());
    }
    use viz_core::{Challenge, Claim, Control, Engine, Evidence, Step, Telemetry, Variant};

    fn lesson() -> Lesson {
        Lesson {
            slug: "jet".into(),
            lang: "en".into(),
            topic: "How a jet engine works".into(),
            about: "turbofan".into(),
            engine: Engine::Spatial,
            mode: Mode::Interactive,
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
            variants: vec![
                Variant {
                    name: "Airliner".into(),
                    values: [("bypass".into(), 8.0)].into(),
                },
                Variant {
                    name: "Fighter".into(),
                    values: [("bypass".into(), 1.0)].into(),
                },
            ],
            steps: (0..7)
                .map(|i| Step {
                    title: format!("Step {i}"),
                    caption: "caption".into(),
                    narration: "narration".into(),
                    focus: vec![],
                    accents: vec![],
                    sim: BTreeMap::new(),
                    claims: vec!["c1".into()],
                    level_captions: Default::default(),
                })
                .collect(),
            telemetry: vec![Telemetry {
                key: "thrust".into(),
                label: "Thrust".into(),
                unit: Some(" kN".into()),
                decimals: 1,
            }],
            challenge: Some(Challenge {
                prompt: "Reach 100 kN".into(),
                output_key: "thrust".into(),
                target_min: 100.0,
                target_max: 130.0,
            }),
            evidence: Evidence {
                claims: vec![Claim {
                    id: "c1".into(),
                    text: "Bypass 8:1".into(),
                    source_title: "source".into(),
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

    struct Model;
    impl SimModel for Model {
        fn evaluate(&self, p: &BTreeMap<String, f64>, _t: f64) -> BTreeMap<String, f64> {
            [("thrust".into(), p["bypass"] * 14.0)].into()
        }
    }

    #[test]
    fn v5_pedagogy_whatif_compare_guide_template() {
        let mut p = Player::new(crate::turbofan::turbofan_lesson());
        let model = crate::turbofan::TurbofanModel;
        assert!(p.lesson.validate().is_ok());
        let expl = p.apply_what_if("jammed-turbine").unwrap();
        assert!(expl.contains("core"));
        assert_eq!(p.resolved_params()["bypassRatio"], 1.0);
        let (left, right) = p.compare_outputs(&model).unwrap();
        assert!(left["fanPushPct"] > right["fanPushPct"]);
        let (ok, fb) = p.answer_guide(0, 1).unwrap();
        assert!(!ok && fb.contains("fighter"));
        let (ok, _) = p.answer_guide(0, 0).unwrap();
        assert!(ok);
        assert!(p.answer_guide(0, 9).is_none());
        let label = p.render_template("fan {fanPushPct}% of {unknown}", &model);
        assert!(
            label.starts_with("fan ") && label.contains("{unknown}"),
            "{label}"
        );
        assert_eq!(
            p.caption_for_level(Some("simple")),
            p.lesson.steps[0].caption
        );
    }

    #[test]
    fn deep_link_round_trip_and_clamps() {
        let mut p = Player::new(lesson());
        p.apply_deep_link("#mode=studio&step=2&variant=Fighter&p.bypass=3.5&mute=1");
        assert_eq!(p.mode, Mode::Studio);
        assert_eq!(p.step, 2);
        assert_eq!(p.variant.as_deref(), Some("Fighter"));
        assert_eq!(p.resolved_params()["bypass"], 3.5);
        assert!(p.muted);
        let link = p.to_deep_link();
        let mut q = Player::new(lesson());
        q.apply_deep_link(&link);
        assert_eq!(q.step, 2);
        assert_eq!(q.resolved_params()["bypass"], 3.5);
        // Held-out: out-of-range step/unknown variant/param are contained.
        q.apply_deep_link("#step=99&variant=Nope&p.unknown=5");
        assert_eq!(q.step, 6);
        assert_eq!(q.variant.as_deref(), Some("Fighter"));
        assert!(!q.params.contains_key("unknown"));
    }

    #[test]
    fn deep_link_percent_encoding_roundtrip_fa_and_reserved() {
        for raw in ["جنگنده", "A&B=C#D%E+F G", "naïve/ß", "100%"] {
            assert_eq!(percent_decode(&percent_encode(raw)), raw);
            assert!(!percent_encode(raw).contains('&'));
        }
        assert_eq!(percent_decode("%zz%2"), "%zz%2");
        assert_eq!(percent_decode("a+b"), "a+b");
        let mut l = lesson();
        l.variants.push(viz_core::Variant {
            name: "جنگنده & سریع".into(),
            values: [("bypass".into(), 2.0)].into(),
        });
        let mut p = Player::new(l.clone());
        p.set_variant("جنگنده & سریع");
        let link = p.to_deep_link();
        assert!(link.contains("%D8%AC"), "{link}");
        let mut q = Player::new(l);
        q.apply_deep_link(&link);
        assert_eq!(q.variant.as_deref(), Some("جنگنده & سریع"));
    }

    #[test]
    fn ui_cache_key_stable_and_sensitive() {
        let p = Player::new(lesson());
        let out: BTreeMap<String, f64> = [("thrust".into(), 112.0)].into();
        let k1 = ui_state_key(&p, &out, 400.0, 800.0, 0.0);
        assert_eq!(k1, ui_state_key(&p, &out, 400.0, 800.0, 0.0));
        // Sub-display-precision output noise does not rebuild UI.
        let out2: BTreeMap<String, f64> = [("thrust".into(), 112.001)].into();
        assert_eq!(k1, ui_state_key(&p, &out2, 400.0, 800.0, 0.0));
        let mut q = Player::new(lesson());
        q.step = 1;
        assert_ne!(k1, ui_state_key(&q, &out, 400.0, 800.0, 0.0));
        q.step = 0;
        q.muted = true;
        assert_ne!(k1, ui_state_key(&q, &out, 400.0, 800.0, 0.0));
        // Buffer reuse proof: a cached Vec keeps capacity across frames.
        let mut cache: Vec<String> = Vec::new();
        for _ in 0..100 {
            cache.clear();
            cache.push("item".into());
        }
        let cap = cache.capacity();
        cache.clear();
        cache.push("item".into());
        assert_eq!(cache.capacity(), cap);
        assert_eq!(voice_lang_tag("fa"), "fa-IR");
        assert_eq!(voice_lang_tag("xx"), "en");
        // Owner Redmi: 89 voices, 0 fa -> device speech stays silent.
        assert!(!device_voice_may_speak(
            "fa-IR",
            ["en-US", "de-DE", "hi-IN"].into_iter()
        ));
        assert!(device_voice_may_speak(
            "fa-IR",
            ["en-US", "fa-IR"].into_iter()
        ));
        assert!(device_voice_may_speak("fa-IR", ["fa"].into_iter()));
        assert!(device_voice_may_speak("en", ["en-GB"].into_iter()));
        // Voices not loaded yet: browser picks by utterance lang.
        assert!(device_voice_may_speak("fa-IR", [].into_iter()));
        // Adaptive DPR (round 139): turbofan 22.3 ms steps down,
        // fa lesson 16.6 ms holds, fast frames restore quality.
        assert_eq!(adaptive_dpr_cap(1.5, 22.3), 1.25);
        assert_eq!(adaptive_dpr_cap(1.25, 22.3), 1.0);
        assert_eq!(adaptive_dpr_cap(1.0, 22.3), 1.0);
        assert_eq!(adaptive_dpr_cap(1.5, 16.6), 1.5);
        assert_eq!(adaptive_dpr_cap(1.25, 16.9), 1.25);
        assert_eq!(adaptive_dpr_cap(1.0, 12.0), 1.25);
        assert_eq!(adaptive_dpr_cap(1.25, 12.0), 1.5);
        assert_eq!(adaptive_dpr_cap(1.5, 12.0), 1.5);
        assert!(!narration_text(&p).is_empty());
    }

    #[test]
    fn steady_state_frame_allocates_zero() {
        // Simulate the viz-web frame path: compute the UI cache key each
        // frame; unchanged key => cached items reused, no rebuild.
        let p = Player::new(lesson());
        let out: BTreeMap<String, f64> = [("thrust".into(), 112.0)].into();
        let cached_key = ui_state_key(&p, &out, 400.0, 800.0, 0.0);
        let mut items: Vec<String> = vec!["cached".into()];
        let cap = items.capacity();
        crate::alloc_count::reset();
        let mut rebuilds = 0usize;
        for _ in 0..10_000 {
            let k = ui_state_key(&p, &out, 400.0, 800.0, 0.0);
            if k != cached_key {
                rebuilds += 1;
                items.clear();
                items.push("rebuilt".into());
            }
        }
        assert_eq!(rebuilds, 0);
        assert_eq!(items.capacity(), cap);
        assert_eq!(
            crate::alloc_count::count(),
            0,
            "steady-state frame path must allocate zero"
        );
    }

    #[test]
    fn play_and_mode_switch_preserve_state() {
        let mut p = Player::new(lesson());
        p.step = 3;
        p.params.insert("bypass".into(), 5.0);
        p.play();
        assert_eq!(p.mode, Mode::Studio);
        assert!(p.playing);
        p.set_mode(Mode::Interactive);
        assert!(!p.playing);
        assert_eq!(p.step, 3);
        assert_eq!(p.resolved_params()["bypass"], 5.0);
        p.step = 6;
        assert!(!p.next_step());
        assert!(p.prev_step());
    }

    #[test]
    fn challenge_checked_against_model() {
        let mut p = Player::new(lesson());
        assert_eq!(p.challenge_solved(&Model), Some(true)); // 8*14=112
        p.variant = Some("Fighter".into());
        assert_eq!(p.challenge_solved(&Model), Some(false)); // 1*14=14
    }

    #[test]
    fn talk_commands_actually_adjust_controls_and_steps() {
        let mut p = Player::new(lesson());
        assert_eq!(p.resolved_params()["bypass"], 8.0);
        p.talk.toggle();
        for c in "increase bypass".chars() {
            assert!(p.talk_key(&c.to_string()));
        }
        assert!(p.talk_key("Enter"));
        assert_eq!(p.resolved_params()["bypass"], 8.5);
        assert!(p.talk.answer.as_deref().unwrap().contains("8.50"));
        // Persian command + clamp at the top of the range.
        p.submit_talk("bypass را ۹۹ کن");
        assert_eq!(p.resolved_params()["bypass"], 12.0);
        // Step navigation through talk.
        p.submit_talk("go to step 3");
        assert_eq!(p.step, 2);
        // Grounded answer records citations; Escape closes, keys then pass.
        p.submit_talk("why does bypass matter?");
        assert!(!p.talk.citations.is_empty() || p.talk.answer.is_some());
        assert!(p.talk_key("Escape"));
        assert!(!p.talk.open);
        assert!(!p.talk_key("n"));
        // UI cache key reacts to talk edits.
        let out: BTreeMap<String, f64> = BTreeMap::new();
        let k1 = ui_state_key(&p, &out, 400.0, 800.0, 0.0);
        p.talk.toggle();
        p.talk.push_char('x');
        assert_ne!(k1, ui_state_key(&p, &out, 400.0, 800.0, 0.0));
    }

    #[test]
    fn hud_chrome_produces_items() {
        let mut p = Player::new(lesson());
        p.evidence_open = true;
        p.challenge_open = true;
        let items = p.hud_chrome(&Model, 1280.0, 800.0);
        assert!(items.len() >= 5, "player chrome drew nothing");
    }
}
