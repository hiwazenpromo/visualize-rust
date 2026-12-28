//! viz-render — Engine A renderer for Visualize-Rust (P1).
//!
//! Port of `src/engines/spatial/` (Three.js + GLSL) to wgpu 31 + WGSL.
//! Behaviour values (palette, camera, lights, materials, volumetric caps)
//! were recorded from the original source first (rust-anything method) and
//! are replay-gated by the tests at the bottom of this file. The same code
//! renders headless to a texture (native QA / `check` screenshots), to a
//! winit surface natively, and to WebGPU/WebGL2 in the browser player.
//!
//! Honest boundary: application code is 100% Rust; WGSL shaders below are
//! the unavoidable GPU language, exactly as GLSL was in the original.

pub mod hud;
pub mod particles;

/// Minimal std-only executor for headless init futures (round 12:
/// replaces the pollster crate; same park/unpark semantics).
pub fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake, Waker};
    struct ThreadWaker(std::thread::Thread);
    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => return v,
            Poll::Pending => std::thread::park(),
        }
    }
}

pub mod math;
use math::Mat4;
pub use math::Vec3;
use viz_geometry::{Mesh, disc_x, lofted_shell, ring_x};

// ---------------------------------------------------------------- palette
/// sRGB hex -> linear RGBA (wgpu Rgba8UnormSrgb target re-encodes on write,
/// matching Three.js SRGBColorSpace output).
pub fn hex_linear(hex: u32) -> [f32; 4] {
    let c = |s: u32| {
        let v = ((hex >> s) & 0xff) as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    [c(16), c(8), c(0), 1.0]
}

/// Engine A tokens, recorded from src/engines/spatial/materials.ts:8-19.
/// NOTE: spatial clay is darker than the diagram engine's same-named tokens.
pub mod tokens {
    pub const CLAY_LIGHT: u32 = 0xf1f0ea;
    pub const CLAY_MID: u32 = 0xd6d4cc;
    pub const CLAY_DARK: u32 = 0x9b9991;
    pub const GRAPHITE: u32 = 0x4b4e54;
    pub const ORANGE: u32 = 0xe05a1e;
    pub const COBALT: u32 = 0x2563eb;
    pub const EMBER: u32 = 0xef4444;
    pub const TEAL: u32 = 0x0d9488;
    pub const GOLD: u32 = 0xd69624;
    pub const EDGE: u32 = 0x2d3036;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
}

impl Theme {
    /// stage.ts:253,262 — flat scene background.
    pub fn background(self) -> u32 {
        match self {
            Theme::Light => 0xf6f5f0,
            Theme::Dark => 0x111317,
        }
    }
    /// lighting.ts + stage.ts:254-269 recorded rig.
    pub fn rig(self) -> LightRig {
        match self {
            Theme::Light => LightRig {
                key: (0xfff6ea, 1.85, Vec3::new(7.5, 11.5, 8.5)),
                fill: (0xdce8ff, 0.75, Vec3::new(-9.0, 5.5, 6.0)),
                rim: (0xfff2e2, 0.52, Vec3::new(-4.0, 7.5, -10.5)),
                hemi_sky: 0xf8f7f2,
                hemi_ground: 0xc8c5bc,
                hemi: 0.68,
                env_intensity: 0.72,
                gtao_blend: 0.54,
            },
            Theme::Dark => LightRig {
                key: (0xfff6ea, 2.15, Vec3::new(7.5, 11.5, 8.5)),
                fill: (0xdce8ff, 0.62, Vec3::new(-9.0, 5.5, 6.0)),
                rim: (0xfff2e2, 1.05, Vec3::new(-4.0, 7.5, -10.5)),
                hemi_sky: 0xd8dde8,
                hemi_ground: 0x1e222b,
                hemi: 0.42,
                env_intensity: 0.55,
                gtao_blend: 0.4212,
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LightRig {
    pub key: (u32, f32, Vec3),
    pub fill: (u32, f32, Vec3),
    pub rim: (u32, f32, Vec3),
    pub hemi_sky: u32,
    pub hemi_ground: u32,
    pub hemi: f32,
    pub env_intensity: f32,
    pub gtao_blend: f32,
}

/// ACES filmic exposure recorded from stage.ts:102-104.
pub const EXPOSURE: f32 = 1.06;

// ---------------------------------------------------------------- material
/// MeshStandardMaterial parameters recorded from materials.ts:51-64.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClayMaterial {
    pub color: u32,
    pub roughness: f32,
    pub metalness: f32,
}

impl ClayMaterial {
    pub fn clay(color: u32) -> Self {
        Self {
            color,
            roughness: 0.78,
            metalness: 0.06,
        }
    }
    pub fn graphite() -> Self {
        Self {
            color: tokens::GRAPHITE,
            roughness: 0.56,
            metalness: 0.22,
        }
    }
    pub fn surface(color: u32) -> Self {
        Self {
            color,
            roughness: 0.62,
            metalness: 0.10,
        }
    }
    /// Procedural finishes (15): name -> roughness/metalness. The
    /// first nine are v5 parity; pearl/carbon-fiber/anodized/
    /// frosted-glass/leather/copper extend the set (every pair is
    /// distinct, so finishes never alias each other in the shader).
    pub fn finish(name: &str, color: u32) -> Option<Self> {
        let (roughness, metalness) = match name {
            "clay" => (0.78, 0.06),
            "matte" => (0.92, 0.0),
            "satin" => (0.55, 0.08),
            "gloss" => (0.22, 0.05),
            "brushed-metal" => (0.42, 0.85),
            "polished-metal" => (0.14, 0.95),
            "graphite" => (0.56, 0.22),
            "ceramic" => (0.34, 0.0),
            "rubber" => (0.96, 0.0),
            "pearl" => (0.28, 0.35),
            "carbon-fiber" => (0.38, 0.55),
            "anodized" => (0.45, 0.75),
            "frosted-glass" => (0.65, 0.02),
            "leather" => (0.82, 0.0),
            "copper" => (0.30, 1.0),
            _ => return None,
        };
        Some(Self {
            color,
            roughness,
            metalness,
        })
    }
    pub const FINISHES: [&'static str; 15] = [
        "clay",
        "matte",
        "satin",
        "gloss",
        "brushed-metal",
        "polished-metal",
        "graphite",
        "ceramic",
        "rubber",
        "pearl",
        "carbon-fiber",
        "anodized",
        "frosted-glass",
        "leather",
        "copper",
    ];
}

// ----------------------------------------------------------------- camera
/// Camera recorded from camera.ts: default ORTHOGRAPHIC (frustum height 7.5),
/// telephoto opt-in at fov 26, near 0.2 far 120, hero preset [8.5,4.8,9.2].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CameraMode {
    Ortho { frustum_height: f32 },
    Telephoto { fov_deg: f32 },
}

#[derive(Debug, Clone, Copy)]
pub struct Camera {
    pub mode: CameraMode,
    pub position: Vec3,
    pub target: Vec3,
    pub zoom: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            mode: CameraMode::Ortho {
                frustum_height: 7.5,
            },
            position: Vec3::new(8.5, 4.8, 9.2),
            target: Vec3::ZERO,
            zoom: 1.0,
            near: 0.2,
            far: 120.0,
        }
    }
}

impl Camera {
    pub fn preset(name: &str) -> Option<Self> {
        let (pos, target, zoom) = match name {
            "hero" | "iso" => ([8.5, 4.8, 9.2], [0.0, 0.0, 0.0], 1.0),
            "side" => ([0.0, 0.7, 12.5], [0.0, 0.0, 0.0], 1.05),
            "front" => ([-11.0, 2.2, 5.5], [0.0, 0.0, 0.0], 1.05),
            "intake" => ([-10.5, 2.6, 6.2], [-1.4, 0.0, 0.0], 1.25),
            "rear" => ([11.0, 2.2, 5.5], [0.0, 0.0, 0.0], 1.05),
            "exhaust" => ([10.5, 2.4, 6.0], [1.6, 0.0, 0.0], 1.25),
            "top" => ([0.0, 12.5, 2.4], [0.0, 0.0, 0.0], 1.0),
            "closeup" => ([2.4, 2.2, 7.2], [0.0, 0.0, 0.0], 1.45),
            _ => return None,
        };
        Some(Self {
            position: Vec3::from_array(pos),
            target: Vec3::from_array(target),
            zoom,
            ..Self::default()
        })
    }

    /// Orbit limits recorded from camera.ts:59-66.
    pub fn clamp_orbit(zoom: f32, polar_rad: f32) -> (f32, f32) {
        // NaN must never poison the camera permanently.
        let zoom = if zoom.is_finite() { zoom } else { 1.0 };
        let polar = if polar_rad.is_finite() {
            polar_rad
        } else {
            std::f32::consts::FRAC_PI_3
        };
        (
            zoom.clamp(0.45, 4.2),
            polar.clamp(0.06 * std::f32::consts::PI, 0.88 * std::f32::consts::PI),
        )
    }

    /// Orbit around the target (drag on phone/mouse). Radius preserved;
    /// polar angle clamped to the original limits so the model never flips.
    pub fn orbit(&mut self, d_azimuth: f32, d_polar: f32) {
        if !d_azimuth.is_finite() || !d_polar.is_finite() {
            return;
        }
        if !self.position.is_finite() || !self.target.is_finite() {
            *self = Self::default();
        }
        let off = self.position - self.target;
        let r = off.length().max(0.001);
        let polar = (off.y / r).clamp(-1.0, 1.0).acos();
        let azimuth = off.z.atan2(off.x);
        let (_, polar) = Self::clamp_orbit(self.zoom, polar + d_polar);
        let azimuth = azimuth + d_azimuth;
        self.position = self.target
            + Vec3::new(
                r * polar.sin() * azimuth.cos(),
                r * polar.cos(),
                r * polar.sin() * azimuth.sin(),
            );
    }

    pub fn zoom_by(&mut self, factor: f32) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let (z, _) = Self::clamp_orbit(self.zoom * factor, 1.0);
        self.zoom = z;
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let aspect = if aspect.is_finite() && aspect > 0.0 {
            aspect
        } else {
            1.0
        };
        let view = Mat4::look_at_rh(self.position, self.target, Vec3::Y);
        let proj = match self.mode {
            CameraMode::Ortho { frustum_height } => {
                let h = frustum_height / self.zoom.max(0.01);
                let w = h * aspect;
                Mat4::orthographic_rh(-w / 2.0, w / 2.0, -h / 2.0, h / 2.0, self.near, self.far)
            }
            CameraMode::Telephoto { fov_deg } => {
                Mat4::perspective_rh(fov_deg.to_radians(), aspect, self.near, self.far)
            }
        };
        proj * view
    }

    /// Project a world point to screen points (origin top-left) for
    /// callout anchors. None when behind the camera.
    pub fn project(&self, point: Vec3, width: f32, height: f32) -> Option<[f32; 2]> {
        let clip = self.view_proj(width / height.max(1.0)) * point.extend(1.0);
        if clip.w.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        Some([(ndc.x * 0.5 + 0.5) * width, (0.5 - ndc.y * 0.5) * height])
    }
}

