//! Engine C diagram layout: Braun/Rams tactile instruments.
//! Port of `src/engines/diagram/` — strip, track, arc-link, stage-node,
//! flow-pipe. Layout is pure math; viz-render draws it with wgpu + glyphon text.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

/// A horizontal strip of equal cells (cache slots, queue, registers).
fn sane(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

pub fn strip(origin: (f32, f32), cell_w: f32, cell_h: f32, gap: f32, count: usize) -> Vec<Rect> {
    let (origin, cell_w, cell_h, gap, count) = (
        (sane(origin.0), sane(origin.1)),
        sane(cell_w),
        sane(cell_h),
        sane(gap),
        count.min(4096),
    );
    (0..count)
        .map(|i| Rect {
            x: origin.0 + i as f32 * (cell_w + gap),
            y: origin.1,
            w: cell_w,
            h: cell_h,
        })
        .collect()
}

/// Cubic arc between two points, sampled for line rendering (arc-link).
pub fn arc_link(from: (f32, f32), to: (f32, f32), lift: f32, samples: usize) -> Vec<(f32, f32)> {
    let (from, to, lift, samples) = (
        (sane(from.0), sane(from.1)),
        (sane(to.0), sane(to.1)),
        sane(lift),
        samples.clamp(1, 4096),
    );
    let mid = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0 - lift);
    (0..=samples)
        .map(|i| {
            let t = i as f32 / samples as f32;
            let u = 1.0 - t;
            (
                u * u * from.0 + 2.0 * u * t * mid.0 + t * t * to.0,
                u * u * from.1 + 2.0 * u * t * mid.1 + t * t * to.1,
            )
        })
        .collect()
}

/// Ease used by every reveal/glide so motion matches the original player.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    1.0 - (1.0 - t).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_cells_do_not_overlap() {
        let cells = strip((0.0, 0.0), 10.0, 8.0, 2.0, 4);
        assert_eq!(cells.len(), 4);
        assert_eq!(cells[3].x, 36.0);
    }

    #[test]
    fn arc_endpoints_are_exact() {
        let pts = arc_link((0.0, 0.0), (100.0, 0.0), 30.0, 16);
        assert_eq!(pts[0], (0.0, 0.0));
        assert_eq!(pts[16], (100.0, 0.0));
        assert!(pts[8].1 < 0.0);
    }
}

// ---------------------------------------------------------- graph layout
/// Deterministic seeded PRNG (xorshift64*) for layout initialisation.
/// Same seed + same graph => bit-identical positions on every machine,
/// so a codemap lesson renders identically on phone and in CI shots.
fn xorshift(state: &mut u64) -> f64 {
    let mut x = if *state == 0 {
        0x9E37_79B9_7F4A_7C15
    } else {
        *state
    };
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    ((x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64) / (1u64 << 53) as f64
}

/// Force-directed layout (Fruchterman-Reingold + deterministic
/// de-overlap projection) for a graph of `node_count` nodes and
/// index-pair `edges`. Positions are normalized to [0.05, 0.95]^2.
/// Self/out-of-range edges are ignored here (validation rejects them
/// in the manifest); duplicate edges act as stronger springs.
/// Cost is O(iterations * n^2); n is capped at 512 for safety, the
/// manifest phone cap is 160.
pub fn force_directed(node_count: usize, edges: &[(usize, usize)], seed: u64) -> Vec<(f32, f32)> {
    let n = node_count.min(512);
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![(0.5, 0.5)];
    }
    let mut rng = seed ^ (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    // Phyllotaxis (sunflower) start: uniform disk coverage so large
    // graphs start separated instead of collapsing from a ring;
    // seeded jitter breaks symmetry deterministically.
    let mut pos: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let a = i as f64 * 2.399_963_229_728_653 + (xorshift(&mut rng) - 0.5) * 0.3;
            let r = 0.46 * ((i as f64 + 0.5) / n as f64).sqrt();
            (
                0.5 + r * a.cos() + 0.01 * (xorshift(&mut rng) - 0.5),
                0.5 + r * a.sin() + 0.01 * (xorshift(&mut rng) - 0.5),
            )
        })
        .collect();
    let valid: Vec<(usize, usize)> = edges
        .iter()
        .copied()
        .filter(|(a, b)| *a < n && *b < n && a != b)
        .collect();
    let k = (1.0 / n as f64).sqrt(); // ideal edge length, unit area
    let iterations = if n > 160 { 200 } else { 700 };
    for it in 0..iterations {
        // Cooling step factor: displacement keeps its force
        // magnitude (normalizing every node to a fixed temperature
        // step collapses dense graphs — measured min-pairwise 0.0).
        let temp = 0.025 * (1.0 - it as f64 / iterations as f64) + 0.0015;
        let mut disp = vec![(0.0f64, 0.0f64); n];
        // Repulsion, all pairs.
        for i in 0..n {
            for j in (i + 1)..n {
                let (dx, dy) = (pos[i].0 - pos[j].0, pos[i].1 - pos[j].1);
                let d2 = (dx * dx + dy * dy).max(1e-9);
                let d = d2.sqrt();
                let f = k * k / d;
                let (fx, fy) = (dx / d * f, dy / d * f);
                disp[i].0 += fx;
                disp[i].1 += fy;
                disp[j].0 -= fx;
                disp[j].1 -= fy;
            }
        }
        // Attraction along edges.
        for &(a, b) in &valid {
            let (dx, dy) = (pos[a].0 - pos[b].0, pos[a].1 - pos[b].1);
            let d = (dx * dx + dy * dy).sqrt().max(1e-9);
            let f = d * d / k;
            let (fx, fy) = (dx / d * f, dy / d * f);
            disp[a].0 -= fx;
            disp[a].1 -= fy;
            disp[b].0 += fx;
            disp[b].1 += fy;
        }
        // Weak centering so disconnected components stay in frame.
        for i in 0..n {
            disp[i].0 += (0.5 - pos[i].0) * 0.02;
            disp[i].1 += (0.5 - pos[i].1) * 0.02;
            let len = (disp[i].0 * disp[i].0 + disp[i].1 * disp[i].1).sqrt();
            let scale = if len > 0.05 / temp { 0.05 / len } else { temp };
            pos[i].0 = (pos[i].0 + disp[i].0 * scale).clamp(0.02, 0.98);
            pos[i].1 = (pos[i].1 + disp[i].1 * scale).clamp(0.02, 0.98);
        }
    }
    // De-overlap projection: push pairs closer than min_dist apart.
    // Deterministic order; bounded passes, phone-safe at n<=160.
    let min_dist = (0.55 / (n as f64).sqrt()).min(0.14);
    for _ in 0..1500 {
        let mut moved = false;
        for i in 0..n {
            for j in (i + 1)..n {
                let (dx, dy) = (pos[j].0 - pos[i].0, pos[j].1 - pos[i].1);
                let d = (dx * dx + dy * dy).sqrt();
                if d < min_dist {
                    moved = true;
                    let (ux, uy) = if d > 1e-9 {
                        (dx / d, dy / d)
                    } else {
                        // Coincident: seeded direction by index pair.
                        let a = (i * 31 + j * 17) as f64;
                        (a.cos(), a.sin())
                    };
                    let push = (min_dist - d) / 2.0 + 1e-6;
                    pos[i].0 = (pos[i].0 - ux * push).clamp(0.001, 0.999);
                    pos[i].1 = (pos[i].1 - uy * push).clamp(0.001, 0.999);
                    pos[j].0 = (pos[j].0 + ux * push).clamp(0.001, 0.999);
                    pos[j].1 = (pos[j].1 + uy * push).clamp(0.001, 0.999);
                }
            }
        }
        if !moved {
            break;
        }
    }
    // Normalize into the [0.05, 0.95] margin box, preserving aspect.
    let (mut lo_x, mut lo_y, mut hi_x, mut hi_y) = (1.0f64, 1.0f64, 0.0f64, 0.0f64);
    for &(x, y) in &pos {
        lo_x = lo_x.min(x);
        lo_y = lo_y.min(y);
        hi_x = hi_x.max(x);
        hi_y = hi_y.max(y);
    }
    let span = (hi_x - lo_x).max(hi_y - lo_y).max(1e-9);
    let scale = 0.90 / span;
    let (cx, cy) = ((lo_x + hi_x) / 2.0, (lo_y + hi_y) / 2.0);
    pos.iter()
        .map(|&(x, y)| {
            (
                (0.5 + (x - cx) * scale).clamp(0.02, 0.98) as f32,
                (0.5 + (y - cy) * scale).clamp(0.02, 0.98) as f32,
            )
        })
        .collect()
}

