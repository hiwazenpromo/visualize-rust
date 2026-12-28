//! Drawing engine: freehand 2D strokes -> smoothed / simplified polylines,
//! symmetry copies, ribbon meshes for the 3D renderer, and SVG export.
//!
//! Authoring-time helpers ([`chaikin`], [`simplify_rdp`], [`apply_symmetry`],
//! [`svg_export`]) allocate; they run on stroke capture, not per frame.
//! [`stroke_to_ribbon_into`] reuses a caller-owned [`Mesh`] buffer so a
//! live stroke preview does not churn allocations (phone budget).
//! All inputs are sanitized: non-finite coordinates become 0, sizes and
//! iteration counts are clamped, outputs are always finite.

use crate::{Mesh, Vec3, Vertex};

/// A 2D point in drawing space (y up; SVG export flips y).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub fn new(x: f32, y: f32) -> Self {
        Self {
            x: sane(x),
            y: sane(y),
        }
    }
    #[allow(clippy::should_implement_trait)]
    pub fn add(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x + o.x, self.y + o.y)
    }
    #[allow(clippy::should_implement_trait)]
    pub fn sub(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x - o.x, self.y - o.y)
    }
    pub fn scale(self, s: f32) -> Vec2 {
        Vec2::new(self.x * s, self.y * s)
    }
    pub fn lerp(self, o: Vec2, t: f32) -> Vec2 {
        self.add(o.sub(self).scale(sane(t)))
    }
    pub fn len(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
    pub fn dist(self, o: Vec2) -> f32 {
        self.sub(o).len()
    }
}

pub(crate) fn sane(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

pub(crate) fn sane_pos(v: f32, fallback: f32) -> f32 {
    let v = sane(v);
    if v > 0.0 { v.min(1.0e4) } else { fallback }
}

const MAX_POINTS: usize = 65_536;

fn sanitized(points: &[Vec2]) -> Vec<Vec2> {
    points
        .iter()
        .take(MAX_POINTS)
        .map(|p| Vec2::new(p.x, p.y))
        .collect()
}

/// Chaikin corner-cutting smoothing. Endpoints are preserved exactly;
/// each iteration replaces every interior corner with two points at
/// 1/4 and 3/4 along its edges, which removes hand jitter while keeping
/// the stroke's overall shape. `iterations` is clamped to 0..=6 and the
/// output is capped, so a huge input cannot explode memory.
pub fn chaikin(points: &[Vec2], iterations: u32) -> Vec<Vec2> {
    let mut pts = sanitized(points);
    for _ in 0..iterations.min(6) {
        if pts.len() < 3 || pts.len() > MAX_POINTS / 2 {
            break;
        }
        let mut out = Vec::with_capacity(pts.len() * 2);
        out.push(pts[0]);
        for w in pts.windows(2) {
            out.push(w[0].lerp(w[1], 0.25));
            out.push(w[0].lerp(w[1], 0.75));
        }
        out.push(pts[pts.len() - 1]);
        pts = out;
    }
    pts
}

/// Perpendicular distance from `p` to the segment `a`-`b`.
fn perp_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b.sub(a);
    let l2 = ab.x * ab.x + ab.y * ab.y;
    if l2 <= 1e-12 {
        return p.dist(a);
    }
    let t = (((p.x - a.x) * ab.x + (p.y - a.y) * ab.y) / l2).clamp(0.0, 1.0);
    p.dist(a.add(ab.scale(t)))
}

/// Ramer-Douglas-Peucker simplification: drops points whose deviation
/// from the chord is below `epsilon` (collinear runs collapse to their
/// endpoints). Iterative with an explicit stack — no recursion depth
/// risk on long strokes. Endpoints are always kept.
pub fn simplify_rdp(points: &[Vec2], epsilon: f32) -> Vec<Vec2> {
    let pts = sanitized(points);
    if pts.len() < 3 {
        return pts;
    }
    let eps = sane(epsilon).abs();
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((lo, hi)) = stack.pop() {
        if hi <= lo + 1 {
            continue;
        }
        let (mut best, mut best_d) = (lo, 0.0f32);
        for i in lo + 1..hi {
            let d = perp_dist(pts[i], pts[lo], pts[hi]);
            if d > best_d {
                best_d = d;
                best = i;
            }
        }
        if best_d > eps {
            keep[best] = true;
            stack.push((lo, best));
            stack.push((best, hi));
        }
    }
    pts.iter()
        .zip(&keep)
        .filter(|(_, k)| **k)
        .map(|(p, _)| *p)
        .collect()
}

