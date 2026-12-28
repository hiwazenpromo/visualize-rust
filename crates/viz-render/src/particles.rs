//! Capped GPU compute particles (plume/mist grains).
//!
//! One storage buffer holds at most [`PARTICLE_CAP`] particles
//! (32 B each, 128 KiB worst case, allocated once). A compute shader
//! integrates + respawns them; an instanced billboard pass draws them
//! reading the same buffer — zero per-frame CPU allocation, zero
//! per-frame upload except a 96 B uniform. Where compute is
//! unavailable (WebGL2 fallback: limits report 0 compute workgroups)
//! the system is not created and the fragment volumetrics carry the
//! effect alone; `Renderer::particles_supported` reports which path
//! is live so the boundary is never silent.

/// Hard cap, phone budget: 4096 particles x 32 B = 128 KiB GPU buffer,
/// one compute dispatch of 16 workgroups, one instanced draw.
pub const PARTICLE_CAP: usize = 4096;
/// Bytes per particle in the storage buffer (pos+life, vel+seed).
pub const PARTICLE_BYTES: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticleConfig {
    pub count: usize,
    pub origin: [f32; 3],
    pub velocity: [f32; 3],
    /// Lateral spread radius at spawn (world units).
    pub spread: f32,
    /// Seconds before respawn.
    pub life: f32,
    /// Billboard half-size in world units.
    pub size: f32,
    pub color: [f32; 4],
}

impl Default for ParticleConfig {
    /// Turbofan plume grains: exhaust origin, +X flow.
    fn default() -> Self {
        Self {
            count: 1024,
            origin: [1.9, 0.0, 0.0],
            velocity: [2.6, 0.0, 0.0],
            spread: 0.30,
            life: 1.4,
            size: 0.035,
            color: [1.0, 0.55, 0.18, 0.55],
        }
    }
}

impl ParticleConfig {
    pub fn capped_count(&self) -> usize {
        self.count.min(PARTICLE_CAP)
    }
    fn sane(&self) -> Self {
        let f = |v: f32, d: f32| if v.is_finite() { v } else { d };
        Self {
            count: self.capped_count(),
            origin: self.origin.map(|v| f(v, 0.0)),
            velocity: self.velocity.map(|v| f(v, 0.0)),
            spread: f(self.spread, 0.3).clamp(0.0, 4.0),
            life: f(self.life, 1.4).clamp(0.05, 30.0),
            size: f(self.size, 0.035).clamp(0.001, 1.0),
            color: self.color.map(|v| f(v, 1.0).clamp(0.0, 1.0)),
        }
    }
}

const SHADER_HEAD: &str = r#"
struct Particle { pos_life: vec4<f32>, vel_seed: vec4<f32> }
struct Params {
  view_proj: mat4x4<f32>,
  cam_right: vec4<f32>, cam_up: vec4<f32>,
  origin: vec4<f32>, velocity: vec4<f32>,
  color: vec4<f32>,
  // x dt, y time, z count, w life
  misc: vec4<f32>,
  // x spread, y size, z -, w -
  misc2: vec4<f32>,
}
@group(0) @binding(1) var<uniform> p: Params;
"#;
// Compute module: read_write storage. Render module: read storage
// (vertex-stage storage must be read-only in WebGPU/WGSL).
const SHADER_COMPUTE: &str = r#"
@group(0) @binding(0) var<storage, read_write> particles: array<Particle>;

fn hash(n: f32) -> f32 { return fract(sin(n * 127.1) * 43758.5453); }

@compute @workgroup_size(256)
fn cs(@builtin(global_invocation_id) gid: vec3<u32>) {
  let i = gid.x;
  if (i >= u32(p.misc.z)) { return; }
  var pt = particles[i];
  let dt = p.misc.x;
  pt.pos_life.w -= dt;
  if (pt.pos_life.w <= 0.0) {
    // Respawn at origin with seeded lateral offset + velocity jitter.
    let s = pt.vel_seed.w + p.misc.y;
    let a = hash(s) * 6.2831853;
    let r = sqrt(hash(s + 17.0)) * p.misc2.x;
    pt.pos_life = vec4<f32>(
      p.origin.xyz + vec3<f32>(0.0, cos(a) * r, sin(a) * r),
      p.misc.w * (0.55 + 0.45 * hash(s + 31.0)));
    pt.vel_seed = vec4<f32>(
      p.velocity.xyz * (0.75 + 0.5 * hash(s + 47.0))
        + vec3<f32>(0.0, cos(a) * 0.12, sin(a) * 0.12),
      pt.vel_seed.w);
  } else {
    pt.pos_life = vec4<f32>(pt.pos_life.xyz + pt.vel_seed.xyz * dt, pt.pos_life.w);
  }
  particles[i] = pt;
}

