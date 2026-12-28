//! thermodynamics-heat-engine — pure sim model (the Rust equivalent of model.mjs).
//!
//! Rules (references/verification.md):
//! - Pure: same params + t -> same outputs, native and WASM bit-exact.
//! - Reference cases first: record expected outputs from primary sources
//!   or the original lesson, lock them in tests, add held-out inputs.
//! - Outputs drive telemetry, scene and the challenge check; never store
//!   a challenge answer, always evaluate the model.

use std::collections::BTreeMap;
use viz_core::SimModel;

#[derive(Debug, Clone, Copy, Default)]
pub struct Model;

impl SimModel for Model {
    fn evaluate(&self, params: &BTreeMap<String, f64>, _t: f64) -> BTreeMap<String, f64> {
        // TODO: replace with the real model. Until then outputs echo the
        // controls so the lesson chrome is testable end to end.
        let mut out = params.clone();
        if let Some((_, v)) = params.iter().next() {
            out.insert("value".into(), *v);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_case() {
        // TODO: recorded reference values go here, e.g.
        // let out = Model.evaluate(&[("capacity".into(), 4.0)].into(), 0.0);
        // assert_eq!(out["hitRate"], 62.0);
        let out = Model.evaluate(&[("x".into(), 1.0)].into(), 0.0);
        assert_eq!(out["value"], 1.0);
    }
}