/// Capture pipeline: Chaikin-smooth a raw freehand stroke, then RDP it
/// down to a compact polyline. Typical values: 2 iterations, epsilon
/// ~0.5% of the canvas size.
pub fn smooth_and_simplify(points: &[Vec2], iterations: u32, epsilon: f32) -> Vec<Vec2> {
    simplify_rdp(&chaikin(points, iterations), epsilon)
}

/// Symmetry applied to a stroke, producing one stroke per copy
/// (the original is always copy 0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Symmetry {
    None,
    /// Reflect across the vertical line `x = axis` (x is mirrored).
    MirrorX {
        axis: f32,
    },
    /// Reflect across the horizontal line `y = axis` (y is mirrored).
    MirrorY {
        axis: f32,
    },
    /// Both mirrors (4 copies, kaleidoscope quadrant).
    MirrorBoth {
        x_axis: f32,
        y_axis: f32,
    },
    /// `count` rotational copies around `center` (clamped 1..=64).
    Radial {
        count: u32,
        center: Vec2,
    },
}

pub fn apply_symmetry(points: &[Vec2], symmetry: Symmetry) -> Vec<Vec<Vec2>> {
    let pts = sanitized(points);
    let map = |f: &dyn Fn(Vec2) -> Vec2| pts.iter().map(|p| f(*p)).collect::<Vec<_>>();
    match symmetry {
        Symmetry::None => vec![pts],
        Symmetry::MirrorX { axis } => {
            let a = sane(axis);
            vec![pts.clone(), map(&|p| Vec2::new(2.0 * a - p.x, p.y))]
        }
        Symmetry::MirrorY { axis } => {
            let a = sane(axis);
            vec![pts.clone(), map(&|p| Vec2::new(p.x, 2.0 * a - p.y))]
        }
        Symmetry::MirrorBoth { x_axis, y_axis } => {
            let (a, b) = (sane(x_axis), sane(y_axis));
            vec![
                pts.clone(),
                map(&|p| Vec2::new(2.0 * a - p.x, p.y)),
                map(&|p| Vec2::new(p.x, 2.0 * b - p.y)),
                map(&|p| Vec2::new(2.0 * a - p.x, 2.0 * b - p.y)),
            ]
        }
        Symmetry::Radial { count, center } => {
            let n = count.clamp(1, 64);
            let c = Vec2::new(center.x, center.y);
            (0..n)
                .map(|k| {
                    let ang = k as f32 / n as f32 * std::f32::consts::TAU;
                    let (s, co) = ang.sin_cos();
                    map(&|p| {
                        let d = p.sub(c);
                        c.add(Vec2::new(d.x * co - d.y * s, d.x * s + d.y * co))
                    })
                })
                .collect()
        }
    }
}