"#;
const SHADER_RENDER: &str = r#"
@group(0) @binding(0) var<storage, read> particles: array<Particle>;
struct VsOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) fade: f32,
}
@vertex fn vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
  let pt = particles[ii];
  let corners = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));
  let c = corners[vi];
  let world = pt.pos_life.xyz
    + (p.cam_right.xyz * c.x + p.cam_up.xyz * c.y) * p.misc2.y;
  var o: VsOut;
  o.clip = p.view_proj * vec4<f32>(world, 1.0);
  o.uv = c;
  o.fade = clamp(pt.pos_life.w / max(p.misc.w, 0.001), 0.0, 1.0);
  return o;
}
@fragment fn fs(in: VsOut) -> @location(0) vec4<f32> {
  let d = length(in.uv);
  let a = smoothstep(1.0, 0.15, d) * p.color.a * sin(in.fade * 3.14159265);
  if (a < 0.004) { discard; }
  return vec4<f32>(p.color.rgb, a);
}
"#;

#[repr(C)]
#[derive(Clone, Copy)]
struct ParticleGpu {
    pos_life: [f32; 4],
    vel_seed: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    view_proj: [[f32; 4]; 4],
    cam_right: [f32; 4],
    cam_up: [f32; 4],
    origin: [f32; 4],
    velocity: [f32; 4],
    color: [f32; 4],
    misc: [f32; 4],
    misc2: [f32; 4],
}

/// True when the device limits allow compute + storage buffers.
/// WebGL2 (`downlevel_webgl2_defaults`) reports 0 here; WebGPU and
/// native Vulkan/Metal/D3D12 report real limits.
pub fn compute_supported(device: &wgpu::Device) -> bool {
    let limits = device.limits();
    limits.max_compute_workgroup_size_x > 0
        && limits.max_compute_workgroups_per_dimension > 0
        && limits.max_storage_buffer_binding_size > 0
}

pub(crate) struct ParticleSystem {
    compute: wgpu::ComputePipeline,
    render: wgpu::RenderPipeline,
    // Kept for native readback; on WASM the bind groups own refs.
    #[allow(dead_code)]
    buffer: wgpu::Buffer,
    uniform: wgpu::Buffer,
    compute_bind: wgpu::BindGroup,
    render_bind: wgpu::BindGroup,
    last_time: f32,
}

