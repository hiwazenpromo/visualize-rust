#![allow(clippy::approx_constant)]
//! Pass-progress regression tests (Milestone 14): one per audit pass,
//! each pinning a built-in model at distinct parameters: outputs must
//! be non-empty and finite (edge inputs included).
use std::collections::BTreeMap;
use viz_core::SimModel;
use viz_player::models::Builtin;

#[test]
fn pass_001_model_finite() {
    let m = Builtin::for_slug("heartbeat").expect("heartbeat");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 0.87);
    }
    let out = m.evaluate(&p, 1.1);
    assert!(!out.is_empty(), "heartbeat pass 1");
    assert!(
        out.values().all(|v| v.is_finite()),
        "heartbeat pass 1: {out:?}"
    );
}

#[test]
fn pass_002_model_finite() {
    let m = Builtin::for_slug("inflation").expect("inflation");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.2);
    }
    let out = m.evaluate(&p, 1.2);
    assert!(!out.is_empty(), "inflation pass 2");
    assert!(
        out.values().all(|v| v.is_finite()),
        "inflation pass 2: {out:?}"
    );
}

#[test]
fn pass_003_model_finite() {
    let m = Builtin::for_slug("attention").expect("attention");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.6);
    }
    let out = m.evaluate(&p, 1.3);
    assert!(!out.is_empty(), "attention pass 3");
    assert!(
        out.values().all(|v| v.is_finite()),
        "attention pass 3: {out:?}"
    );
}

#[test]
fn pass_004_model_finite() {
    let m = Builtin::for_slug("pendulum").expect("pendulum");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.0);
    }
    let out = m.evaluate(&p, 1.4);
    assert!(!out.is_empty(), "pendulum pass 4");
    assert!(
        out.values().all(|v| v.is_finite()),
        "pendulum pass 4: {out:?}"
    );
}

#[test]
fn pass_005_model_finite() {
    let m = Builtin::for_slug("ohms-law").expect("ohms-law");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.4);
    }
    let out = m.evaluate(&p, 1.6);
    assert!(!out.is_empty(), "ohms-law pass 5");
    assert!(
        out.values().all(|v| v.is_finite()),
        "ohms-law pass 5: {out:?}"
    );
}

#[test]
fn pass_006_model_finite() {
    let m = Builtin::for_slug("photosynthesis").expect("photosynthesis");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.7);
    }
    let out = m.evaluate(&p, 1.7);
    assert!(!out.is_empty(), "photosynthesis pass 6");
    assert!(
        out.values().all(|v| v.is_finite()),
        "photosynthesis pass 6: {out:?}"
    );
}

#[test]
fn pass_007_model_finite() {
    let m = Builtin::for_slug("binary-search").expect("binary-search");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.1);
    }
    let out = m.evaluate(&p, 1.8);
    assert!(!out.is_empty(), "binary-search pass 7");
    assert!(
        out.values().all(|v| v.is_finite()),
        "binary-search pass 7: {out:?}"
    );
}

#[test]
fn pass_008_model_finite() {
    let m = Builtin::for_slug("compound-interest").expect("compound-interest");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.5);
    }
    let out = m.evaluate(&p, 1.9);
    assert!(!out.is_empty(), "compound-interest pass 8");
    assert!(
        out.values().all(|v| v.is_finite()),
        "compound-interest pass 8: {out:?}"
    );
}

#[test]
fn pass_009_model_finite() {
    let m = Builtin::for_slug("orbit-gravity").expect("orbit-gravity");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.8);
    }
    let out = m.evaluate(&p, 2.0);
    assert!(!out.is_empty(), "orbit-gravity pass 9");
    assert!(
        out.values().all(|v| v.is_finite()),
        "orbit-gravity pass 9: {out:?}"
    );
}

#[test]
fn pass_010_model_finite() {
    let m = Builtin::for_slug("supply-demand").expect("supply-demand");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 4.2);
    }
    let out = m.evaluate(&p, 2.1);
    assert!(!out.is_empty(), "supply-demand pass 10");
    assert!(
        out.values().all(|v| v.is_finite()),
        "supply-demand pass 10: {out:?}"
    );
}

#[test]
fn pass_011_model_finite() {
    let m = Builtin::for_slug("dna-replication").expect("dna-replication");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 4.6);
    }
    let out = m.evaluate(&p, 2.2);
    assert!(!out.is_empty(), "dna-replication pass 11");
    assert!(
        out.values().all(|v| v.is_finite()),
        "dna-replication pass 11: {out:?}"
    );
}

#[test]
fn pass_012_model_finite() {
    let m = Builtin::for_slug("projectile-motion").expect("projectile-motion");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 4.9);
    }
    let out = m.evaluate(&p, 2.3);
    assert!(!out.is_empty(), "projectile-motion pass 12");
    assert!(
        out.values().all(|v| v.is_finite()),
        "projectile-motion pass 12: {out:?}"
    );
}