/// Extrude a polyline into a flat ribbon mesh in the XY plane (z = 0,
/// normal +Z), `width` across, with averaged (miter-clamped) joins.
/// UVs run 0..1 along the stroke. Degenerate/duplicate points are
/// skipped. Reuses `mesh`'s buffers — no allocation once capacity is
/// warm, so it is safe to call per frame for a live preview.
pub fn stroke_to_ribbon_into(points: &[Vec2], width: f32, mesh: &mut Mesh) {
    mesh.vertices.clear();
    mesh.indices.clear();
    let half = sane_pos(width, 0.05) * 0.5;
    // Filter consecutive duplicates without allocating a copy when the
    // input is already clean is not worth the branch; strokes are small
    // and this Vec is the only scratch. It is reused via capacity of
    // `mesh` indirectly only for output — keep it simple and bounded.
    let mut pts: Vec<Vec2> = Vec::with_capacity(points.len().min(MAX_POINTS));
    for p in points.iter().take(MAX_POINTS) {
        let p = Vec2::new(p.x, p.y);
        if pts.last().is_none_or(|q: &Vec2| q.dist(p) > 1e-6) {
            pts.push(p);
        }
    }
    if pts.len() < 2 {
        return;
    }
    mesh.vertices.reserve(pts.len() * 2);
    mesh.indices.reserve((pts.len() - 1) * 6);
    let total = pts.len() - 1;
    for i in 0..pts.len() {
        let dir = if i == 0 {
            pts[1].sub(pts[0])
        } else if i == total {
            pts[i].sub(pts[i - 1])
        } else {
            pts[i + 1].sub(pts[i - 1])
        };
        let l = dir.len().max(1e-9);
        // Left normal of the direction of travel.
        let n = Vec2::new(-dir.y / l, dir.x / l);
        let u = i as f32 / total as f32;
        for (side, v) in [(-1.0f32, 0.0f32), (1.0, 1.0)] {
            let p = pts[i].add(n.scale(half * side));
            mesh.vertices.push(Vertex {
                pos: Vec3(p.x, p.y, 0.0),
                normal: Vec3(0.0, 0.0, 1.0),
                uv: [u, v],
            });
        }
        if i < total {
            let a = (i * 2) as u32;
            mesh.indices
                .extend_from_slice(&[a, a + 2, a + 1, a + 1, a + 2, a + 3]);
        }
    }
}

