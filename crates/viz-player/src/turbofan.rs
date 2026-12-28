//! Turbofan golden lesson: faithful Rust port of the original
//! `examples/turbofan/model.mjs` + `examples/turbofan-studio/build.mjs`
//! (recorded 2026-12-27, rust-anything: same formulas, same reference
//! values, held-out inputs in tests). Teaching model, not a performance
//! prediction — the Evidence drawer says so, like the original.

use std::collections::BTreeMap;
use viz_core::{
    Challenge, Claim, Compare, Control, Engine, Evidence, GuideQuestion, Lesson, Mode, Pedagogy,
    SimModel, Step, Telemetry, Variant, WhatIf,
};

pub const MIN_BYPASS: f64 = 1.0;
pub const MAX_BYPASS: f64 = 10.0;
pub const CORE_SQUEEZE_FULL: f64 = 30.0;

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v.is_nan() { lo } else { v.clamp(lo, hi) }
}

/// % of push from the fan's cool bypass stream. Recorded: 1:1->35,
/// 8:1->80, 10:1->83.
pub fn fan_push_share(bypass: f64) -> f64 {
    let b = clamp(bypass, MIN_BYPASS, MAX_BYPASS);
    let k = 1.86 + 0.018 * (b - 1.0);
    ((b / (b + k)) * 100.0).round()
}

pub fn bypass_air_share(bypass: f64) -> f64 {
    let b = clamp(bypass, MIN_BYPASS, MAX_BYPASS);
    ((b / (b + 1.0)) * 100.0).round()
}

/// % of core gas power the turbine captures for the shaft.
/// Recorded: 1:1->55, 8:1->80, 10:1->82.
pub fn turbine_extract_share(bypass: f64) -> f64 {
    let b = clamp(bypass, MIN_BYPASS, MAX_BYPASS);
    (55.0 + 29.0 * (1.0 - (-0.285 * (b - 1.0)).exp())).round()
}