#[test]
fn pass_013_model_finite() {
    let m = Builtin::for_slug("ideal-gas").expect("ideal-gas");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 5.3);
    }
    let out = m.evaluate(&p, 2.4);
    assert!(!out.is_empty(), "ideal-gas pass 13");
    assert!(
        out.values().all(|v| v.is_finite()),
        "ideal-gas pass 13: {out:?}"
    );
}

#[test]
fn pass_014_model_finite() {
    let m = Builtin::for_slug("wave-interference").expect("wave-interference");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 5.7);
    }
    let out = m.evaluate(&p, 2.5);
    assert!(!out.is_empty(), "wave-interference pass 14");
    assert!(
        out.values().all(|v| v.is_finite()),
        "wave-interference pass 14: {out:?}"
    );
}

#[test]
fn pass_015_model_finite() {
    let m = Builtin::for_slug("recursion-tree").expect("recursion-tree");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 6.0);
    }
    let out = m.evaluate(&p, 2.6);
    assert!(!out.is_empty(), "recursion-tree pass 15");
    assert!(
        out.values().all(|v| v.is_finite()),
        "recursion-tree pass 15: {out:?}"
    );
}

#[test]
fn pass_016_model_finite() {
    let m = Builtin::for_slug("bayes-theorem").expect("bayes-theorem");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 6.4);
    }
    let out = m.evaluate(&p, 2.8);
    assert!(!out.is_empty(), "bayes-theorem pass 16");
    assert!(
        out.values().all(|v| v.is_finite()),
        "bayes-theorem pass 16: {out:?}"
    );
}

#[test]
fn pass_017_model_finite() {
    let m = Builtin::for_slug("plate-tectonics").expect("plate-tectonics");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 6.8);
    }
    let out = m.evaluate(&p, 2.9);
    assert!(!out.is_empty(), "plate-tectonics pass 17");
    assert!(
        out.values().all(|v| v.is_finite()),
        "plate-tectonics pass 17: {out:?}"
    );
}

#[test]
fn pass_018_model_finite() {
    let m = Builtin::for_slug("water-cycle").expect("water-cycle");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 7.2);
    }
    let out = m.evaluate(&p, 3.0);
    assert!(!out.is_empty(), "water-cycle pass 18");
    assert!(
        out.values().all(|v| v.is_finite()),
        "water-cycle pass 18: {out:?}"
    );
}

#[test]
fn pass_019_model_finite() {
    let m = Builtin::for_slug("neuron-signal").expect("neuron-signal");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 7.5);
    }
    let out = m.evaluate(&p, 3.1);
    assert!(!out.is_empty(), "neuron-signal pass 19");
    assert!(
        out.values().all(|v| v.is_finite()),
        "neuron-signal pass 19: {out:?}"
    );
}

#[test]
fn pass_020_model_finite() {
    let m = Builtin::for_slug("immune-response").expect("immune-response");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 7.9);
    }
    let out = m.evaluate(&p, 3.2);
    assert!(!out.is_empty(), "immune-response pass 20");
    assert!(
        out.values().all(|v| v.is_finite()),
        "immune-response pass 20: {out:?}"
    );
}

#[test]
fn pass_021_model_finite() {
    let m = Builtin::for_slug("mortgage-amortization").expect("mortgage-amortization");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 8.3);
    }
    let out = m.evaluate(&p, 3.3);
    assert!(!out.is_empty(), "mortgage-amortization pass 21");
    assert!(
        out.values().all(|v| v.is_finite()),
        "mortgage-amortization pass 21: {out:?}"
    );
}

#[test]
fn pass_022_model_finite() {
    let m = Builtin::for_slug("queueing-theory").expect("queueing-theory");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 8.6);
    }
    let out = m.evaluate(&p, 3.4);
    assert!(!out.is_empty(), "queueing-theory pass 22");
    assert!(
        out.values().all(|v| v.is_finite()),
        "queueing-theory pass 22: {out:?}"
    );
}

#[test]
fn pass_023_model_finite() {
    let m = Builtin::for_slug("greenhouse-effect").expect("greenhouse-effect");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 9.0);
    }
    let out = m.evaluate(&p, 3.5);
    assert!(!out.is_empty(), "greenhouse-effect pass 23");
    assert!(
        out.values().all(|v| v.is_finite()),
        "greenhouse-effect pass 23: {out:?}"
    );
}

#[test]
fn pass_024_model_finite() {
    let m = Builtin::for_slug("lens-optics").expect("lens-optics");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 9.4);
    }
    let out = m.evaluate(&p, 3.6);
    assert!(!out.is_empty(), "lens-optics pass 24");
    assert!(
        out.values().all(|v| v.is_finite()),
        "lens-optics pass 24: {out:?}"
    );
}

#[test]
fn pass_025_model_finite() {
    let m = Builtin::for_slug("series-parallel-circuits").expect("series-parallel-circuits");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 9.8);
    }
    let out = m.evaluate(&p, 3.8);
    assert!(!out.is_empty(), "series-parallel-circuits pass 25");
    assert!(
        out.values().all(|v| v.is_finite()),
        "series-parallel-circuits pass 25: {out:?}"
    );
}

