//! Scene primitives: tissue membrane, cloth, globe, light-bending lens,
//! cells, currents, waves, beads (see [`PRIMITIVES`] registry).
//!
//! All four are deterministic CPU simulations/geometry with sanitized
//! inputs and finite outputs. The simulators ([`Tissue`], [`Cloth`])
//! preallocate every buffer at construction; `step` performs no
//! allocation and `mesh_into` reuses the caller's [`Mesh`], so they can
//! run per frame inside the phone budget. Grid sizes are capped.
//!
//! Honest boundary for light-bending: ray paths are computed exactly on
//! the CPU (Snell refraction through a spherical biconvex lens).
//! [`REFRACTION_WGSL`] is a ready-to-wire shader snippet, but
//! viz-render's current `DrawKind` set has no refraction kind, so it is
//! not yet consumed by the renderer — the CPU polylines are the
//! deliverable today (render them as ribbons).

use crate::drawing::{sane, sane_pos};
use crate::{Mesh, Vec3, Vertex};
use std::f32::consts::PI;

fn add(a: Vec3, b: Vec3) -> Vec3 {
    Vec3(a.0 + b.0, a.1 + b.1, a.2 + b.2)
}
fn scale(a: Vec3, s: f32) -> Vec3 {
    Vec3(a.0 * s, a.1 * s, a.2 * s)
}
fn dot(a: Vec3, b: Vec3) -> f32 {
    a.0 * b.0 + a.1 * b.1 + a.2 * b.2
}
fn sane3(v: Vec3) -> Vec3 {
    Vec3(sane(v.0), sane(v.1), sane(v.2))
}

const MAX_GRID: usize = 96;

// ------------------------------------------------------------ grid core
/// Shared verlet grid: positions, previous positions, a scratch buffer
/// (so `step` never allocates), pinned mask, structural constraints
/// derived from grid topology on the fly, and precomputed indices.
struct Grid {
    cols: usize,
    rows: usize,
    pos: Vec<Vec3>,
    prev: Vec<Vec3>,
    scratch: Vec<Vec3>,
    rest: Vec<Vec3>,
    pinned: Vec<bool>,
    rest_dx: f32,
    rest_dz: f32,
    indices: Vec<u32>,
}

impl Grid {
    fn new(
        cols: usize,
        rows: usize,
        place: impl Fn(usize, usize) -> Vec3,
        pin: impl Fn(usize, usize) -> bool,
    ) -> Self {
        let cols = cols.clamp(2, MAX_GRID);
        let rows = rows.clamp(2, MAX_GRID);
        let mut pos = Vec::with_capacity(cols * rows);
        let mut pinned = Vec::with_capacity(cols * rows);
        for r in 0..rows {
            for c in 0..cols {
                pos.push(sane3(place(c, r)));
                pinned.push(pin(c, r));
            }
        }
        let rest_dx = pos[1].sub(pos[0]).len().max(1e-6);
        let rest_dz = pos[cols].sub(pos[0]).len().max(1e-6);
        let mut indices = Vec::with_capacity((cols - 1) * (rows - 1) * 6);
        for r in 0..rows - 1 {
            for c in 0..cols - 1 {
                let a = (r * cols + c) as u32;
                let (b, d, e) = (a + 1, a + cols as u32, a + cols as u32 + 1);
                indices.extend_from_slice(&[a, d, b, b, d, e]);
            }
        }
        Self {
            cols,
            rows,
            prev: pos.clone(),
            scratch: pos.clone(),
            rest: pos.clone(),
            pos,
            pinned,
            rest_dx,
            rest_dz,
            indices,
        }
    }

    /// One verlet step: integrate with `accel(i, pos)`, then project
    /// structural distance constraints `iterations` times. Pinned
    /// points never move. No allocation.
    fn step(
        &mut self,
        dt: f32,
        damping: f32,
        iterations: u32,
        accel: impl Fn(usize, Vec3, Vec3) -> Vec3,
    ) {
        let dt = sane(dt).clamp(0.0, 1.0 / 30.0);
        if dt == 0.0 {
            return;
        }
        // Substep so large frame times stay stable; bounded work.
        let sub = ((dt / (1.0 / 240.0)).ceil() as u32).clamp(1, 8);
        let h = dt / sub as f32;
        let damp = sane(damping).clamp(0.0, 1.0);
        for _ in 0..sub {
            for i in 0..self.pos.len() {
                if self.pinned[i] {
                    self.scratch[i] = self.pos[i];
                    continue;
                }
                let vel = scale(self.pos[i].sub(self.prev[i]), damp);
                let a = sane3(accel(i, self.pos[i], self.rest[i]));
                self.scratch[i] = sane3(add(add(self.pos[i], vel), scale(a, h * h)));
            }
            std::mem::swap(&mut self.prev, &mut self.pos);
            std::mem::swap(&mut self.pos, &mut self.scratch);
            for _ in 0..iterations.clamp(1, 16) {
                self.satisfy();
            }
            for i in 0..self.pos.len() {
                if self.pinned[i] {
                    self.pos[i] = self.rest[i];
                    self.prev[i] = self.rest[i];
                }
            }
        }
    }

    fn satisfy(&mut self) {
        let (cols, rows) = (self.cols, self.rows);
        for r in 0..rows {
            for c in 0..cols {
                let i = r * cols + c;
                if c + 1 < cols {
                    self.constrain(i, i + 1, self.rest_dx);
                }
                if r + 1 < rows {
                    self.constrain(i, i + cols, self.rest_dz);
                }
            }
        }
    }

    fn constrain(&mut self, i: usize, j: usize, rest: f32) {
        let (pi, pj) = (self.pinned[i], self.pinned[j]);
        if pi && pj {
            return;
        }
        let delta = self.pos[j].sub(self.pos[i]);
        let dist = delta.len().max(1e-9);
        let diff = (dist - rest) / dist;
        let (wi, wj) = match (pi, pj) {
            (true, false) => (0.0, 1.0),
            (false, true) => (1.0, 0.0),
            _ => (0.5, 0.5),
        };
        self.pos[i] = add(self.pos[i], scale(delta, diff * wi));
        self.pos[j] = add(self.pos[j], scale(delta, -diff * wj));
    }

    fn mesh_into(&self, mesh: &mut Mesh) {
        mesh.vertices.clear();
        mesh.indices.clear();
        mesh.vertices.reserve(self.pos.len());
        mesh.indices.reserve(self.indices.len());
        for (i, p) in self.pos.iter().enumerate() {
            let (c, r) = (i % self.cols, i / self.cols);
            mesh.vertices.push(Vertex {
                pos: *p,
                normal: Vec3(0.0, 1.0, 0.0),
                uv: [
                    c as f32 / (self.cols - 1) as f32,
                    r as f32 / (self.rows - 1) as f32,
                ],
            });
        }
        mesh.indices.extend_from_slice(&self.indices);
        mesh.compute_normals();
    }
}

// ---------------------------------------------------------------- tissue
/// Soft-body tissue membrane: a horizontal mass-spring sheet (XZ
/// plane, edges pinned) with a weak spring back to its rest shape, so
/// a poke makes it bulge and oscillate with bounded amplitude instead
/// of tearing or exploding. Deterministic; step it with a fixed dt.
pub struct Tissue {
    grid: Grid,
    /// Rest-shape spring stiffness (1/s^2) and gravity (m/s^2, -Y).
    pub stiffness: f32,
    pub gravity: f32,
}

impl Tissue {
    pub fn new(cols: usize, rows: usize, width: f32, depth: f32) -> Self {
        let (w, d) = (sane_pos(width, 2.0), sane_pos(depth, 2.0));
        let (cols_c, rows_c) = (cols.clamp(2, MAX_GRID), rows.clamp(2, MAX_GRID));
        let grid = Grid::new(
            cols,
            rows,
            |c, r| {
                Vec3(
                    (c as f32 / (cols_c - 1) as f32 - 0.5) * w,
                    0.0,
                    (r as f32 / (rows_c - 1) as f32 - 0.5) * d,
                )
            },
            |c, r| c == 0 || r == 0 || c == cols_c - 1 || r == rows_c - 1,
        );
        Self {
            grid,
            stiffness: 60.0,
            gravity: 1.2,
        }
    }