// ------------------------------------------------------------------ scene
/// One draw: CPU mesh + material + model transform. Volumetric draws use
/// the plume/air WGSL with normal blending and depth-write off, matching
/// the original (transparent, DoubleSide, renderOrder 3-7, never additive).
#[derive(Clone)]
pub struct DrawItem {
    pub mesh: Mesh,
    pub material: ClayMaterial,
    pub model: Mat4,
    pub kind: DrawKind,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DrawKind {
    Solid,
    /// jetPlume: white->orange->crimson ramp, alpha cap 0.88/0.96.
    Plume {
        intensity: f32,
    },
    /// airVolume: cobalt->sky, alpha cap 0.52.
    Air {
        opacity: f32,
    },
    /// combustor flame: white-yellow core, flicker, alpha cap 0.9.
    Combustor {
        intensity: f32,
    },
    /// cool mist: pale blue-white fbm, alpha cap 0.4.
    Mist {
        opacity: f32,
    },
    /// flow ribbon: banded accent stream, alpha cap 0.75.
    Ribbon {
        opacity: f32,
    },
    /// smoke: dark gray rising fbm billows, alpha cap 0.55.
    Smoke {
        opacity: f32,
    },
    /// steam: white soft billows, alpha cap 0.45.
    Steam {
        opacity: f32,
    },
    /// sparks: thresholded noise embers, alpha cap 0.95.
    Sparks {
        intensity: f32,
    },
}

impl DrawKind {
    /// Every volumetric (non-solid) kind name, registry order: 8
    /// kinds (plume/air/combustor/mist/ribbon + smoke/steam/sparks).
    pub const VOLUMETRIC: [&'static str; 8] = [
        "plume",
        "air",
        "combustor",
        "mist",
        "ribbon",
        "smoke",
        "steam",
        "sparks",
    ];

    /// Stable kind name ("solid" for the PBR path).
    pub fn name(self) -> &'static str {
        match self {
            DrawKind::Solid => "solid",
            DrawKind::Plume { .. } => "plume",
            DrawKind::Air { .. } => "air",
            DrawKind::Combustor { .. } => "combustor",
            DrawKind::Mist { .. } => "mist",
            DrawKind::Ribbon { .. } => "ribbon",
            DrawKind::Smoke { .. } => "smoke",
            DrawKind::Steam { .. } => "steam",
            DrawKind::Sparks { .. } => "sparks",
        }
    }

    /// Shader kind code (`params.w`) + amount (intensity/opacity).
    pub fn code_amount(self) -> (f32, f32) {
        match self {
            DrawKind::Solid => (0.0, 1.0),
            DrawKind::Plume { intensity } => (1.0, intensity),
            DrawKind::Air { opacity } => (2.0, opacity),
            DrawKind::Combustor { intensity } => (3.0, intensity),
            DrawKind::Mist { opacity } => (4.0, opacity),
            DrawKind::Ribbon { opacity } => (5.0, opacity),
            DrawKind::Smoke { opacity } => (6.0, opacity),
            DrawKind::Steam { opacity } => (7.0, opacity),
            DrawKind::Sparks { intensity } => (8.0, intensity),
        }
    }

    /// Build a kind by registry name with an intensity/opacity amount
    /// (sanitized: non-finite becomes the kind's teaching default).
    pub fn from_name(name: &str, amount: f32) -> Option<Self> {
        let amount = if amount.is_finite() {
            amount.clamp(0.0, 4.0)
        } else {
            0.5
        };
        Some(match name {
            "solid" => DrawKind::Solid,
            "plume" => DrawKind::Plume { intensity: amount },
            "air" => DrawKind::Air { opacity: amount },
            "combustor" => DrawKind::Combustor { intensity: amount },
            "mist" => DrawKind::Mist { opacity: amount },
            "ribbon" => DrawKind::Ribbon { opacity: amount },
            "smoke" => DrawKind::Smoke { opacity: amount },
            "steam" => DrawKind::Steam { opacity: amount },
            "sparks" => DrawKind::Sparks { intensity: amount },
            _ => return None,
        })
    }
}

#[derive(Default, Clone)]
pub struct Scene {
    pub items: Vec<DrawItem>,
    /// Optional capped compute particles (plume grains). Drawn only
    /// where compute is supported; see particles module boundary.
    pub particles: Option<particles::ParticleConfig>,
}

/// Golden-reference demo scene: turbofan nacelle (lofted shell, never a
/// stacked-box proxy) + graphite core + cobalt intake air + ember plume.
/// Axis is X, intake at -X, exhaust at +X, like the original lesson.
pub fn demo_turbofan(bypass: f32) -> Scene {
    let mut s = Scene {
        particles: Some(particles::ParticleConfig::default()),
        ..Default::default()
    };
    let r = 1.0 + (bypass - 1.0) * 0.045; // airliner 8:1 wider than fighter 1:1
    let nacelle = lofted_shell(&[
        ring_x(-2.2, r * 0.86, 64),
        ring_x(-1.9, r, 64),
        ring_x(-0.6, r * 1.02, 64),
        ring_x(0.9, r * 0.94, 64),
        ring_x(1.7, r * 0.78, 64),
    ]);
    s.items.push(DrawItem {
        mesh: nacelle,
        material: ClayMaterial::clay(tokens::CLAY_LIGHT),
        model: Mat4::IDENTITY,
        kind: DrawKind::Solid,
    });
    let core = lofted_shell(&[
        ring_x(-2.0, 0.42, 48),
        ring_x(-0.8, 0.52, 48),
        ring_x(0.8, 0.46, 48),
        ring_x(1.9, 0.30, 48),
    ]);
    s.items.push(DrawItem {
        mesh: core,
        material: ClayMaterial::graphite(),
        model: Mat4::IDENTITY,
        kind: DrawKind::Solid,
    });
    let fan = disc_x(-1.98, r * 0.84, 64, false);
    s.items.push(DrawItem {
        mesh: fan,
        material: ClayMaterial::graphite(),
        model: Mat4::IDENTITY,
        kind: DrawKind::Solid,
    });
    // Spinner hub + intake lip ring define the opening.
    let hub = lofted_shell(&[
        ring_x(-2.45, 0.02, 32),
        ring_x(-2.1, 0.30, 32),
        ring_x(-1.9, 0.34, 32),
    ]);
    s.items.push(DrawItem {
        mesh: hub,
        material: ClayMaterial::clay(tokens::CLAY_MID),
        model: Mat4::IDENTITY,
        kind: DrawKind::Solid,
    });
    let lip = lofted_shell(&[
        ring_x(-2.28, r * 0.80, 64),
        ring_x(-2.2, r * 0.88, 64),
        ring_x(-2.05, r * 0.84, 64),
    ]);
    s.items.push(DrawItem {
        mesh: lip,
        material: ClayMaterial::clay(tokens::CLAY_MID),
        model: Mat4::IDENTITY,
        kind: DrawKind::Solid,
    });
    let air = lofted_shell(&[ring_x(-4.4, r * 1.12, 48), ring_x(-2.1, r * 0.9, 48)]);
    s.items.push(DrawItem {
        mesh: air,
        material: ClayMaterial::clay(tokens::COBALT),
        model: Mat4::IDENTITY,
        kind: DrawKind::Air { opacity: 0.34 },
    });
    let plume = lofted_shell(&[
        ring_x(1.75, 0.44, 48),
        ring_x(3.2, 0.38, 48),
        ring_x(4.9, 0.18, 48),
    ]);
    s.items.push(DrawItem {
        mesh: plume,
        material: ClayMaterial::clay(tokens::EMBER),
        model: Mat4::IDENTITY,
        kind: DrawKind::Plume { intensity: 1.0 },
    });
    let plume_core = lofted_shell(&[
        ring_x(1.8, 0.24, 48),
        ring_x(3.0, 0.18, 48),
        ring_x(4.2, 0.07, 48),
    ]);
    s.items.push(DrawItem {
        mesh: plume_core,
        material: ClayMaterial::clay(tokens::EMBER),
        model: Mat4::IDENTITY,
        kind: DrawKind::Plume { intensity: 1.15 },
    });
    // Combustor flame inside the core (v5 volumetrics parity).
    let combustor = lofted_shell(&[ring_x(0.1, 0.34, 40), ring_x(1.1, 0.28, 40)]);
    s.items.push(DrawItem {
        mesh: combustor,
        material: ClayMaterial::clay(tokens::EMBER),
        model: Mat4::IDENTITY,
        kind: DrawKind::Combustor { intensity: 1.0 },
    });
    // Intake mist + bypass flow ribbon.
    let mist = lofted_shell(&[ring_x(-3.4, r * 1.02, 40), ring_x(-2.2, r * 0.92, 40)]);
    s.items.push(DrawItem {
        mesh: mist,
        material: ClayMaterial::clay(tokens::COBALT),
        model: Mat4::IDENTITY,
        kind: DrawKind::Mist { opacity: 0.3 },
    });
    let ribbon = lofted_shell(&[ring_x(-1.8, r * 0.72, 48), ring_x(1.6, r * 0.66, 48)]);
    s.items.push(DrawItem {
        mesh: ribbon,
        material: ClayMaterial::clay(tokens::COBALT),
        model: Mat4::IDENTITY,
        kind: DrawKind::Ribbon { opacity: 0.5 },
    });
    s
}