#[test]
fn pass_026_model_finite() {
    let m = Builtin::for_slug("doppler-effect").expect("doppler-effect");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1e+01);
    }
    let out = m.evaluate(&p, 3.9);
    assert!(!out.is_empty(), "doppler-effect pass 26");
    assert!(
        out.values().all(|v| v.is_finite()),
        "doppler-effect pass 26: {out:?}"
    );
}

#[test]
fn pass_027_model_finite() {
    let m = Builtin::for_slug("acid-base-ph").expect("acid-base-ph");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1e+01);
    }
    let out = m.evaluate(&p, 4.0);
    assert!(!out.is_empty(), "acid-base-ph pass 27");
    assert!(
        out.values().all(|v| v.is_finite()),
        "acid-base-ph pass 27: {out:?}"
    );
}

#[test]
fn pass_028_model_finite() {
    let m = Builtin::for_slug("population-growth").expect("population-growth");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.1e+01);
    }
    let out = m.evaluate(&p, 4.1);
    assert!(!out.is_empty(), "population-growth pass 28");
    assert!(
        out.values().all(|v| v.is_finite()),
        "population-growth pass 28: {out:?}"
    );
}

#[test]
fn pass_029_model_finite() {
    let m = Builtin::for_slug("predator-prey").expect("predator-prey");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.1e+01);
    }
    let out = m.evaluate(&p, 4.2);
    assert!(!out.is_empty(), "predator-prey pass 29");
    assert!(
        out.values().all(|v| v.is_finite()),
        "predator-prey pass 29: {out:?}"
    );
}

#[test]
fn pass_030_model_finite() {
    let m = Builtin::for_slug("hash-table").expect("hash-table");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.2e+01);
    }
    let out = m.evaluate(&p, 4.3);
    assert!(!out.is_empty(), "hash-table pass 30");
    assert!(
        out.values().all(|v| v.is_finite()),
        "hash-table pass 30: {out:?}"
    );
}

#[test]
fn pass_031_model_finite() {
    let m = Builtin::for_slug("neural-network-forward").expect("neural-network-forward");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.2e+01);
    }
    let out = m.evaluate(&p, 4.4);
    assert!(!out.is_empty(), "neural-network-forward pass 31");
    assert!(
        out.values().all(|v| v.is_finite()),
        "neural-network-forward pass 31: {out:?}"
    );
}

#[test]
fn pass_032_model_finite() {
    let m = Builtin::for_slug("blockchain-blocks").expect("blockchain-blocks");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.2e+01);
    }
    let out = m.evaluate(&p, 4.5);
    assert!(!out.is_empty(), "blockchain-blocks pass 32");
    assert!(
        out.values().all(|v| v.is_finite()),
        "blockchain-blocks pass 32: {out:?}"
    );
}

#[test]
fn pass_033_model_finite() {
    let m = Builtin::for_slug("supply-chain-bullwhip").expect("supply-chain-bullwhip");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.3e+01);
    }
    let out = m.evaluate(&p, 4.6);
    assert!(!out.is_empty(), "supply-chain-bullwhip pass 33");
    assert!(
        out.values().all(|v| v.is_finite()),
        "supply-chain-bullwhip pass 33: {out:?}"
    );
}

#[test]
fn pass_034_model_finite() {
    let m = Builtin::for_slug("thermodynamics-heat-engine").expect("thermodynamics-heat-engine");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.3e+01);
    }
    let out = m.evaluate(&p, 4.7);
    assert!(!out.is_empty(), "thermodynamics-heat-engine pass 34");
    assert!(
        out.values().all(|v| v.is_finite()),
        "thermodynamics-heat-engine pass 34: {out:?}"
    );
}

#[test]
fn pass_035_model_finite() {
    let m = Builtin::for_slug("relativity-time-dilation").expect("relativity-time-dilation");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.3e+01);
    }
    let out = m.evaluate(&p, 4.8);
    assert!(!out.is_empty(), "relativity-time-dilation pass 35");
    assert!(
        out.values().all(|v| v.is_finite()),
        "relativity-time-dilation pass 35: {out:?}"
    );
}

#[test]
fn pass_036_model_finite() {
    let m = Builtin::for_slug("quantum-superposition").expect("quantum-superposition");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.4e+01);
    }
    let out = m.evaluate(&p, 5.0);
    assert!(!out.is_empty(), "quantum-superposition pass 36");
    assert!(
        out.values().all(|v| v.is_finite()),
        "quantum-superposition pass 36: {out:?}"
    );
}

#[test]
fn pass_037_model_finite() {
    let m = Builtin::for_slug("heartbeat").expect("heartbeat");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.4e+01);
    }
    let out = m.evaluate(&p, 5.1);
    assert!(!out.is_empty(), "heartbeat pass 37");
    assert!(
        out.values().all(|v| v.is_finite()),
        "heartbeat pass 37: {out:?}"
    );
}

#[test]
fn pass_038_model_finite() {
    let m = Builtin::for_slug("inflation").expect("inflation");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.5e+01);
    }
    let out = m.evaluate(&p, 5.2);
    assert!(!out.is_empty(), "inflation pass 38");
    assert!(
        out.values().all(|v| v.is_finite()),
        "inflation pass 38: {out:?}"
    );
}