    /// Displace the membrane with a smooth gaussian bulge (positive =
    /// up) centered at normalized `(u, v)` in 0..1. Edges stay pinned.
    pub fn poke(&mut self, u: f32, v: f32, strength: f32) {
        let (u, v, s) = (
            sane(u).clamp(0.0, 1.0),
            sane(v).clamp(0.0, 1.0),
            sane(strength).clamp(-2.0, 2.0),
        );
        let (cols, rows) = (self.grid.cols, self.grid.rows);
        for r in 0..rows {
            for c in 0..cols {
                let i = r * cols + c;
                if self.grid.pinned[i] {
                    continue;
                }
                let du = c as f32 / (cols - 1) as f32 - u;
                let dv = r as f32 / (rows - 1) as f32 - v;
                let fall = (-(du * du + dv * dv) / 0.04).exp();
                self.grid.pos[i].1 += s * fall;
                // Give it velocity too, so it oscillates through rest.
                self.grid.prev[i].1 -= s * fall * 0.5;
            }
        }
    }

    pub fn step(&mut self, dt: f32) {
        let (k, g) = (sane(self.stiffness).clamp(0.0, 500.0), sane(self.gravity));
        self.grid.step(dt, 0.985, 3, |_i, p, r| {
            Vec3(k * (r.0 - p.0), k * (r.1 - p.1) - g, k * (r.2 - p.2))
        });
    }

    pub fn positions(&self) -> &[Vec3] {
        &self.grid.pos
    }
    pub fn max_displacement(&self) -> f32 {
        self.grid
            .pos
            .iter()
            .zip(&self.grid.rest)
            .map(|(p, r)| p.sub(*r).len())
            .fold(0.0f32, f32::max)
    }
    pub fn mesh_into(&self, mesh: &mut Mesh) {
        self.grid.mesh_into(mesh);
    }
    pub fn mesh(&self) -> Mesh {
        let mut m = Mesh::default();
        self.mesh_into(&mut m);
        m
    }
}

// ----------------------------------------------------------------- cloth
/// Verlet cloth: a sheet in the XZ plane whose first row (z = -depth/2
/// edge) is pinned; gravity swings the free part down into a drape.
/// Optional constant wind force. Deterministic; no allocation in step.
pub struct Cloth {
    grid: Grid,
    pub gravity: f32,
    pub wind: Vec3,
    pub iterations: u32,
}

impl Cloth {
    pub fn new(cols: usize, rows: usize, width: f32, depth: f32) -> Self {
        let (w, d) = (sane_pos(width, 2.0), sane_pos(depth, 2.0));
        let (cols_c, rows_c) = (cols.clamp(2, MAX_GRID), rows.clamp(2, MAX_GRID));
        let grid = Grid::new(
            cols,
            rows,
            |c, r| {
                let u = c as f32 / (cols_c - 1) as f32;
                Vec3(
                    (u - 0.5) * w,
                    0.02 * (u * PI).sin(), // slight deterministic ripple
                    (r as f32 / (rows_c - 1) as f32 - 0.5) * d,
                )
            },
            |_c, r| r == 0,
        );
        Self {
            grid,
            gravity: 9.8,
            wind: Vec3(0.0, 0.0, 0.0),
            iterations: 4,
        }
    }

    pub fn step(&mut self, dt: f32) {
        let a = Vec3(
            sane(self.wind.0),
            -sane(self.gravity).abs() + sane(self.wind.1),
            sane(self.wind.2),
        );
        let iters = self.iterations;
        self.grid.step(dt, 0.99, iters, |_, _, _| a);
    }

    pub fn positions(&self) -> &[Vec3] {
        &self.grid.pos
    }
    pub fn is_pinned(&self, index: usize) -> bool {
        self.grid.pinned.get(index).copied().unwrap_or(false)
    }
    pub fn cols(&self) -> usize {
        self.grid.cols
    }
    pub fn mesh_into(&self, mesh: &mut Mesh) {
        self.grid.mesh_into(mesh);
    }
    pub fn mesh(&self) -> Mesh {
        let mut m = Mesh::default();
        self.mesh_into(&mut m);
        m
    }
}

// ----------------------------------------------------------------- globe
/// Position on a globe: latitude/longitude in degrees, radius `r`.
/// Convention: lat 0, lon 0 -> +Z; lon +90 -> +X; lat +90 -> +Y (pole).
/// Inputs clamp to valid ranges; output is finite.
pub fn marker_position(lat_deg: f32, lon_deg: f32, radius: f32) -> Vec3 {
    let lat = sane(lat_deg).clamp(-90.0, 90.0).to_radians();
    let lon = sane(lon_deg).to_radians();
    let r = sane_pos(radius, 1.0);
    Vec3(
        r * lat.cos() * lon.sin(),
        r * lat.sin(),
        r * lat.cos() * lon.cos(),
    )
}

/// UV sphere mesh centered at the origin. `lat_segments` pole-to-pole,
/// `lon_segments` around; both clamped. Normals are exact (radial).
pub fn globe_mesh(radius: f32, lat_segments: usize, lon_segments: usize) -> Mesh {
    let mut mesh = Mesh::default();
    globe_mesh_into(radius, lat_segments, lon_segments, &mut mesh);
    mesh
}