/// Make the demo scene respond to the sim model without rebuilding
/// geometry (uniforms only — phone allocation rule): nacelle/fan/air
/// widen with bypass ratio, intake air opacity follows bypass air share,
/// plume intensity/length follows throttle and core push share.
pub fn apply_turbofan_params(scene: &mut Scene, out: &std::collections::BTreeMap<String, f64>) {
    let sane = |k: &str, d: f64, lo: f64, hi: f64| {
        let v = out.get(k).copied().unwrap_or(d);
        if v.is_finite() {
            v.clamp(lo, hi) as f32
        } else {
            d as f32
        }
    };
    let bypass = sane("bypassRatio", 8.0, 1.0, 12.0);
    let throttle = sane("throttlePct", 85.0, 0.0, 100.0);
    let core_push = sane("corePushPct", 20.0, 0.0, 100.0);
    let bypass_air = sane("bypassAirPct", 89.0, 0.0, 100.0);
    let width = (1.0 + (bypass - 1.0) * 0.045) / (1.0 + 7.0 * 0.045);
    for (i, item) in scene.items.iter_mut().enumerate() {
        match i {
            0 | 2 | 4 | 5 => item.model = Mat4::from_scale(Vec3::new(1.0, width, width)),
            6 | 7 => {
                let len = 0.55 + 0.65 * (throttle / 100.0) * (0.5 + core_push / 65.0);
                item.model = Mat4::from_scale(Vec3::new(len, 1.0, 1.0));
            }
            _ => {}
        }
        match &mut item.kind {
            DrawKind::Air { opacity } => {
                *opacity = 0.10 + 0.34 * (bypass_air / 100.0) * (throttle / 100.0)
            }
            DrawKind::Plume { intensity } => {
                *intensity = (0.35 + 0.85 * (throttle / 100.0)) * (0.45 + core_push / 65.0);
            }
            DrawKind::Combustor { intensity } => {
                *intensity = 0.4 + 0.9 * (throttle / 100.0);
            }
            DrawKind::Solid
            | DrawKind::Mist { .. }
            | DrawKind::Ribbon { .. }
            | DrawKind::Smoke { .. }
            | DrawKind::Steam { .. }
            | DrawKind::Sparks { .. } => {}
        }
    }
    if let Some(p) = &mut scene.particles {
        // Grain count/speed follow throttle, hard-capped in particles.
        p.count = (256.0 + 12.0 * throttle) as usize;
        p.velocity = [1.2 + 2.2 * (throttle / 100.0), 0.0, 0.0];
    }
}

// ------------------------------------------------------------- GPU renderer
/// Vertex bytes before quantization: pos f32x3 + normal f32x3 + uv f32x2.
pub const VERTEX_BYTES_BEFORE: usize = 32;
/// Vertex bytes after quantization: pos i16x4 + normal snorm8x4 +
/// uv unorm16x2 = 16 B, exactly half. Position error bound per axis
/// is mesh_extent / 65534 (see `quantize_mesh`); normal angular step
/// is 1/127; uv step 1/65535.
pub const VERTEX_BYTES_AFTER: usize = 16;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct QuantizedVertex {
    pub pos: [i16; 4],
    pub normal: [i8; 4],
    pub uv: [u16; 2],
}