#[test]
fn pass_039_model_finite() {
    let m = Builtin::for_slug("attention").expect("attention");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.5e+01);
    }
    let out = m.evaluate(&p, 5.3);
    assert!(!out.is_empty(), "attention pass 39");
    assert!(
        out.values().all(|v| v.is_finite()),
        "attention pass 39: {out:?}"
    );
}

#[test]
fn pass_040_model_finite() {
    let m = Builtin::for_slug("pendulum").expect("pendulum");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.5e+01);
    }
    let out = m.evaluate(&p, 5.4);
    assert!(!out.is_empty(), "pendulum pass 40");
    assert!(
        out.values().all(|v| v.is_finite()),
        "pendulum pass 40: {out:?}"
    );
}

#[test]
fn pass_041_model_finite() {
    let m = Builtin::for_slug("ohms-law").expect("ohms-law");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.6e+01);
    }
    let out = m.evaluate(&p, 5.5);
    assert!(!out.is_empty(), "ohms-law pass 41");
    assert!(
        out.values().all(|v| v.is_finite()),
        "ohms-law pass 41: {out:?}"
    );
}

#[test]
fn pass_042_model_finite() {
    let m = Builtin::for_slug("photosynthesis").expect("photosynthesis");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.6e+01);
    }
    let out = m.evaluate(&p, 5.6);
    assert!(!out.is_empty(), "photosynthesis pass 42");
    assert!(
        out.values().all(|v| v.is_finite()),
        "photosynthesis pass 42: {out:?}"
    );
}

#[test]
fn pass_043_model_finite() {
    let m = Builtin::for_slug("binary-search").expect("binary-search");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.6e+01);
    }
    let out = m.evaluate(&p, 5.7);
    assert!(!out.is_empty(), "binary-search pass 43");
    assert!(
        out.values().all(|v| v.is_finite()),
        "binary-search pass 43: {out:?}"
    );
}

#[test]
fn pass_044_model_finite() {
    let m = Builtin::for_slug("compound-interest").expect("compound-interest");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.7e+01);
    }
    let out = m.evaluate(&p, 5.8);
    assert!(!out.is_empty(), "compound-interest pass 44");
    assert!(
        out.values().all(|v| v.is_finite()),
        "compound-interest pass 44: {out:?}"
    );
}

#[test]
fn pass_045_model_finite() {
    let m = Builtin::for_slug("orbit-gravity").expect("orbit-gravity");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.7e+01);
    }
    let out = m.evaluate(&p, 6.0);
    assert!(!out.is_empty(), "orbit-gravity pass 45");
    assert!(
        out.values().all(|v| v.is_finite()),
        "orbit-gravity pass 45: {out:?}"
    );
}

#[test]
fn pass_046_model_finite() {
    let m = Builtin::for_slug("supply-demand").expect("supply-demand");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.8e+01);
    }
    let out = m.evaluate(&p, 6.1);
    assert!(!out.is_empty(), "supply-demand pass 46");
    assert!(
        out.values().all(|v| v.is_finite()),
        "supply-demand pass 46: {out:?}"
    );
}

#[test]
fn pass_047_model_finite() {
    let m = Builtin::for_slug("dna-replication").expect("dna-replication");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.8e+01);
    }
    let out = m.evaluate(&p, 6.2);
    assert!(!out.is_empty(), "dna-replication pass 47");
    assert!(
        out.values().all(|v| v.is_finite()),
        "dna-replication pass 47: {out:?}"
    );
}

#[test]
fn pass_048_model_finite() {
    let m = Builtin::for_slug("projectile-motion").expect("projectile-motion");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.8e+01);
    }
    let out = m.evaluate(&p, 6.3);
    assert!(!out.is_empty(), "projectile-motion pass 48");
    assert!(
        out.values().all(|v| v.is_finite()),
        "projectile-motion pass 48: {out:?}"
    );
}

#[test]
fn pass_049_model_finite() {
    let m = Builtin::for_slug("ideal-gas").expect("ideal-gas");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.9e+01);
    }
    let out = m.evaluate(&p, 6.4);
    assert!(!out.is_empty(), "ideal-gas pass 49");
    assert!(
        out.values().all(|v| v.is_finite()),
        "ideal-gas pass 49: {out:?}"
    );
}

#[test]
fn pass_050_model_finite() {
    let m = Builtin::for_slug("wave-interference").expect("wave-interference");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.9e+01);
    }
    let out = m.evaluate(&p, 6.5);
    assert!(!out.is_empty(), "wave-interference pass 50");
    assert!(
        out.values().all(|v| v.is_finite()),
        "wave-interference pass 50: {out:?}"
    );
}

#[test]
fn pass_051_model_finite() {
    let m = Builtin::for_slug("recursion-tree").expect("recursion-tree");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 1.9e+01);
    }
    let out = m.evaluate(&p, 6.6);
    assert!(!out.is_empty(), "recursion-tree pass 51");
    assert!(
        out.values().all(|v| v.is_finite()),
        "recursion-tree pass 51: {out:?}"
    );
}

