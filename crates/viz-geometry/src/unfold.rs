//! Iso projection + unfold/net engine.
//!
//! Isometric: the three world axes project to screen directions 120°
//! apart (Y straight up, X down-right at -30°, Z down-left at 210°),
//! equal foreshortening on every axis — the classic iso drawing.
//!
//! Unfold: each solid is a set of faces; every face corner has a folded
//! position (on the closed solid) and a net position (on the flat
//! development). The mesh at parameter `t` lerps corner-wise between
//! them, so `t = 0` is the closed solid, `t = 1` is the flat net, and
//! intermediate values read as the solid opening up. Face dimensions in
//! the net equal the true face dimensions, so total area at `t = 1`
//! matches the analytic surface area (curved caps are polygons, within
//! a fraction of a percent at the default segment counts). Vertices are
//! duplicated per face, giving flat-shaded faces. The `*_into` variants
//! reuse a caller-owned [`Mesh`] for per-frame animation without
//! allocation churn once capacity is warm.

use crate::drawing::{Vec2, sane, sane_pos};
use crate::{Mesh, Vec3, Vertex};
use std::f32::consts::{PI, TAU};

/// Isometric projection matrix as two rows: `screen = M * world`.
/// Row 0: (cos30, 0, -cos30); row 1: (-sin30, 1, -sin30) with the
/// Y axis un-foreshortened relative to the projected X/Z axes scaled
/// by the same cos30 — directions are what define iso; use
/// [`iso_project`] for the canonical form.
pub fn iso_matrix() -> [[f32; 3]; 2] {
    let c = (PI / 6.0).cos();
    let s = (PI / 6.0).sin();
    [[c, 0.0, -c], [-s, 1.0, -s]]
}

/// Project a world point to isometric screen space (y up).
/// X axis -> -30°, Y axis -> 90°, Z axis -> 210°: pairwise 120°.
pub fn iso_project(p: Vec3) -> Vec2 {
    let m = iso_matrix();
    let (x, y, z) = (sane(p.0), sane(p.1), sane(p.2));
    Vec2::new(
        m[0][0] * x + m[0][1] * y + m[0][2] * z,
        m[1][0] * x + m[1][1] * y + m[1][2] * z,
    )
}

/// Painter's-algorithm depth for iso drawings: larger = nearer viewer
/// (viewer sits along +(1,1,1) looking at the origin).
pub fn iso_depth(p: Vec3) -> f32 {
    sane(p.0) + sane(p.1) + sane(p.2)
}

/// Total triangle area of a mesh (finite-safe).
pub fn mesh_area(mesh: &Mesh) -> f32 {
    let mut area = 0.0f32;
    for tri in mesh.indices.chunks_exact(3) {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a >= mesh.vertices.len() || b >= mesh.vertices.len() || c >= mesh.vertices.len() {
            continue;
        }
        let n = mesh.vertices[b]
            .pos
            .sub(mesh.vertices[a].pos)
            .cross(mesh.vertices[c].pos.sub(mesh.vertices[a].pos));
        area += 0.5 * n.len();
    }
    sane(area)
}

fn clamp_t(t: f32) -> f32 {
    sane(t).clamp(0.0, 1.0)
}