/// Quantize one mesh against its own bounds. Returns the vertices,
/// bounds min, bounds extent, and the measured maximum position
/// error (world units) over all vertices — the honest error bound
/// is extent/65534 per axis, the measured max is <= that.
pub fn quantize_mesh(mesh: &Mesh) -> (Vec<QuantizedVertex>, [f32; 3], [f32; 3], f32) {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for v in &mesh.vertices {
        for (i, c) in [v.pos.0, v.pos.1, v.pos.2].into_iter().enumerate() {
            let c = if c.is_finite() { c } else { 0.0 };
            min[i] = min[i].min(c);
            max[i] = max[i].max(c);
        }
    }
    if mesh.vertices.is_empty() {
        return (Vec::new(), [0.0; 3], [0.0; 3], 0.0);
    }
    let extent = [
        (max[0] - min[0]).max(0.0),
        (max[1] - min[1]).max(0.0),
        (max[2] - min[2]).max(0.0),
    ];
    let mut max_err = 0.0f32;
    let verts = mesh
        .vertices
        .iter()
        .map(|v| {
            let pos = [v.pos.0, v.pos.1, v.pos.2];
            let mut q = [0i16; 4];
            for i in 0..3 {
                let p = if pos[i].is_finite() { pos[i] } else { 0.0 };
                let t = if extent[i] > 0.0 {
                    ((p - min[i]) / extent[i]).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let code = (t * 65534.0).round() as i32 - 32767;
                q[i] = code.clamp(-32767, 32767) as i16;
                let decoded = min[i] + ((q[i] as f32 + 32767.0) / 65534.0) * extent[i];
                max_err = max_err.max((decoded - p).abs());
            }
            let n = [v.normal.0, v.normal.1, v.normal.2];
            let mut normal = [0i8; 4];
            for i in 0..3 {
                let c = if n[i].is_finite() { n[i] } else { 0.0 };
                normal[i] = (c.clamp(-1.0, 1.0) * 127.0).round() as i8;
            }
            let uv = [
                (v.uv[0].clamp(0.0, 1.0) * 65535.0).round() as u16,
                (v.uv[1].clamp(0.0, 1.0) * 65535.0).round() as u16,
            ];
            QuantizedVertex { pos: q, normal, uv }
        })
        .collect();
    (verts, min, extent, max_err)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    cam_pos: [f32; 4],
    base_color: [f32; 4],
    // x roughness, y metalness, z time, w kind (0 solid, 1 plume, 2 air)
    params: [f32; 4],
    // x intensity/opacity, y dark(0/1), z exposure, w env intensity
    params2: [f32; 4],
    key_dir: [f32; 4],
    key_col: [f32; 4],
    fill_dir: [f32; 4],
    fill_col: [f32; 4],
    rim_dir: [f32; 4],
    rim_col: [f32; 4],
    hemi_sky: [f32; 4],
    hemi_ground: [f32; 4],
    quant_min: [f32; 4],
    quant_extent: [f32; 4],
}

const SHADER: &str = r#"
struct U {
  view_proj: mat4x4<f32>, model: mat4x4<f32>, cam_pos: vec4<f32>,
  base_color: vec4<f32>, params: vec4<f32>, params2: vec4<f32>,
  key_dir: vec4<f32>, key_col: vec4<f32>, fill_dir: vec4<f32>, fill_col: vec4<f32>,
  rim_dir: vec4<f32>, rim_col: vec4<f32>, hemi_sky: vec4<f32>, hemi_ground: vec4<f32>,
  quant_min: vec4<f32>, quant_extent: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: U;
struct VsOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) world: vec3<f32>,
  @location(1) normal: vec3<f32>,
  @location(2) uv: vec2<f32>,
};
@vertex fn vs(@location(0) qpos: vec4<i32>, @location(1) n4: vec4<f32>,
               @location(2) uv: vec2<f32>) -> VsOut {
  var o: VsOut;
  // Dequantize i16 positions against per-mesh bounds (16 B/vertex).
  let pos = u.quant_min.xyz
    + (vec3<f32>(qpos.xyz) + vec3<f32>(32767.0)) / 65534.0 * u.quant_extent.xyz;
  let w = u.model * vec4<f32>(pos, 1.0);
  o.world = w.xyz;
  o.normal = normalize((u.model * vec4<f32>(n4.xyz, 0.0)).xyz);
  o.uv = uv;
  o.clip = u.view_proj * w;
  return o;
}
fn hash(p: vec2<f32>) -> f32 {
  return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn noise(p: vec2<f32>) -> f32 {
  let i = floor(p); let f = fract(p);
  let s = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), s.x),
             mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), s.x), s.y);
}
fn fbm(p0: vec2<f32>) -> f32 {
  var p = p0; var a = 0.55; var v = 0.0;
  for (var i = 0; i < 3; i++) { v += a * noise(p); p *= 2.15; a *= 0.5; }
  return v;
}
fn aces(x: vec3<f32>) -> vec3<f32> {
  return clamp(x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14),
               vec3<f32>(0.0), vec3<f32>(1.0));
}
fn ggx(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, rough: f32, f0: vec3<f32>) -> vec3<f32> {
  let h = normalize(v + l);
  let ndv = max(dot(n, v), 1e-4); let ndl = max(dot(n, l), 0.0);
  let ndh = max(dot(n, h), 0.0); let vdh = max(dot(v, h), 0.0);
  let a = rough * rough; let a2 = a * a;
  let d = a2 / (3.14159265 * pow(ndh * ndh * (a2 - 1.0) + 1.0, 2.0));
  let k = a * 0.5;
  let g = (ndv / (ndv * (1.0 - k) + k)) * (ndl / (ndl * (1.0 - k) + k));
  let f = f0 + (1.0 - f0) * pow(1.0 - vdh, 5.0);
  return d * g * f / max(4.0 * ndv * ndl, 1e-4) * ndl;
}
@fragment fn fs(in: VsOut) -> @location(0) vec4<f32> {
  let kind = u.params.w;
  let time = u.params.z;
  let dark = u.params2.y;
  let n = normalize(in.normal);
  let v = normalize(u.cam_pos.xyz - in.world);
  if (kind > 0.5 && kind < 1.5) {
    // jetPlume: recorded ramp white->orange->crimson->dark red, Mach
    // diamonds, alpha cap 0.88, normal blending (plume.ts).
    let t = in.uv.y;
    let turb = fbm(vec2<f32>(in.uv.x * 6.0, t * 4.0 - time * 1.5));
    let core = pow(abs(dot(n, v)), 1.15);
    let mach = pow(0.5 + 0.5 * sin(t * 4.5 * 3.14159265 - time * 2.6), 2.6)
               * smoothstep(0.04, 0.16, t) * (1.0 - smoothstep(0.45, 0.88, t));
    var col = mix(vec3<f32>(1.0, 0.96, 0.80), vec3<f32>(1.0, 0.42, 0.06),
                  smoothstep(0.0, 0.35, t));
    col = mix(col, vec3<f32>(0.86, 0.12, 0.05), smoothstep(0.35, 0.75, t));
    col = mix(col, vec3<f32>(0.58, 0.07, 0.04), smoothstep(0.75, 1.0, t));
    col = mix(col, vec3<f32>(1.0), mach * 0.38);
    col *= (0.75 + 0.5 * turb) * u.params2.x * mix(1.0, 1.24, dark);
    let tail = pow(1.0 - smoothstep(0.28, 1.0, t), 1.05);
    var alpha = core * tail * smoothstep(0.0, 0.08, t) * 0.92
                * (0.55 + 0.65 * turb);
    alpha = min(alpha, 0.88);
    if (alpha < 0.008) { discard; }
    return vec4<f32>(aces(col * u.params2.z), alpha);
  }
  if (kind > 2.5 && kind < 3.5) {
    // combustor: flickering white-yellow flame, alpha cap 0.9.
    let t = in.uv.y;
    let flick = fbm(vec2<f32>(in.uv.x * 8.0, t * 5.0 - time * 3.2));
    var col = mix(vec3<f32>(1.0, 0.98, 0.88), vec3<f32>(1.0, 0.55, 0.10),
                  smoothstep(0.0, 0.7, t));
    col *= (0.8 + 0.6 * flick) * u.params2.x;
    var alpha = pow(abs(dot(n, v)), 1.1) * (0.45 + 0.55 * flick)
                * smoothstep(0.0, 0.12, t) * (1.0 - smoothstep(0.8, 1.0, t));
    alpha = min(alpha, 0.9);
    if (alpha < 0.008) { discard; }
    return vec4<f32>(aces(col * u.params2.z), alpha);
  }
  if (kind > 3.5 && kind < 4.5) {
    // mist: pale cool fbm, alpha cap 0.4.
    let t = in.uv.y;
    let m = fbm(vec2<f32>(in.uv.x * 4.0 + time * 0.12, t * 2.5 - time * 0.4));
    let col = mix(vec3<f32>(0.82, 0.90, 0.98), vec3<f32>(0.55, 0.72, 0.92), m);
    var alpha = smoothstep(0.35, 0.9, m) * u.params2.x
                * smoothstep(0.0, 0.2, t) * (1.0 - smoothstep(0.7, 1.0, t));
    alpha = min(alpha, 0.4);
    if (alpha < 0.006) { discard; }
    return vec4<f32>(aces(col * u.params2.z), alpha);
  }
  if (kind > 4.5 && kind < 5.5) {
    // ribbon: banded flow stream along uv.y, alpha cap 0.75.
    let t = in.uv.y;
    let band = 0.5 + 0.5 * sin((t * 14.0 - time * 2.2) * 3.14159265);
    let col = mix(u.base_color.rgb, vec3<f32>(0.35, 0.75, 1.0), band * 0.7);
    var alpha = (0.25 + 0.55 * band) * u.params2.x
                * smoothstep(0.0, 0.08, t) * (1.0 - smoothstep(0.9, 1.0, t));
    alpha = min(alpha, 0.75);
    if (alpha < 0.006) { discard; }
    return vec4<f32>(aces(col * u.params2.z), alpha);
  }
  if (kind > 5.5 && kind < 6.5) {
    // smoke: dark gray fbm billows rising along uv.y, alpha cap 0.55.
    let t = in.uv.y;
    let m = fbm(vec2<f32>(in.uv.x * 5.0, t * 3.0 - time * 0.55));
    let col = mix(vec3<f32>(0.16, 0.16, 0.17), vec3<f32>(0.45, 0.45, 0.47), m);
    var alpha = smoothstep(0.32, 0.92, m) * u.params2.x
                * smoothstep(0.0, 0.18, t) * (1.0 - smoothstep(0.65, 1.0, t));
    alpha = min(alpha, 0.55);
    if (alpha < 0.006) { discard; }
    return vec4<f32>(aces(col * u.params2.z), alpha);
  }
  if (kind > 6.5 && kind < 7.5) {
    // steam: white soft billows, slower and rounder than smoke, cap 0.45.
    let t = in.uv.y;
    let m = fbm(vec2<f32>(in.uv.x * 3.5 + time * 0.08, t * 2.2 - time * 0.35));
    let col = mix(vec3<f32>(0.92, 0.94, 0.97), vec3<f32>(0.78, 0.84, 0.92), m);
    var alpha = smoothstep(0.38, 0.95, m) * u.params2.x
                * smoothstep(0.0, 0.22, t) * (1.0 - smoothstep(0.6, 1.0, t));
    alpha = min(alpha, 0.45);
    if (alpha < 0.006) { discard; }
    return vec4<f32>(aces(col * u.params2.z), alpha);
  }
  if (kind > 7.5) {
    // sparks: thresholded high-frequency noise embers streaming
    // along uv.y, white-hot core to orange, alpha cap 0.95.
    let t = in.uv.y;
    let cell = vec2<f32>(in.uv.x * 42.0, t * 26.0 - time * 6.0);
    let spark = smoothstep(0.86, 0.99, hash(floor(cell)));
    let col = mix(vec3<f32>(1.0, 0.45, 0.05), vec3<f32>(1.0, 0.95, 0.80), spark);
    var alpha = spark * u.params2.x
                * smoothstep(0.0, 0.1, t) * (1.0 - smoothstep(0.55, 1.0, t));
    alpha = min(alpha, 0.95);
    if (alpha < 0.01) { discard; }
    return vec4<f32>(aces(col * u.params2.z * 1.6), alpha);
  }
  if (kind > 1.5 && kind < 2.5) {
    // airVolume: cobalt -> sky #7dd3fc, alpha cap 0.52 (air.ts).
    let t = in.uv.y;
    let mist = fbm(vec2<f32>(in.uv.x * 5.0 + time * 0.2, t * 3.0 - time * 0.72));
    let silk = fbm(vec2<f32>(in.uv.x * 9.0, t * 6.0 - time * 1.1));
    let density = smoothstep(0.24, 0.84, mist * 0.64 + silk * 0.44);
    let depth = mix(1.22, 0.28, pow(abs(dot(n, v)), 1.15));
    var col = mix(u.base_color.rgb, vec3<f32>(0.20, 0.65, 0.95), silk * 0.52);
    col *= mix(1.0, 1.18, dark);
    var alpha = density * depth * u.params2.x
                * smoothstep(0.0, 0.16, t) * (1.0 - smoothstep(0.74, 1.0, t));
    alpha = min(alpha, 0.52);
    if (alpha < 0.006) { discard; }
    return vec4<f32>(aces(col * u.params2.z), alpha);
  }
  // Solid clay: GGX PBR, recorded 3-light + hemisphere rig, ACES 1.06.
  let rough = clamp(u.params.x, 0.04, 1.0);
  let metal = u.params.y;
  let albedo = u.base_color.rgb;
  let f0 = mix(vec3<f32>(0.04), albedo, metal);
  // AO approximation (GTAO stand-in within phone budget): hemisphere
  // occlusion from normal direction + view grazing darkening.
  let ao = clamp(0.55 + 0.45 * (n.y * 0.5 + 0.5), 0.0, 1.0)
           * (0.82 + 0.18 * abs(dot(n, v)));
  var col = albedo * mix(u.hemi_ground.rgb, u.hemi_sky.rgb, n.y * 0.5 + 0.5)
            * u.params2.w * ao;
  let lights = array<vec4<f32>, 3>(u.key_dir, u.fill_dir, u.rim_dir);
  let cols = array<vec4<f32>, 3>(u.key_col, u.fill_col, u.rim_col);
  for (var i = 0; i < 3; i++) {
    let l = normalize(lights[i].xyz);
    let ndl = max(dot(n, l), 0.0);
    let diff = albedo * (1.0 - metal) * ndl / 3.14159265;
    col += (diff + ggx(n, v, l, rough, f0)) * cols[i].rgb * cols[i].w;
  }
  return vec4<f32>(aces(col * u.params2.z), 1.0);
}
"#;