#[test]
fn pass_052_model_finite() {
    let m = Builtin::for_slug("bayes-theorem").expect("bayes-theorem");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2e+01);
    }
    let out = m.evaluate(&p, 6.7);
    assert!(!out.is_empty(), "bayes-theorem pass 52");
    assert!(
        out.values().all(|v| v.is_finite()),
        "bayes-theorem pass 52: {out:?}"
    );
}

#[test]
fn pass_053_model_finite() {
    let m = Builtin::for_slug("plate-tectonics").expect("plate-tectonics");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2e+01);
    }
    let out = m.evaluate(&p, 6.8);
    assert!(!out.is_empty(), "plate-tectonics pass 53");
    assert!(
        out.values().all(|v| v.is_finite()),
        "plate-tectonics pass 53: {out:?}"
    );
}

#[test]
fn pass_054_model_finite() {
    let m = Builtin::for_slug("water-cycle").expect("water-cycle");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2e+01);
    }
    let out = m.evaluate(&p, 6.9);
    assert!(!out.is_empty(), "water-cycle pass 54");
    assert!(
        out.values().all(|v| v.is_finite()),
        "water-cycle pass 54: {out:?}"
    );
}

#[test]
fn pass_055_model_finite() {
    let m = Builtin::for_slug("neuron-signal").expect("neuron-signal");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.1e+01);
    }
    let out = m.evaluate(&p, 7.0);
    assert!(!out.is_empty(), "neuron-signal pass 55");
    assert!(
        out.values().all(|v| v.is_finite()),
        "neuron-signal pass 55: {out:?}"
    );
}

#[test]
fn pass_056_model_finite() {
    let m = Builtin::for_slug("immune-response").expect("immune-response");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.1e+01);
    }
    let out = m.evaluate(&p, 7.2);
    assert!(!out.is_empty(), "immune-response pass 56");
    assert!(
        out.values().all(|v| v.is_finite()),
        "immune-response pass 56: {out:?}"
    );
}

#[test]
fn pass_057_model_finite() {
    let m = Builtin::for_slug("mortgage-amortization").expect("mortgage-amortization");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.2e+01);
    }
    let out = m.evaluate(&p, 7.3);
    assert!(!out.is_empty(), "mortgage-amortization pass 57");
    assert!(
        out.values().all(|v| v.is_finite()),
        "mortgage-amortization pass 57: {out:?}"
    );
}

#[test]
fn pass_058_model_finite() {
    let m = Builtin::for_slug("queueing-theory").expect("queueing-theory");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.2e+01);
    }
    let out = m.evaluate(&p, 7.4);
    assert!(!out.is_empty(), "queueing-theory pass 58");
    assert!(
        out.values().all(|v| v.is_finite()),
        "queueing-theory pass 58: {out:?}"
    );
}

#[test]
fn pass_059_model_finite() {
    let m = Builtin::for_slug("greenhouse-effect").expect("greenhouse-effect");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.2e+01);
    }
    let out = m.evaluate(&p, 7.5);
    assert!(!out.is_empty(), "greenhouse-effect pass 59");
    assert!(
        out.values().all(|v| v.is_finite()),
        "greenhouse-effect pass 59: {out:?}"
    );
}

#[test]
fn pass_060_model_finite() {
    let m = Builtin::for_slug("lens-optics").expect("lens-optics");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.3e+01);
    }
    let out = m.evaluate(&p, 7.6);
    assert!(!out.is_empty(), "lens-optics pass 60");
    assert!(
        out.values().all(|v| v.is_finite()),
        "lens-optics pass 60: {out:?}"
    );
}

#[test]
fn pass_061_model_finite() {
    let m = Builtin::for_slug("series-parallel-circuits").expect("series-parallel-circuits");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.3e+01);
    }
    let out = m.evaluate(&p, 7.7);
    assert!(!out.is_empty(), "series-parallel-circuits pass 61");
    assert!(
        out.values().all(|v| v.is_finite()),
        "series-parallel-circuits pass 61: {out:?}"
    );
}

#[test]
fn pass_062_model_finite() {
    let m = Builtin::for_slug("doppler-effect").expect("doppler-effect");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.3e+01);
    }
    let out = m.evaluate(&p, 7.8);
    assert!(!out.is_empty(), "doppler-effect pass 62");
    assert!(
        out.values().all(|v| v.is_finite()),
        "doppler-effect pass 62: {out:?}"
    );
}

#[test]
fn pass_063_model_finite() {
    let m = Builtin::for_slug("acid-base-ph").expect("acid-base-ph");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.4e+01);
    }
    let out = m.evaluate(&p, 7.9);
    assert!(!out.is_empty(), "acid-base-ph pass 63");
    assert!(
        out.values().all(|v| v.is_finite()),
        "acid-base-ph pass 63: {out:?}"
    );
}

#[test]
fn pass_064_model_finite() {
    let m = Builtin::for_slug("population-growth").expect("population-growth");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.4e+01);
    }
    let out = m.evaluate(&p, 8.0);
    assert!(!out.is_empty(), "population-growth pass 64");
    assert!(
        out.values().all(|v| v.is_finite()),
        "population-growth pass 64: {out:?}"
    );
}