impl ParticleSystem {
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> Self {
        use wgpu::util::DeviceExt;
        let compute_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viz-particles-compute"),
            source: wgpu::ShaderSource::Wgsl(format!("{SHADER_HEAD}{SHADER_COMPUTE}").into()),
        });
        let render_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viz-particles-render"),
            source: wgpu::ShaderSource::Wgsl(format!("{SHADER_HEAD}{SHADER_RENDER}").into()),
        });
        let make_layout = |read_only: bool, stages: wgpu::ShaderStages| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: None,
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: stages,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE
                            | wgpu::ShaderStages::VERTEX
                            | wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            })
        };
        let compute_layout = make_layout(false, wgpu::ShaderStages::COMPUTE);
        let render_layout = make_layout(true, wgpu::ShaderStages::VERTEX);
        let compute_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(&compute_layout)],
                immediate_size: 0,
            });
        let render_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(&render_layout)],
                immediate_size: 0,
            });
        let compute = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("viz-particles-compute"),
            layout: Some(&compute_pipeline_layout),
            module: &compute_shader,
            entry_point: Some("cs"),
            compilation_options: Default::default(),
            cache: None,
        });
        let render = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("viz-particles-render"),
            layout: Some(&render_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &render_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &render_shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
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
        });
        // Deterministic CPU seed upload, once; compute owns it after.
        let cfg = ParticleConfig::default().sane();
        let mut seed_state: u64 = 0x5EED_4096;
        let mut rand = || {
            seed_state ^= seed_state << 13;
            seed_state ^= seed_state >> 7;
            seed_state ^= seed_state << 17;
            (seed_state >> 40) as f32 / (1u64 << 24) as f32
        };
        let initial: Vec<ParticleGpu> = (0..PARTICLE_CAP)
            .map(|i| {
                let t = rand() * cfg.life;
                ParticleGpu {
                    pos_life: [
                        cfg.origin[0] + cfg.velocity[0] * t,
                        cfg.origin[1] + (rand() - 0.5) * cfg.spread,
                        cfg.origin[2] + (rand() - 0.5) * cfg.spread,
                        cfg.life - t,
                    ],
                    vel_seed: [
                        cfg.velocity[0],
                        cfg.velocity[1],
                        cfg.velocity[2],
                        i as f32 * 0.618_034,
                    ],
                }
            })
            .collect();
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("viz-particles"),
            contents: bytemuck::cast_slice(&initial),
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let make_bind = |layout: &wgpu::BindGroupLayout| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: uniform.as_entire_binding(),
                    },
                ],
            })
        };
        let compute_bind = make_bind(&compute_layout);
        let render_bind = make_bind(&render_layout);
        let _ = queue;
        Self {
            compute,
            render,
            buffer,
            uniform,
            compute_bind,
            render_bind,
            last_time: 0.0,
        }
    }

    #[allow(clippy::too_many_arguments)] // GPU params grouped by caller
    fn write_params(
        &self,
        queue: &wgpu::Queue,
        cfg: &ParticleConfig,
        view_proj: [[f32; 4]; 4],
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        dt: f32,
        time: f32,
    ) {
        let params = Params {
            view_proj,
            cam_right: [cam_right[0], cam_right[1], cam_right[2], 0.0],
            cam_up: [cam_up[0], cam_up[1], cam_up[2], 0.0],
            origin: [cfg.origin[0], cfg.origin[1], cfg.origin[2], 0.0],
            velocity: [cfg.velocity[0], cfg.velocity[1], cfg.velocity[2], 0.0],
            color: cfg.color,
            misc: [dt, time, cfg.capped_count() as f32, cfg.life],
            misc2: [cfg.spread, cfg.size, 0.0, 0.0],
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&params));
    }

    /// Write params once and dispatch compute into `enc`. Must run
    /// before the render pass that draws (wgpu barriers between
    /// passes in one encoder order the storage writes before reads).
    /// A second write_buffer before submit would overwrite dt, so
    /// params are written exactly once per frame here.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare(
        &mut self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        config: &ParticleConfig,
        view_proj: [[f32; 4]; 4],
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        time: f32,
    ) {
        let cfg = config.sane();
        let count = cfg.capped_count();
        if count == 0 {
            return;
        }
        let dt = (time - self.last_time).clamp(0.0, 0.1);
        self.last_time = time;
        self.write_params(queue, &cfg, view_proj, cam_right, cam_up, dt, time);
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("viz-particles"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.compute);
        pass.set_bind_group(0, &self.compute_bind, &[]);
        pass.dispatch_workgroups((count as u32).div_ceil(256), 1, 1);
    }

    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, config: &ParticleConfig) {
        let count = config.capped_count();
        if count == 0 {
            return;
        }
        pass.set_pipeline(&self.render);
        pass.set_bind_group(0, &self.render_bind, &[]);
        pass.draw(0..6, 0..count as u32);
    }

    /// Headless verification readback (native only): step the compute
    /// shader `steps` times and return (pos_life, vel_seed) per
    /// particle for the capped count.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn readback(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        config: &ParticleConfig,
        steps: u32,
        dt: f32,
    ) -> Vec<([f32; 4], [f32; 4])> {
        let cfg = config.sane();
        let count = cfg.capped_count();
        for s in 0..steps.max(1) {
            let time = self.last_time + dt;
            let mut enc = device.create_command_encoder(&Default::default());
            // Force the requested dt regardless of wall clock.
            self.last_time = time - dt;
            self.prepare(
                queue,
                &mut enc,
                &cfg,
                [[0.0; 4]; 4],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                time,
            );
            let _ = s;
            queue.submit([enc.finish()]);
        }
        let bytes = (count * PARTICLE_BYTES) as u64;
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: bytes.max(32),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(&self.buffer, 0, &staging, 0, bytes);
        queue.submit([enc.finish()]);
        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().expect("map callback").expect("map readback");
        let data = slice.get_mapped_range().expect("mapped range");
        let particles: &[ParticleGpu] = bytemuck::cast_slice(&data);
        let out = particles
            .iter()
            .take(count)
            .map(|p| (p.pos_life, p.vel_seed))
            .collect();
        drop(data);
        staging.unmap();
        out
    }
}

// Manual Pod/Zeroable (round 12: drops bytemuck_derive proc-macro;
// all fields are plain numeric arrays, repr(C), no padding).
unsafe impl bytemuck::Zeroable for ParticleGpu {}
unsafe impl bytemuck::Pod for ParticleGpu {}
unsafe impl bytemuck::Zeroable for Params {}
unsafe impl bytemuck::Pod for Params {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particle_cap_and_sane_config() {
        assert_eq!(PARTICLE_CAP, 4096);
        assert_eq!(PARTICLE_CAP * PARTICLE_BYTES, 128 * 1024);
        let cfg = ParticleConfig {
            count: 1_000_000,
            ..Default::default()
        };
        assert_eq!(cfg.capped_count(), 4096);
        let hostile = ParticleConfig {
            count: 10,
            origin: [f32::NAN, f32::INFINITY, 0.0],
            velocity: [f32::NAN; 3],
            spread: f32::NAN,
            life: -5.0,
            size: 1e9,
            color: [2.0, -1.0, f32::NAN, 1.0],
        }
        .sane();
        assert!(hostile.origin.iter().all(|v| v.is_finite()));
        assert!(hostile.life >= 0.05 && hostile.size <= 1.0);
    }
}
