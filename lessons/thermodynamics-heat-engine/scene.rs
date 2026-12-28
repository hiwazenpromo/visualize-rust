//! thermodynamics-heat-engine — scene (the Rust equivalent of scene.mjs).
//!
//! Engine spatial rules:
//! - Spatial: sculpted CAD (lofted shells, airfoil wings from
//!   viz-geometry), never stacked-box proxies; clay palette tokens only;
//!   orthographic camera by default; volumetrics for invisible forces.
//! - Diagram: Braun/Rams instruments from viz-diagram (strip, track,
//!   arc-link, stage-node, flow-pipe); at most 1 callout per step.
//! - Build GPU resources once; per frame only uniform writes + draws
//!   (phone budget, references/phone-budgets.md).

use std::collections::BTreeMap;
use viz_render::Scene;

/// Build the scene once; `apply` mutates uniforms/transforms per frame.
pub fn build_scene() -> Scene {
    // TODO: construct DrawItems (spatial) or diagram layout (diagram).
    Scene::default()
}

pub fn apply(_scene: &mut Scene, _outputs: &BTreeMap<String, f64>) {
    // TODO: map model outputs to scene state. No allocation churn here.
}