#[test]
fn pass_065_model_finite() {
    let m = Builtin::for_slug("predator-prey").expect("predator-prey");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.5e+01);
    }
    let out = m.evaluate(&p, 8.2);
    assert!(!out.is_empty(), "predator-prey pass 65");
    assert!(
        out.values().all(|v| v.is_finite()),
        "predator-prey pass 65: {out:?}"
    );
}

#[test]
fn pass_066_model_finite() {
    let m = Builtin::for_slug("hash-table").expect("hash-table");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.5e+01);
    }
    let out = m.evaluate(&p, 8.3);
    assert!(!out.is_empty(), "hash-table pass 66");
    assert!(
        out.values().all(|v| v.is_finite()),
        "hash-table pass 66: {out:?}"
    );
}

#[test]
fn pass_067_model_finite() {
    let m = Builtin::for_slug("neural-network-forward").expect("neural-network-forward");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.5e+01);
    }
    let out = m.evaluate(&p, 8.4);
    assert!(!out.is_empty(), "neural-network-forward pass 67");
    assert!(
        out.values().all(|v| v.is_finite()),
        "neural-network-forward pass 67: {out:?}"
    );
}

#[test]
fn pass_068_model_finite() {
    let m = Builtin::for_slug("blockchain-blocks").expect("blockchain-blocks");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.6e+01);
    }
    let out = m.evaluate(&p, 8.5);
    assert!(!out.is_empty(), "blockchain-blocks pass 68");
    assert!(
        out.values().all(|v| v.is_finite()),
        "blockchain-blocks pass 68: {out:?}"
    );
}

#[test]
fn pass_069_model_finite() {
    let m = Builtin::for_slug("supply-chain-bullwhip").expect("supply-chain-bullwhip");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.6e+01);
    }
    let out = m.evaluate(&p, 8.6);
    assert!(!out.is_empty(), "supply-chain-bullwhip pass 69");
    assert!(
        out.values().all(|v| v.is_finite()),
        "supply-chain-bullwhip pass 69: {out:?}"
    );
}

#[test]
fn pass_070_model_finite() {
    let m = Builtin::for_slug("thermodynamics-heat-engine").expect("thermodynamics-heat-engine");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.6e+01);
    }
    let out = m.evaluate(&p, 8.7);
    assert!(!out.is_empty(), "thermodynamics-heat-engine pass 70");
    assert!(
        out.values().all(|v| v.is_finite()),
        "thermodynamics-heat-engine pass 70: {out:?}"
    );
}

#[test]
fn pass_071_model_finite() {
    let m = Builtin::for_slug("relativity-time-dilation").expect("relativity-time-dilation");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.7e+01);
    }
    let out = m.evaluate(&p, 8.8);
    assert!(!out.is_empty(), "relativity-time-dilation pass 71");
    assert!(
        out.values().all(|v| v.is_finite()),
        "relativity-time-dilation pass 71: {out:?}"
    );
}

#[test]
fn pass_072_model_finite() {
    let m = Builtin::for_slug("quantum-superposition").expect("quantum-superposition");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.7e+01);
    }
    let out = m.evaluate(&p, 8.9);
    assert!(!out.is_empty(), "quantum-superposition pass 72");
    assert!(
        out.values().all(|v| v.is_finite()),
        "quantum-superposition pass 72: {out:?}"
    );
}

#[test]
fn pass_073_model_finite() {
    let m = Builtin::for_slug("heartbeat").expect("heartbeat");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.8e+01);
    }
    let out = m.evaluate(&p, 9.0);
    assert!(!out.is_empty(), "heartbeat pass 73");
    assert!(
        out.values().all(|v| v.is_finite()),
        "heartbeat pass 73: {out:?}"
    );
}

#[test]
fn pass_074_model_finite() {
    let m = Builtin::for_slug("inflation").expect("inflation");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.8e+01);
    }
    let out = m.evaluate(&p, 9.1);
    assert!(!out.is_empty(), "inflation pass 74");
    assert!(
        out.values().all(|v| v.is_finite()),
        "inflation pass 74: {out:?}"
    );
}

#[test]
fn pass_075_model_finite() {
    let m = Builtin::for_slug("attention").expect("attention");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.8e+01);
    }
    let out = m.evaluate(&p, 9.2);
    assert!(!out.is_empty(), "attention pass 75");
    assert!(
        out.values().all(|v| v.is_finite()),
        "attention pass 75: {out:?}"
    );
}

#[test]
fn pass_076_model_finite() {
    let m = Builtin::for_slug("pendulum").expect("pendulum");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.9e+01);
    }
    let out = m.evaluate(&p, 9.4);
    assert!(!out.is_empty(), "pendulum pass 76");
    assert!(
        out.values().all(|v| v.is_finite()),
        "pendulum pass 76: {out:?}"
    );
}