pub fn globe_mesh_into(radius: f32, lat_segments: usize, lon_segments: usize, mesh: &mut Mesh) {
    let r = sane_pos(radius, 1.0);
    let lat_n = lat_segments.clamp(2, 128);
    let lon_n = lon_segments.clamp(3, 256);
    mesh.vertices.clear();
    mesh.indices.clear();
    mesh.vertices.reserve((lat_n + 1) * (lon_n + 1));
    mesh.indices.reserve(lat_n * lon_n * 6);
    for i in 0..=lat_n {
        let lat = 90.0 - 180.0 * i as f32 / lat_n as f32;
        for j in 0..=lon_n {
            let lon = 360.0 * j as f32 / lon_n as f32;
            let p = marker_position(lat, lon, r);
            mesh.vertices.push(Vertex {
                pos: p,
                normal: p.norm(),
                uv: [j as f32 / lon_n as f32, i as f32 / lat_n as f32],
            });
        }
    }
    let stride = (lon_n + 1) as u32;
    for i in 0..lat_n as u32 {
        for j in 0..lon_n as u32 {
            let a = i * stride + j;
            let (b, c, d) = (a + 1, a + stride, a + stride + 1);
            mesh.indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
}

/// Latitude/longitude graticule as polylines slightly above the surface
/// (`radius * 1.002`), ready to ribbon or line-render. Steps in degrees
/// (clamped 5..=90); each line is sampled every 3 degrees.
pub fn lat_long_lines(radius: f32, lat_step_deg: f32, lon_step_deg: f32) -> Vec<Vec<Vec3>> {
    let r = sane_pos(radius, 1.0) * 1.002;
    let lat_step = sane(lat_step_deg).abs().clamp(5.0, 90.0);
    let lon_step = sane(lon_step_deg).abs().clamp(5.0, 90.0);
    let mut lines = Vec::new();
    let mut lat = -90.0 + lat_step;
    while lat < 90.0 {
        lines.push(
            (0..=120)
                .map(|k| marker_position(lat, k as f32 * 3.0, r))
                .collect(),
        );
        lat += lat_step;
    }
    let mut lon = 0.0;
    while lon < 360.0 {
        lines.push(
            (0..=60)
                .map(|k| marker_position(-90.0 + k as f32 * 3.0, lon, r))
                .collect(),
        );
        lon += lon_step;
    }
    lines
}

/// Small octahedron marker sitting on the globe surface at lat/lon,
/// apex pointing radially outward. `size` is its half-extent.
pub fn marker_mesh(lat_deg: f32, lon_deg: f32, radius: f32, size: f32) -> Mesh {
    let center = marker_position(lat_deg, lon_deg, radius);
    let up = center.norm();
    let s = sane_pos(size, 0.05);
    // Tangent frame (stable except exactly at the poles, handled by
    // picking a different reference axis there).
    let reference = if up.1.abs() > 0.9 {
        Vec3(1.0, 0.0, 0.0)
    } else {
        Vec3(0.0, 1.0, 0.0)
    };
    let t1 = up.cross(reference).norm();
    let t2 = up.cross(t1).norm();
    let pts = [
        add(center, scale(up, s)),
        add(center, scale(up, -s)),
        add(center, scale(t1, s)),
        add(center, scale(t1, -s)),
        add(center, scale(t2, s)),
        add(center, scale(t2, -s)),
    ];
    let faces = [
        [0, 2, 4],
        [0, 4, 3],
        [0, 3, 5],
        [0, 5, 2],
        [1, 4, 2],
        [1, 3, 4],
        [1, 5, 3],
        [1, 2, 5],
    ];
    let mut mesh = Mesh::default();
    for f in faces {
        let base = mesh.vertices.len() as u32;
        for &i in &f {
            mesh.vertices.push(Vertex {
                pos: pts[i],
                normal: up,
                uv: [0.5, 0.5],
            });
        }
        mesh.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }
    mesh.compute_normals();
    mesh
}

// ---------------------------------------------------------- light bending
/// Spherical biconvex lens, optical axis = X, centered at the origin.
/// Both surfaces have radius of curvature `curvature_radius`; the lens
/// is `thickness` thick on axis and clipped at `aperture_radius`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lens {
    pub curvature_radius: f32,
    pub thickness: f32,
    pub aperture_radius: f32,
    pub refractive_index: f32,
}

impl Lens {
    pub fn new(curvature_radius: f32, thickness: f32, aperture_radius: f32, n: f32) -> Self {
        let r = sane_pos(curvature_radius, 2.0);
        Self {
            curvature_radius: r,
            // A biconvex lens cannot be thicker than 2R.
            thickness: sane_pos(thickness, 0.4).min(2.0 * r * 0.999),
            aperture_radius: sane_pos(aperture_radius, 0.8).min(r * 0.999),
            refractive_index: sane(n).clamp(1.0, 3.0),
        }
    }

    /// Thick-lens focal length (lensmaker's equation), from the center.
    pub fn focal_length(&self) -> f32 {
        let (r, t, n) = (self.curvature_radius, self.thickness, self.refractive_index);
        let inv = (n - 1.0) * (2.0 / r - (n - 1.0) * t / (n * r * r));
        if inv.abs() < 1e-9 {
            f32::INFINITY
        } else {
            1.0 / inv
        }
    }

    /// Lathe mesh of the lens solid (surface of revolution about X).
    pub fn mesh(&self, segments: usize, rings: usize) -> Mesh {
        let seg = segments.clamp(8, 256);
        let rings = rings.clamp(2, 64);
        let (r, t, ap) = (self.curvature_radius, self.thickness, self.aperture_radius);
        // Profile: (x, radial) from left pole out to the rim, then
        // back in to the right pole.
        let half_t = t / 2.0;
        let surf_x = |radial: f32| (r * r - radial * radial).max(0.0).sqrt() - (r - half_t);
        let mut profile: Vec<(f32, f32)> = Vec::with_capacity(rings * 2);
        for i in 0..=rings {
            let radial = ap * i as f32 / rings as f32;
            profile.push((-surf_x(radial), radial));
        }
        for i in (0..=rings).rev() {
            let radial = ap * i as f32 / rings as f32;
            profile.push((surf_x(radial), radial));
        }
        let ring_pts: Vec<Vec<Vec3>> = profile
            .iter()
            .map(|&(x, radial)| crate::ring_x(x, radial.max(1e-5), seg))
            .collect();
        crate::lofted_shell(&ring_pts)
    }
}

/// Snell's law: refraction angle (radians) for incidence angle
/// `theta_i` going from index `n1` to `n2`. `None` on total internal
/// reflection.
pub fn snell_angle(theta_i: f32, n1: f32, n2: f32) -> Option<f32> {
    let (n1, n2) = (sane(n1).clamp(0.1, 10.0), sane(n2).clamp(0.1, 10.0));
    let s = n1 / n2 * sane(theta_i).sin();
    if s.abs() > 1.0 { None } else { Some(s.asin()) }
}

/// Vector Snell refraction. `dir` and `normal` need not be unit;
/// `normal` must face against `dir` (dot < 0) for the standard form —
/// it is flipped automatically if needed. `None` on TIR.
pub fn snell_refract(dir: Vec3, normal: Vec3, n1: f32, n2: f32) -> Option<Vec3> {
    let d = sane3(dir).norm();
    let mut n = sane3(normal).norm();
    if dot(d, n) > 0.0 {
        n = scale(n, -1.0);
    }
    let eta = sane(n1).clamp(0.1, 10.0) / sane(n2).clamp(0.1, 10.0);
    let cos_i = -dot(d, n);
    let k = 1.0 - eta * eta * (1.0 - cos_i * cos_i);
    if k < 0.0 {
        return None;
    }
    Some(sane3(add(scale(d, eta), scale(n, eta * cos_i - k.sqrt()))).norm())
}

/// Intersect a ray with a sphere; returns the nearest positive `t`.
fn ray_sphere(origin: Vec3, dir: Vec3, center: Vec3, radius: f32) -> Option<f32> {
    let oc = origin.sub(center);
    let b = dot(oc, dir);
    let c = dot(oc, oc) - radius * radius;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let sq = disc.sqrt();
    [-b - sq, -b + sq].into_iter().find(|t| *t > 1e-6)
}

/// Trace one ray through the lens. Returns the polyline
/// `[origin, entry, exit, end]` when it refracts through,
/// `[origin, end]` when it misses the aperture, and
/// `[origin, entry, exit, reflected_end]`-style termination on total
/// internal reflection at the second surface (documented, finite).
/// `extend` is how far past the lens (or past a miss) to draw.
pub fn ray_through_lens(origin: Vec3, dir: Vec3, lens: &Lens, extend: f32) -> Vec<Vec3> {
    let origin = sane3(origin);
    let dir = sane3(dir).norm();
    let extend = sane_pos(extend, 2.0);
    let (r, half_t, ap, n) = (
        lens.curvature_radius,
        lens.thickness / 2.0,
        lens.aperture_radius,
        lens.refractive_index,
    );
    // Left surface: sphere center at +(R - t/2) on X; the visible cap
    // is its left side. Right surface mirrored.
    let c_left = Vec3(r - half_t, 0.0, 0.0);
    let c_right = Vec3(-(r - half_t), 0.0, 0.0);
    let radial = |p: Vec3| (p.1 * p.1 + p.2 * p.2).sqrt();
    let miss = vec![origin, add(origin, scale(dir, extend))];
    let Some(t1) = ray_sphere(origin, dir, c_left, r) else {
        return miss;
    };
    let entry = add(origin, scale(dir, t1));
    if radial(entry) > ap || entry.0 > 0.0 {
        return miss;
    }
    let n_entry = entry.sub(c_left).norm();
    let Some(inside) = snell_refract(dir, n_entry, 1.0, n) else {
        return vec![origin, entry, add(entry, scale(dir, extend))];
    };
    let Some(t2) = ray_sphere(entry, inside, c_right, r) else {
        return vec![origin, entry, add(entry, scale(inside, extend))];
    };
    let exit = add(entry, scale(inside, t2));
    if radial(exit) > ap {
        return vec![origin, entry, exit, add(exit, scale(inside, extend))];
    }
    let n_exit = exit.sub(c_right).norm();
    match snell_refract(inside, n_exit, n, 1.0) {
        Some(out) => vec![origin, entry, exit, add(exit, scale(out, extend))],
        None => {
            // Total internal reflection: reflect and terminate.
            let reflected = inside.sub(scale(n_exit, 2.0 * dot(inside, n_exit)));
            vec![
                origin,
                entry,
                exit,
                add(exit, scale(reflected.norm(), extend * 0.5)),
            ]
        }
    }
}

/// A fan of parallel rays (along +X) at heights across the aperture,
/// for the classic converging-lens diagram.
pub fn parallel_rays(lens: &Lens, count: usize, start_x: f32, extend: f32) -> Vec<Vec<Vec3>> {
    let count = count.clamp(1, 64);
    let ap = lens.aperture_radius * 0.92;
    (0..count)
        .map(|i| {
            let y = if count == 1 {
                0.0
            } else {
                (i as f32 / (count - 1) as f32 * 2.0 - 1.0) * ap
            };
            ray_through_lens(
                Vec3(sane(start_x), y, 0.0),
                Vec3(1.0, 0.0, 0.0),
                lens,
                extend,
            )
        })
        .collect()
}

/// WGSL refraction shading snippet (Fresnel + refract), ready to wire
/// into viz-render when a refraction `DrawKind` lands. Not yet consumed
/// by the renderer — see the module-level honest boundary.
pub const REFRACTION_WGSL: &str = r#"
// Light-bending (refraction) shading: Snell refraction via the WGSL
// refract() builtin + Schlick Fresnel mix against a sky gradient.
// eta = n_air / n_material (e.g. 1.0 / 1.5 for glass).
fn refraction_color(view_dir: vec3<f32>, normal: vec3<f32>, eta: f32) -> vec3<f32> {
    let n = normalize(normal);
    let v = normalize(view_dir);
    let cos_i = clamp(dot(-v, n), 0.0, 1.0);
    let f0 = pow((1.0 - eta) / (1.0 + eta), 2.0);
    let fresnel = f0 + (1.0 - f0) * pow(1.0 - cos_i, 5.0);
    let refracted = refract(v, n, eta);
    // Bent background sample direction: gradient stands in for an env map.
    let sky = mix(vec3<f32>(0.75, 0.85, 1.0), vec3<f32>(0.15, 0.35, 0.75),
                  clamp(refracted.y * 0.5 + 0.5, 0.0, 1.0));
    let reflected = mix(vec3<f32>(0.9), vec3<f32>(0.4, 0.6, 0.9),
                        clamp(reflect(v, n).y * 0.5 + 0.5, 0.0, 1.0));
    return mix(sky, reflected, fresnel);
}
"#;

// ---------------------------------------------------------------- cells
/// Membrane-bound cell: a wobbling spherical membrane with a nucleus
/// sphere inside, for biology lessons (immune response, mitosis).
/// The membrane radius is modulated by a few spherical harmonics
/// over time, so the cell visibly breathes/deforms without tearing;
/// volume/area are the analytic sphere values at the mean radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    pub radius: f32,
    /// Nucleus radius as a fraction of the cell radius (0..0.9).
    pub nucleus_ratio: f32,
    /// Membrane wobble amplitude as a fraction of the radius (0..0.3).
    pub wobble: f32,
}

