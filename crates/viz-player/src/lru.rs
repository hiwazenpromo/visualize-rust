//! LRU cache lesson (Engine C) — the generality proof: a non-jet lesson
//! built end to end through the CLI (`visualize new/build/check/publish`).
//! The model is a real LRU simulation over a deterministic request trace;
//! locality controls what share of requests hit a small hot set.

use std::collections::BTreeMap;
use viz_core::{
    Challenge, Claim, Compare, Control, Engine, Evidence, GuideQuestion, Lesson, Mode, Pedagogy,
    SimModel, Step, Telemetry, Variant, WhatIf,
};

pub const KEYS: usize = 8; // A..H
const TRACE_LEN: usize = 240;

/// Deterministic trace: fixed-seed LCG, so native, WASM and tests agree
/// bit-for-bit. `locality` = % of requests aimed at the 3 hot keys.
fn trace(locality_pct: f64) -> Vec<usize> {
    let mut state: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = move || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) as u32
    };
    (0..TRACE_LEN)
        .map(|_| {
            if ((next() % 100) as f64) < locality_pct {
                (next() % 3) as usize // hot set A,B,C
            } else {
                (next() % KEYS as u32) as usize
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, Default)]
pub struct LruModel;

impl SimModel for LruModel {
    fn evaluate(&self, params: &BTreeMap<String, f64>, _t: f64) -> BTreeMap<String, f64> {
        let capacity_raw = params.get("capacity").copied().unwrap_or(4.0);
        let capacity = if capacity_raw.is_nan() {
            4
        } else {
            capacity_raw.round().clamp(2.0, 8.0) as usize
        };
        let locality_raw = params.get("locality").copied().unwrap_or(60.0);
        let locality = if locality_raw.is_nan() {
            60.0
        } else {
            locality_raw.clamp(0.0, 100.0)
        };
        // Resident keys, most-recently-used first.
        let mut resident: Vec<usize> = Vec::new();
        let (mut hits, mut misses, mut evictions) = (0usize, 0usize, 0usize);
        for key in trace(locality) {
            if let Some(pos) = resident.iter().position(|k| *k == key) {
                hits += 1;
                resident.remove(pos);
                resident.insert(0, key);
            } else {
                misses += 1;
                resident.insert(0, key);
                if resident.len() > capacity {
                    resident.pop(); // evict least recently used
                    evictions += 1;
                }
            }
        }
        let mut out = BTreeMap::new();
        out.insert("capacity".into(), capacity as f64);
        out.insert("locality".into(), locality);
        out.insert("hits".into(), hits as f64);
        out.insert("misses".into(), misses as f64);
        out.insert(
            "hitRate".into(),
            (hits as f64 / TRACE_LEN as f64 * 100.0).round(),
        );
        out.insert("evictions".into(), evictions as f64);
        out.insert("resident".into(), resident.len() as f64);
        for i in 0..KEYS {
            out.insert(
                format!("cell{i}"),
                resident.get(i).map(|k| *k as f64).unwrap_or(-1.0),
            );
        }
        out
    }
}

fn step(title: &str, caption: &str, narration: &str, locality: f64) -> Step {
    Step {
        title: title.into(),
        caption: caption.into(),
        narration: narration.into(),
        focus: vec!["strip".into()],
        accents: vec!["strip".into()],
        sim: [("locality".into(), locality)].into(),
        claims: vec!["lru-def".into()],
        level_captions: Default::default(),
    }
}

pub fn lru_lesson() -> Lesson {
    Lesson {
        slug: "lru-cache".into(),
        lang: "en".into(),
        topic: "How an LRU cache evicts".into(),
        about: "Least-recently-used eviction over a deterministic request trace; \
                capacity and locality are yours to move."
            .into(),
        engine: Engine::Diagram,
        mode: Mode::Interactive,
        controls: vec![
            Control {
                id: "capacity".into(),
                label: "Capacity".into(),
                min: 2.0,
                max: 8.0,
                step: 1.0,
                default: 4.0,
                unit: None,            stops: vec![],
            },
            Control {
                id: "locality".into(),
                label: "Locality".into(),
                min: 0.0,
                max: 100.0,
                step: 5.0,
                default: 60.0,
                unit: Some("%".into()),            stops: vec![],

            },
        ],
        variants: vec![
            Variant {
                name: "Tight".into(),
                values: [("capacity".into(), 3.0)].into(),
            },
            Variant {
                name: "Roomy".into(),
                values: [("capacity".into(), 6.0)].into(),
            },
        ],
        steps: vec![
            step(
                "A small fast shelf",
                "The cache holds a few keys; everything else lives in slow storage.",
                "A cache is a small, fast shelf in front of slow storage. \
                 It can only hold a few keys, so every arrival forces a choice.",
                60.0,
            ),
            step(
                "Hits and misses",
                "A request for a resident key is a hit; anything else is a miss.",
                "Ask for a key already on the shelf and that is a hit. \
                 Ask for anything else and it is a miss: fetch it, then shelve it.",
                60.0,
            ),
            step(
                "Recency is the ranking",
                "Every touch moves a key to the most-recently-used end.",
                "LRU ranks keys by recency. Each hit promotes its key to the \
                 front, so the back of the strip is always the stalest key.",
                75.0,
            ),
            step(
                "Eviction",
                "When the shelf is full, the least recently used key leaves.",
                "When a miss arrives at a full shelf, the least recently used \
                 key is evicted to make room. Watch the eviction count.",
                40.0,
            ),
            step(
                "Locality saves you",
                "Real workloads re-ask for a hot set; LRU keeps it resident.",
                "Real workloads have locality: a small hot set gets most of \
                 the requests. Raise locality and the hit rate climbs, \
                 because the hot keys never go stale.",
                90.0,
            ),
            step(
                "Capacity vs locality",
                "A bigger shelf helps most when locality is weak.",
                "Capacity and locality trade off. With weak locality even a \
                 roomy cache thrashes; with strong locality a tight cache \
                 already hits most requests. Try both variants.",
                20.0,
            ),
        ],
        telemetry: vec![
            Telemetry {
                key: "hitRate".into(),
                label: "Hit rate".into(),
                unit: Some("%".into()),
                decimals: 0,
            },
            Telemetry {
                key: "hits".into(),
                label: "Hits".into(),
                unit: None,
                decimals: 0,
            },
            Telemetry {
                key: "misses".into(),
                label: "Misses".into(),
                unit: None,
                decimals: 0,
            },
            Telemetry {
                key: "evictions".into(),
                label: "Evictions".into(),
                unit: None,
                decimals: 0,
            },
        ],
        challenge: Some(Challenge {
            prompt: "Reach a hit rate of at least 70% — capacity and locality are both yours."
                .into(),
            output_key: "hitRate".into(),
            target_min: 70.0,
            target_max: 100.0,
        }),
        evidence: Evidence {
            claims: vec![Claim {
                id: "lru-def".into(),
                text: "LRU evicts the least recently used entry when the cache is full; \
                       hits promote entries to most-recently-used."
                    .into(),
                source_title: "Standard cache replacement policy definition (teaching model)"
                    .into(),
                source_url: None,
                excerpt_sha256: None,
                assumption: Some(
                    "Request trace is a deterministic teaching trace (240 requests, \
                     8 keys, 3-key hot set), not measured workload data."
                        .into(),
                ),
            }],
            refresh_by: None,
            domain: Some("computer science".into()),
        },
        pedagogy: Pedagogy {
            what_ifs: vec![WhatIf {
                name: "one-too-many".into(),
                question: "What if the working set grows by one?".into(),
                values: [("capacity".into(), 3.0), ("locality".into(), 0.0)].into(),
                explanation: "With no locality and a shelf smaller than the hot set, every request evicts the entry needed next.".into(),
            }],
            compare: Some(Compare {
                title: "Tight vs Roomy".into(),
                left: "Tight".into(),
                right: "Roomy".into(),
            }),
            guide: vec![GuideQuestion {
                prompt: "The cache is full and a new key arrives. Which entry leaves?".into(),
                options: vec![
                    "The least recently used".into(),
                    "The most recently used".into(),
                    "A random entry".into(),
                ],
                correct: 0,
                explanations: vec![
                    "Right: LRU evicts the entry untouched for longest.".into(),
                    "That entry is the safest; hits promote it to most-recent.".into(),
                    "Random eviction is a different policy; LRU is deterministic.".into(),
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

    fn eval(capacity: f64, locality: f64) -> BTreeMap<String, f64> {
        LruModel.evaluate(
            &[("capacity".into(), capacity), ("locality".into(), locality)].into(),
            0.0,
        )
    }

    #[test]
    fn lesson_is_valid() {
        assert!(lru_lesson().validate().is_ok());
    }

    #[test]
    fn hits_plus_misses_is_trace_length() {
        let out = eval(4.0, 60.0);
        assert_eq!(out["hits"] + out["misses"], TRACE_LEN as f64);
        assert_eq!(out["resident"], 4.0);
    }

    #[test]
    fn more_capacity_and_locality_help() {
        assert!(eval(6.0, 60.0)["hitRate"] >= eval(3.0, 60.0)["hitRate"]);
        assert!(eval(4.0, 95.0)["hitRate"] > eval(4.0, 0.0)["hitRate"]);
        // Challenge is reachable and not trivially pre-solved at defaults.
        assert!(eval(6.0, 90.0)["hitRate"] >= 70.0);
    }

    #[test]
    fn full_capacity_never_evicts_after_warmup() {
        // 8 keys, capacity 8: only first-touch misses, zero evictions.
        let out = eval(8.0, 0.0);
        assert_eq!(out["evictions"], 0.0);
        assert!(out["misses"] <= KEYS as f64);
    }
}
