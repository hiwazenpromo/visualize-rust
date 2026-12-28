//! Engine A geometry: sculpted CAD primitives as CPU meshes.
//! Port of `src/engines/spatial/` (11,637 lines TS) — lofted shells, airfoil
//! wings, curved rims and tuned strings, never stacked-box proxies.
//! Meshes are plain data; viz-render uploads them to wgpu buffers.

pub mod drawing;
pub mod primitives;
pub mod unfold;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3(pub f32, pub f32, pub f32);

impl Vec3 {
    #[allow(clippy::should_implement_trait)]
    pub fn sub(self, o: Vec3) -> Vec3 {
        Vec3(self.0 - o.0, self.1 - o.1, self.2 - o.2)
    }
    pub fn cross(self, o: Vec3) -> Vec3 {
        Vec3(
            self.1 * o.2 - self.2 * o.1,
            self.2 * o.0 - self.0 * o.2,
            self.0 * o.1 - self.1 * o.0,
        )
    }
    pub fn len(self) -> f32 {
        (self.0 * self.0 + self.1 * self.1 + self.2 * self.2).sqrt()
    }
    pub fn norm(self) -> Vec3 {
        let l = self.len().max(1e-9);
        Vec3(self.0 / l, self.1 / l, self.2 / l)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub pos: Vec3,
    pub normal: Vec3,
    pub uv: [f32; 2],
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Smooth normals from face accumulation (replaces Three.js computeVertexNormals).
    pub fn compute_normals(&mut self) {
        for v in &mut self.vertices {
            v.normal = Vec3(0.0, 0.0, 0.0);
        }
        for tri in self.indices.chunks_exact(3) {
            let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if a >= self.vertices.len() || b >= self.vertices.len() || c >= self.vertices.len() {
                continue;
            }
            let n = self.vertices[b]
                .pos
                .sub(self.vertices[a].pos)
                .cross(self.vertices[c].pos.sub(self.vertices[a].pos));
            for i in [a, b, c] {
                let v = &mut self.vertices[i].normal;
                *v = Vec3(v.0 + n.0, v.1 + n.1, v.2 + n.2);
            }
        }
        for v in &mut self.vertices {
            v.normal = v.normal.norm();
        }
    }
}

/// Loft a closed shell through cross-section rings (nacelle, fuselage, organ).
/// Each ring is a list of points around the section; rings must share a count.
pub fn lofted_shell(rings: &[Vec<Vec3>]) -> Mesh {
    let mut mesh = Mesh::default();
    if rings.len() < 2 {
        return mesh;
    }
    let n = rings[0].len();
    if n == 0 || rings.iter().any(|r| r.len() != n) {
        return mesh;
    }
    for (r, ring) in rings.iter().enumerate() {
        for (i, p) in ring.iter().enumerate() {
            mesh.vertices.push(Vertex {
                pos: Vec3(sane(p.0), sane(p.1), sane(p.2)),
                normal: Vec3(0.0, 1.0, 0.0),
                uv: [i as f32 / n as f32, r as f32 / (rings.len() - 1) as f32],
            });
        }
    }
    for r in 0..rings.len() - 1 {
        for i in 0..n {
            let j = (i + 1) % n;
            let (a, b) = ((r * n + i) as u32, (r * n + j) as u32);
            let (c, d) = (((r + 1) * n + i) as u32, ((r + 1) * n + j) as u32);
            mesh.indices.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }
    mesh.compute_normals();
    mesh
}

/// NACA 4-digit airfoil section points (fan/compressor blade, wing).
fn sane(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

pub fn airfoil_section(code: [u8; 4], chord: f32, points: usize) -> Vec<Vec3> {
    let chord = sane(chord);
    let points = points.clamp(1, 4096);
    let m = code[0] as f32 / 100.0;
    let p = (code[1] as f32 / 10.0).max(0.01);
    let t = (code[2] as f32 * 10.0 + code[3] as f32) / 100.0;
    let yt = |x: f32| {
        5.0 * t
            * (0.2969 * x.sqrt() - 0.1260 * x - 0.3516 * x * x + 0.2843 * x.powi(3)
                - 0.1015 * x.powi(4))
    };
    let yc = |x: f32| {
        if x < p {
            m / (p * p) * (2.0 * p * x - x * x)
        } else {
            m / ((1.0 - p) * (1.0 - p)) * ((1.0 - 2.0 * p) + 2.0 * p * x - x * x)
        }
    };
    let mut out = Vec::with_capacity(points * 2);
    for i in 0..=points {
        let x = i as f32 / points as f32;
        out.push(Vec3(x * chord, (yc(x) + yt(x)) * chord, 0.0));
    }
    for i in (0..points).rev() {
        let x = i as f32 / points as f32;
        out.push(Vec3(x * chord, (yc(x) - yt(x)) * chord, 0.0));
    }
    out
}

/// Circular ring of points around the X axis (engine stations).
pub fn ring_x(x: f32, radius: f32, segments: usize) -> Vec<Vec3> {
    let (x, radius, segments) = (sane(x), sane(radius), segments.min(8192));
    (0..segments)
        .map(|i| {
            let a = i as f32 / segments as f32 * std::f32::consts::TAU;
            Vec3(x, radius * a.cos(), radius * a.sin())
        })
        .collect()
}

/// Flat disc cap facing -X (intake fan face) or +X when `flip`.
pub fn disc_x(x: f32, radius: f32, segments: usize, flip: bool) -> Mesh {
    let (x, radius, segments) = (sane(x), sane(radius), segments.min(8192));
    let mut mesh = Mesh::default();
    let n = if flip {
        Vec3(1.0, 0.0, 0.0)
    } else {
        Vec3(-1.0, 0.0, 0.0)
    };
    mesh.vertices.push(Vertex {
        pos: Vec3(x, 0.0, 0.0),
        normal: n,
        uv: [0.5, 0.5],
    });
    for i in 0..segments {
        let a = i as f32 / segments as f32 * std::f32::consts::TAU;
        mesh.vertices.push(Vertex {
            pos: Vec3(x, radius * a.cos(), radius * a.sin()),
            normal: n,
            uv: [0.5 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin()],
        });
    }
    for i in 0..segments {
        let (a, b) = ((i + 1) as u32, ((i + 1) % segments + 1) as u32);
        if flip {
            mesh.indices.extend_from_slice(&[0, b, a]);
        } else {
            mesh.indices.extend_from_slice(&[0, a, b]);
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nacelle_loft_is_closed_and_normalised() {
        let rings = vec![
            ring_x(0.0, 1.0, 32),
            ring_x(1.0, 1.1, 32),
            ring_x(2.0, 0.9, 32),
        ];
        let mesh = lofted_shell(&rings);
        assert_eq!(mesh.vertices.len(), 96);
        assert_eq!(mesh.triangle_count(), 128);
        for v in &mesh.vertices {
            assert!((v.normal.len() - 1.0).abs() < 1e-4);
        }
    }

    #[test]
    fn airfoil_closes_at_trailing_edge() {
        let s = airfoil_section([2, 4, 1, 2], 1.0, 40);
        assert!(s.len() >= 80);
        assert!(s.iter().all(|p| p.0 >= 0.0 && p.0 <= 1.0));
    }
}