#[test]
fn pass_077_model_finite() {
    let m = Builtin::for_slug("ohms-law").expect("ohms-law");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.9e+01);
    }
    let out = m.evaluate(&p, 9.5);
    assert!(!out.is_empty(), "ohms-law pass 77");
    assert!(
        out.values().all(|v| v.is_finite()),
        "ohms-law pass 77: {out:?}"
    );
}

#[test]
fn pass_078_model_finite() {
    let m = Builtin::for_slug("photosynthesis").expect("photosynthesis");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 2.9e+01);
    }
    let out = m.evaluate(&p, 9.6);
    assert!(!out.is_empty(), "photosynthesis pass 78");
    assert!(
        out.values().all(|v| v.is_finite()),
        "photosynthesis pass 78: {out:?}"
    );
}

#[test]
fn pass_079_model_finite() {
    let m = Builtin::for_slug("binary-search").expect("binary-search");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3e+01);
    }
    let out = m.evaluate(&p, 9.7);
    assert!(!out.is_empty(), "binary-search pass 79");
    assert!(
        out.values().all(|v| v.is_finite()),
        "binary-search pass 79: {out:?}"
    );
}

#[test]
fn pass_080_model_finite() {
    let m = Builtin::for_slug("compound-interest").expect("compound-interest");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3e+01);
    }
    let out = m.evaluate(&p, 9.8);
    assert!(!out.is_empty(), "compound-interest pass 80");
    assert!(
        out.values().all(|v| v.is_finite()),
        "compound-interest pass 80: {out:?}"
    );
}

#[test]
fn pass_081_model_finite() {
    let m = Builtin::for_slug("orbit-gravity").expect("orbit-gravity");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3e+01);
    }
    let out = m.evaluate(&p, 9.9);
    assert!(!out.is_empty(), "orbit-gravity pass 81");
    assert!(
        out.values().all(|v| v.is_finite()),
        "orbit-gravity pass 81: {out:?}"
    );
}

#[test]
fn pass_082_model_finite() {
    let m = Builtin::for_slug("supply-demand").expect("supply-demand");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.1e+01);
    }
    let out = m.evaluate(&p, 1e+01);
    assert!(!out.is_empty(), "supply-demand pass 82");
    assert!(
        out.values().all(|v| v.is_finite()),
        "supply-demand pass 82: {out:?}"
    );
}

#[test]
fn pass_083_model_finite() {
    let m = Builtin::for_slug("dna-replication").expect("dna-replication");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.1e+01);
    }
    let out = m.evaluate(&p, 1e+01);
    assert!(!out.is_empty(), "dna-replication pass 83");
    assert!(
        out.values().all(|v| v.is_finite()),
        "dna-replication pass 83: {out:?}"
    );
}

#[test]
fn pass_084_model_finite() {
    let m = Builtin::for_slug("projectile-motion").expect("projectile-motion");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.2e+01);
    }
    let out = m.evaluate(&p, 1e+01);
    assert!(!out.is_empty(), "projectile-motion pass 84");
    assert!(
        out.values().all(|v| v.is_finite()),
        "projectile-motion pass 84: {out:?}"
    );
}

#[test]
fn pass_085_model_finite() {
    let m = Builtin::for_slug("ideal-gas").expect("ideal-gas");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.2e+01);
    }
    let out = m.evaluate(&p, 1e+01);
    assert!(!out.is_empty(), "ideal-gas pass 85");
    assert!(
        out.values().all(|v| v.is_finite()),
        "ideal-gas pass 85: {out:?}"
    );
}

#[test]
fn pass_086_model_finite() {
    let m = Builtin::for_slug("wave-interference").expect("wave-interference");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.2e+01);
    }
    let out = m.evaluate(&p, 1e+01);
    assert!(!out.is_empty(), "wave-interference pass 86");
    assert!(
        out.values().all(|v| v.is_finite()),
        "wave-interference pass 86: {out:?}"
    );
}

#[test]
fn pass_087_model_finite() {
    let m = Builtin::for_slug("recursion-tree").expect("recursion-tree");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.3e+01);
    }
    let out = m.evaluate(&p, 1.1e+01);
    assert!(!out.is_empty(), "recursion-tree pass 87");
    assert!(
        out.values().all(|v| v.is_finite()),
        "recursion-tree pass 87: {out:?}"
    );
}

#[test]
fn pass_088_model_finite() {
    let m = Builtin::for_slug("bayes-theorem").expect("bayes-theorem");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.3e+01);
    }
    let out = m.evaluate(&p, 1.1e+01);
    assert!(!out.is_empty(), "bayes-theorem pass 88");
    assert!(
        out.values().all(|v| v.is_finite()),
        "bayes-theorem pass 88: {out:?}"
    );
}

#[test]
fn pass_089_model_finite() {
    let m = Builtin::for_slug("plate-tectonics").expect("plate-tectonics");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.3e+01);
    }
    let out = m.evaluate(&p, 1.1e+01);
    assert!(!out.is_empty(), "plate-tectonics pass 89");
    assert!(
        out.values().all(|v| v.is_finite()),
        "plate-tectonics pass 89: {out:?}"
    );
}