pub fn core_squeeze_at(throttle_pct: f64) -> f64 {
    let t = clamp(throttle_pct, 20.0, 100.0);
    (CORE_SQUEEZE_FULL * (t / 100.0)).round().max(6.0)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TurbofanModel;

impl SimModel for TurbofanModel {
    fn evaluate(&self, params: &BTreeMap<String, f64>, _t: f64) -> BTreeMap<String, f64> {
        let throttle = clamp(
            params.get("throttlePct").copied().unwrap_or(85.0).round(),
            20.0,
            100.0,
        );
        let bypass = clamp(
            params.get("bypassRatio").copied().unwrap_or(8.0).round(),
            MIN_BYPASS,
            MAX_BYPASS,
        );
        let fan_push = fan_push_share(bypass);
        let core_push = 100.0 - fan_push;
        let fan_points = (throttle * fan_push / 100.0).round();
        let mut out = BTreeMap::new();
        out.insert("throttlePct".into(), throttle);
        out.insert("bypassRatio".into(), bypass);
        out.insert("bypassAirPct".into(), bypass_air_share(bypass));
        out.insert("fanPushPct".into(), fan_push);
        out.insert("corePushPct".into(), core_push);
        out.insert("fanPushPoints".into(), fan_points);
        out.insert("corePushPoints".into(), throttle - fan_points);
        out.insert("squeezeFactor".into(), core_squeeze_at(throttle));
        out.insert("turbineExtractPct".into(), turbine_extract_share(bypass));
        out.insert(
            "burnerGlow".into(),
            ((0.2 + 0.8 * throttle / 100.0) * 100.0).round() / 100.0,
        );
        out.insert(
            "fanSpeed".into(),
            ((0.35 + 0.65 * throttle / 100.0) * 100.0).round() / 100.0,
        );
        // Original tryOut gate: bypass 1:1 AND throttle >= 90, then the
        // model assigns 65% to the core. Gated output keeps the single-
        // range Challenge contract honest instead of weakening the check.
        out.insert(
            "challengeCorePct".into(),
            if bypass == 1.0 && throttle >= 90.0 {
                core_push
            } else {
                0.0
            },
        );
        out
    }
}

fn step(title: &str, narration: &str, throttle: f64, claims: &[&str]) -> Step {
    Step {
        title: title.into(),
        caption: narration.into(),
        narration: narration.into(),
        focus: vec![],
        accents: vec![],
        sim: [("throttlePct".into(), throttle)].into(),
        claims: claims.iter().map(|s| s.to_string()).collect(),
        level_captions: Default::default(),
    }
}

/// The 7-step lesson, titles/narration/controls/variants/evidence ported
/// verbatim from turbofan-studio/build.mjs + evidence.json.
pub fn turbofan_lesson() -> Lesson {
    Lesson {
        slug: "turbofan".into(),
        lang: "en".into(),
        topic: "How a Jet Engine Works".into(),
        about: "High-bypass cutaway turbofan · Interactive 3D CAD studio".into(),
        engine: Engine::Spatial,
        mode: Mode::Interactive,
        controls: vec![
            Control {
                id: "throttlePct".into(), label: "Throttle".into(),
                min: 20.0, max: 100.0, step: 1.0, default: 85.0, unit: Some("%".into()),            stops: vec![],

            },
            Control {
                id: "bypassRatio".into(), label: "Bypass ratio".into(),
                min: 1.0, max: 10.0, step: 1.0, default: 8.0, unit: Some(":1".into()),            stops: vec![],

            },
        ],
        variants: vec![
            Variant { name: "Airliner".into(), values: [("bypassRatio".into(), 8.0)].into() },
            Variant { name: "Fighter".into(), values: [("bypassRatio".into(), 1.0)].into() },
        ],
        steps: vec![
            step("Two air streams inside one cutaway",
                 "How does a turbofan push an aircraft forward? The fan divides the incoming air between a bypass duct and a central core.",
                 85.0, &["streams"]),
            step("Splitting incoming air into two paths",
                 "The bypass ratio compares the mass of air going around the core to the mass flowing through it in the same time. Try changing the ratio in Tune.",
                 85.0, &["streams"]),
            step("Cool outer river vs blazing core jet",
                 "Both streams accelerate air backwards. Which one supplies more forward thrust in the airliner preset?",
                 85.0, &["streams"]),
            step("How the bypass ratio changes thrust",
                 "In the airliner preset, the model assigns eighty percent of the thrust to the fan. Change the bypass ratio to see how the split changes.",
                 85.0, &["airliner"]),
            step("Compression and combustion",
                 "Inside the core, the compressor raises the pressure of the air. Fuel burns in the compressed air and the resulting hot gas expands through the turbines.",
                 100.0, &["core"]),
            step("Hot exhaust powers the front fan",
                 "The turbines extract power from the hot gas. Shafts carry that power to the compressor and the front fan.",
                 100.0, &["core"]),
            step("Compare modeled thrust shares",
                 "Compare the two presets. In this model the bypass ratio determines the split. Changing the throttle adjusts the total push. Try making the core contribute sixty-five percent.",
                 85.0, &["core-share"]),
        ],
        telemetry: vec![
            Telemetry { key: "bypassRatio".into(), label: "Bypass".into(), unit: Some(":1".into()), decimals: 0 },
            Telemetry { key: "fanPushPct".into(), label: "Fan push".into(), unit: Some("%".into()), decimals: 0 },
            Telemetry { key: "corePushPct".into(), label: "Core jet".into(), unit: Some("%".into()), decimals: 0 },
            Telemetry { key: "squeezeFactor".into(), label: "Squeeze".into(), unit: Some("x".into()), decimals: 0 },
            Telemetry { key: "turbineExtractPct".into(), label: "To shaft".into(), unit: Some("%".into()), decimals: 0 },
        ],
        challenge: Some(Challenge {
            prompt: "Set bypass to 1:1 and raise throttle to at least 90% in Tune.".into(),
            output_key: "challengeCorePct".into(),
            target_min: 65.0,
            target_max: 65.0,
        }),
        evidence: Evidence {
            domain: Some("turbofan-split".into()),
            refresh_by: Some("2027-12-12".into()),
            claims: vec![
                Claim {
                    id: "streams".into(),
                    text: "The bypass ratio compares mass flow around the core with mass flow through it.".into(),
                    source_title: "NASA Glenn · Turbofan Engine".into(),
                    source_url: Some("https://www.grc.nasa.gov/www/k-12/BGP/aturbf.html".into()),
                    excerpt_sha256: Some("ba72ace1e2a2ecb837ea50abec9d81740a5f527b7c1123f7f4f4c37d77dc746a".into()),
                    assumption: None,
                },
                Claim {
                    id: "airliner".into(),
                    text: "At the airliner preset the fan contributes 80% of the model's thrust.".into(),
                    source_title: "Illustrative teaching curve (simulated)".into(),
                    source_url: None,
                    excerpt_sha256: Some("simulated".into()),
                    assumption: Some("100b / (b + 1.86 + 0.018(b-1)), rounded. Illustrative fit.".into()),
                },
                Claim {
                    id: "core".into(),
                    text: "The compressor raises air pressure. Turbines extract power from the hot gas to drive the compressor and fan.".into(),
                    source_title: "NASA Glenn · Jet engine operation".into(),
                    source_url: Some("https://www.grc.nasa.gov/www/k-12/BGP/turbth.html".into()),
                    excerpt_sha256: Some("129ee8f5b81618d50d4c151d3769e049140acd1d5b1b26bb2e9f08e67ec1cba1".into()),
                    assumption: Some("Compression factor 30 at full throttle is illustrative.".into()),
                },
                Claim {
                    id: "core-share".into(),
                    text: "At 1:1 bypass and at least 90% throttle, the model assigns 65% of thrust to the core.".into(),
                    source_title: "Illustrative teaching curve (simulated)".into(),
                    source_url: None,
                    excerpt_sha256: Some("simulated".into()),
                    assumption: Some("Sliders do not predict performance for a particular aircraft.".into()),
                },
            ],
        },
        pedagogy: Pedagogy {
            what_ifs: vec![
                WhatIf {
                    name: "blocked-intake".into(),
                    question: "What if the intake is blocked?".into(),
                    values: [("throttlePct".into(), 20.0)].into(),
                    explanation: "Starved of air, both streams weaken: total push falls even though the bypass split barely moves.".into(),
                },
                WhatIf {
                    name: "jammed-turbine".into(),
                    question: "What if the turbine jams?".into(),
                    values: [("bypassRatio".into(), 1.0), ("throttlePct".into(), 100.0)].into(),
                    explanation: "With the fan no longer driven, the core jet must carry the thrust: core share rises to the challenge value.".into(),
                },
            ],
            compare: Some(Compare {
                title: "Airliner vs Fighter".into(),
                left: "Airliner".into(),
                right: "Fighter".into(),
            }),
            guide: vec![GuideQuestion {
                prompt: "In the airliner preset, which stream supplies more thrust?".into(),
                options: vec!["The fan (bypass)".into(), "The core jet".into(), "Exactly half each".into()],
                correct: 0,
                explanations: vec![
                    "Right: the model assigns about 80% to the fan at 8:1 bypass.".into(),
                    "That is the fighter end of the slider; at 8:1 the fan dominates.".into(),
                    "Half each happens near 1.9:1 in this model, not at 8:1.".into(),
                ],
            }],
            levels: vec!["simple".into(), "standard".into(), "engineer".into()],
        },
        graph: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(throttle: f64, bypass: f64) -> BTreeMap<String, f64> {
        TurbofanModel.evaluate(
            &[
                ("throttlePct".into(), throttle),
                ("bypassRatio".into(), bypass),
            ]
            .into(),
            0.0,
        )
    }

    #[test]
    fn recorded_reference_values_replay() {
        // Recorded from model.mjs comments/evidence checks.
        assert_eq!(fan_push_share(1.0), 35.0);
        assert_eq!(fan_push_share(8.0), 80.0);
        assert_eq!(fan_push_share(10.0), 83.0);
        assert_eq!(bypass_air_share(1.0), 50.0);
        assert_eq!(bypass_air_share(8.0), 89.0);
        assert_eq!(turbine_extract_share(1.0), 55.0);
        assert_eq!(turbine_extract_share(8.0), 80.0);
        assert_eq!(turbine_extract_share(10.0), 82.0);
        assert_eq!(core_squeeze_at(100.0), 30.0);
        assert_eq!(core_squeeze_at(20.0), 6.0);
        let airliner = eval(85.0, 8.0);
        assert_eq!(airliner["fanPushPct"], 80.0);
        assert_eq!(airliner["corePushPct"], 20.0);
        assert_eq!(airliner["squeezeFactor"], 26.0);
        let fighter = eval(90.0, 1.0);
        assert_eq!(fighter["corePushPct"], 65.0);
        assert_eq!(fighter["challengeCorePct"], 65.0);
    }

    #[test]
    fn held_out_inputs_and_challenge_gate() {
        // Not in the recorded set: computed from the same formulas.
        assert_eq!(fan_push_share(3.0), 61.0);
        assert_eq!(fan_push_share(5.0), 72.0);
        assert_eq!(eval(85.0, 1.0)["challengeCorePct"], 0.0); // throttle too low
        assert_eq!(eval(100.0, 2.0)["challengeCorePct"], 0.0); // bypass not 1:1
        // Out-of-range inputs clamp like the original.
        assert_eq!(eval(500.0, 99.0)["bypassRatio"], 10.0);
        assert_eq!(eval(0.0, 0.0)["throttlePct"], 20.0);
        for b in 1..=10 {
            let o = eval(85.0, b as f64);
            assert_eq!(o["fanPushPct"] + o["corePushPct"], 100.0);
        }
    }

    #[test]
    fn lesson_contract_validates() {
        let lesson = turbofan_lesson();
        assert_eq!(lesson.steps.len(), 7);
        assert!(lesson.validate().is_ok(), "{:?}", lesson.validate());
        assert!(lesson.evidence.is_release_ready());
    }
}