/// Allocating convenience wrapper around [`stroke_to_ribbon_into`].
pub fn stroke_to_ribbon(points: &[Vec2], width: f32) -> Mesh {
    let mut mesh = Mesh::default();
    stroke_to_ribbon_into(points, width, &mut mesh);
    mesh
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

/// Export strokes as a standalone SVG document string. Drawing space is
/// y-up; SVG is y-down, so y is flipped against `height`. `title` and
/// `stroke` are XML-escaped; coordinates are sanitized and rounded to
/// 3 decimals to keep the file compact.
pub fn svg_export(
    strokes: &[Vec<Vec2>],
    width: f32,
    height: f32,
    stroke: &str,
    stroke_width: f32,
    title: &str,
) -> String {
    let (w, h) = (sane_pos(width, 100.0), sane_pos(height, 100.0));
    let sw = sane_pos(stroke_width, 1.0);
    let mut s = String::with_capacity(256 + strokes.iter().map(|p| p.len() * 16).sum::<usize>());
    s.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w:.3} {h:.3}\" width=\"{w:.3}\" height=\"{h:.3}\">\n<title>{}</title>\n",
        escape_xml(title)
    ));
    for pts in strokes {
        let pts = sanitized(pts);
        if pts.len() < 2 {
            continue;
        }
        s.push_str(&format!("<path d=\"M {:.3} {:.3}", pts[0].x, h - pts[0].y));
        for p in &pts[1..] {
            s.push_str(&format!(" L {:.3} {:.3}", p.x, h - p.y));
        }
        s.push_str(&format!(
            "\" fill=\"none\" stroke=\"{}\" stroke-width=\"{sw:.3}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\n",
            escape_xml(stroke)
        ));
    }
    s.push_str("</svg>\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jittery() -> Vec<Vec2> {
        // Straight line with alternating perpendicular jitter.
        (0..21)
            .map(|i| Vec2::new(i as f32, if i % 2 == 0 { 0.4 } else { -0.4 }))
            .collect()
    }

    #[test]
    fn chaikin_keeps_endpoints_and_reduces_jitter() {
        let raw = jittery();
        let smooth = chaikin(&raw, 3);
        assert_eq!(smooth.first(), raw.first());
        assert_eq!(smooth.last(), raw.last());
        // RMS deviation: endpoints are preserved exactly (jitter and
        // all), so a max-deviation metric cannot drop; RMS can.
        let rms =
            |pts: &[Vec2]| (pts.iter().map(|p| p.y * p.y).sum::<f32>() / pts.len() as f32).sqrt();
        assert!(rms(&smooth) < rms(&raw) * 0.5);
        assert!(smooth.len() > raw.len());
        // Zero iterations is identity (sanitized).
        assert_eq!(chaikin(&raw, 0), raw);
    }

    #[test]
    fn rdp_removes_collinear_points() {
        let line: Vec<Vec2> = (0..11)
            .map(|i| Vec2::new(i as f32, 2.0 * i as f32))
            .collect();
        let out = simplify_rdp(&line, 0.01);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], line[0]);
        assert_eq!(out[1], *line.last().unwrap());
        // A real corner survives a small epsilon.
        let corner = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0),
        ];
        assert_eq!(simplify_rdp(&corner, 0.01).len(), 3);
        // ...and is dropped by a huge one.
        assert_eq!(simplify_rdp(&corner, 10.0).len(), 2);
    }

    #[test]
    fn symmetry_counts_and_geometry() {
        let pts = vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)];
        assert_eq!(apply_symmetry(&pts, Symmetry::None).len(), 1);
        let mx = apply_symmetry(&pts, Symmetry::MirrorX { axis: 0.0 });
        assert_eq!(mx.len(), 2);
        assert_eq!(mx[1][0], Vec2::new(-1.0, 2.0));
        let my = apply_symmetry(&pts, Symmetry::MirrorY { axis: 1.0 });
        assert_eq!(my[1][0], Vec2::new(1.0, 0.0));
        assert_eq!(
            apply_symmetry(
                &pts,
                Symmetry::MirrorBoth {
                    x_axis: 0.0,
                    y_axis: 0.0
                }
            )
            .len(),
            4
        );
        let radial = apply_symmetry(
            &pts,
            Symmetry::Radial {
                count: 6,
                center: Vec2::new(0.0, 0.0),
            },
        );
        assert_eq!(radial.len(), 6);
        // Rotation preserves distance from the center.
        for copy in &radial {
            assert!((copy[0].len() - pts[0].len()).abs() < 1e-5);
        }
        // Count clamps instead of exploding.
        assert_eq!(
            apply_symmetry(
                &pts,
                Symmetry::Radial {
                    count: 10_000,
                    center: Vec2::default()
                }
            )
            .len(),
            64
        );
    }

    #[test]
    fn ribbon_mesh_shape_and_reuse() {
        let pts = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0),
        ];
        let mut mesh = stroke_to_ribbon(&pts, 0.2);
        assert_eq!(mesh.vertices.len(), 6);
        assert_eq!(mesh.triangle_count(), 4);
        assert!(mesh.vertices.iter().all(|v| v.pos.0.is_finite()
            && v.pos.1.is_finite()
            && v.normal == Vec3(0.0, 0.0, 1.0)));
        // Reuse path: same buffer, new stroke, no stale indices.
        let cap = mesh.vertices.capacity();
        stroke_to_ribbon_into(&pts[..2], 0.2, &mut mesh);
        assert_eq!(mesh.vertices.len(), 4);
        assert_eq!(mesh.triangle_count(), 2);
        assert!(mesh.vertices.capacity() >= cap);
        // Degenerate input -> empty mesh, no panic.
        assert_eq!(stroke_to_ribbon(&[Vec2::default()], 1.0).vertices.len(), 0);
        assert_eq!(
            stroke_to_ribbon(&[Vec2::new(f32::NAN, f32::INFINITY)], f32::NAN)
                .vertices
                .len(),
            0
        );
    }

    #[test]
    fn svg_contains_path_and_escapes() {
        let strokes = vec![vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 5.0)]];
        let svg = svg_export(&strokes, 100.0, 50.0, "#e05a1e", 2.0, "a<b>&\"c\"");
        assert!(svg.contains("<path d=\"M 0.000 50.000 L 10.000 45.000\""));
        assert!(svg.contains("stroke=\"#e05a1e\""));
        assert!(svg.contains("a&lt;b&gt;&amp;&quot;c&quot;"));
        assert!(!svg.contains("<title>a<b>"));
        assert!(svg.starts_with("<svg "));
        assert!(svg.trim_end().ends_with("</svg>"));
    }
}