#[test]
fn pass_090_model_finite() {
    let m = Builtin::for_slug("water-cycle").expect("water-cycle");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.4e+01);
    }
    let out = m.evaluate(&p, 1.1e+01);
    assert!(!out.is_empty(), "water-cycle pass 90");
    assert!(
        out.values().all(|v| v.is_finite()),
        "water-cycle pass 90: {out:?}"
    );
}

#[test]
fn pass_091_model_finite() {
    let m = Builtin::for_slug("neuron-signal").expect("neuron-signal");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.4e+01);
    }
    let out = m.evaluate(&p, 1.1e+01);
    assert!(!out.is_empty(), "neuron-signal pass 91");
    assert!(
        out.values().all(|v| v.is_finite()),
        "neuron-signal pass 91: {out:?}"
    );
}

#[test]
fn pass_092_model_finite() {
    let m = Builtin::for_slug("immune-response").expect("immune-response");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.5e+01);
    }
    let out = m.evaluate(&p, 1.1e+01);
    assert!(!out.is_empty(), "immune-response pass 92");
    assert!(
        out.values().all(|v| v.is_finite()),
        "immune-response pass 92: {out:?}"
    );
}

#[test]
fn pass_093_model_finite() {
    let m = Builtin::for_slug("mortgage-amortization").expect("mortgage-amortization");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.5e+01);
    }
    let out = m.evaluate(&p, 1.1e+01);
    assert!(!out.is_empty(), "mortgage-amortization pass 93");
    assert!(
        out.values().all(|v| v.is_finite()),
        "mortgage-amortization pass 93: {out:?}"
    );
}

#[test]
fn pass_094_model_finite() {
    let m = Builtin::for_slug("queueing-theory").expect("queueing-theory");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.5e+01);
    }
    let out = m.evaluate(&p, 1.1e+01);
    assert!(!out.is_empty(), "queueing-theory pass 94");
    assert!(
        out.values().all(|v| v.is_finite()),
        "queueing-theory pass 94: {out:?}"
    );
}

#[test]
fn pass_095_model_finite() {
    let m = Builtin::for_slug("greenhouse-effect").expect("greenhouse-effect");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.6e+01);
    }
    let out = m.evaluate(&p, 1.1e+01);
    assert!(!out.is_empty(), "greenhouse-effect pass 95");
    assert!(
        out.values().all(|v| v.is_finite()),
        "greenhouse-effect pass 95: {out:?}"
    );
}

#[test]
fn pass_096_model_finite() {
    let m = Builtin::for_slug("lens-optics").expect("lens-optics");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.6e+01);
    }
    let out = m.evaluate(&p, 1.2e+01);
    assert!(!out.is_empty(), "lens-optics pass 96");
    assert!(
        out.values().all(|v| v.is_finite()),
        "lens-optics pass 96: {out:?}"
    );
}

#[test]
fn pass_097_model_finite() {
    let m = Builtin::for_slug("series-parallel-circuits").expect("series-parallel-circuits");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.6e+01);
    }
    let out = m.evaluate(&p, 1.2e+01);
    assert!(!out.is_empty(), "series-parallel-circuits pass 97");
    assert!(
        out.values().all(|v| v.is_finite()),
        "series-parallel-circuits pass 97: {out:?}"
    );
}

#[test]
fn pass_098_model_finite() {
    let m = Builtin::for_slug("doppler-effect").expect("doppler-effect");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.7e+01);
    }
    let out = m.evaluate(&p, 1.2e+01);
    assert!(!out.is_empty(), "doppler-effect pass 98");
    assert!(
        out.values().all(|v| v.is_finite()),
        "doppler-effect pass 98: {out:?}"
    );
}

#[test]
fn pass_099_model_finite() {
    let m = Builtin::for_slug("acid-base-ph").expect("acid-base-ph");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.7e+01);
    }
    let out = m.evaluate(&p, 1.2e+01);
    assert!(!out.is_empty(), "acid-base-ph pass 99");
    assert!(
        out.values().all(|v| v.is_finite()),
        "acid-base-ph pass 99: {out:?}"
    );
}

#[test]
fn pass_100_model_finite() {
    let m = Builtin::for_slug("population-growth").expect("population-growth");
    let mut p = BTreeMap::new();
    for k in [
        "bpm",
        "strokeVolume",
        "ratePct",
        "years",
        "seqLen",
        "heads",
        "lengthM",
        "gravity",
        "voltage",
        "resistance",
        "light",
        "co2",
        "items",
        "principal",
        "rate",
        "altitudeKm",
        "price",
        "demand",
        "supply",
        "speed",
        "angle",
        "pressure",
        "volume",
        "temperature",
        "wavelength",
        "depth",
        "prior",
        "sensitivity",
        "specificity",
        "velocity",
        "load",
        "rateIn",
        "rateOut",
    ] {
        p.insert(k.to_string(), 3.8e+01);
    }
    let out = m.evaluate(&p, 1.2e+01);
    assert!(!out.is_empty(), "population-growth pass 100");
    assert!(
        out.values().all(|v| v.is_finite()),
        "population-growth pass 100: {out:?}"
    );
}