impl Cell {
    pub fn new(radius: f32, nucleus_ratio: f32, wobble: f32) -> Self {
        Self {
            radius: sane_pos(radius, 1.0),
            nucleus_ratio: sane(nucleus_ratio).clamp(0.0, 0.9),
            wobble: sane(wobble).clamp(0.0, 0.3),
        }
    }

    pub fn volume(&self) -> f32 {
        4.0 / 3.0 * PI * self.radius.powi(3)
    }

    pub fn surface_area(&self) -> f32 {
        4.0 * PI * self.radius * self.radius
    }

    /// Membrane radius in direction `dir` (unit) at time `t` seconds.
    pub fn membrane_radius(&self, dir: Vec3, t: f32) -> f32 {
        let t = sane(t);
        let d = sane3(dir).norm();
        let m = 1.0
            + self.wobble
                * (0.6 * (3.0 * d.0 + 2.0 * t).sin()
                    + 0.4 * (4.0 * d.1 - 1.7 * t).sin()
                    + 0.5 * (5.0 * d.2 + 1.3 * t).cos())
                / 1.5;
        self.radius * m.max(0.5)
    }

    /// Membrane + nucleus as one mesh (nucleus offset toward +X so it
    /// reads through a translucent membrane material).
    pub fn mesh(&self, center: Vec3, t: f32, segments: usize) -> Mesh {
        let center = sane3(center);
        let seg = segments.clamp(8, 96);
        let rings = (seg / 2).max(4);
        let mut mesh = Mesh::default();
        // Membrane: lat/lon grid displaced by membrane_radius.
        let base = mesh.vertices.len() as u32;
        for i in 0..=rings {
            let lat = PI * i as f32 / rings as f32; // 0..pi from +Y
            for j in 0..=seg {
                let lon = 2.0 * PI * j as f32 / seg as f32;
                let dir = Vec3(lat.sin() * lon.cos(), lat.cos(), lat.sin() * lon.sin());
                let r = self.membrane_radius(dir, t);
                mesh.vertices.push(Vertex {
                    pos: add(center, scale(dir, r)),
                    normal: dir,
                    uv: [j as f32 / seg as f32, i as f32 / rings as f32],
                });
            }
        }
        let stride = (seg + 1) as u32;
        for i in 0..rings as u32 {
            for j in 0..seg as u32 {
                let a = base + i * stride + j;
                let (b, c, d) = (a + 1, a + stride, a + stride + 1);
                mesh.indices.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
        // Nucleus: plain sphere, offset inside the membrane.
        if self.nucleus_ratio > 0.0 {
            let nucleus = globe_mesh(self.radius * self.nucleus_ratio, rings, seg);
            let offset = add(center, Vec3(self.radius * 0.25, 0.0, 0.0));
            let nbase = mesh.vertices.len() as u32;
            for v in &nucleus.vertices {
                mesh.vertices.push(Vertex {
                    pos: add(offset, v.pos),
                    normal: v.normal,
                    uv: v.uv,
                });
            }
            mesh.indices
                .extend(nucleus.indices.iter().map(|i| i + nbase));
        }
        mesh.compute_normals();
        mesh
    }
}

/// A small colony of cells on a jittered grid (deterministic jitter
/// from index hashing — same layout every run, no RNG state).
pub fn cell_colony_mesh(count: usize, radius: f32, t: f32, segments: usize) -> Mesh {
    let count = count.clamp(1, 64);
    let r = sane_pos(radius, 0.5);
    let cols = (count as f32).sqrt().ceil() as usize;
    let mut mesh = Mesh::default();
    for i in 0..count {
        let (cx, cz) = ((i % cols) as f32, (i / cols) as f32);
        // Deterministic pseudo-jitter in [-0.3, 0.3] of the spacing.
        let hash = |n: usize| {
            let x = (n as f32 * 12.9898).sin() * 43_758.547;
            (x - x.floor() - 0.5) * 0.6
        };
        let center = Vec3(
            (cx + hash(i)) * r * 2.4,
            hash(i + 100) * r * 0.5,
            (cz + hash(i + 200)) * r * 2.4,
        );
        let cell = Cell::new(r, 0.45, 0.08).mesh(center, sane(t) + i as f32 * 0.37, segments);
        let base = mesh.vertices.len() as u32;
        mesh.vertices.extend(cell.vertices);
        mesh.indices.extend(cell.indices.iter().map(|ix| ix + base));
    }
    mesh
}

// -------------------------------------------------------------- currents
/// Flow-field streamlines (ocean/air currents, field lines): RK2
/// (midpoint) integration of `field` from each seed, so curved flow
/// is followed accurately at phone-friendly step counts. Steps and
/// seeds are capped; a non-finite field value stops that line
/// instead of poisoning the mesh.
pub fn current_streamlines(
    field: impl Fn(Vec3) -> Vec3,
    seeds: &[Vec3],
    steps: usize,
    dt: f32,
) -> Vec<Vec<Vec3>> {
    let steps = steps.clamp(1, 512);
    let dt = sane(dt).clamp(0.0, 1.0);
    seeds
        .iter()
        .take(256)
        .map(|seed| {
            let mut p = sane3(*seed);
            let mut line = Vec::with_capacity(steps + 1);
            line.push(p);
            for _ in 0..steps {
                let v1 = sane3(field(p));
                let mid = add(p, scale(v1, dt * 0.5));
                let v2 = sane3(field(mid));
                p = add(p, scale(v2, dt));
                if !p.0.is_finite() || !p.1.is_finite() || !p.2.is_finite() {
                    break;
                }
                line.push(p);
            }
            line
        })
        .collect()
}

/// Solid-body vortex field around the Y axis through `center`:
/// tangential velocity proportional to radius (ocean gyre / cyclone
/// teaching model), plus a gentle inward spiral when `inflow > 0`.
pub fn vortex_field(center: Vec3, strength: f32, inflow: f32) -> impl Fn(Vec3) -> Vec3 {
    let center = sane3(center);
    let strength = sane(strength).clamp(-10.0, 10.0);
    let inflow = sane(inflow).clamp(-1.0, 1.0);
    move |p: Vec3| {
        let d = sane3(p).sub(center);
        Vec3(
            -strength * d.2 - inflow * d.0,
            0.0,
            strength * d.0 - inflow * d.2,
        )
    }
}

/// Streamlines as flat ribbon quads (width across, facing +Y) so the
/// solid/volumetric renderer can draw currents without line support.
pub fn streamline_mesh(lines: &[Vec<Vec3>], width: f32) -> Mesh {
    let half = sane_pos(width, 0.05) * 0.5;
    let mut mesh = Mesh::default();
    for line in lines.iter().take(256) {
        if line.len() < 2 {
            continue;
        }
        let base = mesh.vertices.len() as u32;
        for (i, p) in line.iter().enumerate() {
            let p = sane3(*p);
            let next = sane3(line[(i + 1).min(line.len() - 1)]);
            let prev = sane3(line[i.saturating_sub(1)]);
            let tangent = next.sub(prev).norm();
            // Side vector horizontal-perpendicular to the tangent.
            let mut side = Vec3(-tangent.2, 0.0, tangent.0);
            if side.len() < 1e-6 {
                side = Vec3(1.0, 0.0, 0.0);
            }
            let side = scale(side.norm(), half);
            for s in [1.0f32, -1.0] {
                mesh.vertices.push(Vertex {
                    pos: add(p, scale(side, s)),
                    normal: Vec3(0.0, 1.0, 0.0),
                    uv: [
                        i as f32 / (line.len() - 1) as f32,
                        if s > 0.0 { 0.0 } else { 1.0 },
                    ],
                });
            }
        }
        for i in 0..line.len() as u32 - 1 {
            let a = base + i * 2;
            mesh.indices
                .extend_from_slice(&[a, a + 2, a + 1, a + 1, a + 2, a + 3]);
        }
    }
    mesh.compute_normals();
    mesh
}

// ----------------------------------------------------------------- waves
/// Analytic wave height: two crossing sine trains (interference
/// lessons). `amplitude` in world units, `wavelength` the primary
/// train's wavelength; the second train runs at 0.63x wavelength on
/// a diagonal, so the surface shows a real interference pattern.
pub fn wave_height(x: f32, z: f32, t: f32, amplitude: f32, wavelength: f32) -> f32 {
    let a = sane(amplitude).clamp(0.0, 10.0);
    let lambda = sane_pos(wavelength, 2.0);
    let k = 2.0 * PI / lambda;
    let (x, z, t) = (sane(x), sane(z), sane(t));
    a * (k * x - 2.0 * t).sin() + 0.6 * a * (k * 0.63 * (x * 0.7 + z * 0.7) - 1.4 * t).sin()
}

/// Wave surface heightfield mesh over a `width` x `depth` patch
/// centered at the origin, displaced by [`wave_height`].
pub fn wave_surface_mesh(
    cols: usize,
    rows: usize,
    width: f32,
    depth: f32,
    amplitude: f32,
    wavelength: f32,
    t: f32,
) -> Mesh {
    let cols = cols.clamp(2, MAX_GRID);
    let rows = rows.clamp(2, MAX_GRID);
    let (w, d) = (sane_pos(width, 4.0), sane_pos(depth, 4.0));
    let mut mesh = Mesh::default();
    mesh.vertices.reserve(cols * rows);
    mesh.indices.reserve((cols - 1) * (rows - 1) * 6);
    for r in 0..rows {
        for c in 0..cols {
            let x = (c as f32 / (cols - 1) as f32 - 0.5) * w;
            let z = (r as f32 / (rows - 1) as f32 - 0.5) * d;
            mesh.vertices.push(Vertex {
                pos: Vec3(x, wave_height(x, z, t, amplitude, wavelength), z),
                normal: Vec3(0.0, 1.0, 0.0),
                uv: [c as f32 / (cols - 1) as f32, r as f32 / (rows - 1) as f32],
            });
        }
    }
    for r in 0..rows - 1 {
        for c in 0..cols - 1 {
            let a = (r * cols + c) as u32;
            let (b, d2, e) = (a + 1, a + cols as u32, a + cols as u32 + 1);
            mesh.indices.extend_from_slice(&[a, d2, b, b, d2, e]);
        }
    }
    mesh.compute_normals();
    mesh
}

// ----------------------------------------------------------------- beads
/// Bead positions along a sagging string between two anchors: a
/// parabola approximating the catenary (exact at the anchors,
/// `sag` deep at the middle), evenly spaced in the parameter.
pub fn bead_positions(start: Vec3, end: Vec3, sag: f32, count: usize) -> Vec<Vec3> {
    let (start, end) = (sane3(start), sane3(end));
    let sag = sane(sag).clamp(0.0, 100.0);
    let count = count.clamp(1, 256);
    (0..count)
        .map(|i| {
            let u = if count == 1 {
                0.5
            } else {
                i as f32 / (count - 1) as f32
            };
            let mut p = add(start, scale(end.sub(start), u));
            p.1 -= sag * 4.0 * u * (1.0 - u);
            p
        })
        .collect()
}

/// Beads on a string as one mesh: a sphere per bead (counting /
/// abacus / molecular-chain lessons). Bead radius shrinks to fit
/// the spacing so neighbours touch but never deeply overlap.
pub fn bead_chain_mesh(
    start: Vec3,
    end: Vec3,
    sag: f32,
    count: usize,
    radius: f32,
    segments: usize,
) -> Mesh {
    let positions = bead_positions(start, end, sag, count);
    let spacing = if positions.len() > 1 {
        positions[1].sub(positions[0]).len()
    } else {
        sane_pos(radius, 0.2) * 2.0
    };
    let r = sane_pos(radius, 0.2).min(spacing * 0.55).max(1e-4);
    let seg = segments.clamp(6, 48);
    let mut mesh = Mesh::default();
    for center in positions {
        let bead = globe_mesh(r, (seg / 2).max(3), seg);
        let base = mesh.vertices.len() as u32;
        for v in &bead.vertices {
            mesh.vertices.push(Vertex {
                pos: add(center, v.pos),
                normal: v.normal,
                uv: v.uv,
            });
        }
        mesh.indices.extend(bead.indices.iter().map(|i| i + base));
    }
    mesh
}

// ------------------------------------------------- helix / gear / molecule
/// Double-helix backbone points (DNA, spring, screw): two strands offset
/// by PI, `turns` full rotations over `height`, sanitized inputs.
pub fn helix_points(turns: f32, height: f32, radius: f32, samples: usize) -> Vec<Vec3> {
    let turns = sane(turns).clamp(0.1, 40.0);
    let height = sane_pos(height, 3.0);
    let radius = sane_pos(radius, 0.8);
    let n = samples.clamp(8, 2048);
    (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            let a = t * turns * 2.0 * PI;
            Vec3(radius * a.cos(), (t - 0.5) * height, radius * a.sin())
        })
        .collect()
}

/// Tube mesh along a polyline (helix strands, bonds, wires).
pub fn tube_mesh(points: &[Vec3], tube_radius: f32, sides: usize) -> Mesh {
    let r = sane_pos(tube_radius, 0.08);
    let sides = sides.clamp(3, 24);
    let mut mesh = Mesh::default();
    if points.len() < 2 {
        return mesh;
    }
    for (i, p) in points.iter().enumerate() {
        let p = sane3(*p);
        let tangent = if i + 1 < points.len() {
            sane3(points[i + 1]).sub(p)
        } else {
            p.sub(sane3(points[i - 1]))
        }
        .norm();
        let helper = if tangent.1.abs() < 0.9 {
            Vec3(0.0, 1.0, 0.0)
        } else {
            Vec3(1.0, 0.0, 0.0)
        };
        let n1 = tangent.cross(helper).norm();
        let n2 = tangent.cross(n1).norm();
        for j in 0..sides {
            let a = j as f32 / sides as f32 * 2.0 * PI;
            let off = add(scale(n1, r * a.cos()), scale(n2, r * a.sin()));
            mesh.vertices.push(Vertex {
                pos: add(p, off),
                normal: off.norm(),
                uv: [0.0, 0.0],
            });
        }
    }
    for i in 0..points.len() - 1 {
        for j in 0..sides {
            let a = (i * sides + j) as u32;
            let b = (i * sides + (j + 1) % sides) as u32;
            let c = a + sides as u32;
            let d = b + sides as u32;
            mesh.indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    mesh
}

pub fn helix_mesh(turns: f32, height: f32, radius: f32) -> Mesh {
    let a = helix_points(turns, height, radius, 220);
    let b: Vec<Vec3> = a.iter().map(|p| Vec3(-p.0, p.1, -p.2)).collect();
    let mut mesh = tube_mesh(&a, 0.07, 8);
    let other = tube_mesh(&b, 0.07, 8);
    let base = mesh.vertices.len() as u32;
    mesh.vertices.extend(other.vertices);
    mesh.indices.extend(other.indices.iter().map(|i| i + base));
    // Rungs every 20 samples connect the strands (base pairs).
    for i in (0..a.len()).step_by(20) {
        let rung = tube_mesh(&[a[i], b[i]], 0.035, 6);
        let base = mesh.vertices.len() as u32;
        mesh.vertices.extend(rung.vertices);
        mesh.indices.extend(rung.indices.iter().map(|i| i + base));
    }
    mesh
}

/// Involute-ish gear outline extruded: `teeth` trapezoidal teeth between
/// root and tip radius, exact tooth count, sanitized inputs.
pub fn gear_mesh(teeth: usize, root_radius: f32, tip_radius: f32, thickness: f32) -> Mesh {
    let teeth = teeth.clamp(4, 128);
    let root = sane_pos(root_radius, 1.2);
    let tip = sane_pos(tip_radius, 1.5).max(root + 0.01);
    let half = sane_pos(thickness, 0.4) / 2.0;
    let mut outline: Vec<Vec3> = Vec::new();
    for t in 0..teeth {
        let base = t as f32 / teeth as f32 * 2.0 * PI;
        let step = 2.0 * PI / teeth as f32;
        for (frac, r) in [
            (0.0, root),
            (0.25, root),
            (0.4, tip),
            (0.65, tip),
            (0.8, root),
        ] {
            let a = base + frac * step;
            outline.push(Vec3(r * a.cos(), r * a.sin(), 0.0));
        }
    }
    let mut mesh = Mesh::default();
    let n = outline.len();
    for z in [-half, half] {
        for p in &outline {
            mesh.vertices.push(Vertex {
                pos: Vec3(p.0, p.1, z),
                normal: Vec3(0.0, 0.0, z.signum()),
                uv: [0.0, 0.0],
            });
        }
    }
    // Side walls.
    for i in 0..n {
        let j = (i + 1) % n;
        let (a, b, c, d) = (i as u32, j as u32, (i + n) as u32, (j + n) as u32);
        mesh.indices.extend_from_slice(&[a, b, c, b, d, c]);
    }
    // Front/back fans around centroid vertices.
    let front = mesh.vertices.len() as u32;
    mesh.vertices.push(Vertex {
        pos: Vec3(0.0, 0.0, half),
        normal: Vec3(0.0, 0.0, 1.0),
        uv: [0.0, 0.0],
    });
    let back = mesh.vertices.len() as u32;
    mesh.vertices.push(Vertex {
        pos: Vec3(0.0, 0.0, -half),
        normal: Vec3(0.0, 0.0, -1.0),
        uv: [0.0, 0.0],
    });
    for i in 0..n {
        let j = (i + 1) % n;
        mesh.indices
            .extend_from_slice(&[front, (i + n) as u32, (j + n) as u32]);
        mesh.indices.extend_from_slice(&[back, j as u32, i as u32]);
    }
    mesh.compute_normals();
    mesh
}

/// Ball-and-stick molecule: atoms as spheres, bonds as tubes.
pub fn molecule_mesh(atoms: &[(Vec3, f32)], bonds: &[(usize, usize)]) -> Mesh {
    let mut mesh = Mesh::default();
    for (center, radius) in atoms.iter().take(512) {
        let sphere = globe_mesh(sane_pos(*radius, 0.3), 14, 20);
        let base = mesh.vertices.len() as u32;
        let c = sane3(*center);
        mesh.vertices.extend(sphere.vertices.iter().map(|v| Vertex {
            pos: add(v.pos, c),
            normal: v.normal,
            uv: v.uv,
        }));
        mesh.indices.extend(sphere.indices.iter().map(|i| i + base));
    }
    for (a, b) in bonds.iter().take(1024) {
        if *a < atoms.len() && *b < atoms.len() {
            let tube = tube_mesh(&[atoms[*a].0, atoms[*b].0], 0.07, 8);
            let base = mesh.vertices.len() as u32;
            mesh.vertices.extend(tube.vertices);
            mesh.indices.extend(tube.indices.iter().map(|i| i + base));
        }
    }
    mesh
}

pub fn water_molecule_mesh() -> Mesh {
    // H-O-H angle 104.5 degrees, O-H 0.96 angstrom scaled x1.4.
    let half = (104.5f32 / 2.0).to_radians();
    let d = 1.34;
    molecule_mesh(
        &[
            (Vec3(0.0, 0.0, 0.0), 0.62),
            (Vec3(d * half.sin(), d * half.cos(), 0.0), 0.34),
            (Vec3(-d * half.sin(), d * half.cos(), 0.0), 0.34),
        ],
        &[(0, 1), (0, 2)],
    )
}

// -------------------------------------------------------------- registry
/// Every named scene primitive this module can build, in registry
/// order. Countable surface for audits/MCP: 11 primitives (tissue,
/// cloth, globe, lens, cells, currents, waves, beads, helix, gear,
/// molecule).
pub const PRIMITIVES: [&str; 11] = [
    "tissue", "cloth", "globe", "lens", "cells", "currents", "waves", "beads", "helix", "gear",
    "molecule",
];

/// Build a demo mesh for a registered primitive by name (the same
/// builders lessons use, at teaching scale). `None` for unknown
/// names — the registry never advertises a primitive it cannot build.
pub fn primitive_demo_mesh(name: &str) -> Option<Mesh> {
    Some(match name {
        "tissue" => {
            let mut tissue = Tissue::new(16, 16, 3.0, 3.0);
            tissue.poke(0.5, 0.5, 1.0);
            for _ in 0..30 {
                tissue.step(1.0 / 60.0);
            }
            tissue.mesh()
        }
        "cloth" => {
            let mut cloth = Cloth::new(16, 16, 3.0, 3.0);
            for _ in 0..30 {
                cloth.step(1.0 / 60.0);
            }
            cloth.mesh()
        }
        "globe" => globe_mesh(1.5, 24, 36),
        "lens" => Lens::new(2.0, 0.5, 1.0, 1.5).mesh(48, 16),
        "cells" => cell_colony_mesh(7, 0.55, 1.0, 32),
        "currents" => {
            let seeds: Vec<Vec3> = (0..8)
                .map(|i| {
                    let a = i as f32 / 8.0 * 2.0 * PI;
                    Vec3(1.6 * a.cos(), 0.0, 1.6 * a.sin())
                })
                .collect();
            let lines = current_streamlines(
                vortex_field(Vec3(0.0, 0.0, 0.0), 0.9, 0.04),
                &seeds,
                90,
                0.05,
            );
            streamline_mesh(&lines, 0.09)
        }
        "waves" => wave_surface_mesh(40, 40, 5.0, 5.0, 0.28, 2.2, 1.0),
        "beads" => bead_chain_mesh(Vec3(-2.2, 1.0, 0.0), Vec3(2.2, 1.0, 0.0), 0.9, 11, 0.24, 20),
        "helix" => helix_mesh(3.0, 3.4, 0.8),
        "gear" => gear_mesh(14, 1.15, 1.45, 0.42),
        "molecule" => water_molecule_mesh(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_finite(pts: &[Vec3]) -> bool {
        pts.iter()
            .all(|p| p.0.is_finite() && p.1.is_finite() && p.2.is_finite())
    }

    #[test]
    fn cloth_falls_but_pinned_row_stays() {
        let mut cloth = Cloth::new(12, 12, 2.0, 2.0);
        let pinned_before: Vec<Vec3> = cloth
            .positions()
            .iter()
            .enumerate()
            .filter(|(i, _)| cloth.is_pinned(*i))
            .map(|(_, p)| *p)
            .collect();
        assert_eq!(pinned_before.len(), cloth.cols());
        let free_y0 = cloth.positions().last().unwrap().1;
        for _ in 0..120 {
            cloth.step(1.0 / 60.0);
        }
        // Free edge has swung down well below its start.
        assert!(cloth.positions().last().unwrap().1 < free_y0 - 0.5);
        // Pinned row is bit-identical.
        let pinned_after: Vec<Vec3> = cloth
            .positions()
            .iter()
            .enumerate()
            .filter(|(i, _)| cloth.is_pinned(*i))
            .map(|(_, p)| *p)
            .collect();
        assert_eq!(pinned_before, pinned_after);
        assert!(all_finite(cloth.positions()));
        let mesh = cloth.mesh();
        assert_eq!(mesh.vertices.len(), 144);
        assert_eq!(mesh.triangle_count(), 11 * 11 * 2);
    }

    #[test]
    fn tissue_oscillates_bounded() {
        let mut tissue = Tissue::new(16, 16, 2.0, 2.0);
        tissue.poke(0.5, 0.5, 0.35);
        let mut peak = 0.0f32;
        let mut sign_changes = 0;
        let mut prev_sign = 1.0f32;
        for _ in 0..600 {
            tissue.step(1.0 / 60.0);
            peak = peak.max(tissue.max_displacement());
            let center = tissue.positions()[8 * 16 + 8].1;
            if center.signum() != prev_sign && center.abs() > 0.01 {
                sign_changes += 1;
                prev_sign = center.signum();
            }
        }
        // Bounded: never blows past the sheet size, and it oscillates
        // (crosses rest) rather than sticking or diverging.
        assert!(peak < 1.0, "peak displacement {peak}");
        assert!(sign_changes >= 1, "no oscillation observed");
        assert!(all_finite(tissue.positions()));
        assert!(tissue.max_displacement() < 0.35);
    }

    #[test]
    fn globe_marker_equator_and_pole() {
        let eq = marker_position(0.0, 0.0, 2.0);
        assert!((eq.0).abs() < 1e-6 && eq.1.abs() < 1e-6 && (eq.2 - 2.0).abs() < 1e-6);
        let pole = marker_position(90.0, 123.0, 2.0);
        assert!(pole.0.abs() < 1e-5 && (pole.1 - 2.0).abs() < 1e-6);
        let east = marker_position(0.0, 90.0, 1.0);
        assert!((east.0 - 1.0).abs() < 1e-6 && east.2.abs() < 1e-6);
        // Every marker sits on the sphere.
        for (lat, lon) in [(30.0, 45.0), (-52.0, -170.0), (89.0, 0.0)] {
            assert!((marker_position(lat, lon, 1.5).len() - 1.5).abs() < 1e-5);
        }
        let globe = globe_mesh(1.0, 18, 36);
        assert_eq!(globe.vertices.len(), 19 * 37);
        assert!(
            globe
                .vertices
                .iter()
                .all(|v| (v.pos.len() - 1.0).abs() < 1e-5 && (v.normal.len() - 1.0).abs() < 1e-5)
        );
        let lines = lat_long_lines(1.0, 30.0, 30.0);
        assert_eq!(lines.len(), 5 + 12);
        assert!(lines.iter().flatten().all(|p| p.len() > 1.0));
        let marker = marker_mesh(0.0, 0.0, 1.0, 0.08);
        assert_eq!(marker.triangle_count(), 8);
        assert!(all_finite(
            &marker.vertices.iter().map(|v| v.pos).collect::<Vec<_>>()
        ));
    }

    #[test]
    fn snell_angle_matches_formula() {
        // 45 degrees air -> glass (n=1.5): asin(sin45/1.5) = 28.13 deg.
        let theta = snell_angle(PI / 4.0, 1.0, 1.5).unwrap();
        let want = ((PI / 4.0).sin() / 1.5).asin();
        assert!((theta - want).abs() < 1e-6);
        assert!((theta.to_degrees() - 28.13).abs() < 0.01);
        // Normal incidence does not bend.
        assert_eq!(snell_angle(0.0, 1.0, 1.5), Some(0.0));
        // Glass -> air beyond the critical angle: total internal reflection.
        assert_eq!(snell_angle(60.0f32.to_radians(), 1.5, 1.0), None);
        // Vector form agrees with the scalar form.
        let dir = Vec3((PI / 4.0).sin(), -(PI / 4.0).cos(), 0.0);
        let out = snell_refract(dir, Vec3(0.0, 1.0, 0.0), 1.0, 1.5).unwrap();
        let angle_from_normal = out.0.atan2(-out.1);
        assert!((angle_from_normal - want).abs() < 1e-5);
        assert!((out.len() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn lens_bends_parallel_rays_toward_focus() {
        let lens = Lens::new(2.0, 0.4, 0.85, 1.5);
        let f = lens.focal_length();
        assert!(f > 1.5 && f < 2.5, "focal length {f}");
        let rays = parallel_rays(&lens, 5, -2.0, 3.0);
        assert_eq!(rays.len(), 5);
        for ray in &rays {
            assert!(all_finite(ray));
        }
        // Top ray (y > 0) exits heading down toward the axis; the
        // central ray goes straight through.
        let top = rays.last().unwrap();
        assert_eq!(top.len(), 4);
        let exit_dir = top[3].sub(top[2]);
        assert!(exit_dir.1 < 0.0, "top ray should bend down: {exit_dir:?}");
        let center = &rays[2];
        assert!(center.iter().all(|p| p.1.abs() < 1e-6));
        // A paraxial ray crosses near the focal point (within 15% of
        // f); the marginal ray crosses closer — spherical aberration,
        // real physics of a spherical lens, asserted not hidden.
        let cross_x = |ray: &[Vec3]| {
            let d = ray[3].sub(ray[2]);
            ray[2].0 + d.0 * (-ray[2].1 / d.1)
        };
        let paraxial = ray_through_lens(Vec3(-2.0, 0.2, 0.0), Vec3(1.0, 0.0, 0.0), &lens, 3.0);
        let x_cross = cross_x(&paraxial);
        assert!(
            (x_cross - f).abs() / f < 0.15,
            "paraxial crossing {x_cross} vs f {f}"
        );
        assert!(cross_x(top) < x_cross, "spherical aberration expected");
        // A ray outside the aperture misses cleanly.
        let miss = ray_through_lens(Vec3(-2.0, 5.0, 0.0), Vec3(1.0, 0.0, 0.0), &lens, 4.0);
        assert_eq!(miss.len(), 2);
        // Lens mesh is a real solid of revolution.
        let mesh = lens.mesh(48, 12);
        assert!(mesh.triangle_count() > 500);
        assert!(mesh.vertices.iter().all(|v| v.pos.0.abs() <= 0.21));
        assert!(REFRACTION_WGSL.contains("refract("));
    }

    #[test]
    fn degenerate_inputs_stay_finite() {
        let mut cloth = Cloth::new(0, 10_000, f32::NAN, -1.0);
        cloth.wind = Vec3(f32::NAN, f32::INFINITY, 0.0);
        cloth.step(f32::NAN);
        cloth.step(10.0);
        assert!(all_finite(cloth.positions()));
        let mut tissue = Tissue::new(3, 3, 0.0, 0.0);
        tissue.poke(f32::NAN, 5.0, 1e9);
        tissue.step(1.0 / 60.0);
        assert!(all_finite(tissue.positions()));
        let lens = Lens::new(f32::NAN, -1.0, 1e9, f32::NAN);
        let ray = ray_through_lens(
            Vec3(f32::NAN, 0.0, 0.0),
            Vec3(0.0, 0.0, 0.0),
            &lens,
            f32::NAN,
        );
        assert!(all_finite(&ray));
        assert!(all_finite(&[marker_position(
            f32::NAN,
            f32::INFINITY,
            -1.0
        )]));
    }

    fn mesh_finite(mesh: &Mesh) -> bool {
        !mesh.vertices.is_empty()
            && mesh.triangle_count() > 0
            && mesh
                .vertices
                .iter()
                .all(|v| v.pos.0.is_finite() && v.pos.1.is_finite() && v.pos.2.is_finite())
            && mesh
                .indices
                .iter()
                .all(|i| (*i as usize) < mesh.vertices.len())
    }

    #[test]
    fn primitive_registry_builds_everything() {
        assert_eq!(PRIMITIVES.len(), 11);
        let unique: std::collections::BTreeSet<&str> = PRIMITIVES.into_iter().collect();
        assert_eq!(unique.len(), 11);
        for name in PRIMITIVES {
            let mesh = primitive_demo_mesh(name).expect(name);
            assert!(mesh_finite(&mesh), "{name}");
        }
        assert!(primitive_demo_mesh("hologram").is_none());
    }

    #[test]
    fn cells_wobble_and_colony() {
        let cell = Cell::new(1.0, 0.45, 0.1);
        assert!((cell.volume() - 4.18879).abs() < 1e-4);
        assert!((cell.surface_area() - 12.56637).abs() < 1e-4);
        // Wobble deforms the membrane but stays bounded near radius.
        let r0 = cell.membrane_radius(Vec3(1.0, 0.0, 0.0), 0.0);
        let r1 = cell.membrane_radius(Vec3(1.0, 0.0, 0.0), 2.0);
        assert!((0.85..=1.15).contains(&r0) && (0.85..=1.15).contains(&r1));
        assert!((r0 - r1).abs() > 1e-3, "membrane must move over time");
        let mesh = cell.mesh(Vec3(0.0, 0.0, 0.0), 1.0, 32);
        assert!(mesh_finite(&mesh));
        // Nucleus adds geometry beyond the membrane alone.
        let bare = Cell::new(1.0, 0.0, 0.0).mesh(Vec3(0.0, 0.0, 0.0), 0.0, 32);
        assert!(mesh.vertices.len() > bare.vertices.len());
        assert!(mesh_finite(&cell_colony_mesh(7, 0.55, 1.0, 24)));
        assert!(mesh_finite(&cell_colony_mesh(0, f32::NAN, f32::NAN, 0)));
    }

    #[test]
    fn currents_follow_vortex() {
        // Uniform field: straight line, exact endpoint.
        let lines = current_streamlines(|_| Vec3(1.0, 0.0, 0.0), &[Vec3(0.0, 0.0, 0.0)], 10, 0.1);
        assert_eq!(lines.len(), 1);
        assert!((lines[0].last().unwrap().0 - 1.0).abs() < 1e-5);
        // Vortex: particle orbits — radius roughly preserved without
        // inflow, shrinks with inflow, angle advances.
        let seed = Vec3(1.5, 0.0, 0.0);
        let orbit = current_streamlines(
            vortex_field(Vec3(0.0, 0.0, 0.0), 1.0, 0.0),
            &[seed],
            60,
            0.05,
        );
        let end = *orbit[0].last().unwrap();
        assert!((end.len() - 1.5).abs() < 0.05, "radius drift {}", end.len());
        // 60 steps x 0.05 x strength 1.0 = 3 rad of orbit: the seed
        // at +X ends near -X, having passed through +Z.
        assert!(end.0 < -1.0, "must have orbited half a turn: {end:?}");
        assert!(orbit[0].iter().any(|p| p.2 > 1.0), "path crosses +Z");
        let spiral = current_streamlines(
            vortex_field(Vec3(0.0, 0.0, 0.0), 1.0, 0.2),
            &[seed],
            60,
            0.05,
        );
        assert!(spiral[0].last().unwrap().len() < 1.2);
        let mesh = streamline_mesh(&orbit, 0.08);
        assert!(mesh_finite(&mesh));
        assert!(streamline_mesh(&[], f32::NAN).vertices.is_empty());
    }

    #[test]
    fn waves_heightfield() {
        // Zero amplitude is a flat sheet; height is bounded by 1.6a.
        assert_eq!(wave_height(1.0, 2.0, 3.0, 0.0, 2.0), 0.0);
        for i in 0..50 {
            let h = wave_height(i as f32 * 0.37, i as f32 * 0.11, 1.0, 0.3, 2.2);
            assert!(h.abs() <= 1.6 * 0.3 + 1e-6);
        }
        // Crest travels: same phase point moves with time.
        let mesh = wave_surface_mesh(24, 24, 5.0, 5.0, 0.28, 2.2, 1.0);
        assert!(mesh_finite(&mesh));
        let ys: Vec<f32> = mesh.vertices.iter().map(|v| v.pos.1).collect();
        let spread = ys.iter().cloned().fold(f32::MIN, f32::max)
            - ys.iter().cloned().fold(f32::MAX, f32::min);
        assert!(spread > 0.3, "surface must undulate: {spread}");
        assert!(mesh_finite(&wave_surface_mesh(
            0,
            0,
            f32::NAN,
            -1.0,
            f32::NAN,
            0.0,
            f32::NAN
        )));
    }

    #[test]
    fn beads_on_sagging_string() {
        let pos = bead_positions(Vec3(-2.0, 1.0, 0.0), Vec3(2.0, 1.0, 0.0), 0.8, 9);
        assert_eq!(pos.len(), 9);
        assert!((pos[0].1 - 1.0).abs() < 1e-6 && (pos[8].1 - 1.0).abs() < 1e-6);
        assert!((pos[4].1 - 0.2).abs() < 1e-6, "middle sags by full sag");
        assert!(pos[2].1 > pos[4].1 && pos[2].1 < 1.0);
        let mesh = bead_chain_mesh(Vec3(-2.0, 1.0, 0.0), Vec3(2.0, 1.0, 0.0), 0.8, 9, 0.3, 16);
        assert!(mesh_finite(&mesh));
        // One bead centers; hostile inputs stay finite.
        assert_eq!(
            bead_positions(Vec3(0.0, 0.0, 0.0), Vec3(2.0, 0.0, 0.0), 0.0, 1).len(),
            1
        );
        assert!(mesh_finite(&bead_chain_mesh(
            Vec3(f32::NAN, 0.0, 0.0),
            Vec3(1.0, 0.0, 0.0),
            f32::NAN,
            0,
            -1.0,
            0
        )));
    }
    #[test]
    fn helix_gear_molecule_primitives() {
        let pts = helix_points(2.0, 3.0, 0.8, 101);
        assert_eq!(pts.len(), 101);
        // Radius preserved on every sample; height spans exactly.
        for p in &pts {
            assert!(((p.0 * p.0 + p.2 * p.2).sqrt() - 0.8).abs() < 1e-5);
        }
        assert!((pts[0].1 + 1.5).abs() < 1e-6 && (pts[100].1 - 1.5).abs() < 1e-6);
        assert!(mesh_finite(&helix_mesh(3.0, 3.4, 0.8)));
        assert!(mesh_finite(&helix_mesh(f32::NAN, -1.0, f32::INFINITY)));
        let gear = gear_mesh(12, 1.0, 1.3, 0.4);
        assert!(mesh_finite(&gear));
        let max_r = gear
            .vertices
            .iter()
            .map(|v| (v.pos.0 * v.pos.0 + v.pos.1 * v.pos.1).sqrt())
            .fold(0.0f32, f32::max);
        assert!((max_r - 1.3).abs() < 1e-5, "tip radius exact: {max_r}");
        assert!(mesh_finite(&gear_mesh(0, f32::NAN, -2.0, 0.0)));
        let water = water_molecule_mesh();
        assert!(mesh_finite(&water) && water.triangle_count() > 100);
        // Registry: 11 primitives, every one builds a finite demo mesh.
        assert_eq!(PRIMITIVES.len(), 11);
        for name in PRIMITIVES {
            let mesh = primitive_demo_mesh(name).expect(name);
            assert!(mesh_finite(&mesh) && mesh.triangle_count() > 0, "{name}");
        }
    }
}
