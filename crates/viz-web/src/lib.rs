//! viz-web — browser entry point for the single-file lesson.
//!
//! Lesson chrome is the lightweight HUD renderer (viz-render::hud), not
//! egui: egui 0.38's text stack added ~2.4 MB to the WASM and broke the
//! phone file budget. Player state/model are shared with the native HUD player.
//!
//! Phone hardening (owner's Redmi, 2026-12-27): WebGPU detection with
//! WebGL2 fallback, backend-correct limits, queried MSAA, DPR cap 1.5 /
//! max dimension 1440, FrameCache (no per-frame GPU churn), on-page
//! #viz-status diagnostics, orbit drag/pinch on open canvas only.

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::rc::Rc;
    use viz_core::i18n;
    use viz_core::{Engine, Mode};
    use viz_player::{AnyModel, Player};
    use viz_render::hud::HudItem;
    use viz_render::{Camera, Renderer, Scene, Theme, apply_turbofan_params, demo_turbofan};

    /// World anchors for callout labels (turbofan-scale scene, x = axis).
    fn anchor_for(label: &str) -> viz_render::Vec3 {
        let l = label.to_lowercase();
        let (x, y) = if l.contains("fan") || l.contains("intake") || l.contains("فن") {
            (-1.6, 0.9)
        } else if l.contains("compress") || l.contains("squeeze") || l.contains("کمپرسور") {
            (-0.5, 0.7)
        } else if l.contains("combust")
            || l.contains("core")
            || l.contains("احتراق")
            || l.contains("هسته")
        {
            (0.4, 0.6)
        } else if l.contains("turbine") || l.contains("توربین") {
            (1.2, 0.7)
        } else if l.contains("exhaust") || l.contains("plume") || l.contains("خروجی") {
            (2.2, 0.4)
        } else if l.contains("air") || l.contains("هوا") {
            (-2.4, 1.4)
        } else {
            (0.0, 1.2)
        };
        viz_render::Vec3::new(x, y, 0.0)
    }
    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::*;

    type Rect = [f32; 4]; // x y w h, points

    #[derive(Clone, Copy, PartialEq)]
    enum Action {
        Play,
        Interactive,
        Studio,
        Theme,
        Evidence,
        Challenge,
        Mute,
        Prev,
        Next,
        Variant(usize),
        CloseEvidence,
        Talk,
        TalkAsk,
        TalkClear,
        TalkClose,
        TalkSuggestion(usize),
        TalkShowStep,
        TalkKb,
        TalkKey(char),
        TalkKbLang,
        TalkKbShift,
        TalkBackspace,
    }

    struct App {
        renderer: Renderer,
        surface: wgpu::Surface<'static>,
        config: wgpu::SurfaceConfiguration,
        scene: Scene,
        camera: Camera,
        player: Player,
        model: AnyModel,
        css_w: f32,
        css_h: f32,
        start: f64,
        last: f64,
        frames: u32,
        frame_t0_ms: f64,
        // Adaptive DPR cap (round 139): steps 1.5->1.25->1.0 under
        // sustained slow frames, back up with headroom.
        dpr_cap: f64,
        frame_ema_ms: f64,
        hits: Vec<(Rect, Action)>,
        sliders: Vec<(Rect, String)>,
        ui_rects: Vec<Rect>,
        pointers: HashMap<i32, (f64, f64)>,
        pinch: Option<f64>,
        pressed: Option<Action>,
        active_slider: Option<String>,
        evidence_scroll: f32,
        evidence_drag: Option<f64>,
        // UI allocation cache: items/hits rebuilt only when the state
        // key changes; steady-state frames allocate nothing here.
        items_cache: Vec<HudItem>,
        ui_key: u64,
        // Voice: step currently being spoken (None = silent).
        voice_step: Option<usize>,
        voice_was_playing: bool,
        // Round 76 pre-rendered Opus narration: embedded tracks
        // (empty = device SpeechSynthesis path), lazily created
        // AudioContext, shared one-shot source + decode generation
        // so pause/mute/step-change cancels stale decodes, and a
        // shared state cell (0 ok, 1 decode failed -> fall back to
        // device voice next frame, 2 fallback done).
        opus_tracks: Vec<Vec<u8>>,
        audio_ctx: Option<web_sys::AudioContext>,
        audio_source: Rc<RefCell<Option<web_sys::AudioBufferSourceNode>>>,
        opus_generation: Rc<Cell<u64>>,
        opus_state: Rc<Cell<u8>>,
        reduced_motion: bool,
        saved_step: usize,
    }

    fn status(msg: &str) {
        if let Some(el) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("viz-status"))
        {
            el.set_text_content(Some(msg));
        }
        web_sys::console::log_1(&JsValue::from_str(msg));
    }

    fn fail(msg: String) -> JsValue {
        status(&format!("خطا / Error: {msg}"));
        JsValue::from_str(&msg)
    }

    fn inside(r: Rect, x: f32, y: f32) -> bool {
        x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]
    }

    struct Palette {
        panel: [f32; 4],
        panel2: [f32; 4],
        text: [f32; 4],
        muted: [f32; 4],
        accent: [f32; 4],
        accent_text: [f32; 4],
        track: [f32; 4],
    }

    fn palette(theme: Theme) -> Palette {
        match theme {
            Theme::Light => Palette {
                panel: [0.965, 0.961, 0.941, 0.96],
                panel2: [0.88, 0.87, 0.84, 1.0],
                text: [0.10, 0.10, 0.11, 1.0],
                muted: [0.38, 0.38, 0.40, 1.0],
                accent: [0.10, 0.45, 0.85, 1.0],
                accent_text: [1.0, 1.0, 1.0, 1.0],
                track: [0.72, 0.71, 0.68, 1.0],
            },
            Theme::Dark => Palette {
                panel: [0.067, 0.075, 0.090, 0.96],
                panel2: [0.16, 0.17, 0.20, 1.0],
                text: [0.94, 0.94, 0.92, 1.0],
                muted: [0.65, 0.66, 0.68, 1.0],
                accent: [0.15, 0.55, 0.95, 1.0],
                accent_text: [1.0, 1.0, 1.0, 1.0],
                track: [0.32, 0.33, 0.36, 1.0],
            },
        }
    }

    impl App {
        fn rtl(&self) -> bool {
            i18n::is_rtl(&self.player.lesson.lang)
        }

        fn ui(&self) -> &'static i18n::UiStrings {
            i18n::ui(&self.player.lesson.lang)
        }

        /// Text item honoring RTL: right-aligned to `edge` when rtl.
        fn text(
            &self,
            items: &mut Vec<HudItem>,
            edge: f32,
            y: f32,
            size: f32,
            color: [f32; 4],
            text: String,
        ) {
            let x = if self.rtl() {
                edge - self.renderer.hud_measure(&text, size)
            } else {
                edge
            };
            items.push(HudItem::Text {
                x,
                y,
                size,
                color,
                text,
            });
        }

        fn button(
            &mut self,
            items: &mut Vec<HudItem>,
            x: f32,
            y: f32,
            label: &str,
            selected: bool,
            action: Action,
            pal: &Palette,
        ) -> f32 {
            let w = self.renderer.hud_measure(label, 13.0) + 18.0;
            let h = 30.0;
            items.push(HudItem::Rect {
                x,
                y,
                w,
                h,
                color: if selected { pal.accent } else { pal.panel2 },
            });
            items.push(HudItem::Text {
                x: x + 9.0,
                y: y + 6.0,
                size: 13.0,
                color: if selected { pal.accent_text } else { pal.text },
                text: label.into(),
            });
            self.hits.push(([x, y, w, h], action));
            w + 6.0
        }

        fn build_ui(&mut self) {
            let outputs = self.player.outputs(&self.model);
            let key = viz_player::ui_state_key(
                &self.player,
                &outputs,
                self.css_w,
                self.css_h,
                self.evidence_scroll,
            );
            if key != self.ui_key || self.items_cache.is_empty() {
                self.ui_key = key;
                let mut items = std::mem::take(&mut self.items_cache);
                items.clear();
                self.build_ui_into(&mut items, &outputs);
                self.items_cache = items;
            }
        }

        fn build_ui_into(
            &mut self,
            items: &mut Vec<HudItem>,
            outputs: &std::collections::BTreeMap<String, f64>,
        ) {
            self.hits.clear();
            self.sliders.clear();
            self.ui_rects.clear();
            let pal = palette(self.player.theme);
            let (w, h) = (self.css_w, self.css_h);
            let outputs = outputs.clone();

            // ---- top bar. Narrow screens (owner Redmi 384 CSS px,
            // round 134 screenshot): title, mode row and evidence row
            // each get their own row — sharing the title row made the
            // evidence cluster overlap the title and mode labels.
            let narrow = w < 560.0;
            let top_h = if narrow { 114.0 } else { 78.0 };
            items.push(HudItem::Rect {
                x: 0.0,
                y: 0.0,
                w,
                h: top_h,
                color: pal.panel,
            });
            self.ui_rects.push([0.0, 0.0, w, top_h]);
            // Lesson progress: thin accent track under the top bar,
            // fill grows from the start edge (mirrored in RTL).
            {
                let steps = self.player.lesson.steps.len().max(1) as f32;
                let frac = ((self.player.step + 1) as f32 / steps).clamp(0.0, 1.0);
                items.push(HudItem::Rect {
                    x: 0.0,
                    y: top_h,
                    w,
                    h: 4.0,
                    color: pal.track,
                });
                let fw = w * frac;
                items.push(HudItem::Rect {
                    x: if self.rtl() { w - fw } else { 0.0 },
                    y: top_h,
                    w: fw,
                    h: 4.0,
                    color: pal.accent,
                });
            }
            let ui = self.ui();
            let rtl = self.rtl();
            let start_edge = if rtl { w - 10.0 } else { 10.0 };
            self.text(
                items,
                start_edge,
                8.0,
                15.0,
                pal.text,
                self.player.lesson.topic.clone(),
            );
            // Mode cluster from the start edge; evidence cluster opposite.
            let labels = [
                (
                    ui.interactive,
                    self.player.mode == Mode::Interactive,
                    Action::Interactive,
                ),
                (ui.studio, self.player.mode == Mode::Studio, Action::Studio),
                (
                    if self.player.playing {
                        ui.pause
                    } else {
                        ui.play
                    },
                    self.player.playing,
                    Action::Play,
                ),
                (
                    if self.player.theme == Theme::Dark {
                        ui.light
                    } else {
                        ui.dark
                    },
                    false,
                    Action::Theme,
                ),
                (ui.mute, self.player.muted, Action::Mute),
            ];
            let mut x = 10.0;
            let y = if narrow { 34.0 } else { 38.0 };
            if rtl {
                let total: f32 = labels
                    .iter()
                    .map(|(l, _, _)| self.renderer.hud_measure(l, 13.0) + 24.0)
                    .sum();
                x = w - 10.0 - total + 6.0;
            }
            for (label, selected, action) in labels {
                x += self.button(items, x, y, label, selected, action, &pal);
            }
            let mut x2 = if rtl { 10.0 } else { w - 10.0 };
            let ev_y = if narrow { 72.0 } else { 6.0 };
            let talk_label = if self.player.lesson.lang.starts_with("fa") {
                "گفتگو"
            } else {
                "Talk"
            };
            for (label, action) in [
                (ui.evidence, Action::Evidence),
                (ui.challenge, Action::Challenge),
                (talk_label, Action::Talk),
            ] {
                let bw = self.renderer.hud_measure(label, 13.0) + 18.0;
                if rtl {
                    self.button(
                        items,
                        x2,
                        ev_y,
                        label,
                        (action == Action::Evidence && self.player.evidence_open)
                            || (action == Action::Challenge && self.player.challenge_open)
                            || (action == Action::Talk && self.player.talk.open),
                        action,
                        &pal,
                    );
                    x2 += bw + 6.0;
                } else {
                    x2 -= bw;
                    self.button(
                        items,
                        x2,
                        ev_y,
                        label,
                        (action == Action::Evidence && self.player.evidence_open)
                            || (action == Action::Challenge && self.player.challenge_open)
                            || (action == Action::Talk && self.player.talk.open),
                        action,
                        &pal,
                    );
                    x2 -= 6.0;
                }
            }

            // ---- bottom dock
            let step = self
                .player
                .lesson
                .steps
                .get(self.player.step)
                .cloned()
                .unwrap_or_else(|| viz_core::Step {
                    title: String::new(),
                    caption: String::new(),
                    narration: String::new(),
                    focus: vec![],
                    accents: vec![],
                    sim: Default::default(),
                    claims: vec![],
                    level_captions: Default::default(),
                });
            let caption_lines = self.renderer.hud_wrap(&step.caption, 13.0, w - 20.0);
            let telemetry_text = self
                .player
                .lesson
                .telemetry
                .iter()
                .filter_map(|t| {
                    outputs.get(&t.key).map(|v| {
                        format!(
                            "{} {:.*}{}",
                            t.label,
                            t.decimals as usize,
                            v,
                            t.unit.as_deref().unwrap_or("")
                        )
                    })
                })
                .collect::<Vec<_>>()
                .join("  ·  ");
            let telemetry_lines = self.renderer.hud_wrap(&telemetry_text, 12.5, w - 20.0);
            let challenge_h = if self.player.challenge_open {
                44.0
            } else {
                0.0
            };
            let dock_h = 34.0
                + caption_lines.len() as f32 * 17.0
                + 36.0
                + self.player.lesson.controls.len() as f32 * 34.0
                + telemetry_lines.len() as f32 * 16.0
                + challenge_h
                + 12.0;
            let dock_y = h - dock_h;
            // Every non-spatial engine renders through the shared HUD
            // fallback builders (diagram strip/graph, drawing strokes,
            // iso cube, unfold net, codemap graph, simulation plot);
            // spatial renders the wgpu scene behind the HUD.
            if self.player.lesson.engine != Engine::Spatial {
                items.extend(viz_player::diagram::engine_items(
                    &self.player.lesson,
                    &self.model,
                    &outputs,
                    self.player.step,
                    w,
                    top_h + 8.0,
                    dock_y - 8.0,
                    self.player.theme,
                ));
            }
            items.push(HudItem::Rect {
                x: 0.0,
                y: dock_y,
                w,
                h: dock_h,
                color: pal.panel,
            });
            self.ui_rects.push([0.0, dock_y, w, dock_h]);
            let mut cy = dock_y + 6.0;
            // step nav (mirrored in RTL: previous/next swap sides)
            let (prev_x, next_x, prev_glyph, next_glyph) = if rtl {
                (w - 42.0, 10.0, ">", "<")
            } else {
                (10.0, w - 42.0, "<", ">")
            };
            self.button(items, prev_x, cy, prev_glyph, false, Action::Prev, &pal);
            self.text(
                items,
                if rtl { w - 48.0 } else { 48.0 },
                cy + 6.0,
                13.0,
                pal.text,
                format!(
                    "{} {}/{}  {}",
                    ui.step,
                    self.player.step + 1,
                    self.player.lesson.steps.len(),
                    step.title
                ),
            );
            self.button(items, next_x, cy, next_glyph, false, Action::Next, &pal);
            cy += 34.0;
            for line in &caption_lines {
                self.text(items, start_edge, cy, 13.0, pal.muted, line.clone());
                cy += 17.0;
            }
            // variants
            let variants = self.player.lesson.variants.clone();
            let mut vx = 10.0;
            if rtl {
                let total: f32 = variants
                    .iter()
                    .map(|v| self.renderer.hud_measure(&v.name, 13.0) + 24.0)
                    .sum();
                vx = (w - 10.0 - total + 6.0).max(10.0);
            }
            for (i, v) in variants.iter().enumerate() {
                vx += self.button(
                    items,
                    vx,
                    cy,
                    &v.name,
                    self.player.variant.as_deref() == Some(v.name.as_str()),
                    Action::Variant(i),
                    &pal,
                );
            }
            cy += 36.0;
            // sliders
            let params = self.player.resolved_params();
            for control in self.player.lesson.controls.clone() {
                let value = params.get(&control.id).copied().unwrap_or(control.default);
                self.text(
                    items,
                    start_edge,
                    cy + 4.0,
                    12.5,
                    pal.text,
                    control.label.clone(),
                );
                // RTL mirrors the whole row (round 134): label at the
                // right start edge, value at the left, track between —
                // the old LTR geometry put the value text on top of
                // the RTL label («35% محلی» overlap in owner shot).
                let (track_x, track_w) = if rtl {
                    (62.0, (w - 62.0 - 106.0).max(60.0))
                } else {
                    (108.0, (w - 108.0 - 76.0).max(60.0))
                };
                let frac = ((value - control.min) / (control.max - control.min)) as f32;
                // RTL sliders fill from the right.
                let fill_x = if rtl {
                    track_x + track_w * (1.0 - frac)
                } else {
                    track_x
                };
                let knob_x = if rtl {
                    track_x + track_w * (1.0 - frac) - 9.0
                } else {
                    track_x + track_w * frac - 9.0
                };
                items.push(HudItem::Rect {
                    x: track_x,
                    y: cy + 11.0,
                    w: track_w,
                    h: 5.0,
                    color: pal.track,
                });
                items.push(HudItem::Rect {
                    x: fill_x,
                    y: cy + 11.0,
                    w: track_w * frac,
                    h: 5.0,
                    color: pal.accent,
                });
                items.push(HudItem::Rect {
                    x: knob_x,
                    y: cy + 3.0,
                    w: 18.0,
                    h: 21.0,
                    color: pal.accent,
                });
                items.push(HudItem::Text {
                    x: if rtl { 10.0 } else { track_x + track_w + 10.0 },
                    y: cy + 4.0,
                    size: 12.5,
                    color: pal.text,
                    text: format!("{value:.0}{}", control.unit.as_deref().unwrap_or("")),
                });
                self.sliders.push((
                    [track_x - 6.0, cy, track_w + 12.0, 28.0],
                    control.id.clone(),
                ));
                cy += 34.0;
            }
            for line in &telemetry_lines {
                self.text(items, start_edge, cy, 12.5, pal.text, line.clone());
                cy += 16.0;
            }
            if self.player.challenge_open {
                if let Some(ch) = self.player.lesson.challenge.clone() {
                    for line in self.renderer.hud_wrap(&ch.prompt, 12.5, w - 20.0) {
                        self.text(items, start_edge, cy, 12.5, pal.muted, line);
                        cy += 16.0;
                    }
                    let solved = self.player.challenge_solved(&self.model) == Some(true);
                    self.text(
                        items,
                        start_edge,
                        cy,
                        13.0,
                        if solved {
                            [0.05, 0.62, 0.60, 1.0]
                        } else {
                            pal.muted
                        },
                        if solved {
                            ui.solved.into()
                        } else {
                            ui.not_yet.into()
                        },
                    );
                }
            }

            // ---- callouts: step accents anchored in the 3D scene
            if self.player.lesson.engine == Engine::Spatial {
                for accent in step.accents.iter().take(2) {
                    let anchor_world = anchor_for(accent);
                    if let Some(pt) = self.camera.project(anchor_world, w, h) {
                        if pt[1] > top_h + 40.0 && pt[1] < dock_y - 10.0 {
                            let renderer = &self.renderer;
                            items.extend(viz_render::hud::callout_items(
                                pt,
                                accent,
                                rtl,
                                |t, sz| renderer.hud_measure(t, sz),
                                pal.panel,
                                pal.text,
                                pal.accent,
                            ));
                        }
                    }
                }
            }

            // ---- talk panel (grounded Q&A + fa/en commands)
            if self.player.talk.open {
                let fa = self.player.lesson.lang.starts_with("fa");
                let answer_lines: Vec<String> = match &self.player.talk.answer {
                    Some(a) => self
                        .renderer
                        .hud_wrap(a, 12.5, w - 24.0)
                        .into_iter()
                        .take(7)
                        .collect(),
                    None => Vec::new(),
                };
                let cites = self.player.talk.citation_line();
                let kb = self.player.talk.kb_open;
                let sug_count = if kb {
                    0
                } else {
                    self.player.talk.suggestions.len().min(4)
                };
                let panel_h = 118.0
                    + answer_lines.len() as f32 * 16.0
                    + if cites.is_empty() { 0.0 } else { 16.0 }
                    + sug_count as f32 * 36.0
                    + if kb { 190.0 } else { 0.0 };
                let panel_y = (dock_y - panel_h).max(top_h + 6.0);
                items.push(HudItem::Rect {
                    x: 0.0,
                    y: panel_y,
                    w,
                    h: panel_h,
                    color: pal.panel,
                });
                self.ui_rects.push([0.0, panel_y, w, panel_h]);
                let mut ty = panel_y + 8.0;
                self.text(
                    items,
                    start_edge,
                    ty,
                    14.0,
                    pal.text,
                    if fa {
                        "گفتگو با درس".into()
                    } else {
                        "Talk to this lesson".into()
                    },
                );
                self.button(
                    items,
                    w - 44.0,
                    ty - 4.0,
                    "x",
                    false,
                    Action::TalkClose,
                    &pal,
                );
                ty += 24.0;
                // Input box: last ~64 chars so long typing stays visible.
                items.push(HudItem::Rect {
                    x: 10.0,
                    y: ty,
                    w: w - 20.0,
                    h: 30.0,
                    color: pal.panel2,
                });
                let input = &self.player.talk.input;
                let shown: String = if input.is_empty() {
                    if fa {
                        "بپرس یا دستور بده…".into()
                    } else {
                        "Ask, or say: increase …".into()
                    }
                } else {
                    let tail: String = input
                        .chars()
                        .rev()
                        .take(64)
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect();
                    format!("{tail}_")
                };
                self.text(items, start_edge, ty + 7.0, 13.0, pal.text, shown);
                ty += 36.0;
                let mut bx = 10.0;
                bx += self.button(
                    items,
                    bx,
                    ty,
                    if fa { "بپرس" } else { "Ask" },
                    true,
                    Action::TalkAsk,
                    &pal,
                );
                bx += self.button(
                    items,
                    bx,
                    ty,
                    if fa { "پاک کن" } else { "Clear" },
                    false,
                    Action::TalkClear,
                    &pal,
                );
                bx += self.button(
                    items,
                    bx,
                    ty,
                    if fa {
                        "صفحه‌کلید"
                    } else {
                        "Keyboard"
                    },
                    kb,
                    Action::TalkKb,
                    &pal,
                );
                if let Some(step) = self.player.talk.answer_step
                    && step != self.player.step
                {
                    self.button(
                        items,
                        bx,
                        ty,
                        &format!("{} {}", ui.step, step + 1),
                        false,
                        Action::TalkShowStep,
                        &pal,
                    );
                }
                ty += 38.0;
                for line in &answer_lines {
                    self.text(items, start_edge, ty, 12.5, pal.text, line.clone());
                    ty += 16.0;
                }
                if !cites.is_empty() {
                    self.text(items, start_edge, ty, 11.5, pal.muted, cites);
                    ty += 16.0;
                }
                for (i, sug) in self
                    .player
                    .talk
                    .suggestions
                    .clone()
                    .into_iter()
                    .take(sug_count)
                    .enumerate()
                {
                    self.button(
                        items,
                        10.0,
                        ty,
                        &sug,
                        false,
                        Action::TalkSuggestion(i),
                        &pal,
                    );
                    ty += 36.0;
                }
                if kb {
                    // Native on-screen keyboard (round 92): canvas
                    // taps never summon the system keyboard, so talk
                    // typing on a phone happens here. Fixed grid,
                    // fa ISIRI / en QWERTY, one-shot shift.
                    let (kb_fa, kb_shift) = (self.player.talk.kb_fa, self.player.talk.kb_shift);
                    for row in viz_player::talk::osk_rows(kb_fa) {
                        let n = row.chars().count() as f32;
                        let kw = (w - 20.0) / n.max(1.0);
                        for (i, c) in row.chars().enumerate() {
                            let label = if kb_shift && c.is_ascii_alphabetic() {
                                c.to_ascii_uppercase()
                            } else {
                                c
                            };
                            let x = 10.0 + i as f32 * kw;
                            items.push(HudItem::Rect {
                                x: x + 1.5,
                                y: ty,
                                w: kw - 3.0,
                                h: 32.0,
                                color: pal.panel2,
                            });
                            items.push(HudItem::Text {
                                x: x + kw / 2.0 - 4.0,
                                y: ty + 7.0,
                                size: 14.0,
                                color: pal.text,
                                text: label.to_string(),
                            });
                            self.hits.push(([x, ty, kw, 32.0], Action::TalkKey(c)));
                        }
                        ty += 38.0;
                    }
                    let mut bx = 10.0;
                    bx += self.button(
                        items,
                        bx,
                        ty,
                        if kb_fa { "EN" } else { "فا" },
                        false,
                        Action::TalkKbLang,
                        &pal,
                    );
                    bx += self.button(items, bx, ty, "⇧", kb_shift, Action::TalkKbShift, &pal);
                    bx += self.button(
                        items,
                        bx,
                        ty,
                        if fa { "فاصله" } else { "Space" },
                        false,
                        Action::TalkKey(' '),
                        &pal,
                    );
                    self.button(items, bx, ty, "⌫", false, Action::TalkBackspace, &pal);
                }
            }

            // ---- evidence drawer
            if self.player.evidence_open {
                let dw = (w * 0.88).min(420.0);
                let dx = if rtl { 0.0 } else { w - dw };
                items.push(HudItem::Rect {
                    x: dx,
                    y: 0.0,
                    w: dw,
                    h,
                    color: pal.panel,
                });
                self.ui_rects.push([dx, 0.0, dw, h]);
                self.text(
                    items,
                    if rtl { dx + dw - 12.0 } else { dx + 12.0 },
                    10.0,
                    15.0,
                    pal.text,
                    ui.evidence.into(),
                );
                self.button(
                    items,
                    if rtl { dx + 6.0 } else { w - 44.0 },
                    6.0,
                    "x",
                    false,
                    Action::CloseEvidence,
                    &pal,
                );
                let mut ey = 44.0 - self.evidence_scroll;
                for claim in self.player.lesson.evidence.claims.clone() {
                    for line in self.renderer.hud_wrap(&claim.text, 12.5, dw - 24.0) {
                        if ey > 36.0 && ey < h - 16.0 {
                            self.text(
                                items,
                                if rtl { dx + dw - 12.0 } else { dx + 12.0 },
                                ey,
                                12.5,
                                pal.text,
                                line,
                            );
                        }
                        ey += 16.0;
                    }
                    for line in self.renderer.hud_wrap(&claim.source_title, 11.5, dw - 24.0) {
                        if ey > 36.0 && ey < h - 16.0 {
                            self.text(
                                items,
                                if rtl { dx + dw - 12.0 } else { dx + 12.0 },
                                ey,
                                11.5,
                                pal.muted,
                                line,
                            );
                        }
                        ey += 15.0;
                    }
                    ey += 10.0;
                }
                if let Some(r) = &self.player.lesson.evidence.refresh_by {
                    if ey > 36.0 && ey < h - 16.0 {
                        self.text(
                            items,
                            if rtl { dx + dw - 12.0 } else { dx + 12.0 },
                            ey,
                            11.5,
                            pal.muted,
                            format!("{r} · teaching model, not a prediction"),
                        );
                    }
                }
            }
        }

        fn voice_cancel(&mut self) {
            self.voice_step = None;
            self.opus_generation
                .set(self.opus_generation.get().wrapping_add(1));
            if let Some(src) = self.audio_source.borrow_mut().take() {
                let _ = web_sys::AudioScheduledSourceNode::stop(&src);
            }
            if let Some(synth) = web_sys::window().and_then(|w| w.speech_synthesis().ok()) {
                synth.cancel();
            }
        }

        /// Play the embedded pre-rendered Opus track for `step` via
        /// the browser's native decoder (round 76). Async decode;
        /// generation guard drops stale results after pause/mute/
        /// step change. Decode failure sets opus_state=1 and the
        /// next voice_sync falls back to device SpeechSynthesis —
        /// never silence, never a claimed timbre.
        fn opus_play(&mut self, step: usize) {
            let Some(track) = self.opus_tracks.get(step).cloned() else {
                self.opus_state.set(1);
                return;
            };
            if self.audio_ctx.is_none() {
                self.audio_ctx = web_sys::AudioContext::new().ok();
            }
            let Some(ctx) = self.audio_ctx.clone() else {
                self.opus_state.set(1);
                return;
            };
            let _ = ctx.resume();
            if let Some(synth) = web_sys::window().and_then(|w| w.speech_synthesis().ok()) {
                synth.cancel();
            }
            if let Some(src) = self.audio_source.borrow_mut().take() {
                let _ = web_sys::AudioScheduledSourceNode::stop(&src);
            }
            let generation = self.opus_generation.get().wrapping_add(1);
            self.opus_generation.set(generation);
            let gen_cell = self.opus_generation.clone();
            let state_cell = self.opus_state.clone();
            let source_cell = self.audio_source.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let bytes = js_sys::Uint8Array::from(track.as_slice());
                let decoded = match ctx.decode_audio_data(&bytes.buffer()) {
                    Ok(promise) => wasm_bindgen_futures::JsFuture::from(promise).await,
                    Err(_) => Err(JsValue::NULL),
                };
                if gen_cell.get() != generation {
                    return; // superseded by pause/mute/step change
                }
                let buffer = decoded
                    .ok()
                    .and_then(|v| v.dyn_into::<web_sys::AudioBuffer>().ok());
                let Some(buffer) = buffer else {
                    state_cell.set(1);
                    return;
                };
                let Ok(src) = ctx.create_buffer_source() else {
                    state_cell.set(1);
                    return;
                };
                src.set_buffer(Some(&buffer));
                if src.connect_with_audio_node(&ctx.destination()).is_err() || src.start().is_err()
                {
                    state_cell.set(1);
                    return;
                }
                *source_cell.borrow_mut() = Some(src);
            });
        }

        /// Narration via device speech synthesis (P5): speak the current
        /// step when playing unmuted, re-speak on step change, cancel on
        /// pause/mute/interactive. Voice chosen by lesson lang tag;
        /// quality/coverage depend on device voices, captions remain.
        fn voice_sync(&mut self) {
            let want =
                self.player.playing && !self.player.muted && self.player.mode == Mode::Studio;
            if !want {
                if self.voice_step.is_some() {
                    self.voice_cancel();
                }
                self.voice_was_playing = false;
                return;
            }
            // Decode-failure fallback: speak this step with the
            // device voice instead of staying silent.
            if self.opus_state.get() == 1 {
                self.opus_state.set(2);
                self.voice_step = None;
            }
            if self.voice_step == Some(self.player.step) && self.voice_was_playing {
                return;
            }
            self.voice_was_playing = true;
            self.voice_step = Some(self.player.step);
            if self.opus_state.get() == 0 && self.opus_tracks.get(self.player.step).is_some() {
                self.opus_play(self.player.step);
                return;
            }
            let Some(synth) = web_sys::window().and_then(|w| w.speech_synthesis().ok()) else {
                return;
            };
            synth.cancel();
            let text = viz_player::narration_text(&self.player).to_string();
            if text.trim().is_empty() {
                return;
            }
            let Ok(utter) = web_sys::SpeechSynthesisUtterance::new_with_text(&text) else {
                return;
            };
            let tag = viz_player::voice_lang_tag(&self.player.lesson.lang);
            utter.set_lang(tag);
            let prefix = tag.split('-').next().unwrap_or(tag);
            let voices: Vec<web_sys::SpeechSynthesisVoice> = synth
                .get_voices()
                .iter()
                .filter_map(|v| v.dyn_into::<web_sys::SpeechSynthesisVoice>().ok())
                .collect();
            if let Some(voice) = voices
                .iter()
                .find(|v| v.lang().to_lowercase().starts_with(&tag.to_lowercase()))
                .or_else(|| {
                    voices
                        .iter()
                        .find(|v| v.lang().to_lowercase().starts_with(prefix))
                })
            {
                utter.set_voice(Some(voice));
            }
            // Owner Redmi data: 89 device voices, 0 fa. Never read a
            // lesson aloud in a wrong-language default voice; the
            // embedded neural track + captions carry narration.
            let langs: Vec<String> = voices.iter().map(|v| v.lang()).collect();
            if !viz_player::device_voice_may_speak(tag, langs.iter().map(String::as_str)) {
                return;
            }
            synth.speak(&utter);
        }

        fn apply_action(&mut self, action: Action) {
            match action {
                Action::Play => {
                    if self.player.playing {
                        self.player.playing = false;
                    } else {
                        self.player.play();
                    }
                }
                Action::Interactive => self.player.set_mode(Mode::Interactive),
                Action::Studio => self.player.set_mode(Mode::Studio),
                Action::Theme => self.player.toggle_theme(),
                Action::Evidence => self.player.evidence_open = !self.player.evidence_open,
                Action::Challenge => self.player.challenge_open = !self.player.challenge_open,
                Action::Mute => {
                    self.player.muted = !self.player.muted;
                    if self.player.muted {
                        self.voice_cancel();
                    }
                }
                Action::Prev => {
                    self.player.prev_step();
                }
                Action::Next => {
                    self.player.next_step();
                }
                Action::Variant(i) => {
                    if let Some(v) = self.player.lesson.variants.get(i).cloned() {
                        self.player.set_variant(&v.name);
                    }
                }
                Action::CloseEvidence => self.player.evidence_open = false,
                Action::Talk => self.player.talk.toggle(),
                Action::TalkClose => self.player.talk.close(),
                Action::TalkClear => self.player.talk.clear_input(),
                Action::TalkAsk => {
                    let text = self.player.talk.input.clone();
                    if !text.trim().is_empty() {
                        self.player.submit_talk(&text);
                    }
                }
                Action::TalkSuggestion(i) => {
                    if let Some(sug) = self.player.talk.suggestions.get(i).cloned() {
                        self.player.submit_talk(&sug);
                    }
                }
                Action::TalkKb => self.player.talk.toggle_kb(),
                Action::TalkKey(c) => {
                    self.player.talk.kb_key(c);
                }
                Action::TalkKbLang => self.player.talk.kb_toggle_lang(),
                Action::TalkKbShift => self.player.talk.kb_toggle_shift(),
                Action::TalkBackspace => {
                    self.player.talk.backspace();
                }
                Action::TalkShowStep => {
                    if let Some(step) = self.player.talk.answer_step {
                        self.player.step =
                            step.min(self.player.lesson.steps.len().saturating_sub(1));
                        self.player.step_clock = 0.0;
                    }
                }
            }
        }

        fn slider_set(&mut self, id: &str, x: f32) {
            if let Some((rect, _)) = self.sliders.iter().find(|(_, s)| s == id).cloned() {
                if let Some(c) = self
                    .player
                    .lesson
                    .controls
                    .iter()
                    .find(|c| c.id == id)
                    .cloned()
                {
                    let mut frac = ((x - rect[0] - 6.0) / (rect[2] - 12.0)).clamp(0.0, 1.0) as f64;
                    if self.rtl() {
                        frac = 1.0 - frac;
                    }
                    let v = c.clamp(c.min + frac * (c.max - c.min));
                    self.player.params.insert(id.to_string(), v);
                }
            }
        }

        fn pointer_down(&mut self, id: i32, x: f32, y: f32) {
            // Evidence drawer is modal: only its close (Evidence action)
            // and drag inside the drawer respond; nothing leaks through.
            if self.player.evidence_open {
                if let Some((_, action)) = self
                    .hits
                    .iter()
                    .find(|(r, a)| *a == Action::Evidence && inside(*r, x, y))
                    .cloned()
                {
                    self.pressed = Some(action);
                    return;
                }
                let dw = (self.css_w * 0.88).min(420.0);
                let dx = if self.rtl() { 0.0 } else { self.css_w - dw };
                if x >= dx && x <= dx + dw {
                    self.evidence_drag = Some(y as f64);
                }
                return;
            }
            if let Some((_, sid)) = self.sliders.iter().find(|(r, _)| inside(*r, x, y)).cloned() {
                self.active_slider = Some(sid.clone());
                self.slider_set(&sid, x);
                return;
            }
            if let Some((_, action)) = self.hits.iter().find(|(r, _)| inside(*r, x, y)).cloned() {
                self.pressed = Some(action);
                return;
            }
            if self.ui_rects.iter().any(|r| inside(*r, x, y)) {
                return; // panel owns it; never orbit
            }
            self.pointers.insert(id, (x as f64, y as f64));
        }

        fn pointer_move(&mut self, id: i32, x: f32, y: f32) {
            if let Some(sid) = self.active_slider.clone() {
                self.slider_set(&sid, x);
                return;
            }
            if let Some(prev_y) = self.evidence_drag {
                self.evidence_scroll =
                    (self.evidence_scroll - (y as f64 - prev_y) as f32).clamp(0.0, 600.0);
                self.evidence_drag = Some(y as f64);
                return;
            }
            // Only pointers registered by pointer_down on open canvas may
            // orbit; hover/panel-started pointers must not insert here.
            let Some(prev) = self.pointers.get(&id).copied() else {
                return;
            };
            self.pointers.insert(id, (x as f64, y as f64));
            if self.pointers.len() == 1 {
                self.camera.orbit(
                    -((x as f64 - prev.0) as f32) * 0.008,
                    -((y as f64 - prev.1) as f32) * 0.008,
                );
            } else if self.pointers.len() == 2 {
                let pts: Vec<(f64, f64)> = self.pointers.values().copied().collect();
                let d = ((pts[0].0 - pts[1].0).powi(2) + (pts[0].1 - pts[1].1).powi(2)).sqrt();
                if let Some(old) = self.pinch {
                    if old > 0.0 {
                        self.camera.zoom_by((d / old) as f32);
                    }
                }
                self.pinch = Some(d);
            }
        }

        fn pointer_up(&mut self, id: i32, x: f32, y: f32) {
            if let Some(action) = self.pressed.take() {
                if self
                    .hits
                    .iter()
                    .any(|(r, a)| *a == action && inside(*r, x, y))
                {
                    self.apply_action(action);
                }
            }
            self.active_slider = None;
            self.evidence_drag = None;
            self.pointers.remove(&id);
            if self.pointers.len() < 2 {
                self.pinch = None;
            }
        }
    }

    /// Decode the embedded font pack: base85 (Milestone 11, matches
    /// viz-compiler B85); falls back to legacy base64 for older files.
    /// Round-81 payload v2: shell hands font/voice bytes as
    /// window.__vizFont/__vizVoice Uint8Arrays from the deflate stream.
    fn window_payload(window: &web_sys::Window, name: &str) -> Option<Vec<u8>> {
        let v = js_sys::Reflect::get(window.as_ref(), &JsValue::from_str(name)).ok()?;
        let arr = v.dyn_into::<js_sys::Uint8Array>().ok()?;
        Some(arr.to_vec())
    }

    fn payload_decode(s: &str) -> Result<Vec<u8>, String> {
        const B85: &[u8; 85] =
            b"!#$%&'()*+,-./0123456789:;=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[]^_abcdefghijklmnopqrstuvwxy";
        let bytes = s.as_bytes();
        if bytes
            .iter()
            .any(|b| B85.contains(b) && !b.is_ascii_alphanumeric())
        {
            let mut out = Vec::with_capacity(bytes.len() * 4 / 5 + 4);
            for chunk in bytes.chunks(5) {
                if chunk.len() == 1 {
                    return Err("bad base85".into());
                }
                let mut n: u64 = 0;
                for i in 0..5 {
                    let v = if i < chunk.len() {
                        B85.iter()
                            .position(|&c| c == chunk[i])
                            .ok_or("bad base85")? as u64
                    } else {
                        84
                    };
                    n = n * 85 + v;
                }
                if n > u32::MAX as u64 {
                    return Err("base85 overflow".into());
                }
                out.extend_from_slice(&(n as u32).to_be_bytes()[..chunk.len() - 1]);
            }
            return Ok(out);
        }
        let mut out = Vec::with_capacity(s.len() * 3 / 4);
        let (mut acc, mut nbits) = (0u32, 0u32);
        for c in s.bytes() {
            if c == b'=' || c.is_ascii_whitespace() {
                continue;
            }
            let v = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return Err("bad base64".into()),
            } as u32;
            acc = (acc << 6) | v;
            nbits += 6;
            if nbits >= 8 {
                nbits -= 8;
                out.push((acc >> nbits) as u8);
            }
        }
        Ok(out)
    }

    /// Rasterize missing glyphs with the browser's own fonts (Canvas2D
    /// fillText + getImageData alpha) into the HUD atlas. This is how
    /// Han/kana/Hangul render: device fonts, correct shaping, zero
    /// embedded bytes. Failures leave the glyph missing (status shows
    /// count) rather than crashing the lesson.
    fn rasterize_device_glyphs(document: &web_sys::Document, renderer: &Renderer, chars: &[char]) {
        let Ok(canvas) = document.create_element("canvas") else {
            return;
        };
        let Ok(canvas) = canvas.dyn_into::<web_sys::HtmlCanvasElement>() else {
            return;
        };
        canvas.set_width(64);
        canvas.set_height(64);
        let Ok(Some(ctx)) = canvas.get_context("2d") else {
            return;
        };
        let Ok(ctx) = ctx.dyn_into::<web_sys::CanvasRenderingContext2d>() else {
            return;
        };
        ctx.set_font("34px sans-serif");
        ctx.set_fill_style_str("#ffffff");
        ctx.set_text_baseline("alphabetic");
        let mut done = 0usize;
        for &ch in chars {
            let s = ch.to_string();
            let advance = ctx
                .measure_text(&s)
                .map(|m| m.width() as f32)
                .unwrap_or(17.0)
                .max(4.0);
            ctx.clear_rect(0.0, 0.0, 64.0, 64.0);
            let _ = ctx.fill_text(&s, 2.0, 40.0);
            let Ok(img) = ctx.get_image_data(0.0, 0.0, 64.0, 64.0) else {
                continue;
            };
            let data = img.data();
            // Bounding box of alpha.
            let (mut x0, mut y0, mut x1, mut y1) = (64u32, 64u32, 0u32, 0u32);
            for y in 0..64u32 {
                for x in 0..64u32 {
                    if data[((y * 64 + x) * 4 + 3) as usize] > 0 {
                        x0 = x0.min(x);
                        y0 = y0.min(y);
                        x1 = x1.max(x + 1);
                        y1 = y1.max(y + 1);
                    }
                }
            }
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let (w, h) = (x1 - x0, y1 - y0);
            let mut bitmap = vec![0u8; (w * h) as usize];
            for y in 0..h {
                for x in 0..w {
                    bitmap[(y * w + x) as usize] =
                        data[(((y0 + y) * 64 + x0 + x) * 4 + 3) as usize];
                }
            }
            // xmin/ymin in fontdue convention (baseline at y=40, pen x=2).
            let xmin = x0 as f32 - 2.0;
            let ymin = 40.0 - y1 as f32;
            if renderer
                .hud_add_glyph_bitmap(ch, w, h, &bitmap, xmin, ymin, advance)
                .is_ok()
            {
                done += 1;
            }
        }
        status(&format!(
            "گلیف‌های فونت دستگاه: {done}/{} / device-font glyphs {done}/{}",
            chars.len(),
            chars.len()
        ));
    }

    #[wasm_bindgen(start)]
    pub async fn start() -> Result<(), JsValue> {
        std::panic::set_hook(Box::new(|info| {
            status(&format!("خطا / Panic: {info}"));
        }));
        status("در حال بارگذاری موتور Rust… / Loading Rust engine…");
        let window = web_sys::window().ok_or_else(|| fail("no window".into()))?;
        let document = window
            .document()
            .ok_or_else(|| fail("no document".into()))?;
        let canvas: web_sys::HtmlCanvasElement = document
            .get_element_by_id("viz")
            .ok_or_else(|| fail("no #viz canvas".into()))?
            .dyn_into()
            .map_err(|_| fail("#viz is not a canvas".into()))?;

        let dpr = window.device_pixel_ratio().clamp(1.0, 1.5);
        let css_w = window
            .inner_width()
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(1280.0) as f32;
        let css_h = window
            .inner_height()
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(800.0) as f32;
        let width = ((css_w as f64 * dpr) as u32).max(1);
        let height = ((css_h as f64 * dpr) as u32).max(1);
        let scale = (1440.0 / width.max(height) as f64).min(1.0);
        let width = ((width as f64 * scale) as u32).max(1);
        let height = ((height as f64 * scale) as u32).max(1);
        canvas.set_width(width);
        canvas.set_height(height);

        let instance = wgpu::util::new_instance_with_webgpu_detection(
            wgpu::InstanceDescriptor::new_without_display_handle(),
        )
        .await;
        let canvas_el = canvas.clone();
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(|e| fail(format!("create_surface: {e}")))?;
        status("در حال گرفتن GPU… / Requesting GPU…");
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::default(),
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| fail(format!("request_adapter: {e}")))?;
        let info = adapter.get_info();
        let is_gl = matches!(info.backend, wgpu::Backend::Gl);
        status(&format!("GPU: {} ({:?})", info.name, info.backend));
        let limits = if is_gl {
            wgpu::Limits::downlevel_webgl2_defaults()
        } else {
            wgpu::Limits::downlevel_defaults()
        };
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("viz-web"),
                required_features: wgpu::Features::empty(),
                required_limits: limits,
                ..Default::default()
            })
            .await
            .map_err(|e| fail(format!("request_device: {e}")))?;
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| {
                matches!(
                    f,
                    wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Rgba8UnormSrgb
                )
            })
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| fail("surface has no formats".into()))?;
        let sample_count = if adapter
            .get_texture_format_features(format)
            .flags
            .sample_count_supported(4)
        {
            4
        } else {
            1
        };
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&device, &config);
        let renderer = Renderer::with_device_format_samples(
            device,
            queue,
            info.name.clone(),
            format,
            sample_count,
        );
        status(&format!(
            "رندر شروع شد — {} ({:?}, MSAA x{})",
            info.name, info.backend, sample_count
        ));
        // Pipeline/atlas warmup on the loading screen, not first frame.
        renderer.warmup();
        let lesson = document
            .get_element_by_id("viz-manifest")
            .and_then(|el| el.text_content())
            .and_then(|text| viz_core::manifest::lesson_from_json(&text).ok())
            .filter(|lesson| lesson.validate().is_ok())
            .unwrap_or_else(|| {
                status("درس نامعتبر بود؛ درس پیش‌فرض بارگذاری شد / Invalid lesson manifest; loaded default lesson");
                viz_player::turbofan::turbofan_lesson()
            });
        let model = AnyModel::for_lesson(&lesson);
        let scene = if lesson.engine == Engine::Spatial {
            demo_turbofan(8.0)
        } else {
            Scene::default()
        };
        let mut player = Player::new(lesson);
        let reduced_motion = window
            .match_media("(prefers-reduced-motion: reduce)")
            .ok()
            .flatten()
            .map(|m| m.matches())
            .unwrap_or(false);
        if let Ok(hash) = window.location().hash() {
            if !hash.is_empty() {
                player.apply_deep_link(&hash);
            } else if let Ok(Some(storage)) = window.local_storage() {
                // Resume where the learner left off (offline, on-device).
                let key = format!("viz-progress-{}", player.lesson.slug);
                if let Ok(Some(saved)) = storage.get_item(&key) {
                    player.apply_deep_link(&saved);
                }
            }
        }
        // Round 76: embedded pre-rendered Opus narration, if the
        // lesson carries it. Invalid payload = device voice path.
        let opus_tracks: Vec<Vec<u8>> = window_payload(&window, "__vizVoice")
            .or_else(|| {
                document
                    .get_element_by_id("viz-voice")
                    .and_then(|el| el.text_content())
                    .and_then(|text| payload_decode(text.trim()).ok())
            })
            .and_then(|bytes| viz_player::audio::unpack_opus_payload(&bytes).ok())
            .unwrap_or_default();
        if !opus_tracks.is_empty() {
            status(&format!(
                "روایت صوتی آماده است ({} گام) / Narration tracks loaded ({} steps)",
                opus_tracks.len(),
                opus_tracks.len()
            ));
        }
        let now0 = window.performance().map(|p| p.now()).unwrap_or(0.0);
        let app = Rc::new(RefCell::new(App {
            renderer,
            surface,
            config,
            scene,
            camera: Camera::default(),
            player,
            model,
            css_w,
            css_h,
            start: now0,
            last: now0,
            frames: 0,
            frame_t0_ms: 0.0,
            dpr_cap: 1.5,
            frame_ema_ms: 16.7,
            hits: Vec::new(),
            sliders: Vec::new(),
            ui_rects: Vec::new(),
            pointers: HashMap::new(),
            pinch: None,
            pressed: None,
            active_slider: None,
            evidence_scroll: 0.0,
            evidence_drag: None,
            items_cache: Vec::new(),
            ui_key: 0,
            voice_step: None,
            voice_was_playing: false,
            opus_tracks,
            audio_ctx: None,
            audio_source: Rc::new(RefCell::new(None)),
            opus_generation: Rc::new(Cell::new(0)),
            opus_state: Rc::new(Cell::new(0)),
            reduced_motion,
            saved_step: usize::MAX,
        }));

        // Script fonts: embedded per-lesson pack (17 scripts incl.
        // exact-charset CJK CFF packs, round 91) into the HUD atlas;
        // glyphs beyond a pack rasterized from the device font via
        // Canvas2D (browser shapes, no tofu).
        {
            let a = app.borrow();
            let lang = i18n::language(&a.player.lesson.lang);
            let font_bytes = window_payload(&window, "__vizFont").or_else(|| {
                document
                    .get_element_by_id("viz-font")
                    .and_then(|el| el.text_content())
                    .and_then(|text| payload_decode(text.trim()).ok())
            });
            if let Some(bytes) = font_bytes {
                if let Some(lang) = lang {
                    if let Some(ranges) = viz_render::hud::script_ranges(lang.script.name()) {
                        match a.renderer.hud_add_font(&bytes, ranges) {
                            Ok(n) => status(&format!(
                                "فونت {} بارگذاری شد ({n} گلیف) / {} font loaded",
                                lang.script.name(),
                                lang.script.name()
                            )),
                            Err(e) => status(&format!("خطا / Font: {e}")),
                        }
                    }
                }
            }
            // Device-font fallback for any glyph still missing.
            let mut charset: Vec<char> = Vec::new();
            let mut collect = |t: &str| {
                for c in viz_render::hud::shape_text(t).chars() {
                    if c != ' ' && !charset.contains(&c) {
                        charset.push(c);
                    }
                }
            };
            if let Some(lang) = lang {
                for t in lang.ui.all() {
                    collect(t);
                }
            }
            collect(&a.player.lesson.topic.clone());
            for claim in a.player.lesson.evidence.claims.clone() {
                collect(&claim.text);
            }
            for control in a.player.lesson.controls.clone() {
                collect(&control.label);
                collect(&control.id);
            }
            if let Some(graph) = &a.player.lesson.graph {
                for node in graph.nodes.clone() {
                    collect(&node.label);
                }
            }
            collect("Talk Ask Clear گفتگو بپرس پاک کن");
            for step in a.player.lesson.steps.clone() {
                collect(&step.title);
                collect(&step.caption);
            }
            let missing: Vec<char> = charset
                .into_iter()
                .filter(|c| !a.renderer.hud_has_glyph(*c))
                .collect();
            if !missing.is_empty() {
                rasterize_device_glyphs(&document, &a.renderer, &missing);
            }
        }

        // Pointer input: UI first, orbit on open canvas.
        {
            let target: &web_sys::EventTarget = canvas_el.as_ref();
            let on = |name: &str, cb: Closure<dyn FnMut(web_sys::PointerEvent)>| {
                let _ = target.add_event_listener_with_callback(name, cb.as_ref().unchecked_ref());
                cb.forget();
            };
            {
                let app = app.clone();
                on(
                    "pointerdown",
                    Closure::wrap(Box::new(move |e: web_sys::PointerEvent| {
                        app.borrow_mut().pointer_down(
                            e.pointer_id(),
                            e.client_x() as f32,
                            e.client_y() as f32,
                        );
                    }) as Box<dyn FnMut(_)>),
                );
            }
            {
                let app = app.clone();
                on(
                    "pointermove",
                    Closure::wrap(Box::new(move |e: web_sys::PointerEvent| {
                        app.borrow_mut().pointer_move(
                            e.pointer_id(),
                            e.client_x() as f32,
                            e.client_y() as f32,
                        );
                    }) as Box<dyn FnMut(_)>),
                );
            }
            for name in ["pointerup", "pointercancel", "pointerleave"] {
                let app = app.clone();
                on(
                    name,
                    Closure::wrap(Box::new(move |e: web_sys::PointerEvent| {
                        app.borrow_mut().pointer_up(
                            e.pointer_id(),
                            e.client_x() as f32,
                            e.client_y() as f32,
                        );
                    }) as Box<dyn FnMut(_)>),
                );
            }
            {
                let app = app.clone();
                let cb = Closure::wrap(Box::new(move |e: web_sys::WheelEvent| {
                    e.prevent_default();
                    let mut a = app.borrow_mut();
                    let (x, y) = (e.client_x() as f32, e.client_y() as f32);
                    if !a.ui_rects.iter().any(|r| inside(*r, x, y)) {
                        a.camera.zoom_by(if e.delta_y() < 0.0 { 1.1 } else { 0.9 });
                    }
                }) as Box<dyn FnMut(_)>);
                let _ =
                    target.add_event_listener_with_callback("wheel", cb.as_ref().unchecked_ref());
                cb.forget();
            }
        }

        // Keyboard: arrows orbit, +/- zoom, space play, n/p steps,
        // f fullscreen, t theme, e evidence, r reset camera.
        {
            let app = app.clone();
            let cb = Closure::wrap(Box::new(move |e: web_sys::KeyboardEvent| {
                let key = e.key();
                let mut a = app.borrow_mut();
                // Talk panel owns the keyboard while open: typing,
                // Enter submits, Backspace edits, Escape closes.
                if a.player.talk.open {
                    if matches!(key.as_str(), " " | "Backspace" | "Enter") {
                        e.prevent_default();
                    }
                    a.player.talk_key(&key);
                    return;
                }
                match key.as_str() {
                    "?" => a.player.talk.toggle(),
                    "ArrowLeft" => a.camera.orbit(0.12, 0.0),
                    "ArrowRight" => a.camera.orbit(-0.12, 0.0),
                    "ArrowUp" => a.camera.orbit(0.0, -0.08),
                    "ArrowDown" => a.camera.orbit(0.0, 0.08),
                    "+" | "=" => a.camera.zoom_by(1.12),
                    "-" | "_" => a.camera.zoom_by(0.89),
                    " " => {
                        e.prevent_default();
                        a.apply_action(Action::Play);
                    }
                    "n" | "N" => a.apply_action(Action::Next),
                    "p" | "P" => a.apply_action(Action::Prev),
                    "t" | "T" => a.apply_action(Action::Theme),
                    "e" | "E" => a.apply_action(Action::Evidence),
                    "r" | "R" | "0" => a.camera = Camera::default(),
                    "f" | "F" => {
                        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
                            if doc.fullscreen_element().is_some() {
                                doc.exit_fullscreen();
                            } else if let Some(el) = doc.document_element() {
                                let _ = el.request_fullscreen();
                            }
                        }
                    }
                    _ => {}
                }
            }) as Box<dyn FnMut(_)>);
            let _ = window.add_event_listener_with_callback("keydown", cb.as_ref().unchecked_ref());
            cb.forget();
        }

        let raf: Rc<RefCell<Option<Closure<dyn FnMut()>>>> = Rc::new(RefCell::new(None));
        let raf2 = raf.clone();
        let app2 = app.clone();
        *raf.borrow_mut() = Some(Closure::wrap(Box::new(move || {
            {
                let mut a = app2.borrow_mut();
                let now = web_sys::window()
                    .and_then(|w| w.performance())
                    .map(|p| p.now())
                    .unwrap_or(a.start);
                // Pause when hidden: no tick, no render, no battery burn.
                if web_sys::window()
                    .and_then(|w| w.document())
                    .map(|d| d.hidden())
                    .unwrap_or(false)
                {
                    a.last = now;
                    if let Some(w) = web_sys::window() {
                        let _ = w.request_animation_frame(
                            raf2.borrow().as_ref().unwrap().as_ref().unchecked_ref(),
                        );
                    }
                    return;
                }
                let t = if a.reduced_motion {
                    0.0
                } else {
                    ((now - a.start) / 1000.0) as f32
                };
                let dt = ((now - a.last) / 1000.0).clamp(0.0, 0.1);
                a.last = now;
                // Adaptive DPR (round 139): EMA of real frame time;
                // every 60 frames step the cap and reconfigure if it
                // changed (30.6%/55.6% fewer pixels at 1.25/1.0).
                if dt > 0.0 {
                    a.frame_ema_ms = a.frame_ema_ms * 0.95 + dt * 1000.0 * 0.05;
                }
                if a.frames > 0 && a.frames % 60 == 0 {
                    let cap = viz_player::adaptive_dpr_cap(a.dpr_cap, a.frame_ema_ms);
                    if (cap - a.dpr_cap).abs() > f64::EPSILON {
                        a.dpr_cap = cap;
                        if let Some(win) = web_sys::window() {
                            let dpr = win.device_pixel_ratio().clamp(1.0, cap);
                            let mut nw = ((a.css_w as f64 * dpr) as u32).max(1);
                            let mut nh = ((a.css_h as f64 * dpr) as u32).max(1);
                            let scale = (1440.0 / nw.max(nh) as f64).min(1.0);
                            nw = ((nw as f64 * scale) as u32).max(1);
                            nh = ((nh as f64 * scale) as u32).max(1);
                            if nw != a.config.width || nh != a.config.height {
                                a.config.width = nw;
                                a.config.height = nh;
                                let cfg = a.config.clone();
                                a.surface.configure(a.renderer.device(), &cfg);
                            }
                        }
                    }
                }
                // Resize/rotation: recompute DPR-capped size, reconfigure.
                if let Some(win) = web_sys::window() {
                    let cw = win
                        .inner_width()
                        .ok()
                        .and_then(|v| v.as_f64())
                        .unwrap_or(a.css_w as f64) as f32;
                    let ch = win
                        .inner_height()
                        .ok()
                        .and_then(|v| v.as_f64())
                        .unwrap_or(a.css_h as f64) as f32;
                    if (cw - a.css_w).abs() > 1.0 || (ch - a.css_h).abs() > 1.0 {
                        a.css_w = cw.max(1.0);
                        a.css_h = ch.max(1.0);
                        let dpr = win.device_pixel_ratio().clamp(1.0, a.dpr_cap);
                        let mut nw = ((cw as f64 * dpr) as u32).max(1);
                        let mut nh = ((ch as f64 * dpr) as u32).max(1);
                        let scale = (1440.0 / nw.max(nh) as f64).min(1.0);
                        nw = ((nw as f64 * scale) as u32).max(1);
                        nh = ((nh as f64 * scale) as u32).max(1);
                        if nw != a.config.width || nh != a.config.height {
                            a.config.width = nw;
                            a.config.height = nh;
                            let cfg = a.config.clone();
                            a.surface.configure(a.renderer.device(), &cfg);
                        }
                    }
                }
                a.player.tick(dt);
                a.voice_sync();
                if a.saved_step != a.player.step {
                    a.saved_step = a.player.step;
                    if let Some(win) = web_sys::window() {
                        if let Ok(Some(storage)) = win.local_storage() {
                            let key = format!("viz-progress-{}", a.player.lesson.slug);
                            let _ = storage.set_item(&key, &a.player.to_deep_link());
                        }
                    }
                }
                let outputs = a.player.outputs(&a.model);
                if a.model == AnyModel::Turbofan {
                    apply_turbofan_params(&mut a.scene, &outputs);
                }
                match a.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(frame)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                        let view = frame.texture.create_view(&Default::default());
                        let (w, h) = (a.config.width, a.config.height);
                        let theme = a.player.theme;
                        a.renderer
                            .render_to_view(&a.scene, &a.camera, theme, t, w, h, &view);
                        let ppp = w as f32 / a.css_w.max(1.0);
                        a.build_ui();
                        let items = std::mem::take(&mut a.items_cache);
                        a.renderer.render_hud_to_view(&view, &items, w, h, ppp);
                        a.items_cache = items;
                        a.renderer.queue().present(frame);
                        a.frames += 1;
                        // Lag harness (round 125): frame-time telemetry
                        // in the status line so the owner device gate
                        // reads real avg frame ms off the phone screen.
                        if a.frames == 1 {
                            a.frame_t0_ms = web_sys::window()
                                .and_then(|w| w.performance())
                                .map(|p| p.now())
                                .unwrap_or(0.0);
                        }
                        if a.frames == 120 {
                            let now = web_sys::window()
                                .and_then(|w| w.performance())
                                .map(|p| p.now())
                                .unwrap_or(0.0);
                            let avg = (now - a.frame_t0_ms) / 119.0;
                            status(&format!(
                                "قاب / frame avg {avg:.1} ms ({:.0} fps, 120 frames)",
                                1000.0 / avg.max(0.01)
                            ));
                        }
                        if a.frames == 300 {
                            if let Some(el) = web_sys::window()
                                .and_then(|w| w.document())
                                .and_then(|d| d.get_element_by_id("viz-status"))
                            {
                                let _ = el.set_attribute("style", "display:none");
                            }
                        }
                    }
                    wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                        let cfg = a.config.clone();
                        a.surface.configure(a.renderer.device(), &cfg);
                    }
                    other => {
                        if a.frames == 0 {
                            status(&format!("خطا / Surface: {other:?}"));
                        }
                    }
                }
            }
            if let Some(w) = web_sys::window() {
                let _ = w.request_animation_frame(
                    raf2.borrow().as_ref().unwrap().as_ref().unchecked_ref(),
                );
            }
        }) as Box<dyn FnMut()>));
        window.request_animation_frame(raf.borrow().as_ref().unwrap().as_ref().unchecked_ref())?;
        Ok(())
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::start;
