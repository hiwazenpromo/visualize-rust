//! Native Vec3/Vec4/Mat4 (round 16: replaces the glam dependency).
//! Column-major, right-handed, clip depth [0, 1] — the exact
//! conventions the renderer already used, so no visual change.

use std::ops::{Add, Div, Mul, Sub};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub const Y: Self = Self::new(0.0, 1.0, 0.0);
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    pub const fn from_array(a: [f32; 3]) -> Self {
        Self::new(a[0], a[1], a[2])
    }
    pub const fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn normalize_or_zero(self) -> Self {
        let l = self.length();
        if l > 0.0 && l.is_finite() {
            self / l
        } else {
            Self::ZERO
        }
    }
    pub fn extend(self, w: f32) -> Vec4 {
        Vec4 {
            x: self.x,
            y: self.y,
            z: self.z,
            w,
        }
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}
impl Div<f32> for Vec3 {
    type Output = Self;
    fn div(self, s: f32) -> Self {
        Self::new(self.x / s, self.y / s, self.z / s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Vec4 {
    pub fn truncate(self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat4 {
    cols: [[f32; 4]; 4],
}

impl Mat4 {
    pub const IDENTITY: Self = Self {
        cols: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
    };

    pub fn from_cols_array_2d(cols: [[f32; 4]; 4]) -> Self {
        Self { cols }
    }
    pub fn to_cols_array_2d(self) -> [[f32; 4]; 4] {
        self.cols
    }
    pub fn to_cols_array(self) -> [f32; 16] {
        let mut out = [0.0f32; 16];
        for c in 0..4 {
            out[c * 4..c * 4 + 4].copy_from_slice(&self.cols[c]);
        }
        out
    }
    pub fn is_finite(self) -> bool {
        self.cols.iter().flatten().all(|v| v.is_finite())
    }

    pub fn from_scale(s: Vec3) -> Self {
        Self::from_cols_array_2d([
            [s.x, 0.0, 0.0, 0.0],
            [0.0, s.y, 0.0, 0.0],
            [0.0, 0.0, s.z, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    pub fn from_translation(t: Vec3) -> Self {
        Self::from_cols_array_2d([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [t.x, t.y, t.z, 1.0],
        ])
    }

    pub fn look_at_rh(eye: Vec3, target: Vec3, up: Vec3) -> Self {
        let f = (target - eye).normalize_or_zero();
        let s = f.cross(up).normalize_or_zero();
        let u = s.cross(f);
        Self::from_cols_array_2d([
            [s.x, u.x, -f.x, 0.0],
            [s.y, u.y, -f.y, 0.0],
            [s.z, u.z, -f.z, 0.0],
            [-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0],
        ])
    }

    pub fn orthographic_rh(
        left: f32,
        right: f32,
        bottom: f32,
        top: f32,
        near: f32,
        far: f32,
    ) -> Self {
        let rml = right - left;
        let tmb = top - bottom;
        let fmn = far - near;
        Self::from_cols_array_2d([
            [2.0 / rml, 0.0, 0.0, 0.0],
            [0.0, 2.0 / tmb, 0.0, 0.0],
            [0.0, 0.0, -1.0 / fmn, 0.0],
            [
                -(right + left) / rml,
                -(top + bottom) / tmb,
                -near / fmn,
                1.0,
            ],
        ])
    }

    pub fn perspective_rh(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Self {
        let f = 1.0 / (fov_y_rad * 0.5).tan();
        Self::from_cols_array_2d([
            [f / aspect, 0.0, 0.0, 0.0],
            [0.0, f, 0.0, 0.0],
            [0.0, 0.0, far / (near - far), -1.0],
            [0.0, 0.0, (near * far) / (near - far), 0.0],
        ])
    }
}

impl Mul for Mat4 {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        let mut cols = [[0.0f32; 4]; 4];
        for (c, col) in cols.iter_mut().enumerate() {
            for (r, v) in col.iter_mut().enumerate() {
                *v = (0..4).map(|k| self.cols[k][r] * rhs.cols[c][k]).sum();
            }
        }
        Self { cols }
    }
}

impl Mul<Vec4> for Mat4 {
    type Output = Vec4;
    fn mul(self, v: Vec4) -> Vec4 {
        let a = [v.x, v.y, v.z, v.w];
        let mut out = [0.0f32; 4];
        for (r, o) in out.iter_mut().enumerate() {
            *o = (0..4).map(|k| self.cols[k][r] * a[k]).sum();
        }
        Vec4 {
            x: out[0],
            y: out[1],
            z: out[2],
            w: out[3],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_math_matches_rh_clip_conventions() {
        // Ortho: near plane -> z 0, far plane -> z 1 (wgpu clip).
        let o = Mat4::orthographic_rh(-2.0, 2.0, -1.0, 1.0, 0.2, 120.0);
        let zn = o * Vec3::new(0.0, 0.0, -0.2).extend(1.0);
        let zf = o * Vec3::new(0.0, 0.0, -120.0).extend(1.0);
        assert!(zn.z.abs() < 1e-6, "near z {}", zn.z);
        assert!((zf.z - 1.0).abs() < 1e-5, "far z {}", zf.z);
        // Perspective: near -> 0, far -> 1 after divide.
        let p = Mat4::perspective_rh(0.5, 1.5, 0.2, 120.0);
        let pn = p * Vec3::new(0.0, 0.0, -0.2).extend(1.0);
        let pf = p * Vec3::new(0.0, 0.0, -120.0).extend(1.0);
        assert!((pn.z / pn.w).abs() < 1e-6);
        assert!(((pf.z / pf.w) - 1.0).abs() < 1e-5);
        // Look-at: eye maps to origin, target to -Z.
        let v = Mat4::look_at_rh(Vec3::new(8.5, 4.8, 9.2), Vec3::ZERO, Vec3::Y);
        let e = v * Vec3::new(8.5, 4.8, 9.2).extend(1.0);
        let t = v * Vec3::ZERO.extend(1.0);
        assert!(e.truncate().length() < 1e-4);
        assert!(t.x.abs() < 1e-4 && t.y.abs() < 1e-4 && t.z < 0.0);
        // Identity/scale/translation composition.
        let m = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0))
            * Mat4::from_scale(Vec3::new(2.0, 2.0, 2.0));
        let q = m * Vec3::new(1.0, 1.0, 1.0).extend(1.0);
        assert_eq!(q.truncate(), Vec3::new(3.0, 4.0, 5.0));
        assert_eq!(Mat4::IDENTITY * q, q);
    }
}