/// Minimum pairwise distance of a layout (separation quality metric).
pub fn min_pairwise_distance(positions: &[(f32, f32)]) -> f32 {
    let mut best = f32::INFINITY;
    for i in 0..positions.len() {
        for j in (i + 1)..positions.len() {
            let dx = positions[i].0 - positions[j].0;
            let dy = positions[i].1 - positions[j].1;
            best = best.min((dx * dx + dy * dy).sqrt());
        }
    }
    if best.is_infinite() { 0.0 } else { best }
}

#[cfg(test)]
mod graph_tests {
    use super::*;

    fn ring_edges(n: usize) -> Vec<(usize, usize)> {
        (0..n).map(|i| (i, (i + 1) % n)).collect()
    }

    #[test]
    fn force_layout_deterministic_separated_normalized() {
        let edges = ring_edges(24);
        let a = force_directed(24, &edges, 42);
        let b = force_directed(24, &edges, 42);
        assert_eq!(a, b, "same seed must be bit-identical");
        let c = force_directed(24, &edges, 43);
        assert_ne!(a, c, "different seed should move nodes");
        assert_eq!(a.len(), 24);
        for &(x, y) in &a {
            assert!(
                (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y),
                "{x},{y}"
            );
            assert!(x.is_finite() && y.is_finite());
        }
        let min_d = min_pairwise_distance(&a);
        assert!(min_d > 0.07, "nodes too close: min pairwise {min_d}");
        // Edge endpoints are distinct positions (edges preserved as pairs).
        for &(u, v) in &edges {
            assert_ne!(a[u], a[v]);
        }
    }

    #[test]
    fn force_layout_edge_cases() {
        assert!(force_directed(0, &[], 1).is_empty());
        assert_eq!(force_directed(1, &[], 1), vec![(0.5, 0.5)]);
        // Hostile edges ignored, disconnected nodes still separated.
        let pos = force_directed(6, &[(0, 99), (2, 2), (0, 1)], 7);
        assert_eq!(pos.len(), 6);
        assert!(min_pairwise_distance(&pos) > 0.05);
        // Phone cap scale: 160 nodes, chain edges.
        let edges: Vec<(usize, usize)> = (0..159).map(|i| (i, i + 1)).collect();
        let pos = force_directed(160, &edges, 9);
        assert_eq!(pos.len(), 160);
        assert!(pos.iter().all(|(x, y)| x.is_finite() && y.is_finite()));
        let min_d = min_pairwise_distance(&pos);
        eprintln!("160-node chain layout min pairwise {min_d:.4}");
        assert!(min_d > 0.03, "160 nodes too close: {min_d}");
    }
}