struct CachedItem {
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    ub: wgpu::Buffer,
    bind: wgpu::BindGroup,
    index_count: u32,
    kind: DrawKind,
    scene_index: usize,
    quant_min: [f32; 3],
    quant_extent: [f32; 3],
}

/// GPU resources built once and reused every frame. The first version
/// recreated MSAA/depth textures and every vertex/index/uniform buffer
/// per frame — on the owner's Redmi that churn crashed the phone.
struct FrameCache {
    w: u32,
    h: u32,
    scene_key: u64,
    msaa_view: Option<wgpu::TextureView>,
    depth_view: wgpu::TextureView,
    items: Vec<CachedItem>,
}

pub struct Renderer {
    format: wgpu::TextureFormat,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pub adapter_name: String,
    solid: wgpu::RenderPipeline,
    volume: wgpu::RenderPipeline,
    sample_count: u32,
    bind_layout: wgpu::BindGroupLayout,
    cache: std::cell::RefCell<Option<FrameCache>>,
    hud: std::cell::RefCell<Option<hud::HudRenderer>>,
    particles: std::cell::RefCell<Option<particles::ParticleSystem>>,
    compute_supported: bool,
}

impl Renderer {
    /// Headless-first: works with no surface (CI, check screenshots).
    /// `force_fallback` selects a software adapter (llvmpipe) when present.
    pub async fn new_headless(force_fallback: bool) -> Result<Self, String> {
        let instance = wgpu::Instance::default();
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: force_fallback,
                compatible_surface: None,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("no wgpu adapter: {e}"))?;
        let info = adapter.get_info();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("viz-render"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults(),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("request_device: {e}"))?;
        Ok(Self::with_device(
            device,
            queue,
            format!("{} ({:?})", info.name, info.backend),
        ))
    }

    pub fn with_device(device: wgpu::Device, queue: wgpu::Queue, adapter_name: String) -> Self {
        Self::with_device_format(
            device,
            queue,
            adapter_name,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        )
    }

    /// Surface presentation (native winit / browser canvas) uses the
    /// surface's preferred format; headless QA uses Rgba8UnormSrgb.
    pub fn with_device_format(
        device: wgpu::Device,
        queue: wgpu::Queue,
        adapter_name: String,
        format: wgpu::TextureFormat,
    ) -> Self {
        Self::with_device_format_samples(device, queue, adapter_name, format, 4)
    }

    /// `sample_count` 4 = MSAA like the original; 1 = direct render for
    /// WebGL2 adapters that cannot multisample the surface format
    /// (a hard-coded 4 silently draws nothing there — blank page).
    pub fn with_device_format_samples(
        device: wgpu::Device,
        queue: wgpu::Queue,
        adapter_name: String,
        format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viz-engine-a"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        const ATTRS: [wgpu::VertexAttribute; 3] =
            wgpu::vertex_attr_array![0 => Sint16x4, 1 => Snorm8x4, 2 => Unorm16x2];
        let vbuf = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<QuantizedVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &ATTRS,
        };
        let make =
            |blend: Option<wgpu::BlendState>, depth_write: bool, cull: Option<wgpu::Face>| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: None,
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs"),
                        compilation_options: Default::default(),
                        buffers: &[Some(vbuf.clone())],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fs"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        cull_mode: cull,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: wgpu::TextureFormat::Depth32Float,
                        depth_write_enabled: Some(depth_write),
                        depth_compare: Some(wgpu::CompareFunction::LessEqual),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: wgpu::MultisampleState {
                        count: sample_count,
                        ..Default::default()
                    },
                    multiview_mask: None,
                    cache: None,
                })
            };
        // Solids: MSAA 4x like the original GTAO composer path.
        let solid = make(None, true, Some(wgpu::Face::Back));
        // Volumetrics: normal blending, depth-write off, DoubleSide.
        let volume = make(Some(wgpu::BlendState::ALPHA_BLENDING), false, None);
        let compute_supported = particles::compute_supported(&device);
        Self {
            format,
            device,
            queue,
            adapter_name,
            solid,
            volume,
            bind_layout,
            sample_count,
            cache: std::cell::RefCell::new(None),
            hud: std::cell::RefCell::new(None),
            particles: std::cell::RefCell::new(None),
            compute_supported,
        }
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Whether capped compute particles can run on this device
    /// (false on the WebGL2 fallback, where fragment volumetrics
    /// carry the effect alone).
    pub fn particles_supported(&self) -> bool {
        self.compute_supported
    }

    fn particle_system(&self) -> std::cell::RefMut<'_, Option<particles::ParticleSystem>> {
        let mut guard = self.particles.borrow_mut();
        if guard.is_none() && self.compute_supported {
            *guard = Some(particles::ParticleSystem::new(
                &self.device,
                &self.queue,
                self.format,
                self.sample_count,
            ));
        }
        guard
    }

    /// Eager pipeline/atlas warmup: create the HUD renderer (glyph
    /// atlas rasterization + pipeline) and the particle pipelines
    /// now, on the loading screen, instead of stalling the first
    /// frame. wgpu 31 exposes no public async pipeline creation
    /// (only the internal webgpu_sys bindings), so this synchronous
    /// warmup during startup is the honest equivalent; measured
    /// creation times are reported by the render tests.
    pub fn warmup(&self) {
        let _ = self.hud_renderer();
        let _ = self.particle_system();
    }

    /// Headless particle verification: step compute and read back
    /// (pos_life, vel_seed). `None` when compute is unsupported.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn particles_readback(
        &self,
        config: &particles::ParticleConfig,
        steps: u32,
        dt: f32,
    ) -> Option<Vec<([f32; 4], [f32; 4])>> {
        let mut guard = self.particle_system();
        guard
            .as_mut()
            .map(|sys| sys.readback(&self.device, &self.queue, config, steps, dt))
    }

    #[allow(clippy::too_many_arguments)] // render API grouped by caller
    fn uniforms(
        &self,
        item: &DrawItem,
        cam: &Camera,
        aspect: f32,
        theme: Theme,
        time: f32,
        quant_min: [f32; 3],
        quant_extent: [f32; 3],
    ) -> Uniforms {
        let rig = theme.rig();
        let light = |l: (u32, f32, Vec3)| {
            let c = hex_linear(l.0);
            ([l.2.x, l.2.y, l.2.z, 0.0], [c[0], c[1], c[2], l.1])
        };
        let (kd, kc) = light(rig.key);
        let (fd, fc) = light(rig.fill);
        let (rd, rc) = light(rig.rim);
        let (kind, amount) = item.kind.code_amount();
        Uniforms {
            view_proj: cam.view_proj(aspect).to_cols_array_2d(),
            model: item.model.to_cols_array_2d(),
            cam_pos: [cam.position.x, cam.position.y, cam.position.z, 1.0],
            base_color: hex_linear(item.material.color),
            params: [item.material.roughness, item.material.metalness, time, kind],
            params2: [
                amount,
                if theme == Theme::Dark { 1.0 } else { 0.0 },
                EXPOSURE,
                rig.env_intensity * rig.hemi * 0.35,
            ],
            key_dir: kd,
            key_col: kc,
            fill_dir: fd,
            fill_col: fc,
            rim_dir: rd,
            rim_col: rc,
            hemi_sky: hex_linear(rig.hemi_sky),
            hemi_ground: hex_linear(rig.hemi_ground),
            quant_min: [quant_min[0], quant_min[1], quant_min[2], 0.0],
            quant_extent: [quant_extent[0], quant_extent[1], quant_extent[2], 0.0],
        }
    }

    /// Render one frame into a surface texture view (browser canvas /
    /// native window). MSAA 4x resolves into `target`.
    #[allow(clippy::too_many_arguments)] // render API: device/queue/targets grouped by caller
    pub fn render_to_view(
        &self,
        scene: &Scene,
        cam: &Camera,
        theme: Theme,
        time: f32,
        width: u32,
        height: u32,
        target: &wgpu::TextureView,
    ) {
        let mut enc = self.device.create_command_encoder(&Default::default());
        self.frame_pass(&mut enc, target, scene, cam, theme, time, width, height);
        self.queue.submit([enc.finish()]);
    }

    fn hud_renderer(&self) -> std::cell::RefMut<'_, Option<hud::HudRenderer>> {
        let mut guard = self.hud.borrow_mut();
        if guard.is_none() {
            *guard = Some(hud::HudRenderer::new(
                &self.device,
                &self.queue,
                self.format,
            ));
        }
        guard
    }

    pub fn hud_measure(&self, text: &str, size: f32) -> f32 {
        self.hud_renderer().as_ref().unwrap().measure(text, size)
    }

    pub fn hud_wrap(&self, text: &str, size: f32, max_w: f32) -> Vec<String> {
        self.hud_renderer()
            .as_ref()
            .unwrap()
            .wrap(text, size, max_w)
    }

    /// No-tofu gate: every char of `text` has a real atlas glyph.
    pub fn hud_covers(&self, text: &str) -> bool {
        self.hud_renderer().as_ref().unwrap().covers(text)
    }

    /// Load a per-lesson script font payload into the HUD atlas.
    pub fn hud_add_font(&self, bytes: &[u8], ranges: &[(u32, u32)]) -> Result<usize, String> {
        let mut guard = self.hud_renderer();
        guard.as_mut().unwrap().add_font(&self.queue, bytes, ranges)
    }

    pub fn hud_has_glyph(&self, c: char) -> bool {
        self.hud_renderer().as_ref().unwrap().has_glyph(c)
    }

    /// Distinct shaped chars of `text` with no atlas glyph (tofu list).
    pub fn hud_missing_chars(&self, text: &str) -> Vec<char> {
        let guard = self.hud_renderer();
        let hud = guard.as_ref().unwrap();
        let mut missing: Vec<char> = Vec::new();
        for c in hud::shape_text(text).chars() {
            if !hud.has_glyph(c) && !missing.contains(&c) {
                missing.push(c);
            }
        }
        missing
    }

    /// Insert a device-font rasterized glyph (Canvas2D fallback).
    #[allow(clippy::too_many_arguments)]
    pub fn hud_add_glyph_bitmap(
        &self,
        ch: char,
        w: u32,
        h: u32,
        bitmap: &[u8],
        xmin: f32,
        ymin: f32,
        advance: f32,
    ) -> Result<(), String> {
        let mut guard = self.hud_renderer();
        guard
            .as_mut()
            .unwrap()
            .add_glyph_bitmap(&self.queue, ch, w, h, bitmap, xmin, ymin, advance)
    }

    pub fn render_hud_to_view(
        &self,
        view: &wgpu::TextureView,
        items: &[hud::HudItem],
        width: u32,
        height: u32,
        pixels_per_point: f32,
    ) {
        let mut guard = self.hud_renderer();
        guard.as_mut().unwrap().render(
            &self.device,
            &self.queue,
            view,
            items,
            width,
            height,
            pixels_per_point,
        );
    }

    #[allow(clippy::too_many_arguments)] // render API: device/queue/targets grouped by caller
    fn frame_pass(
        &self,
        enc: &mut wgpu::CommandEncoder,
        resolve_view: &wgpu::TextureView,
        scene: &Scene,
        cam: &Camera,
        theme: Theme,
        time: f32,
        width: u32,
        height: u32,
    ) {
        use wgpu::util::DeviceExt;
        let (w, h) = (width.max(1), height.max(1));
        let aspect = w as f32 / h as f32;
        let scene_key = scene.items.iter().fold(0xcbf29ce484222325u64, |acc, i| {
            // Hash geometry content + kind, not just lengths: same-count
            // mesh replacement must rebuild GPU buffers (audit finding).
            let kind_tag = i.kind.code_amount().0 as u64 + 1;
            let mut h = acc ^ kind_tag.wrapping_mul(0x100000001b3);
            for v in &i.mesh.vertices {
                for c in [v.pos.0, v.pos.1, v.pos.2] {
                    h = (h ^ c.to_bits() as u64).wrapping_mul(0x100000001b3);
                }
            }
            for idx in &i.mesh.indices {
                h = (h ^ *idx as u64).wrapping_mul(0x100000001b3);
            }
            h
        });
        let mut guard = self.cache.borrow_mut();
        let stale = guard
            .as_ref()
            .is_none_or(|c| c.w != w || c.h != h || c.scene_key != scene_key);
        if stale {
            let mk_tex = |format, samples| {
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
            };
            let msaa_view = (self.sample_count > 1)
                .then(|| mk_tex(self.format, self.sample_count).create_view(&Default::default()));
            let depth_view = mk_tex(wgpu::TextureFormat::Depth32Float, self.sample_count)
                .create_view(&Default::default());
            let mut order: Vec<usize> = (0..scene.items.len())
                .filter(|&i| scene.items[i].kind == DrawKind::Solid)
                .collect();
            order
                .extend((0..scene.items.len()).filter(|&i| scene.items[i].kind != DrawKind::Solid));
            let items = order
                .iter()
                .map(|&scene_index| {
                    let item = &scene.items[scene_index];
                    let (verts, quant_min, quant_extent, _max_err) = quantize_mesh(&item.mesh);
                    let vb = self
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: None,
                            contents: bytemuck::cast_slice(&verts),
                            usage: wgpu::BufferUsages::VERTEX,
                        });
                    let ib = self
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: None,
                            contents: bytemuck::cast_slice(&item.mesh.indices),
                            usage: wgpu::BufferUsages::INDEX,
                        });
                    let ub = self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: None,
                        size: std::mem::size_of::<Uniforms>() as u64,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: None,
                        layout: &self.bind_layout,
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: ub.as_entire_binding(),
                        }],
                    });
                    CachedItem {
                        vb,
                        ib,
                        ub,
                        bind,
                        index_count: item.mesh.indices.len() as u32,
                        kind: item.kind,
                        scene_index,
                        quant_min,
                        quant_extent,
                    }
                })
                .collect();
            *guard = Some(FrameCache {
                w,
                h,
                scene_key,
                msaa_view,
                depth_view,
                items,
            });
        }
        let cache = guard.as_ref().unwrap();
        // Per-frame cost is now only uniform writes + draw calls.
        for ci in &cache.items {
            let u = self.uniforms(
                &scene.items[ci.scene_index],
                cam,
                aspect,
                theme,
                time,
                ci.quant_min,
                ci.quant_extent,
            );
            self.queue.write_buffer(&ci.ub, 0, bytemuck::bytes_of(&u));
        }
        // Compute particles dispatch before the render pass opens.
        let mut particle_guard = self.particle_system();
        if let (Some(cfg), Some(sys)) = (&scene.particles, particle_guard.as_mut()) {
            let forward = (cam.target - cam.position).normalize_or_zero();
            let right = forward.cross(Vec3::Y).normalize_or_zero();
            let up = right.cross(forward).normalize_or_zero();
            sys.prepare(
                &self.queue,
                enc,
                cfg,
                cam.view_proj(aspect).to_cols_array_2d(),
                right.to_array(),
                up.to_array(),
                time,
            );
        }
        let bg = hex_linear(theme.background());
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("viz-frame"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: cache.msaa_view.as_ref().unwrap_or(resolve_view),
                depth_slice: None,
                resolve_target: cache.msaa_view.as_ref().map(|_| resolve_view),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: bg[0] as f64,
                        g: bg[1] as f64,
                        b: bg[2] as f64,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &cache.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        for ci in &cache.items {
            pass.set_pipeline(if ci.kind == DrawKind::Solid {
                &self.solid
            } else {
                &self.volume
            });
            pass.set_bind_group(0, &ci.bind, &[]);
            pass.set_vertex_buffer(0, ci.vb.slice(..));
            pass.set_index_buffer(ci.ib.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..ci.index_count, 0, 0..1);
        }
        if let (Some(cfg), Some(sys)) = (&scene.particles, particle_guard.as_ref()) {
            sys.draw(&mut pass, cfg);
        }
    }

    /// Render one frame offscreen; returns tightly packed RGBA8 sRGB bytes.
    pub fn render_rgba(
        &self,
        scene: &Scene,
        cam: &Camera,
        theme: Theme,
        time: f32,
        width: u32,
        height: u32,
    ) -> Vec<u8> {
        self.render_rgba_impl(scene, cam, theme, time, width, height, None)
    }

    /// Offscreen scene + HUD composite (`visualize check` screenshots for
    /// diagram lessons and the phone chrome, same items viz-web draws).
    #[allow(clippy::too_many_arguments)] // render API: device/queue/targets grouped by caller
    pub fn render_rgba_hud(
        &self,
        scene: &Scene,
        cam: &Camera,
        theme: Theme,
        time: f32,
        width: u32,
        height: u32,
        items: &[hud::HudItem],
    ) -> Vec<u8> {
        self.render_rgba_impl(scene, cam, theme, time, width, height, Some(items))
    }

    #[allow(clippy::too_many_arguments)] // render API: device/queue/targets grouped by caller
    fn render_rgba_impl(
        &self,
        scene: &Scene,
        cam: &Camera,
        theme: Theme,
        time: f32,
        width: u32,
        height: u32,
        hud_items: Option<&[hud::HudItem]>,
    ) -> Vec<u8> {
        let (w, h) = (width.max(1), height.max(1));
        let resolve = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = resolve.create_view(&Default::default());
        let mut enc = self.device.create_command_encoder(&Default::default());
        self.frame_pass(&mut enc, &view, scene, cam, theme, time, w, h);
        self.queue.submit([enc.finish()]);
        if let Some(items) = hud_items {
            self.render_hud_to_view(&view, items, w, h, 1.0);
        }
        let mut enc = self.device.create_command_encoder(&Default::default());
        let bytes_per_row = (w * 4).div_ceil(256) * 256;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (bytes_per_row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &resolve,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([enc.finish()]);
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().expect("map callback").expect("map readback");
        let data = slice.get_mapped_range().expect("mapped range");
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for row in 0..h {
            let start = (row * bytes_per_row) as usize;
            out.extend_from_slice(&data[start..start + (w * 4) as usize]);
        }
        drop(data);
        readback.unmap();
        out
    }

    #[cfg(feature = "png-out")]
    pub fn render_png(
        &self,
        scene: &Scene,
        cam: &Camera,
        theme: Theme,
        time: f32,
        width: u32,
        height: u32,
    ) -> Vec<u8> {
        let rgba = self.render_rgba(scene, cam, theme, time, width, height);
        encode_png_rgba(width, height, &rgba)
    }
}