fn lerp3(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    Vec3(
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

/// One face under construction: folded corners and net corners, same
/// winding, lerped by `t`. Net lives in the XY plane (z = 0).
struct FaceBuilder<'a> {
    mesh: &'a mut Mesh,
    t: f32,
}

impl FaceBuilder<'_> {
    fn quad(&mut self, folded: [Vec3; 4], net: [Vec2; 4]) {
        let base = self.mesh.vertices.len() as u32;
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        for i in 0..4 {
            let pos = lerp3(folded[i], Vec3(net[i].x, net[i].y, 0.0), self.t);
            self.mesh.vertices.push(Vertex {
                pos,
                normal: Vec3(0.0, 1.0, 0.0),
                uv: uvs[i],
            });
        }
        self.mesh
            .indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    fn tri(&mut self, folded: [Vec3; 3], net: [Vec2; 3]) {
        // Degenerate quad keeps one code path; area is the triangle's.
        self.quad(
            [folded[0], folded[1], folded[2], folded[2]],
            [net[0], net[1], net[2], net[2]],
        );
    }
    fn finish(self) {
        self.mesh.compute_normals();
    }
}

// ------------------------------------------------------------------- box
/// Analytic surface area of a box `w` (x) by `h` (y) by `d` (z).
pub fn box_surface_area(w: f32, h: f32, d: f32) -> f32 {
    let (w, h, d) = (sane_pos(w, 1.0), sane_pos(h, 1.0), sane_pos(d, 1.0));
    2.0 * (w * h + w * d + h * d)
}

/// Box unfold: front face is the net's center panel, top/bottom/left/
/// right fold out around it, back attaches to the right panel.
/// 6 quad faces, 24 vertices.
pub fn unfold_box_into(w: f32, h: f32, d: f32, t: f32, mesh: &mut Mesh) {
    let (w, h, d) = (sane_pos(w, 1.0), sane_pos(h, 1.0), sane_pos(d, 1.0));
    let (x, y, z) = (w / 2.0, h / 2.0, d / 2.0);
    mesh.vertices.clear();
    mesh.indices.clear();
    mesh.vertices.reserve(24);
    mesh.indices.reserve(36);
    let mut b = FaceBuilder {
        mesh,
        t: clamp_t(t),
    };
    // Corner helper: signs sx, sy, sz.
    let c = |sx: f32, sy: f32, sz: f32| Vec3(sx * x, sy * y, sz * z);
    // Front (+z), net center panel [-x..x] x [-y..y].
    b.quad(
        [
            c(-1., -1., 1.),
            c(1., -1., 1.),
            c(1., 1., 1.),
            c(-1., 1., 1.),
        ],
        [
            Vec2::new(-x, -y),
            Vec2::new(x, -y),
            Vec2::new(x, y),
            Vec2::new(-x, y),
        ],
    );
    // Top (+y), net panel above front: y in [y, y+d].
    b.quad(
        [
            c(-1., 1., 1.),
            c(1., 1., 1.),
            c(1., 1., -1.),
            c(-1., 1., -1.),
        ],
        [
            Vec2::new(-x, y),
            Vec2::new(x, y),
            Vec2::new(x, y + d),
            Vec2::new(-x, y + d),
        ],
    );
    // Bottom (-y), net panel below front.
    b.quad(
        [
            c(-1., -1., -1.),
            c(1., -1., -1.),
            c(1., -1., 1.),
            c(-1., -1., 1.),
        ],
        [
            Vec2::new(-x, -y - d),
            Vec2::new(x, -y - d),
            Vec2::new(x, -y),
            Vec2::new(-x, -y),
        ],
    );
    // Right (+x), net panel right of front: x in [x, x+d].
    b.quad(
        [
            c(1., -1., 1.),
            c(1., -1., -1.),
            c(1., 1., -1.),
            c(1., 1., 1.),
        ],
        [
            Vec2::new(x, -y),
            Vec2::new(x + d, -y),
            Vec2::new(x + d, y),
            Vec2::new(x, y),
        ],
    );
    // Left (-x), net panel left of front.
    b.quad(
        [
            c(-1., -1., -1.),
            c(-1., -1., 1.),
            c(-1., 1., 1.),
            c(-1., 1., -1.),
        ],
        [
            Vec2::new(-x - d, -y),
            Vec2::new(-x, -y),
            Vec2::new(-x, y),
            Vec2::new(-x - d, y),
        ],
    );
    // Back (-z), net panel right of the right panel: x in [x+d, x+d+w].
    b.quad(
        [
            c(1., -1., -1.),
            c(-1., -1., -1.),
            c(-1., 1., -1.),
            c(1., 1., -1.),
        ],
        [
            Vec2::new(x + d, -y),
            Vec2::new(x + d + w, -y),
            Vec2::new(x + d + w, y),
            Vec2::new(x + d, y),
        ],
    );
    b.finish();
}

pub fn unfold_box(w: f32, h: f32, d: f32, t: f32) -> Mesh {
    let mut m = Mesh::default();
    unfold_box_into(w, h, d, t, &mut m);
    m
}

// -------------------------------------------------------------- cylinder
pub fn cylinder_surface_area(r: f32, h: f32) -> f32 {
    let (r, h) = (sane_pos(r, 1.0), sane_pos(h, 1.0));
    TAU * r * h + 2.0 * PI * r * r
}

/// Cylinder unfold (axis Y): lateral surface unrolls to a rectangle
/// `2πr` wide; the two caps are polygon fans tangent to the rectangle's
/// top and bottom edges in the net.
pub fn unfold_cylinder_into(r: f32, h: f32, segments: usize, t: f32, mesh: &mut Mesh) {
    let (r, h) = (sane_pos(r, 1.0), sane_pos(h, 1.0));
    let n = segments.clamp(3, 256);
    mesh.vertices.clear();
    mesh.indices.clear();
    // lateral quads + 2 cap fans, 4 verts each.
    mesh.vertices.reserve(n * 4 * 3);
    mesh.indices.reserve(n * 6 * 3);
    let mut b = FaceBuilder {
        mesh,
        t: clamp_t(t),
    };
    let circ = TAU * r;
    let ring = |i: usize, y: f32| {
        let a = i as f32 / n as f32 * TAU;
        Vec3(r * a.cos(), y, r * a.sin())
    };
    for i in 0..n {
        let (u0, u1) = (
            i as f32 / n as f32 * circ - circ / 2.0,
            (i + 1) as f32 / n as f32 * circ - circ / 2.0,
        );
        b.quad(
            [
                ring(i, -h / 2.0),
                ring(i + 1, -h / 2.0),
                ring(i + 1, h / 2.0),
                ring(i, h / 2.0),
            ],
            [
                Vec2::new(u0, -h / 2.0),
                Vec2::new(u1, -h / 2.0),
                Vec2::new(u1, h / 2.0),
                Vec2::new(u0, h / 2.0),
            ],
        );
    }
    // Caps: net circle centers tangent above/below the rectangle.
    for (sign, y) in [(1.0f32, h / 2.0), (-1.0, -h / 2.0)] {
        let center_net = Vec2::new(0.0, sign * (h / 2.0 + r));
        for i in 0..n {
            let a0 = i as f32 / n as f32 * TAU;
            let a1 = (i + 1) as f32 / n as f32 * TAU;
            // Net rim angle chosen so the rim point nearest the
            // rectangle is the one at the rectangle's mid-angle.
            let rim = |a: f32| center_net.add(Vec2::new(r * a.sin(), -sign * r * a.cos()));
            b.tri(
                [Vec3(0.0, y, 0.0), ring(i, y), ring(i + 1, y)],
                [center_net, rim(a0), rim(a1)],
            );
        }
    }
    b.finish();
}

pub fn unfold_cylinder(r: f32, h: f32, segments: usize, t: f32) -> Mesh {
    let mut m = Mesh::default();
    unfold_cylinder_into(r, h, segments, t, &mut m);
    m
}

// ------------------------------------------------------------------ cone
pub fn cone_surface_area(r: f32, h: f32) -> f32 {
    let (r, h) = (sane_pos(r, 1.0), sane_pos(h, 1.0));
    let slant = (r * r + h * h).sqrt();
    PI * r * slant + PI * r * r
}

/// Cone unfold (axis Y, apex up): lateral surface unrolls to a circular
/// sector of radius = slant height and angle `2πr / slant`; the base
/// cap is a polygon fan tangent to the sector arc's midpoint.
pub fn unfold_cone_into(r: f32, h: f32, segments: usize, t: f32, mesh: &mut Mesh) {
    let (r, h) = (sane_pos(r, 1.0), sane_pos(h, 1.0));
    let n = segments.clamp(3, 256);
    let slant = (r * r + h * h).sqrt();
    let sector = TAU * r / slant; // radians, < TAU for any real cone
    mesh.vertices.clear();
    mesh.indices.clear();
    mesh.vertices.reserve(n * 4 * 2);
    mesh.indices.reserve(n * 6 * 2);
    let mut b = FaceBuilder {
        mesh,
        t: clamp_t(t),
    };
    let apex = Vec3(0.0, h / 2.0, 0.0);
    let base_ring = |i: usize| {
        let a = i as f32 / n as f32 * TAU;
        Vec3(r * a.cos(), -h / 2.0, r * a.sin())
    };
    // Sector symmetric about +Y in the net, apex at origin.
    let arc = |i: usize| {
        let a = PI / 2.0 + (i as f32 / n as f32 - 0.5) * sector;
        Vec2::new(slant * a.cos(), slant * a.sin())
    };
    for i in 0..n {
        b.tri(
            [apex, base_ring(i), base_ring(i + 1)],
            [Vec2::new(0.0, 0.0), arc(i), arc(i + 1)],
        );
    }
    // Base cap tangent beyond the arc midpoint (direction +Y).
    let center_net = Vec2::new(0.0, slant + r);
    for i in 0..n {
        let a0 = i as f32 / n as f32 * TAU;
        let a1 = (i + 1) as f32 / n as f32 * TAU;
        let rim = |a: f32| center_net.add(Vec2::new(r * a.sin(), -r * a.cos()));
        b.tri(
            [Vec3(0.0, -h / 2.0, 0.0), base_ring(i), base_ring(i + 1)],
            [center_net, rim(a0), rim(a1)],
        );
    }
    b.finish();
}

pub fn unfold_cone(r: f32, h: f32, segments: usize, t: f32) -> Mesh {
    let mut m = Mesh::default();
    unfold_cone_into(r, h, segments, t, &mut m);
    m
}

// ------------------------------------------------------- triangular prism
/// Equilateral triangular prism: triangle `side`, extruded `length`
/// along Y. Surface area = 3 side·length + 2 · (√3/4 side²).
pub fn prism_surface_area(side: f32, length: f32) -> f32 {
    let (s, l) = (sane_pos(side, 1.0), sane_pos(length, 1.0));
    3.0 * s * l + (3.0f32.sqrt() / 2.0) * s * s
}

/// Prism unfold: three rectangular panels in a horizontal strip, the
/// triangular ends attached to the middle panel's top and bottom.
/// 3 quads + 2 triangles = 20 vertices.
pub fn unfold_prism_into(side: f32, length: f32, t: f32, mesh: &mut Mesh) {
    let (s, l) = (sane_pos(side, 1.0), sane_pos(length, 1.0));
    let tri_h = s * 3.0f32.sqrt() / 2.0;
    // Equilateral triangle in the XZ plane, circumradius s/√3,
    // one vertex toward +Z.
    let big_r = s / 3.0f32.sqrt();
    let corner = |k: usize, y: f32| {
        let a = PI / 2.0 + k as f32 * TAU / 3.0;
        Vec3(big_r * a.cos(), y, big_r * a.sin())
    };
    mesh.vertices.clear();
    mesh.indices.clear();
    mesh.vertices.reserve(20);
    mesh.indices.reserve(30);
    let mut b = FaceBuilder {
        mesh,
        t: clamp_t(t),
    };
    // Strip panels: panel k spans net x in [(k-1.5)s, (k-0.5)s].
    for k in 0..3 {
        let (x0, x1) = ((k as f32 - 1.5) * s, (k as f32 - 0.5) * s);
        b.quad(
            [
                corner(k, -l / 2.0),
                corner(k + 1, -l / 2.0),
                corner(k + 1, l / 2.0),
                corner(k, l / 2.0),
            ],
            [
                Vec2::new(x0, -l / 2.0),
                Vec2::new(x1, -l / 2.0),
                Vec2::new(x1, l / 2.0),
                Vec2::new(x0, l / 2.0),
            ],
        );
    }
    // Triangular ends on the middle panel (net x in [-s/2, s/2]).
    // Top end (y = +l/2 folded): triangle above the strip. Its base
    // edge is the middle panel's top edge = folded edge corner(1)-corner(2).
    b.tri(
        [corner(1, l / 2.0), corner(2, l / 2.0), corner(0, l / 2.0)],
        [
            Vec2::new(-s / 2.0, l / 2.0),
            Vec2::new(s / 2.0, l / 2.0),
            Vec2::new(0.0, l / 2.0 + tri_h),
        ],
    );
    b.tri(
        [
            corner(2, -l / 2.0),
            corner(1, -l / 2.0),
            corner(0, -l / 2.0),
        ],
        [
            Vec2::new(s / 2.0, -l / 2.0),
            Vec2::new(-s / 2.0, -l / 2.0),
            Vec2::new(0.0, -l / 2.0 - tri_h),
        ],
    );
    b.finish();
}

pub fn unfold_prism(side: f32, length: f32, t: f32) -> Mesh {
    let mut m = Mesh::default();
    unfold_prism_into(side, length, t, &mut m);
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn angle_deg(v: Vec2) -> f32 {
        v.y.atan2(v.x).to_degrees()
    }
    fn angle_between(a: Vec2, b: Vec2) -> f32 {
        let d = (angle_deg(a) - angle_deg(b)).abs() % 360.0;
        d.min(360.0 - d)
    }

    #[test]
    fn iso_axes_are_120_degrees_apart() {
        let x = iso_project(Vec3(1.0, 0.0, 0.0));
        let y = iso_project(Vec3(0.0, 1.0, 0.0));
        let z = iso_project(Vec3(0.0, 0.0, 1.0));
        for (a, b) in [(x, y), (y, z), (z, x)] {
            assert!((angle_between(a, b) - 120.0).abs() < 0.01);
        }
        // Matrix and point transform agree; origin maps to origin.
        assert_eq!(iso_project(Vec3(0.0, 0.0, 0.0)), Vec2::new(0.0, 0.0));
        assert!(iso_depth(Vec3(1.0, 1.0, 1.0)) > iso_depth(Vec3(0.0, 0.0, 0.0)));
        assert!(iso_project(Vec3(f32::NAN, 0.0, 0.0)).x.is_finite());
    }

    #[test]
    fn box_net_area_and_counts() {
        let net = unfold_box(2.0, 1.0, 0.5, 1.0);
        assert_eq!(net.vertices.len(), 24);
        assert_eq!(net.triangle_count(), 12);
        let want = box_surface_area(2.0, 1.0, 0.5);
        assert!((mesh_area(&net) - want).abs() / want < 1e-5);
        // Folded box has the same area and is not flat.
        let folded = unfold_box(2.0, 1.0, 0.5, 0.0);
        assert!((mesh_area(&folded) - want).abs() / want < 1e-5);
        assert!(folded.vertices.iter().any(|v| v.pos.2.abs() > 0.2));
        assert!(net.vertices.iter().all(|v| v.pos.2 == 0.0));
    }

    #[test]
    fn cylinder_and_cone_net_areas() {
        let cyl = unfold_cylinder(0.7, 1.6, 64, 1.0);
        assert_eq!(cyl.vertices.len(), 64 * 4 * 3);
        let want = cylinder_surface_area(0.7, 1.6);
        assert!(
            (mesh_area(&cyl) - want).abs() / want < 0.01,
            "cyl {} vs {want}",
            mesh_area(&cyl)
        );
        let cone = unfold_cone(0.8, 1.4, 64, 1.0);
        assert_eq!(cone.vertices.len(), 64 * 4 * 2);
        let want = cone_surface_area(0.8, 1.4);
        assert!(
            (mesh_area(&cone) - want).abs() / want < 0.01,
            "cone {} vs {want}",
            mesh_area(&cone)
        );
        // Folded forms are closed-ish solids: apex / cap extents exist.
        let folded = unfold_cone(0.8, 1.4, 32, 0.0);
        assert!(folded.vertices.iter().any(|v| (v.pos.1 - 0.7).abs() < 1e-6));
    }

    #[test]
    fn prism_net_area_and_counts() {
        let net = unfold_prism(1.0, 2.0, 1.0);
        assert_eq!(net.vertices.len(), 20);
        let want = prism_surface_area(1.0, 2.0);
        assert!((mesh_area(&net) - want).abs() / want < 1e-5);
        let folded = unfold_prism(1.0, 2.0, 0.0);
        assert!((mesh_area(&folded) - want).abs() / want < 1e-5);
    }

    #[test]
    fn t_clamps_and_output_is_finite() {
        for t in [-5.0, 0.0, 0.5, 1.0, 99.0, f32::NAN] {
            for mesh in [
                unfold_box(1.0, 1.0, 1.0, t),
                unfold_cylinder(1.0, 1.0, 16, t),
                unfold_cone(1.0, 1.0, 16, t),
                unfold_prism(1.0, 1.0, t),
            ] {
                assert!(mesh.vertices.iter().all(|v| {
                    v.pos.0.is_finite() && v.pos.1.is_finite() && v.pos.2.is_finite()
                }));
            }
        }
        // Out-of-range t equals the clamped endpoint exactly.
        assert_eq!(
            unfold_box(1.0, 2.0, 3.0, 7.0),
            unfold_box(1.0, 2.0, 3.0, 1.0)
        );
        assert_eq!(
            unfold_box(1.0, 2.0, 3.0, -1.0),
            unfold_box(1.0, 2.0, 3.0, 0.0)
        );
        // Mid-unfold interpolates between folded and net positions.
        let mid = unfold_box(1.0, 1.0, 1.0, 0.5);
        let flat = unfold_box(1.0, 1.0, 1.0, 1.0);
        assert!(mid.vertices.iter().any(|v| v.pos.2.abs() > 0.01));
        assert!(flat.vertices.iter().all(|v| v.pos.2 == 0.0));
        // Degenerate dimensions sanitize instead of panicking.
        assert!(!unfold_box(f32::NAN, -1.0, 0.0, 0.5).vertices.is_empty());
    }
}