/// Native RGBA PNG encoder (round 13: replaces the `png` crate and its
/// duplicate miniz_oxide 0.8 subtree). Per-row MSAD filter choice
/// (None/Sub/Up/Avg/Paeth), raw deflate via the already-locked
/// miniz_oxide 0.9, zlib wrapper + CRC-32/Adler-32 by hand.
#[cfg(feature = "png-out")]
pub fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc_data = Vec::with_capacity(4 + data.len());
        crc_data.extend_from_slice(kind);
        crc_data.extend_from_slice(data);
        out.extend_from_slice(&crc32(&crc_data).to_be_bytes());
    }
    let stride = width as usize * 4;
    let mut filtered = Vec::with_capacity((stride + 1) * height as usize);
    let mut prev: &[u8] = &[];
    for row in rgba.chunks_exact(stride).take(height as usize) {
        let mut best: (u64, u8, Vec<u8>) = (u64::MAX, 0, Vec::new());
        for filter in 0u8..=4 {
            let mut cand = Vec::with_capacity(stride);
            let mut score = 0u64;
            for i in 0..stride {
                let a = if i >= 4 { row[i - 4] } else { 0 } as i32;
                let b = if prev.is_empty() { 0 } else { prev[i] } as i32;
                let c = if prev.is_empty() || i < 4 {
                    0
                } else {
                    prev[i - 4]
                } as i32;
                let pred = match filter {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => (a + b) / 2,
                    _ => {
                        let p = a + b - c;
                        let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
                        if pa <= pb && pa <= pc {
                            a
                        } else if pb <= pc {
                            b
                        } else {
                            c
                        }
                    }
                };
                let v = row[i].wrapping_sub(pred as u8);
                score += (v as i8).unsigned_abs() as u64;
                cand.push(v);
            }
            if score < best.0 {
                best = (score, filter, cand);
            }
        }
        filtered.push(best.1);
        filtered.extend_from_slice(&best.2);
        prev = row;
    }
    let raw = miniz_oxide::deflate::compress_to_vec(&filtered, 10);
    let (mut lo, mut hi) = (1u32, 0u32);
    for &b in &filtered {
        lo = (lo + b as u32) % 65521;
        hi = (hi + lo) % 65521;
    }
    let adler = (hi << 16) | lo;
    let mut idat = Vec::with_capacity(raw.len() + 6);
    idat.extend_from_slice(&[0x78, 0x9C]);
    idat.extend_from_slice(&raw);
    idat.extend_from_slice(&adler.to_be_bytes());
    let mut out = Vec::new();
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &idat);
    chunk(&mut out, b"IEND", &[]);
    out
}

// Manual Pod/Zeroable (round 12: drops bytemuck_derive proc-macro;
// all fields are plain numeric arrays, repr(C), no padding).
unsafe impl bytemuck::Zeroable for QuantizedVertex {}
unsafe impl bytemuck::Pod for QuantizedVertex {}
unsafe impl bytemuck::Zeroable for Uniforms {}
unsafe impl bytemuck::Pod for Uniforms {}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "png-out")]
    #[test]
    fn native_png_encoder_roundtrip_structure() {
        // 2x2 RGBA, known pixels; verify signature, IHDR, and that the
        // IDAT zlib stream inflates back to filtered rows of right size.
        let rgba: Vec<u8> = (0..16).collect();
        let png = encode_png_rgba(2, 2, &rgba);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 2);
        let idat_len = u32::from_be_bytes(png[33..37].try_into().unwrap()) as usize;
        assert_eq!(&png[37..41], b"IDAT");
        let zlib = &png[41..41 + idat_len];
        assert_eq!(&zlib[..2], &[0x78, 0x9C]);
        let raw = miniz_oxide::inflate::decompress_to_vec(&zlib[2..zlib.len() - 4]).unwrap();
        assert_eq!(raw.len(), 2 * (1 + 8));
        assert!(png.ends_with(b"IEND\xaeB`\x82"));
    }

    #[test]
    fn v5_finishes_and_volumetric_kinds() {
        for name in ClayMaterial::FINISHES {
            assert!(ClayMaterial::finish(name, 0x123456).is_some(), "{name}");
        }
        assert!(ClayMaterial::finish("nope", 0).is_none());
        let scene = demo_turbofan(8.0);
        let kinds: Vec<String> = scene
            .items
            .iter()
            .map(|i| {
                format!("{:?}", i.kind)
                    .split(' ')
                    .next()
                    .unwrap()
                    .to_string()
            })
            .collect();
        for want in ["Combustor", "Mist", "Ribbon", "Plume", "Air"] {
            assert!(
                kinds.iter().any(|k| k.starts_with(want)),
                "{want}: {kinds:?}"
            );
        }
    }

    #[test]
    fn finishes_fifteen_distinct_and_volumetrics_eight() {
        assert_eq!(ClayMaterial::FINISHES.len(), 15);
        let mut pairs = std::collections::BTreeSet::new();
        for name in ClayMaterial::FINISHES {
            let m = ClayMaterial::finish(name, 0x123456).expect(name);
            assert!(
                pairs.insert((m.roughness.to_bits(), m.metalness.to_bits())),
                "finish {name} aliases another finish"
            );
            assert!((0.0..=1.0).contains(&m.roughness));
            assert!((0.0..=1.0).contains(&m.metalness));
        }
        assert_eq!(DrawKind::VOLUMETRIC.len(), 8);
        let mut codes = std::collections::BTreeSet::new();
        for name in DrawKind::VOLUMETRIC {
            let kind = DrawKind::from_name(name, 0.7).expect(name);
            assert_eq!(kind.name(), name);
            assert!(codes.insert(kind.code_amount().0.to_bits()), "{name} code");
            // Every volumetric kind has a WGSL branch keyed by its code.
            assert!(
                SHADER.contains(&format!("// {name}:")) || SHADER.contains(name),
                "shader branch for {name}"
            );
        }
        for branch in ["// smoke:", "// steam:", "// sparks:"] {
            assert!(SHADER.contains(branch), "{branch}");
        }
        assert!(DrawKind::from_name("hologram", 1.0).is_none());
        assert_eq!(
            DrawKind::from_name("smoke", f32::NAN)
                .unwrap()
                .code_amount(),
            (6.0, 0.5)
        );
    }

    #[test]
    fn headless_render_new_primitives_and_volumetrics() {
        let renderer = match crate::block_on(Renderer::new_headless(false))
            .or_else(|_| crate::block_on(Renderer::new_headless(true)))
        {
            Ok(r) => r,
            Err(e) => {
                eprintln!("SKIP headless render: {e}");
                return;
            }
        };
        use viz_geometry::primitives::primitive_demo_mesh;
        let mut scene = Scene::default();
        // New primitives as solids with new finishes...
        for (i, (prim, finish)) in [
            ("cells", "pearl"),
            ("waves", "frosted-glass"),
            ("beads", "copper"),
            ("currents", "anodized"),
        ]
        .into_iter()
        .enumerate()
        {
            scene.items.push(DrawItem {
                mesh: primitive_demo_mesh(prim).expect(prim),
                material: ClayMaterial::finish(finish, tokens::TEAL).expect(finish),
                model: Mat4::from_translation(Vec3::new(
                    (i as f32 - 1.5) * 1.4,
                    (i as f32 % 2.0) * 1.2 - 0.6,
                    0.0,
                )),
                kind: DrawKind::Solid,
            });
        }
        // ...and the three new volumetric kinds over lofted shells.
        for (i, name) in ["smoke", "steam", "sparks"].into_iter().enumerate() {
            let x = (i as f32 - 1.0) * 1.8;
            scene.items.push(DrawItem {
                mesh: lofted_shell(&[ring_x(x - 0.5, 0.55, 32), ring_x(x + 0.5, 0.35, 32)]),
                material: ClayMaterial::clay(tokens::EMBER),
                model: Mat4::IDENTITY,
                kind: DrawKind::from_name(name, 1.0).expect(name),
            });
        }
        let png = renderer.render_png(&scene, &Camera::default(), Theme::Dark, 1.0, 480, 320);
        assert!(png.starts_with(b"\x89PNG"), "screenshot is a PNG");
        assert!(png.len() > 2_000, "screenshot has content: {}", png.len());
        let rgba = renderer.render_rgba(&scene, &Camera::default(), Theme::Dark, 1.0, 480, 320);
        let mut colors = std::collections::HashSet::new();
        for px in rgba.as_chunks::<4>().0.iter().step_by(37) {
            colors.insert([px[0], px[1], px[2]]);
        }
        assert!(
            colors.len() > 24,
            "scene not blank: {} colors",
            colors.len()
        );
    }

    #[test]
    fn orbit_preserves_radius_and_clamps_polar() {
        let mut c = Camera::default();
        let r0 = (c.position - c.target).length();
        c.orbit(1.2, 0.4);
        assert!(((c.position - c.target).length() - r0).abs() < 1e-4);
        c.orbit(0.0, 99.0);
        let off = c.position - c.target;
        let polar = (off.y / off.length()).acos();
        assert!(polar <= 0.88 * std::f32::consts::PI + 1e-5);
        c.zoom_by(100.0);
        assert_eq!(c.zoom, 4.2);
    }

    #[test]
    fn palette_replays_original_tokens() {
        // Recorded values, materials.ts:8-19 / stage.ts:253,262.
        assert_eq!(tokens::CLAY_LIGHT, 0xf1f0ea);
        assert_eq!(tokens::GRAPHITE, 0x4b4e54);
        assert_eq!(tokens::COBALT, 0x2563eb);
        assert_eq!(Theme::Light.background(), 0xf6f5f0);
        assert_eq!(Theme::Dark.background(), 0x111317);
        let lin = hex_linear(0xffffff);
        assert!((lin[0] - 1.0).abs() < 1e-6);
        assert_eq!(ClayMaterial::clay(tokens::CLAY_MID).roughness, 0.78);
        assert_eq!(ClayMaterial::graphite().metalness, 0.22);
        assert_eq!(Theme::Light.rig().rim.1, 0.52); // not the 0.55 ctor value
        assert_eq!(Theme::Dark.rig().gtao_blend, 0.4212);
    }

    #[test]
    fn camera_replays_original_defaults() {
        let c = Camera::default();
        assert_eq!(
            c.mode,
            CameraMode::Ortho {
                frustum_height: 7.5
            }
        );
        assert_eq!(c.position, Vec3::new(8.5, 4.8, 9.2));
        assert_eq!((c.near, c.far), (0.2, 120.0));
        assert_eq!(
            Camera::preset("exhaust").unwrap().target,
            Vec3::new(1.6, 0.0, 0.0)
        );
        assert!(Camera::preset("nope").is_none());
        let (z, p) = Camera::clamp_orbit(99.0, 99.0);
        assert_eq!(z, 4.2);
        assert!((p - 0.88 * std::f32::consts::PI).abs() < 1e-6);
        // Held-out: ortho width scales with aspect, height fixed at 7.5/zoom.
        let vp = c.view_proj(2.0);
        assert!(vp.is_finite());
    }

    #[test]
    fn demo_scene_shape() {
        let s = demo_turbofan(8.0);
        assert_eq!(s.items.len(), 11); // + combustor/mist/ribbon (v5 parity)
        let tris: usize = s.items.iter().map(|i| i.mesh.triangle_count()).sum();
        assert!(tris > 1000, "tris={tris}");
        // Wider bypass => wider nacelle (held-out monotonicity).
        let max_r = |sc: &Scene| {
            sc.items[0]
                .mesh
                .vertices
                .iter()
                .map(|v| (v.pos.1 * v.pos.1 + v.pos.2 * v.pos.2).sqrt())
                .fold(0.0f32, f32::max)
        };
        assert!(max_r(&demo_turbofan(8.0)) > max_r(&demo_turbofan(1.0)));
    }

    #[test]
    fn quantized_vertices_half_bytes_bounded_error() {
        assert_eq!(std::mem::size_of::<QuantizedVertex>(), VERTEX_BYTES_AFTER);
        assert_eq!(VERTEX_BYTES_AFTER * 2, VERTEX_BYTES_BEFORE);
        let scene = demo_turbofan(8.0);
        let mut total_verts = 0usize;
        let mut worst_err = 0.0f32;
        let mut worst_bound = 0.0f32;
        for item in &scene.items {
            let (verts, _min, extent, max_err) = quantize_mesh(&item.mesh);
            assert_eq!(verts.len(), item.mesh.vertices.len());
            let bound = extent.iter().copied().fold(0.0f32, f32::max) / 65534.0;
            assert!(max_err <= bound + 1e-9, "err {max_err} > bound {bound}");
            total_verts += verts.len();
            worst_err = worst_err.max(max_err);
            worst_bound = worst_bound.max(bound);
        }
        eprintln!(
            "quantized: {total_verts} verts, {} -> {} bytes (-50%), max pos err {worst_err:.3e} (bound {worst_bound:.3e})",
            total_verts * VERTEX_BYTES_BEFORE,
            total_verts * VERTEX_BYTES_AFTER
        );
        assert!(total_verts > 1000);
        assert!(worst_err < 1e-4, "world-unit error too large: {worst_err}");
    }

    #[test]
    fn compute_particles_headless_step_and_cap() {
        let t_construct = std::time::Instant::now();
        let renderer = match crate::block_on(Renderer::new_headless(false))
            .or_else(|_| crate::block_on(Renderer::new_headless(true)))
        {
            Ok(r) => r,
            Err(e) => {
                eprintln!("SKIP particles: {e}");
                return;
            }
        };
        eprintln!(
            "renderer construct (adapter+device+solid/volume pipelines): {:?}",
            t_construct.elapsed()
        );
        eprintln!(
            "adapter {} particles_supported={}",
            renderer.adapter_name,
            renderer.particles_supported()
        );
        if !renderer.particles_supported() {
            return;
        }
        // Warmup timing: HUD atlas + particle pipelines, measured.
        let t0 = std::time::Instant::now();
        renderer.warmup();
        eprintln!(
            "warmup (hud atlas + particle pipelines): {:?}",
            t0.elapsed()
        );
        let cfg = particles::ParticleConfig {
            count: 100_000, // over cap on purpose
            ..Default::default()
        };
        let before = renderer.particles_readback(&cfg, 1, 0.0).unwrap();
        assert_eq!(before.len(), particles::PARTICLE_CAP);
        let after = renderer.particles_readback(&cfg, 30, 1.0 / 60.0).unwrap();
        assert_eq!(after.len(), particles::PARTICLE_CAP);
        let mut moved = 0usize;
        for ((p0, _), (p1, v1)) in before.iter().zip(after.iter()) {
            assert!(p1.iter().all(|c| c.is_finite()), "non-finite {p1:?}");
            assert!(v1.iter().all(|c| c.is_finite()));
            if (p1[0] - p0[0]).abs() > 0.01 {
                moved += 1;
            }
            // Life stays within [0, life] after respawn logic.
            assert!(p1[3] > 0.0 && p1[3] <= cfg.life + 0.001, "life {}", p1[3]);
        }
        eprintln!("particles moved {moved}/{}", after.len());
        assert!(moved > after.len() / 2, "compute did not integrate");
    }

    #[test]
    fn headless_render_produces_scene_pixels() {
        let renderer = match crate::block_on(Renderer::new_headless(false))
            .or_else(|_| crate::block_on(Renderer::new_headless(true)))
        {
            Ok(r) => r,
            Err(e) => {
                eprintln!("SKIP headless render: {e}");
                return;
            }
        };
        eprintln!("adapter: {}", renderer.adapter_name);
        let scene = demo_turbofan(8.0);
        let rgba = renderer.render_rgba(&scene, &Camera::default(), Theme::Light, 0.5, 320, 200);
        assert_eq!(rgba.len(), 320 * 200 * 4);
        // Background corner must be paper #f6f5f0 (ACES on clear colour is
        // NOT applied — clear writes linear paper, target encodes to sRGB).
        let corner = &rgba[0..4];
        assert!(corner[0] > 235 && corner[2] > 225, "corner={corner:?}");
        // Scene must cover a real fraction and contain plume-orange pixels.
        let bg_like = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 240 && p[1] > 238 && p[2] > 230)
            .count();
        let orange = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 200 && p[1] > 110 && (p[0] as u16) > (p[2] as u16) + 55)
            .count();
        let cobalt = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| (p[2] as u16) > (p[0] as u16) + 18 && p[2] > 150)
            .count();
        eprintln!(
            "bg={bg_like} orange={orange} cobalt={cobalt} of {}",
            320 * 200
        );
        assert!(bg_like < 320 * 200 * 9 / 10, "scene invisible");
        assert!(orange > 20, "plume missing");
        assert!(cobalt > 20, "intake air missing");
    }
}

#[cfg(test)]
mod block_on_tests {
    #[test]
    fn block_on_ready_and_pending() {
        assert_eq!(crate::block_on(async { 42 }), 42);
        let mut n = 0;
        let v = crate::block_on(std::future::poll_fn(move |cx| {
            n += 1;
            if n < 3 {
                cx.waker().wake_by_ref();
                std::task::Poll::Pending
            } else {
                std::task::Poll::Ready(n)
            }
        }));
        assert_eq!(v, 3);
    }
}
