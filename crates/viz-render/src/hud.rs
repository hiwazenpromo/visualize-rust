//! Lightweight HUD renderer for the phone file: rects + text from a
//! fontdue-rasterized glyph atlas over per-script subset fonts.
//! Latin is embedded in the player; Arabic/Cyrillic/Greek/Hebrew and
//! the other 14 glyf scripts ship as per-lesson font payloads selected at
//! build time (`script_font_pack`, native-only table so the WASM stays
//! small) and are rasterized into the atlas at startup via `add_font`.
//! Han/kana/Hangul ship exact-charset CFF packs (round 91: UI strings
//! and CJK punctuation, kana block for Japanese, jamo for Korean;
//! fontdue rasterizes CFF, measured 19 to 45 KB per pack). Lesson-content
//! glyphs beyond a pack still fall back to the browser's device font
//! through Canvas2D in viz-web. Exists because
//! egui 0.38's text stack (epaint/harfrust/kurbo/peniko) added ~2.4 MB
//! to the WASM and broke the ~1.5 MB single-file phone budget; the egui
//! player remains for native/headless. Same grow-only buffer discipline
//! as FrameCache: no per-frame GPU allocation churn.
//!
//! Arabic-script text (fa-IR/ar/ur/ps) is shaped here: joining forms
//! (initial/medial/final/isolated presentation forms), lam-alef
//! ligatures, ZWNJ/ZWJ handling and RTL visual ordering — fontdue does
//! none of that, and glyphon/cosmic-text would break the size budget
//! (see PORTING-LEDGER.md).

use std::collections::HashMap;

const ATLAS_PX: f32 = 34.0;
const ATLAS_W: u32 = 2048;
const ATLAS_H: u32 = 2048;

/// Embedded per-script subsets (Noto, OFL — see assets/FONTS.md).
#[allow(clippy::type_complexity)]
#[cfg(target_arch = "wasm32")]
#[allow(clippy::type_complexity)]
const FONTS: &[(&[u8], &[(u32, u32)])] = &[(
    include_bytes!("../assets/font-latin.ttf"),
    &[
        (0x20, 0x24F),
        (0x300, 0x36F),
        (0x1E00, 0x1EFF),
        (0x2000, 0x206F),
        (0x2190, 0x21FF),
        (0x2200, 0x22FF),
    ],
)];

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::type_complexity)]
const FONTS: &[(&[u8], &[(u32, u32)])] = &[
    (
        include_bytes!("../assets/font-latin.ttf"),
        &[
            (0x20, 0x24F),
            (0x300, 0x36F),
            (0x1E00, 0x1EFF),
            (0x2000, 0x206F),
            (0x2190, 0x21FF),
            (0x2200, 0x22FF),
        ],
    ),
    (
        include_bytes!("../assets/font-arabic.ttf"),
        &[(0x600, 0x6FF), (0xFB50, 0xFDFF), (0xFE70, 0xFEFF)],
    ),
    (
        include_bytes!("../assets/font-cyrillic-greek.ttf"),
        &[(0x370, 0x3FF), (0x400, 0x52F)],
    ),
    (
        include_bytes!("../assets/font-hebrew.ttf"),
        &[(0x590, 0x5FF)],
    ),
];

/// Codepoint ranges rasterized for a script font pack (also used by the
/// WASM player to load the embedded payload; bytes stay native-only).
pub fn script_ranges(script: &str) -> Option<&'static [(u32, u32)]> {
    Some(match script {
        "Arabic" => &[(0x600, 0x6FF), (0xFB50, 0xFDFF), (0xFE70, 0xFEFF)],
        "Cyrillic" => &[(0x400, 0x52F)],
        "Greek" => &[(0x370, 0x3FF)],
        "Hebrew" => &[(0x590, 0x5FF)],
        "Devanagari" => &[(0x900, 0x97F), (0xA8E0, 0xA8FF)],
        "Bengali" => &[(0x980, 0x9FF), (0x964, 0x965)],
        "Telugu" => &[(0xC00, 0xC7F), (0x964, 0x965)],
        "Tamil" => &[(0xB80, 0xBFF), (0x964, 0x965)],
        "Gujarati" => &[(0xA80, 0xAFF), (0x964, 0x965)],
        "Kannada" => &[(0xC80, 0xCFF), (0x964, 0x965)],
        "Malayalam" => &[(0xD00, 0xD7F), (0x964, 0x965)],
        "Odia" => &[(0xB00, 0xB7F), (0x964, 0x965)],
        "Gurmukhi" => &[(0xA00, 0xA7F), (0x964, 0x965)],
        "Thai" => &[(0xE00, 0xE7F)],
        "Ethiopic" => &[(0x1200, 0x139F), (0x2D80, 0x2DDF)],
        "Myanmar" => &[(0x1000, 0x109F), (0xA9E0, 0xA9FF), (0xAA60, 0xAA7F)],
        "Khmer" => &[(0x1780, 0x17FF), (0x19E0, 0x19FF)],
        "Sinhala" => &[(0xD80, 0xDFF), (0x964, 0x965)],
        // CJK exact-charset packs (round 91): ranges are wide but
        // add_font skips glyph-index-0 codepoints, so only the subset
        // glyphs rasterize into the atlas.
        "Han" => &[
            (0x3000, 0x303F),
            (0x4E00, 0x9FFF),
            (0xFF01, 0xFF60),
            (0xFFE0, 0xFFE6),
        ],
        "Japanese" => &[
            (0x3000, 0x303F),
            (0x3040, 0x30FF),
            (0x31F0, 0x31FF),
            (0x4E00, 0x9FFF),
            (0xFF66, 0xFF9F),
        ],
        "Hangul" => &[
            (0x1100, 0x11FF),
            (0x3000, 0x303F),
            (0x3130, 0x318F),
            (0xAC00, 0xD7AF),
            (0xFF01, 0xFF60),
        ],
        _ => return None,
    })
}

/// Per-lesson script font packs (full script block subsets, Noto OFL).
/// Native-only: the CLI embeds the one pack a lesson needs into its
/// HTML as a font payload; the WASM player never carries all of them.
/// Returns (ttf bytes, codepoint ranges to rasterize).
#[cfg(not(target_arch = "wasm32"))]
type FontPack = (&'static [u8], &'static [(u32, u32)]);

#[cfg(not(target_arch = "wasm32"))]
pub fn script_font_pack(script: &str) -> Option<FontPack> {
    Some(match script {
        "Arabic" => (
            include_bytes!("../assets/font-arabic.ttf"),
            &[(0x600, 0x6FF), (0xFB50, 0xFDFF), (0xFE70, 0xFEFF)],
        ),
        "Cyrillic" => (
            include_bytes!("../assets/font-cyrillic-greek.ttf"),
            &[(0x400, 0x52F)],
        ),
        "Greek" => (
            include_bytes!("../assets/font-cyrillic-greek.ttf"),
            &[(0x370, 0x3FF)],
        ),
        "Hebrew" => (
            include_bytes!("../assets/font-hebrew.ttf"),
            &[(0x590, 0x5FF)],
        ),
        "Devanagari" => (
            include_bytes!("../assets/font-devanagari.ttf"),
            &[(0x900, 0x97F), (0xA8E0, 0xA8FF)],
        ),
        "Bengali" => (
            include_bytes!("../assets/font-bengali.ttf"),
            &[(0x980, 0x9FF), (0x964, 0x965)],
        ),
        "Telugu" => (
            include_bytes!("../assets/font-telugu.ttf"),
            &[(0xC00, 0xC7F), (0x964, 0x965)],
        ),
        "Tamil" => (
            include_bytes!("../assets/font-tamil.ttf"),
            &[(0xB80, 0xBFF), (0x964, 0x965)],
        ),
        "Gujarati" => (
            include_bytes!("../assets/font-gujarati.ttf"),
            &[(0xA80, 0xAFF), (0x964, 0x965)],
        ),
        "Kannada" => (
            include_bytes!("../assets/font-kannada.ttf"),
            &[(0xC80, 0xCFF), (0x964, 0x965)],
        ),
        "Malayalam" => (
            include_bytes!("../assets/font-malayalam.ttf"),
            &[(0xD00, 0xD7F), (0x964, 0x965)],
        ),
        "Odia" => (
            include_bytes!("../assets/font-odia.ttf"),
            &[(0xB00, 0xB7F), (0x964, 0x965)],
        ),
        "Gurmukhi" => (
            include_bytes!("../assets/font-gurmukhi.ttf"),
            &[(0xA00, 0xA7F), (0x964, 0x965)],
        ),
        "Thai" => (include_bytes!("../assets/font-thai.ttf"), &[(0xE00, 0xE7F)]),
        "Ethiopic" => (
            include_bytes!("../assets/font-ethiopic.ttf"),
            &[(0x1200, 0x139F), (0x2D80, 0x2DDF)],
        ),
        "Myanmar" => (
            include_bytes!("../assets/font-myanmar.ttf"),
            &[(0x1000, 0x109F), (0xA9E0, 0xA9FF), (0xAA60, 0xAA7F)],
        ),
        "Khmer" => (
            include_bytes!("../assets/font-khmer.ttf"),
            &[(0x1780, 0x17FF), (0x19E0, 0x19FF)],
        ),
        "Sinhala" => (
            include_bytes!("../assets/font-sinhala.ttf"),
            &[(0xD80, 0xDFF), (0x964, 0x965)],
        ),
        "Han" => (
            include_bytes!("../assets/font-han.otf"),
            &[
                (0x3000, 0x303F),
                (0x4E00, 0x9FFF),
                (0xFF01, 0xFF60),
                (0xFFE0, 0xFFE6),
            ],
        ),
        "Japanese" => (
            include_bytes!("../assets/font-japanese.otf"),
            &[
                (0x3000, 0x303F),
                (0x3040, 0x30FF),
                (0x31F0, 0x31FF),
                (0x4E00, 0x9FFF),
                (0xFF66, 0xFF9F),
            ],
        ),
        "Hangul" => (
            include_bytes!("../assets/font-hangul.otf"),
            &[
                (0x1100, 0x11FF),
                (0x3000, 0x303F),
                (0x3130, 0x318F),
                (0xAC00, 0xD7AF),
                (0xFF01, 0xFF60),
            ],
        ),
        _ => return None,
    })
}

/// Scripts whose glyphs come only from the device font via Canvas2D
/// fallback at runtime. None since round 91: Han/Japanese/Hangul ship
/// exact-charset CFF packs like every other non-Latin script (glyphs
/// beyond a pack still use the generic device-font fallback).
pub fn script_uses_device_font(_script: &str) -> bool {
    false
}

/// Conservative atlas-area estimate for `distinct` extra glyphs at
/// ATLAS_PX: (needed_px, capacity_px). The check gate fails a lesson
/// whose charset cannot fit, instead of overflowing silently at runtime.
pub fn atlas_estimate(distinct_glyphs: usize) -> (u64, u64) {
    let cell = 40u64 * 40; // glyph + padding at 34px raster, generous
    (
        distinct_glyphs as u64 * cell,
        (ATLAS_W as u64) * (ATLAS_H as u64),
    )
}

const SHADER: &str = r#"
struct Uniforms { screen: vec2<f32>, _pad: vec2<f32> }
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;
struct VsIn { @location(0) pos: vec2<f32>, @location(1) uv: vec2<f32>, @location(2) color: vec4<f32> }
struct VsOut { @builtin(position) clip: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) color: vec4<f32> }
fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3<f32>(2.4)), step(vec3<f32>(0.04045), c));
}
@vertex fn vs(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip = vec4<f32>(in.pos.x / u.screen.x * 2.0 - 1.0, 1.0 - in.pos.y / u.screen.y * 2.0, 0.0, 1.0);
    out.uv = in.uv;
    out.color = vec4<f32>(srgb_to_linear(in.color.rgb), in.color.a);
    return out;
}
@fragment fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let a = textureSample(tex, samp, in.uv).a;
    return vec4<f32>(in.color.rgb, in.color.a * a);
}
"#;

#[derive(Clone)]
pub enum HudItem {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: [f32; 4],
    },
    /// y is the top of the line box; size in points.
    Text {
        x: f32,
        y: f32,
        size: f32,
        color: [f32; 4],
        text: String,
    },
    /// Convex polygon (fan-triangulated): callout leaders, arc links.
    Polygon {
        points: Vec<[f32; 2]>,
        color: [f32; 4],
    },
}

#[derive(Clone, Copy)]
struct Glyph {
    uv: [f32; 4], // u0 v0 u1 v1
    w: f32,
    h: f32,
    xmin: f32,
    ymin: f32,
    advance: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct HudVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

pub struct HudRenderer {
    pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    uniform_bind: wgpu::BindGroup,
    atlas_bind: wgpu::BindGroup,
    atlas_texture: wgpu::Texture,
    atlas_cpu: Vec<u8>,
    atlas_cursor: (u32, u32, u32), // x, y, row height
    glyphs: HashMap<char, Glyph>,
    /// GSUB ligature sequences (Indic conjuncts) -> PUA sentinel char
    /// whose glyph was rasterized by glyph index in add_font.
    ligatures: Vec<(Vec<char>, char)>,
    /// GPOS positioning (round 88): pair kern advance adjustments,
    /// single adjustments (x-place, y-place, x-advance) and mark
    /// attachment anchor deltas, all in atlas px, keyed by char.
    kern: HashMap<(char, char), f32>,
    single: HashMap<char, (f32, f32, f32)>,
    mark_attach: HashMap<(char, char), (f32, f32)>,
    /// GPOS type 3 cursive anchors (round 90): char (or ligature /
    /// substitute sentinel) -> (entry, exit) anchor in atlas px.
    cursive: Vec<(char, CursiveAnchors)>,
    /// Contextual GSUB/GPOS rules (round 89): GSUB 5/6/8 + direct
    /// 1/2, GPOS 7/8 with nested single/pair/mark actions.
    contextual: Vec<ContextRule>,
    /// Substitute glyph id -> PUA sentinel char rasterized by index.
    subst_sentinels: HashMap<u16, char>,
    next_sentinel: u32,
    vbuf: Option<(wgpu::Buffer, u64)>,
    ibuf: Option<(wgpu::Buffer, u64)>,
    staging_v: Vec<HudVertex>,
    staging_i: Vec<u32>,
}

impl HudRenderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        // Rasterize atlas once, from per-script subset fonts.
        let mut atlas = vec![0u8; (ATLAS_W * ATLAS_H * 4) as usize];
        // Solid white block at origin for rect fills.
        for y in 0..4 {
            for x in 0..4 {
                let i = ((y * ATLAS_W + x) * 4) as usize;
                atlas[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let mut glyphs = HashMap::new();
        let mut kern = HashMap::new();
        let mut single = HashMap::new();
        let mut mark_attach = HashMap::new();
        let mut cursive = Vec::new();
        let mut contextual = Vec::new();
        let mut subst_sentinels: HashMap<u16, char> = HashMap::new();
        let mut next_sentinel = 0xE000u32;
        let (mut cx, mut cy, mut row_h) = (8u32, 8u32, 0u32);
        for (bytes, ranges) in FONTS {
            let font = fontdue::Font::from_bytes(
                *bytes,
                fontdue::FontSettings {
                    scale: ATLAS_PX,
                    ..Default::default()
                },
            )
            .expect("subset font parses");
            for &(lo, hi) in *ranges {
                for cp in lo..=hi {
                    let Some(ch) = char::from_u32(cp) else {
                        continue;
                    };
                    if glyphs.contains_key(&ch) || font.lookup_glyph_index(ch) == 0 {
                        continue;
                    }
                    let (m, bitmap) = font.rasterize(ch, ATLAS_PX);
                    let (gw, gh) = (m.width as u32, m.height as u32);
                    if cx + gw + 2 > ATLAS_W {
                        cx = 8;
                        cy += row_h + 2;
                        row_h = 0;
                    }
                    if cy + gh > ATLAS_H {
                        continue; // atlas full: covers() gate reports it
                    }
                    row_h = row_h.max(gh);
                    for row in 0..gh {
                        for col in 0..gw {
                            let a = bitmap[(row * gw + col) as usize];
                            let i = (((cy + row) * ATLAS_W + cx + col) * 4) as usize;
                            atlas[i..i + 4].copy_from_slice(&[255, 255, 255, a]);
                        }
                    }
                    glyphs.insert(
                        ch,
                        Glyph {
                            uv: [
                                cx as f32 / ATLAS_W as f32,
                                cy as f32 / ATLAS_H as f32,
                                (cx + gw) as f32 / ATLAS_W as f32,
                                (cy + gh) as f32 / ATLAS_H as f32,
                            ],
                            w: gw as f32,
                            h: gh as f32,
                            xmin: m.xmin as f32,
                            ymin: m.ymin as f32,
                            advance: m.advance_width,
                        },
                    );
                    cx += gw + 2;
                }
            }
            let gid_char: HashMap<u16, char> = ranges
                .iter()
                .flat_map(|&(lo, hi)| lo..=hi)
                .filter_map(char::from_u32)
                .filter_map(|ch| {
                    let gid = font.lookup_glyph_index(ch);
                    (gid != 0).then_some((gid, ch))
                })
                .collect();
            let (k, si, ma, cu) = gpos_positioning(bytes, &gid_char);
            kern.extend(k);
            single.extend(si);
            mark_attach.extend(ma.clone());
            let (rules, outputs) = contextual_rules(bytes, &gid_char, &ma);
            contextual.extend(rules);
            for gid in outputs {
                if subst_sentinels.contains_key(&gid) {
                    continue;
                }
                let Some(sentinel) = char::from_u32(next_sentinel) else {
                    break;
                };
                next_sentinel += 1;
                let (m, bitmap) = font.rasterize_indexed(gid, ATLAS_PX);
                let (gw, gh) = (m.width as u32, m.height as u32);
                if cx + gw + 2 > ATLAS_W {
                    cx = 8;
                    cy += row_h + 2;
                    row_h = 0;
                }
                if cy + gh > ATLAS_H {
                    continue;
                }
                row_h = row_h.max(gh);
                for row in 0..gh {
                    for col in 0..gw {
                        let a = bitmap[(row * gw + col) as usize];
                        let i = (((cy + row) * ATLAS_W + cx + col) * 4) as usize;
                        atlas[i..i + 4].copy_from_slice(&[255, 255, 255, a]);
                    }
                }
                glyphs.insert(
                    sentinel,
                    Glyph {
                        uv: [
                            cx as f32 / ATLAS_W as f32,
                            cy as f32 / ATLAS_H as f32,
                            (cx + gw) as f32 / ATLAS_W as f32,
                            (cy + gh) as f32 / ATLAS_H as f32,
                        ],
                        w: gw as f32,
                        h: gh as f32,
                        xmin: m.xmin as f32,
                        ymin: m.ymin as f32,
                        advance: m.advance_width,
                    },
                );
                cx += gw + 2;
                subst_sentinels.insert(gid, sentinel);
            }
            resolve_cursive(&mut cursive, &gid_char, &subst_sentinels, cu);
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hud-atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_W,
                height: ATLAS_H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &atlas,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(ATLAS_W * 4),
                rows_per_image: Some(ATLAS_H),
            },
            wgpu::Extent3d {
                width: ATLAS_W,
                height: ATLAS_H,
                depth_or_array_layers: 1,
            },
        );

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viz-hud"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&uniform_layout), Some(&tex_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("viz-hud"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<HudVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x2, 1 => Float32x2, 2 => Float32x4
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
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
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &uniform_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: None,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let view = texture.create_view(&Default::default());
        let atlas_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &tex_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Self {
            pipeline,
            uniform_buf,
            uniform_bind,
            atlas_bind,
            atlas_texture: texture,
            atlas_cpu: atlas,
            atlas_cursor: (cx, cy, row_h),
            glyphs,
            ligatures: Vec::new(),
            kern,
            single,
            mark_attach,
            cursive,
            contextual,
            subst_sentinels,
            next_sentinel,
            vbuf: None,
            ibuf: None,
            staging_v: Vec::new(),
            staging_i: Vec::new(),
        }
    }

    /// shape_text + contextual GSUB + ligature substitution.
    fn shape(&self, text: &str) -> String {
        let shaped = shape_text(text);
        let shaped = apply_contextual_subs(&shaped, &self.contextual, &self.subst_sentinels);
        if self.ligatures.is_empty() {
            return shaped;
        }
        let chars: Vec<char> = shaped.chars().collect();
        let mut out = String::with_capacity(shaped.len());
        let mut i = 0;
        while i < chars.len() {
            let mut matched = false;
            for (seq, sentinel) in &self.ligatures {
                if chars.len() - i >= seq.len() && &chars[i..i + seq.len()] == seq.as_slice() {
                    out.push(*sentinel);
                    i += seq.len();
                    matched = true;
                    break;
                }
            }
            if !matched {
                out.push(chars[i]);
                i += 1;
            }
        }
        out
    }

    pub fn measure(&self, text: &str, size: f32) -> f32 {
        let scale = size / ATLAS_PX;
        let chars: Vec<char> = self.shape(text).chars().collect();
        let (adj, pair, _) = contextual_adjustments(&chars, &self.contextual);
        let cursive = cursive_layout(&chars, &self.cursive);
        let mut total = 0.0f32;
        for (i, &c) in chars.iter().enumerate() {
            let (entry_x, exit_x, _) = cursive.get(i).copied().unwrap_or((0.0, None, 0.0));
            let (xp, _, xa) = self.single.get(&c).copied().unwrap_or((0.0, 0.0, 0.0));
            if let Some(ex) = exit_x
                && self.glyphs.contains_key(&c)
            {
                // Cursive connection: advance is the exit anchor x
                // (HarfBuzz LTR), mirroring render().
                total += ex + xp + adj[i].0 - entry_x;
                continue;
            }
            total += self
                .glyphs
                .get(&c)
                .map(|g| g.advance)
                .unwrap_or(ATLAS_PX * 0.5);
            total += xa + adj[i].2 + pair[i] - entry_x;
            if let Some(&next) = chars.get(i + 1)
                && let Some(&k) = self.kern.get(&(c, next))
            {
                total += k;
            }
        }
        total * scale
    }

    /// Contextual rule count — audit/test visibility.
    pub fn contextual_count(&self) -> usize {
        self.contextual.len()
    }

    /// GPOS entry counts (kern pairs, single, mark attachments,
    /// cursive anchors) — audit/test visibility into the engine.
    pub fn gpos_counts(&self) -> (usize, usize, usize, usize) {
        (
            self.kern.len(),
            self.single.len(),
            self.mark_attach.len(),
            self.cursive.len(),
        )
    }

    /// True if every non-space char of `text` (after shaping) has a real
    /// glyph in the atlas — the no-tofu gate for embedded scripts.
    pub fn covers(&self, text: &str) -> bool {
        self.shape(text)
            .chars()
            .all(|c| c == ' ' || self.glyphs.contains_key(&c))
    }

    pub fn glyph_count(&self) -> usize {
        self.glyphs.len()
    }

    pub fn has_glyph(&self, c: char) -> bool {
        c == ' ' || self.glyphs.contains_key(&c)
    }

    /// Rasterize a per-lesson script font payload into the atlas.
    /// Hard error on atlas overflow (never silent tofu): the caller
    /// surfaces it in #viz-status and the check gate pre-flights it.
    pub fn add_font(
        &mut self,
        queue: &wgpu::Queue,
        bytes: &[u8],
        ranges: &[(u32, u32)],
    ) -> Result<usize, String> {
        let font = fontdue::Font::from_bytes(
            bytes,
            fontdue::FontSettings {
                scale: ATLAS_PX,
                ..Default::default()
            },
        )
        .map_err(|e| format!("font payload does not parse: {e}"))?;
        let mut added = 0usize;
        for &(lo, hi) in ranges {
            for cp in lo..=hi {
                let Some(ch) = char::from_u32(cp) else {
                    continue;
                };
                if self.glyphs.contains_key(&ch) || font.lookup_glyph_index(ch) == 0 {
                    continue;
                }
                let (m, bitmap) = font.rasterize(ch, ATLAS_PX);
                self.insert_glyph(
                    ch,
                    m.width as u32,
                    m.height as u32,
                    &bitmap,
                    m.xmin as f32,
                    m.ymin as f32,
                    m.advance_width,
                )?;
                added += 1;
            }
        }
        // GSUB ligatures (Indic conjuncts, akhn/half features retained
        // in the packs): rasterize each ligature glyph by index under a
        // PUA sentinel; shape() substitutes the sequence. Fail-closed:
        // unparseable GSUB simply yields no ligatures (visible virama).
        let mut gid_char: HashMap<u16, char> = HashMap::new();
        for &(lo, hi) in ranges {
            for cp in lo..=hi {
                if let Some(ch) = char::from_u32(cp) {
                    let gid = font.lookup_glyph_index(ch);
                    if gid != 0 {
                        gid_char.entry(gid).or_insert(ch);
                    }
                }
            }
        }
        for (seq_gids, lig_gid) in gsub_ligatures(bytes) {
            let Some(seq) = seq_gids
                .iter()
                .map(|g| gid_char.get(g).copied())
                .collect::<Option<Vec<char>>>()
            else {
                continue;
            };
            if seq.len() < 2 || self.ligatures.iter().any(|(s, _)| *s == seq) {
                continue;
            }
            let Some(sentinel) = char::from_u32(self.next_sentinel) else {
                break;
            };
            self.next_sentinel += 1;
            let (m, bitmap) = font.rasterize_indexed(lig_gid, ATLAS_PX);
            self.insert_glyph(
                sentinel,
                m.width as u32,
                m.height as u32,
                &bitmap,
                m.xmin as f32,
                m.ymin as f32,
                m.advance_width,
            )?;
            self.ligatures.push((seq, sentinel));
            // Cursive exit anchors live on ligature glyphs (Sinhala:
            // all 41); keep the gid -> sentinel link for resolution.
            self.subst_sentinels.entry(lig_gid).or_insert(sentinel);
            added += 1;
        }
        self.ligatures
            .sort_by_key(|(seq, _)| std::cmp::Reverse(seq.len()));
        let (k, si, ma, cu) = gpos_positioning(bytes, &gid_char);
        self.kern.extend(k);
        self.single.extend(si);
        self.mark_attach.extend(ma.clone());
        // Contextual GSUB/GPOS (round 89): rasterize substitute
        // glyphs by index under PUA sentinels, like ligatures.
        let (rules, outputs) = contextual_rules(bytes, &gid_char, &ma);
        self.contextual.extend(rules);
        for gid in outputs {
            if self.subst_sentinels.contains_key(&gid) {
                continue;
            }
            let Some(sentinel) = char::from_u32(self.next_sentinel) else {
                break;
            };
            self.next_sentinel += 1;
            let (m, bitmap) = font.rasterize_indexed(gid, ATLAS_PX);
            self.insert_glyph(
                sentinel,
                m.width as u32,
                m.height as u32,
                &bitmap,
                m.xmin as f32,
                m.ymin as f32,
                m.advance_width,
            )?;
            self.subst_sentinels.insert(gid, sentinel);
            added += 1;
        }
        resolve_cursive(&mut self.cursive, &gid_char, &self.subst_sentinels, cu);
        self.upload_atlas(queue);
        Ok(added)
    }

    /// Insert one externally rasterized glyph (Canvas2D device-font
    /// fallback for Han/kana/Hangul). Bitmap is 8-bit alpha, row-major.
    #[allow(clippy::too_many_arguments)]
    pub fn add_glyph_bitmap(
        &mut self,
        queue: &wgpu::Queue,
        ch: char,
        w: u32,
        h: u32,
        bitmap: &[u8],
        xmin: f32,
        ymin: f32,
        advance: f32,
    ) -> Result<(), String> {
        if self.glyphs.contains_key(&ch) {
            return Ok(());
        }
        self.insert_glyph(ch, w, h, bitmap, xmin, ymin, advance)?;
        self.upload_atlas(queue);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_glyph(
        &mut self,
        ch: char,
        gw: u32,
        gh: u32,
        bitmap: &[u8],
        xmin: f32,
        ymin: f32,
        advance: f32,
    ) -> Result<(), String> {
        let (mut cx, mut cy, mut row_h) = self.atlas_cursor;
        if cx + gw + 2 > ATLAS_W {
            cx = 8;
            cy += row_h + 2;
            row_h = 0;
        }
        if cy + gh > ATLAS_H || gw > ATLAS_W - 16 {
            return Err(format!(
                "glyph atlas overflow at U+{:04X} ({gw}x{gh})",
                ch as u32
            ));
        }
        row_h = row_h.max(gh);
        for row in 0..gh {
            for col in 0..gw {
                let a = bitmap.get((row * gw + col) as usize).copied().unwrap_or(0);
                let i = (((cy + row) * ATLAS_W + cx + col) * 4) as usize;
                self.atlas_cpu[i..i + 4].copy_from_slice(&[255, 255, 255, a]);
            }
        }
        self.glyphs.insert(
            ch,
            Glyph {
                uv: [
                    cx as f32 / ATLAS_W as f32,
                    cy as f32 / ATLAS_H as f32,
                    (cx + gw) as f32 / ATLAS_W as f32,
                    (cy + gh) as f32 / ATLAS_H as f32,
                ],
                w: gw as f32,
                h: gh as f32,
                xmin,
                ymin,
                advance,
            },
        );
        self.atlas_cursor = (cx + gw + 2, cy, row_h);
        Ok(())
    }

    fn upload_atlas(&self, queue: &wgpu::Queue) {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.atlas_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &self.atlas_cpu,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(ATLAS_W * 4),
                rows_per_image: Some(ATLAS_H),
            },
            wgpu::Extent3d {
                width: ATLAS_W,
                height: ATLAS_H,
                depth_or_array_layers: 1,
            },
        );
    }

    pub fn wrap(&self, text: &str, size: f32, max_w: f32) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = String::new();
        for word in text.split_whitespace() {
            let trial = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if self.measure(&trial, size) > max_w && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                line = word.to_string();
            } else {
                line = trial;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
    }

    fn quad(&mut self, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], color: [f32; 4]) {
        let base = self.staging_v.len() as u32;
        let corners = [
            ([x, y], [uv[0], uv[1]]),
            ([x + w, y], [uv[2], uv[1]]),
            ([x + w, y + h], [uv[2], uv[3]]),
            ([x, y + h], [uv[0], uv[3]]),
        ];
        for (pos, uv) in corners {
            self.staging_v.push(HudVertex { pos, uv, color });
        }
        self.staging_i
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    #[allow(clippy::too_many_arguments)] // render API: device/queue/targets grouped by caller
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view: &wgpu::TextureView,
        items: &[HudItem],
        width_px: u32,
        height_px: u32,
        pixels_per_point: f32,
    ) {
        let screen = [
            width_px as f32 / pixels_per_point,
            height_px as f32 / pixels_per_point,
            0.0,
            0.0,
        ];
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::cast_slice(&screen));
        self.staging_v.clear();
        self.staging_i.clear();
        let white_uv = [
            2.0 / ATLAS_W as f32,
            2.0 / ATLAS_H as f32,
            2.0 / ATLAS_W as f32,
            2.0 / ATLAS_H as f32,
        ];
        for item in items {
            match item {
                HudItem::Rect { x, y, w, h, color } => {
                    self.quad(*x, *y, *w, *h, white_uv, *color);
                }
                HudItem::Polygon { points, color } => {
                    if points.len() >= 3 {
                        let base = self.staging_v.len() as u32;
                        for pt in points {
                            self.staging_v.push(HudVertex {
                                pos: *pt,
                                uv: white_uv[..2].try_into().unwrap(),
                                color: *color,
                            });
                        }
                        for i in 1..points.len() as u32 - 1 {
                            self.staging_i
                                .extend_from_slice(&[base, base + i, base + i + 1]);
                        }
                    }
                }
                HudItem::Text {
                    x,
                    y,
                    size,
                    color,
                    text,
                } => {
                    let scale = size / ATLAS_PX;
                    let baseline = y + size * 0.82;
                    let mut pen = *x;
                    let chars: Vec<char> = self.shape(text).chars().collect();
                    let (adj, pair, mark_delta) = contextual_adjustments(&chars, &self.contextual);
                    let cursive = cursive_layout(&chars, &self.cursive);
                    let mut prev: Option<(char, f32)> = None; // char, origin x
                    for (i, &c) in chars.iter().enumerate() {
                        if let Some(g) = self.glyphs.get(&c).copied() {
                            let (xp, yp, xa) =
                                self.single.get(&c).copied().unwrap_or((0.0, 0.0, 0.0));
                            let (entry_x, exit_x, cy) =
                                cursive.get(i).copied().unwrap_or((0.0, None, 0.0));
                            let mut origin = pen + (xp + adj[i].0 - entry_x) * scale;
                            let mut yshift = (yp + adj[i].1 + cy) * scale;
                            if let Some((pc, porigin)) = prev
                                && let Some(&(dx, dy)) = mark_delta[i]
                                    .as_ref()
                                    .or_else(|| self.mark_attach.get(&(c, pc)))
                            {
                                origin = porigin + dx * scale;
                                yshift = dy * scale;
                            }
                            if g.w > 0.0 && g.h > 0.0 {
                                self.quad(
                                    origin + g.xmin * scale,
                                    baseline - (g.ymin + g.h) * scale - yshift,
                                    g.w * scale,
                                    g.h * scale,
                                    g.uv,
                                    *color,
                                );
                            }
                            prev = Some((c, origin));
                            if let Some(ex) = exit_x {
                                // Cursive: advance = exit anchor x +
                                // x-offset (HarfBuzz LTR); kern skipped
                                // on a connected pair.
                                pen += (ex + xp + adj[i].0 - entry_x) * scale;
                            } else {
                                pen += (g.advance + xa + adj[i].2 + pair[i] - entry_x) * scale;
                                if let Some(&next) = chars.get(i + 1)
                                    && let Some(&k) = self.kern.get(&(c, next))
                                {
                                    pen += k * scale;
                                }
                            }
                        } else {
                            prev = None;
                            pen += size * 0.5;
                        }
                    }
                }
            }
        }
        if self.staging_i.is_empty() {
            return;
        }
        for (slot, bytes, usage) in [
            (
                &mut self.vbuf,
                self.staging_v.len() * 32,
                wgpu::BufferUsages::VERTEX,
            ),
            (
                &mut self.ibuf,
                self.staging_i.len() * 4,
                wgpu::BufferUsages::INDEX,
            ),
        ] {
            let cap = slot.as_ref().map(|(_, c)| *c).unwrap_or(0);
            if cap < bytes as u64 {
                let size = (bytes as u64).next_power_of_two().max(4096);
                *slot = Some((
                    device.create_buffer(&wgpu::BufferDescriptor {
                        label: None,
                        size,
                        usage: usage | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }),
                    size,
                ));
            }
        }
        queue.write_buffer(
            &self.vbuf.as_ref().unwrap().0,
            0,
            bytemuck::cast_slice(&self.staging_v),
        );
        queue.write_buffer(
            &self.ibuf.as_ref().unwrap().0,
            0,
            bytemuck::cast_slice(&self.staging_i),
        );
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viz-hud"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.uniform_bind, &[]);
            pass.set_bind_group(1, &self.atlas_bind, &[]);
            pass.set_vertex_buffer(0, self.vbuf.as_ref().unwrap().0.slice(..));
            pass.set_index_buffer(
                self.ibuf.as_ref().unwrap().0.slice(..),
                wgpu::IndexFormat::Uint32,
            );
            pass.draw_indexed(0..self.staging_i.len() as u32, 0, 0..1);
        }
        queue.submit([enc.finish()]);
    }
}

/// Parse GSUB ligature substitutions (lookup type 4) from a TTF:
/// (component glyph ids, ligature glyph id). Bounds-checked; malformed
/// tables yield what parsed so far (fail-closed, visible virama).
pub fn gsub_ligatures(b: &[u8]) -> Vec<(Vec<u16>, u16)> {
    fn u(b: &[u8], o: usize) -> Option<u16> {
        b.get(o..o + 2).map(|s| u16::from_be_bytes([s[0], s[1]]))
    }
    let mut out = Vec::new();
    let (Some(n), true) = (u(b, 4), b.len() > 12) else {
        return out;
    };
    let Some(gsub) = (0..n as usize).find_map(|i| {
        let r = 12 + i * 16;
        (b.get(r..r + 4) == Some(b"GSUB".as_slice()))
            .then(|| {
                b.get(r + 8..r + 12)
                    .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize)
            })
            .flatten()
    }) else {
        return out;
    };
    let Some(list) = u(b, gsub + 8)
        .filter(|v| *v != 0)
        .map(|v| gsub + v as usize)
    else {
        return out;
    };
    for i in 0..u(b, list).unwrap_or(0) as usize {
        let Some(lookup) = u(b, list + 2 + i * 2).map(|v| list + v as usize) else {
            continue;
        };
        if u(b, lookup) != Some(4) {
            continue;
        }
        for j in 0..u(b, lookup + 4).unwrap_or(0) as usize {
            let Some(sub) = u(b, lookup + 6 + j * 2).map(|v| lookup + v as usize) else {
                continue;
            };
            let (Some(cov), Some(n_sets)) =
                (u(b, sub + 2).map(|v| sub + v as usize), u(b, sub + 4))
            else {
                continue;
            };
            let mut firsts = Vec::new();
            match u(b, cov) {
                Some(1) => firsts.extend(
                    (0..u(b, cov + 2).unwrap_or(0) as usize).filter_map(|k| u(b, cov + 4 + k * 2)),
                ),
                Some(2) => {
                    for k in 0..u(b, cov + 2).unwrap_or(0) as usize {
                        if let (Some(a), Some(z)) = (u(b, cov + 4 + k * 6), u(b, cov + 6 + k * 6)) {
                            firsts.extend(a..=z);
                        }
                    }
                }
                _ => continue,
            }
            for (idx, first) in firsts.iter().enumerate().take(n_sets as usize) {
                let Some(set) = u(b, sub + 6 + idx * 2)
                    .filter(|v| *v != 0)
                    .map(|v| sub + v as usize)
                else {
                    continue;
                };
                for j in 0..u(b, set).unwrap_or(0) as usize {
                    let Some(lig) = u(b, set + 2 + j * 2).map(|v| set + v as usize) else {
                        continue;
                    };
                    let (Some(gid), Some(cc)) = (u(b, lig), u(b, lig + 2)) else {
                        continue;
                    };
                    if !(2..=8).contains(&cc) {
                        continue;
                    }
                    let mut seq = vec![*first];
                    seq.extend((0..cc as usize - 1).filter_map(|k| u(b, lig + 4 + k * 2)));
                    if seq.len() == cc as usize {
                        out.push((seq, gid));
                    }
                }
            }
        }
    }
    out
}

/// Cursive (GPOS type 3) anchors per glyph: (entry, exit), atlas px.
pub type CursiveAnchors = (Option<(f32, f32)>, Option<(f32, f32)>);

/// Resolve gid-keyed cursive anchors to chars: encoded chars first,
/// then ligature/substitute sentinels (Sinhala exit anchors live on
/// unencoded ligature glyphs). Unresolvable glyphs are dropped.
fn resolve_cursive(
    map: &mut Vec<(char, CursiveAnchors)>,
    gid_char: &HashMap<u16, char>,
    sentinels: &HashMap<u16, char>,
    cursive_gid: Vec<(u16, CursiveAnchors)>,
) {
    for (gid, anchors) in cursive_gid {
        if let Some(&ch) = gid_char.get(&gid).or_else(|| sentinels.get(&gid)) {
            match map.iter_mut().find(|(c, _)| *c == ch) {
                Some(slot) => slot.1 = anchors,
                None => map.push((ch, anchors)),
            }
        }
    }
}

/// Cursive layout per char (round 90): (entry_x subtracted from the
/// origin/advance when connected from the previous char, exit_x
/// replacing the advance when connected to the next, cumulative
/// y-shift aligning exit/entry anchors along a chain). LTR HarfBuzz
/// semantics; empty (no allocation) when the font has no cursive.
fn cursive_layout(
    chars: &[char],
    cursive: &[(char, CursiveAnchors)],
) -> Vec<(f32, Option<f32>, f32)> {
    if cursive.is_empty() {
        return Vec::new();
    }
    // Vec storage (<= ~83 entries): linear lookup avoids a new
    // HashMap monomorphization in the phone WASM (round 90 size).
    let anchor = |c: &char, entry: bool| {
        cursive
            .iter()
            .find(|(ch, _)| ch == c)
            .and_then(|(_, a)| if entry { a.0 } else { a.1 })
    };
    let mut out = Vec::with_capacity(chars.len());
    let mut y = 0.0f32;
    for (i, c) in chars.iter().enumerate() {
        let entry_x = match (
            i.checked_sub(1).and_then(|p| anchor(&chars[p], false)),
            anchor(c, true),
        ) {
            (Some(exit), Some(entry)) => {
                y += exit.1 - entry.1;
                entry.0
            }
            _ => {
                y = 0.0;
                0.0
            }
        };
        let exit_x = match (
            anchor(c, false),
            chars.get(i + 1).and_then(|n| anchor(n, true)),
        ) {
            (Some(exit), Some(_)) => Some(exit.0),
            _ => None,
        };
        out.push((entry_x, exit_x, y));
    }
    out
}

/// Parse GPOS positioning (lookup types 1 single, 2 pair kern,
/// 3 cursive, 4 mark-to-base, 5 mark-to-ligature first component,
/// 6 mark-to-mark, 9 extension) from a TTF into char-keyed atlas-px
/// adjustments (cursive stays gid-keyed until sentinels resolve).
/// Bounds-checked and capped; malformed tables yield what parsed so
/// far (fail-closed: unpositioned glyphs, never a panic). Contextual
/// types 7/8 are handled by contextual_rules (round 89).
#[allow(clippy::type_complexity)]
pub fn gpos_positioning(
    b: &[u8],
    gid_char: &HashMap<u16, char>,
) -> (
    HashMap<(char, char), f32>,
    HashMap<char, (f32, f32, f32)>,
    HashMap<(char, char), (f32, f32)>,
    Vec<(u16, CursiveAnchors)>,
) {
    fn u(b: &[u8], o: usize) -> Option<u16> {
        b.get(o..o + 2).map(|s| u16::from_be_bytes([s[0], s[1]]))
    }
    fn i(b: &[u8], o: usize) -> Option<i16> {
        u(b, o).map(|v| v as i16)
    }
    fn table(b: &[u8], tag: &[u8; 4]) -> Option<usize> {
        let n = u(b, 4)? as usize;
        (0..n).find_map(|k| {
            let r = 12 + k * 16;
            (b.get(r..r + 4) == Some(tag.as_slice()))
                .then(|| {
                    b.get(r + 8..r + 12)
                        .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize)
                })
                .flatten()
        })
    }
    fn coverage(b: &[u8], cov: usize) -> Vec<u16> {
        let mut out = Vec::new();
        match u(b, cov) {
            Some(1) => out.extend(
                (0..u(b, cov + 2).unwrap_or(0) as usize)
                    .take(8192)
                    .filter_map(|k| u(b, cov + 4 + k * 2)),
            ),
            Some(2) => {
                for k in 0..u(b, cov + 2).unwrap_or(0) as usize {
                    if let (Some(a), Some(z)) = (u(b, cov + 4 + k * 6), u(b, cov + 6 + k * 6)) {
                        out.extend((a..=z).take(8192 - out.len().min(8192)));
                    }
                    if out.len() >= 8192 {
                        break;
                    }
                }
            }
            _ => {}
        }
        out
    }
    fn class_of(b: &[u8], cd: usize, gid: u16) -> u16 {
        match u(b, cd) {
            Some(1) => {
                let (start, count) = (u(b, cd + 2).unwrap_or(0), u(b, cd + 4).unwrap_or(0));
                if gid >= start && (gid - start) < count {
                    u(b, cd + 6 + (gid - start) as usize * 2).unwrap_or(0)
                } else {
                    0
                }
            }
            Some(2) => {
                for k in 0..u(b, cd + 2).unwrap_or(0) as usize {
                    let r = cd + 4 + k * 6;
                    if let (Some(a), Some(z), Some(c)) = (u(b, r), u(b, r + 2), u(b, r + 4))
                        && gid >= a
                        && gid <= z
                    {
                        return c;
                    }
                }
                0
            }
            _ => 0,
        }
    }
    // ValueRecord: (xPlace, yPlace, xAdvance) in design units.
    fn value(b: &[u8], o: usize, fmt: u16) -> (i16, i16, i16) {
        let mut p = o;
        let mut take = |bit: u16| {
            if fmt & bit != 0 {
                let v = i(b, p).unwrap_or(0);
                p += 2;
                v
            } else {
                0
            }
        };
        let xp = take(0x0001);
        let yp = take(0x0002);
        let xa = take(0x0004);
        (xp, yp, xa)
    }
    fn value_size(fmt: u16) -> usize {
        (fmt & 0x00FF).count_ones() as usize * 2
    }
    fn anchor(b: &[u8], o: usize) -> Option<(i16, i16)> {
        if u(b, o)? >= 1 {
            Some((i(b, o + 2)?, i(b, o + 4)?))
        } else {
            None
        }
    }
    let mut kern = HashMap::new();
    let mut single = HashMap::new();
    let mut mark = HashMap::new();
    let mut cursive: Vec<(u16, CursiveAnchors)> = Vec::new();
    let (Some(gpos), Some(head)) = (table(b, b"GPOS"), table(b, b"head")) else {
        return (kern, single, mark, cursive);
    };
    let upem = u(b, head + 18).filter(|v| *v > 0).unwrap_or(1000) as f32;
    let sc = ATLAS_PX / upem;
    let Some(list) = u(b, gpos + 8)
        .filter(|v| *v != 0)
        .map(|v| gpos + v as usize)
    else {
        return (kern, single, mark, cursive);
    };
    for li in 0..u(b, list).unwrap_or(0) as usize {
        let Some(lookup) = u(b, list + 2 + li * 2).map(|v| list + v as usize) else {
            continue;
        };
        let ltype = u(b, lookup).unwrap_or(0);
        for si in 0..u(b, lookup + 4).unwrap_or(0) as usize {
            let Some(mut sub) = u(b, lookup + 6 + si * 2).map(|v| lookup + v as usize) else {
                continue;
            };
            let mut ty = ltype;
            if ty == 9 {
                // Extension: format, extensionLookupType, offset32.
                let (Some(et), Some(off)) = (
                    u(b, sub + 2),
                    b.get(sub + 4..sub + 8)
                        .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize),
                ) else {
                    continue;
                };
                ty = et;
                sub += off;
            }
            match ty {
                1 => {
                    let (Some(cov), Some(fmt)) =
                        (u(b, sub + 2).map(|v| sub + v as usize), u(b, sub + 4))
                    else {
                        continue;
                    };
                    let glyphs = coverage(b, cov);
                    for (idx, gid) in glyphs.iter().enumerate() {
                        let Some(&ch) = gid_char.get(gid) else {
                            continue;
                        };
                        let o = match u(b, sub) {
                            Some(1) => sub + 6,
                            Some(2) => sub + 8 + idx * value_size(fmt),
                            _ => continue,
                        };
                        let (xp, yp, xa) = value(b, o, fmt);
                        if xp != 0 || yp != 0 || xa != 0 {
                            single.insert(ch, (xp as f32 * sc, yp as f32 * sc, xa as f32 * sc));
                        }
                    }
                }
                2 => {
                    let (Some(cov), Some(f1), Some(f2)) = (
                        u(b, sub + 2).map(|v| sub + v as usize),
                        u(b, sub + 4),
                        u(b, sub + 6),
                    ) else {
                        continue;
                    };
                    let firsts = coverage(b, cov);
                    match u(b, sub) {
                        Some(1) => {
                            for (idx, g1) in firsts.iter().enumerate() {
                                let Some(&c1) = gid_char.get(g1) else {
                                    continue;
                                };
                                let Some(set) = u(b, sub + 10 + idx * 2)
                                    .filter(|v| *v != 0)
                                    .map(|v| sub + v as usize)
                                else {
                                    continue;
                                };
                                let rec = 2 + value_size(f1) + value_size(f2);
                                for k in 0..u(b, set).unwrap_or(0) as usize {
                                    let o = set + 2 + k * rec;
                                    let (Some(g2), Some(&c2)) =
                                        (u(b, o), u(b, o).and_then(|g| gid_char.get(&g)))
                                    else {
                                        continue;
                                    };
                                    let _ = g2;
                                    let xa = value(b, o + 2, f1).2;
                                    if xa != 0 && kern.len() < 60_000 {
                                        kern.insert((c1, c2), xa as f32 * sc);
                                    }
                                }
                            }
                        }
                        Some(2) => {
                            let (Some(cd1), Some(cd2), Some(n1), Some(n2)) = (
                                u(b, sub + 8).map(|v| sub + v as usize),
                                u(b, sub + 10).map(|v| sub + v as usize),
                                u(b, sub + 12),
                                u(b, sub + 14),
                            ) else {
                                continue;
                            };
                            let rec = value_size(f1) + value_size(f2);
                            for &g1 in &firsts {
                                let Some(&c1) = gid_char.get(&g1) else {
                                    continue;
                                };
                                let cl1 = class_of(b, cd1, g1) as usize;
                                if cl1 >= n1 as usize {
                                    continue;
                                }
                                for (&g2, &c2) in gid_char {
                                    let cl2 = class_of(b, cd2, g2) as usize;
                                    if cl2 >= n2 as usize {
                                        continue;
                                    }
                                    let o = sub + 16 + (cl1 * n2 as usize + cl2) * rec;
                                    let xa = value(b, o, f1).2;
                                    if xa != 0 && kern.len() < 60_000 {
                                        kern.insert((c1, c2), xa as f32 * sc);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                3 => {
                    // CursivePosFormat1: format, coverage, count, then
                    // EntryExitRecords (entry/exit anchor offsets from
                    // the subtable start, NULL = undefined side).
                    let Some(cov) = u(b, sub + 2).map(|v| sub + v as usize) else {
                        continue;
                    };
                    for (idx, gid) in coverage(b, cov).iter().enumerate() {
                        let rec = sub + 6 + idx * 4;
                        let entry = u(b, rec)
                            .filter(|v| *v != 0)
                            .and_then(|v| anchor(b, sub + v as usize));
                        let exit = u(b, rec + 2)
                            .filter(|v| *v != 0)
                            .and_then(|v| anchor(b, sub + v as usize));
                        if (entry.is_some() || exit.is_some()) && cursive.len() < 60_000 {
                            let scale = |a: Option<(i16, i16)>| {
                                a.map(|(x, y)| (x as f32 * sc, y as f32 * sc))
                            };
                            match cursive.iter_mut().find(|(g, _)| g == gid) {
                                Some(slot) => slot.1 = (scale(entry), scale(exit)),
                                None => cursive.push((*gid, (scale(entry), scale(exit)))),
                            }
                        }
                    }
                }
                4..=6 => {
                    // MarkArray + base/ligature/mark attach arrays share
                    // the header: format, markCov, baseCov, classCount,
                    // markArrayOff, baseArrayOff.
                    let (Some(mcov), Some(bcov), Some(classes), Some(marr), Some(barr)) = (
                        u(b, sub + 2).map(|v| sub + v as usize),
                        u(b, sub + 4).map(|v| sub + v as usize),
                        u(b, sub + 6),
                        u(b, sub + 8).map(|v| sub + v as usize),
                        u(b, sub + 10).map(|v| sub + v as usize),
                    ) else {
                        continue;
                    };
                    let marks = coverage(b, mcov);
                    let bases = coverage(b, bcov);
                    // mark gid -> (class, anchor)
                    let mut mark_info: Vec<(u16, u16, (i16, i16))> = Vec::new();
                    for (idx, &mg) in marks.iter().enumerate() {
                        let o = marr + 2 + idx * 4;
                        if let (Some(class), Some(aoff)) = (
                            u(b, o),
                            u(b, o + 2).filter(|v| *v != 0).map(|v| marr + v as usize),
                        ) && let Some(a) = anchor(b, aoff)
                        {
                            mark_info.push((mg, class, a));
                        }
                    }
                    for (bidx, &bg) in bases.iter().enumerate() {
                        let Some(&bc) = gid_char.get(&bg) else {
                            continue;
                        };
                        // Base record anchor offsets (per class). Type 5
                        // wraps them in LigatureAttach -> first component.
                        let rec = if ty == 5 {
                            let Some(attach) = u(b, barr + 2 + bidx * 2)
                                .filter(|v| *v != 0)
                                .map(|v| barr + v as usize)
                            else {
                                continue;
                            };
                            // componentCount, then ComponentRecord offsets;
                            // first component record follows.
                            attach + 2
                        } else {
                            barr + 2 + bidx * classes as usize * 2
                        };
                        for &(mg, class, manchor) in &mark_info {
                            if class >= classes {
                                continue;
                            }
                            let Some(&mc) = gid_char.get(&mg) else {
                                continue;
                            };
                            let banchor = if ty == 5 {
                                let attach = u(b, barr + 2 + bidx * 2)
                                    .map(|v| barr + v as usize)
                                    .unwrap_or(0);
                                u(b, rec + class as usize * 2)
                                    .filter(|v| *v != 0)
                                    .and_then(|v| anchor(b, attach + v as usize))
                            } else {
                                u(b, rec + class as usize * 2)
                                    .filter(|v| *v != 0)
                                    .and_then(|v| anchor(b, barr + v as usize))
                            };
                            if let Some((bx, by)) = banchor
                                && mark.len() < 60_000
                            {
                                mark.insert(
                                    (mc, bc),
                                    ((bx - manchor.0) as f32 * sc, (by - manchor.1) as f32 * sc),
                                );
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    (kern, single, mark, cursive)
}

/// One contextual layout rule in char space (round 89). Matchers are
/// char sets per position; backtrack sits immediately before input,
/// lookahead immediately after it (OpenType GSUB 5/6, GPOS 7/8).
#[derive(Clone)]
pub struct ContextRule {
    pub backtrack: Vec<Vec<char>>,
    pub input: Vec<Vec<char>>,
    pub lookahead: Vec<Vec<char>>,
    pub actions: Vec<ContextAction>,
    /// GSUB type 8 reverse chaining: scan right-to-left.
    pub reverse: bool,
}

#[derive(Clone)]
pub enum ContextAction {
    /// GSUB single: replace char at input index (from-filtered).
    Substitute {
        index: usize,
        from: char,
        to_gid: u16,
    },
    /// GSUB multiple: replace one char with a glyph sequence.
    Multiple {
        index: usize,
        from: char,
        to_gids: Vec<u16>,
    },
    /// GSUB ligature nested in context (shape() ligature pass runs
    /// after; this records the contextual requirement was parsed).
    Ligature { index: usize },
    /// GPOS single adjustment at input index (from-filtered if set).
    Single {
        index: usize,
        from: Option<char>,
        adj: (f32, f32, f32),
    },
    /// GPOS pair kern from input index to the next char.
    Pair {
        index: usize,
        kern: HashMap<(char, char), f32>,
    },
    /// GPOS mark-to-base nested in context: anchor deltas by
    /// (mark, base) char pair.
    Mark {
        index: usize,
        deltas: HashMap<(char, char), (f32, f32)>,
    },
}

fn context_matches(rule: &ContextRule, chars: &[char], start: usize) -> bool {
    if start < rule.backtrack.len()
        || start + rule.input.len() + rule.lookahead.len() > chars.len()
        || rule.input.is_empty()
    {
        return false;
    }
    let bt = start - rule.backtrack.len();
    rule.backtrack
        .iter()
        .enumerate()
        .all(|(k, set)| set.contains(&chars[bt + k]))
        && rule
            .input
            .iter()
            .enumerate()
            .all(|(k, set)| set.contains(&chars[start + k]))
        && rule
            .lookahead
            .iter()
            .enumerate()
            .all(|(k, set)| set.contains(&chars[start + rule.input.len() + k]))
}

/// Apply contextual/direct GSUB substitutions (single, multiple,
/// reverse chaining) over shaped text. Substitute glyphs resolve to
/// PUA sentinels rasterized by glyph index; unresolved outputs keep
/// the original char (fail-closed, never tofu-by-substitution).
pub fn apply_contextual_subs(
    text: &str,
    rules: &[ContextRule],
    sentinels: &HashMap<u16, char>,
) -> String {
    if rules.is_empty() {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    // Reverse-chaining rules first, right-to-left (GSUB type 8).
    for rule in rules.iter().filter(|r| r.reverse) {
        let mut start = chars.len();
        while start > 0 {
            start -= 1;
            if context_matches(rule, &chars, start) {
                for action in &rule.actions {
                    if let ContextAction::Substitute {
                        index,
                        from,
                        to_gid,
                    } = action
                        && chars.get(start + index) == Some(from)
                        && let Some(&sentinel) = sentinels.get(to_gid)
                    {
                        chars[start + index] = sentinel;
                    }
                }
            }
        }
    }
    let mut out: Vec<char> = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        let mut applied = false;
        for rule in rules.iter().filter(|r| !r.reverse) {
            if !context_matches(rule, &chars, i) {
                continue;
            }
            let mut segment: Vec<char> = chars[i..i + rule.input.len()].to_vec();
            let mut changed = false;
            for action in &rule.actions {
                match action {
                    ContextAction::Substitute {
                        index,
                        from,
                        to_gid,
                    } if segment.get(*index) == Some(from) => {
                        if let Some(&sentinel) = sentinels.get(to_gid) {
                            segment[*index] = sentinel;
                            changed = true;
                        }
                    }
                    ContextAction::Multiple {
                        index,
                        from,
                        to_gids,
                    } if segment.get(*index) == Some(from) => {
                        let resolved: Option<Vec<char>> =
                            to_gids.iter().map(|g| sentinels.get(g).copied()).collect();
                        if let Some(resolved) = resolved {
                            segment.splice(*index..*index + 1, resolved);
                            changed = true;
                        }
                    }
                    _ => {}
                }
            }
            if changed {
                out.extend(segment);
                i += rule.input.len();
                applied = true;
                break;
            }
        }
        if !applied {
            out.push(chars[i]);
            i += 1;
        }
    }
    out.into_iter().collect()
}

/// Contextual GPOS adjustments per char position: single adjustments,
/// pair kern additions, and mark anchor delta overrides.
#[allow(clippy::type_complexity)]
pub fn contextual_adjustments(
    chars: &[char],
    rules: &[ContextRule],
) -> (Vec<(f32, f32, f32)>, Vec<f32>, Vec<Option<(f32, f32)>>) {
    let mut adj = vec![(0.0f32, 0.0f32, 0.0f32); chars.len()];
    let mut pair = vec![0.0f32; chars.len()];
    let mut mark: Vec<Option<(f32, f32)>> = vec![None; chars.len()];
    for start in 0..chars.len() {
        for rule in rules {
            if !context_matches(rule, chars, start) {
                continue;
            }
            for action in &rule.actions {
                match action {
                    ContextAction::Single {
                        index,
                        from,
                        adj: a,
                    } => {
                        let pos = start + index;
                        if pos < chars.len() && from.is_none_or(|f| f == chars[pos]) {
                            adj[pos].0 += a.0;
                            adj[pos].1 += a.1;
                            adj[pos].2 += a.2;
                        }
                    }
                    ContextAction::Pair { index, kern } => {
                        let pos = start + index;
                        if pos + 1 < chars.len()
                            && let Some(&k) = kern.get(&(chars[pos], chars[pos + 1]))
                        {
                            pair[pos] += k;
                        }
                    }
                    ContextAction::Mark { index, deltas } => {
                        let pos = start + index;
                        if pos > 0
                            && pos < chars.len()
                            && let Some(&d) = deltas.get(&(chars[pos], chars[pos - 1]))
                        {
                            mark[pos] = Some(d);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    (adj, pair, mark)
}

/// Parse contextual layout rules from a TTF: GSUB direct single (1)
/// and multiple (2), contextual (5), chaining contextual (6),
/// extension (7), reverse chaining single (8); GPOS contextual (7),
/// chaining contextual (8), extension (9) with nested single (1),
/// pair (2) and mark-to-base (4) actions. All three subtable formats
/// (glyph / class / coverage) for contextual types. Bounds-checked
/// and capped; malformed tables yield what parsed so far.
/// Returns (rules, substitute glyph ids needing sentinel raster).
pub fn contextual_rules(
    b: &[u8],
    gid_char: &HashMap<u16, char>,
    mark_attach: &HashMap<(char, char), (f32, f32)>,
) -> (Vec<ContextRule>, Vec<u16>) {
    fn u(b: &[u8], o: usize) -> Option<u16> {
        b.get(o..o + 2).map(|s| u16::from_be_bytes([s[0], s[1]]))
    }
    fn table(b: &[u8], tag: &[u8; 4]) -> Option<usize> {
        let n = u(b, 4)? as usize;
        (0..n).find_map(|k| {
            let r = 12 + k * 16;
            (b.get(r..r + 4) == Some(tag.as_slice()))
                .then(|| {
                    b.get(r + 8..r + 12)
                        .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize)
                })
                .flatten()
        })
    }
    fn coverage(b: &[u8], cov: usize) -> Vec<u16> {
        let mut out = Vec::new();
        match u(b, cov) {
            Some(1) => out.extend(
                (0..u(b, cov + 2).unwrap_or(0) as usize)
                    .take(8192)
                    .filter_map(|k| u(b, cov + 4 + k * 2)),
            ),
            Some(2) => {
                for k in 0..u(b, cov + 2).unwrap_or(0) as usize {
                    if let (Some(a), Some(z)) = (u(b, cov + 4 + k * 6), u(b, cov + 6 + k * 6)) {
                        out.extend((a..=z).take(8192 - out.len().min(8192)));
                    }
                    if out.len() >= 8192 {
                        break;
                    }
                }
            }
            _ => {}
        }
        out
    }
    fn class_of(b: &[u8], cd: usize, gid: u16) -> u16 {
        match u(b, cd) {
            Some(1) => {
                let (start, count) = (u(b, cd + 2).unwrap_or(0), u(b, cd + 4).unwrap_or(0));
                if gid >= start && (gid - start) < count {
                    u(b, cd + 6 + (gid - start) as usize * 2).unwrap_or(0)
                } else {
                    0
                }
            }
            Some(2) => {
                for k in 0..u(b, cd + 2).unwrap_or(0) as usize {
                    let r = cd + 4 + k * 6;
                    if let (Some(a), Some(z), Some(c)) = (u(b, r), u(b, r + 2), u(b, r + 4))
                        && gid >= a
                        && gid <= z
                    {
                        return c;
                    }
                }
                0
            }
            _ => 0,
        }
    }
    // One matcher position: glyph ids -> chars (unmapped dropped).
    fn matcher(gids: &[u16], gid_char: &HashMap<u16, char>) -> Vec<char> {
        let mut out: Vec<char> = gids
            .iter()
            .filter_map(|g| gid_char.get(g).copied())
            .collect();
        out.sort_unstable();
        out.dedup();
        out.truncate(2048);
        out
    }
    fn class_matcher(b: &[u8], cd: usize, class: u16, gid_char: &HashMap<u16, char>) -> Vec<char> {
        let mut out: Vec<char> = gid_char
            .iter()
            .filter(|(gid, _)| class_of(b, cd, **gid) == class)
            .map(|(_, &ch)| ch)
            .collect();
        out.sort_unstable();
        out.dedup();
        out.truncate(2048);
        out
    }

    let upem = table(b, b"head")
        .and_then(|h| u(b, h + 18))
        .filter(|v| *v > 0)
        .unwrap_or(1000) as f32;
    let sc = ATLAS_PX / upem;
    let mut rules: Vec<ContextRule> = Vec::new();
    let mut outputs: Vec<u16> = Vec::new();

    for (tag, is_gsub) in [(b"GSUB", true), (b"GPOS", false)] {
        let Some(tbl) = table(b, tag) else { continue };
        let Some(list) = u(b, tbl + 8).filter(|v| *v != 0).map(|v| tbl + v as usize) else {
            continue;
        };
        let n_lookups = u(b, list).unwrap_or(0) as usize;
        let lookup_off = |li: usize| -> Option<usize> {
            u(b, list + 2 + li * 2)
                .filter(|v| *v != 0)
                .map(|v| list + v as usize)
        };
        // Resolve a nested lookup into actions at a sequence index.
        let nested_actions = |li: usize,
                              index: usize,
                              outputs: &mut Vec<u16>|
         -> Vec<ContextAction> {
            let mut acts = Vec::new();
            let Some(lookup) = lookup_off(li) else {
                return acts;
            };
            let ltype = u(b, lookup).unwrap_or(0);
            for si in 0..u(b, lookup + 4).unwrap_or(0) as usize {
                let Some(mut sub) = u(b, lookup + 6 + si * 2)
                    .filter(|v| *v != 0)
                    .map(|v| lookup + v as usize)
                else {
                    continue;
                };
                let mut ty = ltype;
                if (is_gsub && ty == 7) || (!is_gsub && ty == 9) {
                    let (Some(et), Some(off)) = (
                        u(b, sub + 2),
                        b.get(sub + 4..sub + 8)
                            .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize),
                    ) else {
                        continue;
                    };
                    ty = et;
                    sub += off;
                }
                if is_gsub {
                    match ty {
                        1 => {
                            let Some(cov) = u(b, sub + 2).map(|v| sub + v as usize) else {
                                continue;
                            };
                            let glyphs = coverage(b, cov);
                            for (k, &gid) in glyphs.iter().enumerate() {
                                let Some(&from) = gid_char.get(&gid) else {
                                    continue;
                                };
                                let to = match u(b, sub) {
                                    Some(1) => u(b, sub + 4).map(|d| gid.wrapping_add(d)),
                                    Some(2) => u(b, sub + 6 + k * 2),
                                    _ => None,
                                };
                                if let Some(to_gid) = to.filter(|t| *t != 0 && *t != gid) {
                                    outputs.push(to_gid);
                                    acts.push(ContextAction::Substitute {
                                        index,
                                        from,
                                        to_gid,
                                    });
                                }
                            }
                        }
                        2 => {
                            let (Some(cov), Some(count)) =
                                (u(b, sub + 2).map(|v| sub + v as usize), u(b, sub + 4))
                            else {
                                continue;
                            };
                            let glyphs = coverage(b, cov);
                            for (k, &gid) in glyphs.iter().enumerate().take(count as usize) {
                                let Some(&from) = gid_char.get(&gid) else {
                                    continue;
                                };
                                let Some(seq) = u(b, sub + 6 + k * 2)
                                    .filter(|v| *v != 0)
                                    .map(|v| sub + v as usize)
                                else {
                                    continue;
                                };
                                let to_gids: Vec<u16> = (0..u(b, seq).unwrap_or(0) as usize)
                                    .filter_map(|j| u(b, seq + 2 + j * 2))
                                    .collect();
                                if !to_gids.is_empty() && to_gids.len() <= 8 {
                                    outputs.extend(&to_gids);
                                    acts.push(ContextAction::Multiple {
                                        index,
                                        from,
                                        to_gids,
                                    });
                                }
                            }
                        }
                        4 => acts.push(ContextAction::Ligature { index }),
                        _ => {}
                    }
                } else {
                    match ty {
                        1 => {
                            let (Some(cov), Some(fmt)) =
                                (u(b, sub + 2).map(|v| sub + v as usize), u(b, sub + 4))
                            else {
                                continue;
                            };
                            let glyphs = coverage(b, cov);
                            for (k, &gid) in glyphs.iter().enumerate() {
                                let Some(&from) = gid_char.get(&gid) else {
                                    continue;
                                };
                                let o = match u(b, sub) {
                                    Some(1) => sub + 6,
                                    Some(2) => sub + 8 + k * (fmt & 0xFF).count_ones() as usize * 2,
                                    _ => continue,
                                };
                                let mut p = o;
                                let mut take = |bit: u16| {
                                    if fmt & bit != 0 {
                                        let v = u(b, p).map(|x| x as i16).unwrap_or(0);
                                        p += 2;
                                        v
                                    } else {
                                        0
                                    }
                                };
                                let (xp, yp, xa) = (take(1), take(2), take(4));
                                if xp != 0 || yp != 0 || xa != 0 {
                                    acts.push(ContextAction::Single {
                                        index,
                                        from: Some(from),
                                        adj: (xp as f32 * sc, yp as f32 * sc, xa as f32 * sc),
                                    });
                                }
                            }
                        }
                        2 => {
                            // Pair kern via the static GPOS map would
                            // double-apply; contextual pair values are
                            // read here for the covered first glyphs.
                            let (Some(cov), Some(f1), Some(f2)) = (
                                u(b, sub + 2).map(|v| sub + v as usize),
                                u(b, sub + 4),
                                u(b, sub + 6),
                            ) else {
                                continue;
                            };
                            if u(b, sub) != Some(1) {
                                continue;
                            }
                            let vs = |f: u16| (f & 0xFF).count_ones() as usize * 2;
                            let mut kern = HashMap::new();
                            for (k, &g1) in coverage(b, cov).iter().enumerate() {
                                let Some(&c1) = gid_char.get(&g1) else {
                                    continue;
                                };
                                let Some(set) = u(b, sub + 10 + k * 2)
                                    .filter(|v| *v != 0)
                                    .map(|v| sub + v as usize)
                                else {
                                    continue;
                                };
                                let rec = 2 + vs(f1) + vs(f2);
                                for j in 0..u(b, set).unwrap_or(0) as usize {
                                    let o = set + 2 + j * rec;
                                    let Some(&c2) = u(b, o).and_then(|g| gid_char.get(&g)) else {
                                        continue;
                                    };
                                    // xAdvance is the 3rd value field.
                                    let mut p = o + 2;
                                    let mut xa = 0i16;
                                    for bit in [1u16, 2, 4] {
                                        if f1 & bit != 0 {
                                            if bit == 4 {
                                                xa = u(b, p).map(|x| x as i16).unwrap_or(0);
                                            }
                                            p += 2;
                                        }
                                    }
                                    if xa != 0 {
                                        kern.insert((c1, c2), xa as f32 * sc);
                                    }
                                }
                            }
                            if !kern.is_empty() {
                                acts.push(ContextAction::Pair { index, kern });
                            }
                        }
                        4 => {
                            let Some(mcov) = u(b, sub + 2).map(|v| sub + v as usize) else {
                                continue;
                            };
                            let marks: Vec<char> = coverage(b, mcov)
                                .iter()
                                .filter_map(|g| gid_char.get(g).copied())
                                .collect();
                            let deltas: HashMap<(char, char), (f32, f32)> = mark_attach
                                .iter()
                                .filter(|((m, _), _)| marks.contains(m))
                                .map(|(k, v)| (*k, *v))
                                .collect();
                            if !deltas.is_empty() {
                                acts.push(ContextAction::Mark { index, deltas });
                            }
                        }
                        _ => {}
                    }
                }
            }
            acts
        };

        for li in 0..n_lookups {
            if rules.len() >= 4096 {
                break;
            }
            let Some(lookup) = lookup_off(li) else {
                continue;
            };
            let ltype = u(b, lookup).unwrap_or(0);
            // Direct GSUB single/multiple become unconditional rules.
            if is_gsub && (ltype == 1 || ltype == 2) {
                for action in nested_actions(li, 0, &mut outputs) {
                    let from = match &action {
                        ContextAction::Substitute { from, .. }
                        | ContextAction::Multiple { from, .. } => *from,
                        _ => continue,
                    };
                    rules.push(ContextRule {
                        backtrack: Vec::new(),
                        input: vec![vec![from]],
                        lookahead: Vec::new(),
                        actions: vec![action],
                        reverse: false,
                    });
                }
                continue;
            }
            let chained = (is_gsub && ltype == 6) || (!is_gsub && ltype == 8);
            let contextual =
                (is_gsub && (ltype == 5 || ltype == 6)) || (!is_gsub && (ltype == 7 || ltype == 8));
            if is_gsub && ltype == 8 {
                // Reverse chaining single substitution.
                for si in 0..u(b, lookup + 4).unwrap_or(0) as usize {
                    let Some(sub) = u(b, lookup + 6 + si * 2)
                        .filter(|v| *v != 0)
                        .map(|v| lookup + v as usize)
                    else {
                        continue;
                    };
                    if u(b, sub) != Some(1) {
                        continue;
                    }
                    let Some(cov) = u(b, sub + 2).map(|v| sub + v as usize) else {
                        continue;
                    };
                    let glyphs = coverage(b, cov);
                    let mut o = sub + 4;
                    let bc = u(b, o).unwrap_or(0) as usize;
                    o += 2;
                    let mut backtrack = Vec::new();
                    for k in 0..bc {
                        if let Some(c) = u(b, o + k * 2).map(|v| sub + v as usize) {
                            backtrack.push(matcher(&coverage(b, c), gid_char));
                        }
                    }
                    o += bc * 2;
                    let lc = u(b, o).unwrap_or(0) as usize;
                    o += 2;
                    let mut lookahead = Vec::new();
                    for k in 0..lc {
                        if let Some(c) = u(b, o + k * 2).map(|v| sub + v as usize) {
                            lookahead.push(matcher(&coverage(b, c), gid_char));
                        }
                    }
                    o += lc * 2;
                    // Backtrack sequence is stored nearest-first in
                    // the table; char-space order is left-to-right.
                    backtrack.reverse();
                    for (k, &gid) in glyphs.iter().enumerate() {
                        let (Some(&from), Some(to_gid)) = (gid_char.get(&gid), u(b, o + k * 2))
                        else {
                            continue;
                        };
                        if to_gid == 0 || to_gid == gid {
                            continue;
                        }
                        outputs.push(to_gid);
                        rules.push(ContextRule {
                            backtrack: backtrack.clone(),
                            input: vec![vec![from]],
                            lookahead: lookahead.clone(),
                            actions: vec![ContextAction::Substitute {
                                index: 0,
                                from,
                                to_gid,
                            }],
                            reverse: true,
                        });
                    }
                }
                continue;
            }
            if !contextual {
                continue;
            }
            for si in 0..u(b, lookup + 4).unwrap_or(0) as usize {
                let Some(sub) = u(b, lookup + 6 + si * 2)
                    .filter(|v| *v != 0)
                    .map(|v| lookup + v as usize)
                else {
                    continue;
                };
                // Each parsed rule: (backtrack, input, lookahead,
                // seq lookup records).
                type ParsedRule = (
                    Vec<Vec<char>>,
                    Vec<Vec<char>>,
                    Vec<Vec<char>>,
                    Vec<(usize, usize)>,
                );
                let mut parsed: Vec<ParsedRule> = Vec::new();
                match u(b, sub) {
                    Some(1) => {
                        let (Some(cov), Some(n_sets)) =
                            (u(b, sub + 2).map(|v| sub + v as usize), u(b, sub + 4))
                        else {
                            continue;
                        };
                        let firsts = coverage(b, cov);
                        for (idx, &first) in firsts.iter().enumerate().take(n_sets as usize) {
                            let Some(&first_ch) = gid_char.get(&first) else {
                                continue;
                            };
                            let Some(set) = u(b, sub + 6 + idx * 2)
                                .filter(|v| *v != 0)
                                .map(|v| sub + v as usize)
                            else {
                                continue;
                            };
                            for j in 0..u(b, set).unwrap_or(0) as usize {
                                let Some(rule) = u(b, set + 2 + j * 2)
                                    .filter(|v| *v != 0)
                                    .map(|v| set + v as usize)
                                else {
                                    continue;
                                };
                                let mut o = rule;
                                let mut backtrack = Vec::new();
                                if chained {
                                    let bc = u(b, o).unwrap_or(0) as usize;
                                    o += 2;
                                    for k in 0..bc {
                                        if let Some(g) = u(b, o + k * 2) {
                                            backtrack.push(matcher(&[g], gid_char));
                                        }
                                    }
                                    o += bc * 2;
                                    backtrack.reverse();
                                }
                                let ic = u(b, o).unwrap_or(0) as usize;
                                if ic == 0 || ic > 16 {
                                    continue;
                                }
                                let (scount, seq_off) = if chained {
                                    (None, o + 2)
                                } else {
                                    (u(b, o + 2), o + 4)
                                };
                                let mut input = vec![vec![first_ch]];
                                for k in 0..ic - 1 {
                                    if let Some(g) = u(b, seq_off + k * 2) {
                                        input.push(matcher(&[g], gid_char));
                                    }
                                }
                                let mut lookahead = Vec::new();
                                let mut rec_off = seq_off + (ic - 1) * 2;
                                if chained {
                                    let lc = u(b, rec_off).unwrap_or(0) as usize;
                                    rec_off += 2;
                                    for k in 0..lc {
                                        if let Some(g) = u(b, rec_off + k * 2) {
                                            lookahead.push(matcher(&[g], gid_char));
                                        }
                                    }
                                    rec_off += lc * 2;
                                }
                                let scount = match scount {
                                    Some(v) => v as usize,
                                    None => u(b, rec_off).unwrap_or(0) as usize,
                                };
                                if chained {
                                    rec_off += 2;
                                }
                                let records = (0..scount.min(16))
                                    .filter_map(|k| {
                                        Some((
                                            u(b, rec_off + k * 4)? as usize,
                                            u(b, rec_off + k * 4 + 2)? as usize,
                                        ))
                                    })
                                    .collect();
                                parsed.push((backtrack, input, lookahead, records));
                            }
                        }
                    }
                    Some(2) => {
                        let Some(cov) = u(b, sub + 2).map(|v| sub + v as usize) else {
                            continue;
                        };
                        let firsts = coverage(b, cov);
                        let (bt_cd, in_cd, la_cd, sets_off) = if chained {
                            (
                                u(b, sub + 4).map(|v| sub + v as usize),
                                u(b, sub + 6).map(|v| sub + v as usize),
                                u(b, sub + 8).map(|v| sub + v as usize),
                                sub + 10,
                            )
                        } else {
                            let cd = u(b, sub + 4).map(|v| sub + v as usize);
                            (cd, cd, cd, sub + 6)
                        };
                        let (Some(bt_cd), Some(in_cd), Some(la_cd), Some(n_sets)) =
                            (bt_cd, in_cd, la_cd, u(b, sets_off))
                        else {
                            continue;
                        };
                        for class in 0..n_sets {
                            // Only classes present in coverage can start.
                            if !firsts.iter().any(|&g| class_of(b, in_cd, g) == class) {
                                continue;
                            }
                            let Some(set) = u(b, sets_off + 2 + class as usize * 2)
                                .filter(|v| *v != 0)
                                .map(|v| sub + v as usize)
                            else {
                                continue;
                            };
                            for j in 0..u(b, set).unwrap_or(0) as usize {
                                let Some(rule) = u(b, set + 2 + j * 2)
                                    .filter(|v| *v != 0)
                                    .map(|v| set + v as usize)
                                else {
                                    continue;
                                };
                                let mut o = rule;
                                let mut backtrack = Vec::new();
                                if chained {
                                    let bc = u(b, o).unwrap_or(0) as usize;
                                    o += 2;
                                    for k in 0..bc {
                                        if let Some(c) = u(b, o + k * 2) {
                                            backtrack.push(class_matcher(b, bt_cd, c, gid_char));
                                        }
                                    }
                                    o += bc * 2;
                                    backtrack.reverse();
                                }
                                let ic = u(b, o).unwrap_or(0) as usize;
                                if ic == 0 || ic > 16 {
                                    continue;
                                }
                                let (scount, seq_off) = if chained {
                                    (None, o + 2)
                                } else {
                                    (u(b, o + 2), o + 4)
                                };
                                let mut input = vec![class_matcher(b, in_cd, class, gid_char)];
                                for k in 0..ic - 1 {
                                    if let Some(c) = u(b, seq_off + k * 2) {
                                        input.push(class_matcher(b, in_cd, c, gid_char));
                                    }
                                }
                                let mut lookahead = Vec::new();
                                let mut rec_off = seq_off + (ic - 1) * 2;
                                if chained {
                                    let lc = u(b, rec_off).unwrap_or(0) as usize;
                                    rec_off += 2;
                                    for k in 0..lc {
                                        if let Some(c) = u(b, rec_off + k * 2) {
                                            lookahead.push(class_matcher(b, la_cd, c, gid_char));
                                        }
                                    }
                                    rec_off += lc * 2;
                                }
                                let scount = match scount {
                                    Some(v) => v as usize,
                                    None => u(b, rec_off).unwrap_or(0) as usize,
                                };
                                if chained {
                                    rec_off += 2;
                                }
                                let records = (0..scount.min(16))
                                    .filter_map(|k| {
                                        Some((
                                            u(b, rec_off + k * 4)? as usize,
                                            u(b, rec_off + k * 4 + 2)? as usize,
                                        ))
                                    })
                                    .collect();
                                parsed.push((backtrack, input, lookahead, records));
                            }
                        }
                    }
                    Some(3) => {
                        let mut o = sub + 2;
                        let mut backtrack = Vec::new();
                        if chained {
                            let bc = u(b, o).unwrap_or(0) as usize;
                            o += 2;
                            for k in 0..bc {
                                if let Some(c) = u(b, o + k * 2).map(|v| sub + v as usize) {
                                    backtrack.push(matcher(&coverage(b, c), gid_char));
                                }
                            }
                            o += bc * 2;
                            backtrack.reverse();
                        }
                        let ic = u(b, o).unwrap_or(0) as usize;
                        o += 2;
                        if ic == 0 || ic > 16 {
                            continue;
                        }
                        let mut input = Vec::new();
                        for k in 0..ic {
                            if let Some(c) = u(b, o + k * 2).map(|v| sub + v as usize) {
                                input.push(matcher(&coverage(b, c), gid_char));
                            }
                        }
                        o += ic * 2;
                        let mut lookahead = Vec::new();
                        if chained {
                            let lc = u(b, o).unwrap_or(0) as usize;
                            o += 2;
                            for k in 0..lc {
                                if let Some(c) = u(b, o + k * 2).map(|v| sub + v as usize) {
                                    lookahead.push(matcher(&coverage(b, c), gid_char));
                                }
                            }
                            o += lc * 2;
                        }
                        let scount = u(b, o).unwrap_or(0) as usize;
                        o += 2;
                        let records = (0..scount.min(16))
                            .filter_map(|k| {
                                Some((u(b, o + k * 4)? as usize, u(b, o + k * 4 + 2)? as usize))
                            })
                            .collect();
                        parsed.push((backtrack, input, lookahead, records));
                    }
                    _ => continue,
                }
                for (backtrack, input, lookahead, records) in parsed {
                    if input.iter().any(|m| m.is_empty())
                        || backtrack.iter().any(|m| m.is_empty())
                        || lookahead.iter().any(|m| m.is_empty())
                    {
                        continue;
                    }
                    let mut actions = Vec::new();
                    for (index, nested_li) in records {
                        if index < input.len() {
                            actions.extend(nested_actions(nested_li, index, &mut outputs));
                        }
                    }
                    if !actions.is_empty() && rules.len() < 4096 {
                        rules.push(ContextRule {
                            backtrack,
                            input,
                            lookahead,
                            actions,
                            reverse: false,
                        });
                    }
                }
            }
        }
    }
    outputs.sort_unstable();
    outputs.dedup();
    (rules, outputs)
}

// ------------------------------------------------------------------ shaping
// Text shaping for the HUD (fontdue does none of this):
// - Arabic joining (fa-IR/ar/ur/ps): presentation forms, lam-alef,
//   ZWNJ/ZWJ, completed ur/ps letter table.
// - Bidi: UAX #9 core — paragraph direction from first strong, embedding
//   levels for L/R/EN/AN/ET/ES/CS, neutral resolution (N1/N2), bracket
//   mirroring at odd levels, L2 level-run reversal. Explicit embedding
//   controls are stripped (lesson text never needs them; stripping is
//   also the anti-spoofing choice).
// - Indic basic: pre-base matra reordering (i-matra moves before its
//   consonant cluster), virama+ZWJ/ZWNJ kept visible-safe.
// - Thai: above/below marks are zero-advance in the subset metrics and
//   stay attached to their base (no reordering needed for Thai).

fn is_arabic_letter(c: char) -> bool {
    matches!(c as u32, 0x621..=0x64A | 0x66E..=0x6D3 | 0x6FA..=0x6FC | 0x6FF
        | 0x750..=0x77F | 0x8A0..=0x8FF)
}

fn is_diacritic(c: char) -> bool {
    matches!(c as u32, 0x64B..=0x65F | 0x670 | 0x6D6..=0x6DC | 0x6DF..=0x6E4
        | 0x6E7 | 0x6E8 | 0x6EA..=0x6ED | 0x591..=0x5BD | 0x5BF | 0x5C1..=0x5C2
        | 0x5C4..=0x5C7)
}

/// (isolated, final, initial, medial); 0 = form does not exist.
fn arabic_forms(c: char) -> Option<[u32; 4]> {
    Some(match c as u32 {
        0x621 => [0xFE80, 0, 0, 0],
        0x622 => [0xFE81, 0xFE82, 0, 0],
        0x623 => [0xFE83, 0xFE84, 0, 0],
        0x624 => [0xFE85, 0xFE86, 0, 0],
        0x625 => [0xFE87, 0xFE88, 0, 0],
        0x626 => [0xFE89, 0xFE8A, 0xFE8B, 0xFE8C],
        0x627 => [0xFE8D, 0xFE8E, 0, 0],
        0x628 => [0xFE8F, 0xFE90, 0xFE91, 0xFE92],
        0x629 => [0xFE93, 0xFE94, 0, 0],
        0x62A => [0xFE95, 0xFE96, 0xFE97, 0xFE98],
        0x62B => [0xFE99, 0xFE9A, 0xFE9B, 0xFE9C],
        0x62C => [0xFE9D, 0xFE9E, 0xFE9F, 0xFEA0],
        0x62D => [0xFEA1, 0xFEA2, 0xFEA3, 0xFEA4],
        0x62E => [0xFEA5, 0xFEA6, 0xFEA7, 0xFEA8],
        0x62F => [0xFEA9, 0xFEAA, 0, 0],
        0x630 => [0xFEAB, 0xFEAC, 0, 0],
        0x631 => [0xFEAD, 0xFEAE, 0, 0],
        0x632 => [0xFEAF, 0xFEB0, 0, 0],
        0x633 => [0xFEB1, 0xFEB2, 0xFEB3, 0xFEB4],
        0x634 => [0xFEB5, 0xFEB6, 0xFEB7, 0xFEB8],
        0x635 => [0xFEB9, 0xFEBA, 0xFEBB, 0xFEBC],
        0x636 => [0xFEBD, 0xFEBE, 0xFEBF, 0xFEC0],
        0x637 => [0xFEC1, 0xFEC2, 0xFEC3, 0xFEC4],
        0x638 => [0xFEC5, 0xFEC6, 0xFEC7, 0xFEC8],
        0x639 => [0xFEC9, 0xFECA, 0xFECB, 0xFECC],
        0x63A => [0xFECD, 0xFECE, 0xFECF, 0xFED0],
        0x641 => [0xFED1, 0xFED2, 0xFED3, 0xFED4],
        0x642 => [0xFED5, 0xFED6, 0xFED7, 0xFED8],
        0x643 => [0xFED9, 0xFEDA, 0xFEDB, 0xFEDC],
        0x644 => [0xFEDD, 0xFEDE, 0xFEDF, 0xFEE0],
        0x645 => [0xFEE1, 0xFEE2, 0xFEE3, 0xFEE4],
        0x646 => [0xFEE5, 0xFEE6, 0xFEE7, 0xFEE8],
        0x647 => [0xFEE9, 0xFEEA, 0xFEEB, 0xFEEC],
        0x648 => [0xFEED, 0xFEEE, 0, 0],
        0x649 => [0xFEEF, 0xFEF0, 0, 0],
        0x64A => [0xFEF1, 0xFEF2, 0xFEF3, 0xFEF4],
        0x671 => [0xFB50, 0xFB51, 0, 0],
        0x679 => [0xFB66, 0xFB67, 0xFB68, 0xFB69], // ٹ tteh (ur)
        0x67E => [0xFB56, 0xFB57, 0xFB58, 0xFB59], // پ peh
        0x686 => [0xFB7A, 0xFB7B, 0xFB7C, 0xFB7D], // چ tcheh
        0x688 => [0xFB88, 0xFB89, 0, 0],           // ڈ ddal (ur)
        0x691 => [0xFB8C, 0xFB8D, 0, 0],           // ڑ rreh (ur)
        0x698 => [0xFB8A, 0xFB8B, 0, 0],           // ژ jeh
        0x6A9 => [0xFB8E, 0xFB8F, 0xFB90, 0xFB91], // ک keheh
        0x6AF => [0xFB92, 0xFB93, 0xFB94, 0xFB95], // گ gaf
        0x6BA => [0xFB9E, 0xFB9F, 0, 0],           // ں noon ghunna (ur)
        0x6BE => [0xFBAA, 0xFBAB, 0xFBAC, 0xFBAD], // ھ heh doachashmee (ur)
        0x6C0 => [0xFBA4, 0xFBA5, 0, 0],           // ۀ heh with yeh above
        0x6C1 => [0xFBA6, 0xFBA7, 0xFBA8, 0xFBA9], // ہ heh goal (ur)
        0x6CC => [0xFBFC, 0xFBFD, 0xFBFE, 0xFBFF], // ی farsi yeh
        0x6D0 => [0xFBE4, 0xFBE5, 0xFBE6, 0xFBE7], // ې e (ps)
        0x6D2 => [0xFBAE, 0xFBAF, 0, 0],           // ے yeh barree (ur)
        0x6D3 => [0xFBB0, 0xFBB1, 0, 0],           // ۓ yeh barree hamza (ur)
        0x6D5 => [0xFEE9, 0xFEEA, 0, 0],           // ە ae (ps/kk)
        _ => return None,
    })
}

fn joins_forward(c: char) -> bool {
    arabic_forms(c).map(|f| f[2] != 0).unwrap_or(false)
}
fn joins_backward(c: char) -> bool {
    arabic_forms(c).map(|f| f[1] != 0).unwrap_or(false)
}

/// Arabic joining in logical order over the whole string: neighbours are
/// the adjacent Arabic letters ignoring diacritics; spaces/neutrals break
/// joining, ZWNJ breaks, ZWJ forces. Lam-alef ligatures collapse.
fn shape_arabic(chars: &[char]) -> Vec<char> {
    let mut out: Vec<char> = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\u{200C}' || c == '\u{200D}' {
            i += 1;
            continue;
        }
        if !is_arabic_letter(c) {
            out.push(c);
            i += 1;
            continue;
        }
        let prev = (0..i).rev().map(|j| chars[j]).find(|&p| !is_diacritic(p));
        let next = chars[i + 1..].iter().copied().find(|&n| !is_diacritic(n));
        let join_prev = match prev {
            Some('\u{200D}') => true,
            Some(p) => is_arabic_letter(p) && joins_forward(p) && joins_backward(c),
            None => false,
        };
        let join_next = match next {
            Some('\u{200D}') => true,
            Some(n) => is_arabic_letter(n) && joins_forward(c) && joins_backward(n),
            None => false,
        };
        if c == 'ل'
            && let Some(n) = next
        {
            let lig = match n {
                'آ' => Some(0xFEF5),
                'أ' => Some(0xFEF7),
                'إ' => Some(0xFEF9),
                'ا' => Some(0xFEFB),
                _ => None,
            };
            if let Some(base) = lig {
                out.push(char::from_u32(base + join_prev as u32).unwrap());
                i += 1;
                while i < chars.len() && chars[i] != n {
                    if is_diacritic(chars[i]) {
                        out.push(chars[i]);
                    }
                    i += 1;
                }
                i += 1;
                continue;
            }
        }
        match arabic_forms(c) {
            Some(forms) => {
                let idx = match (join_prev, join_next) {
                    (true, true) => 3,
                    (true, false) => 1,
                    (false, true) => 2,
                    (false, false) => 0,
                };
                let cp = if forms[idx] != 0 {
                    forms[idx]
                } else {
                    forms[0]
                };
                out.push(char::from_u32(cp).unwrap_or(c));
            }
            // Letters without presentation forms (e.g. Pashto ټ U+067C,
            // ډ U+0689, ۍ U+06CD) render from the base glyph in the
            // Arabic subset; they still join logically for neighbours
            // via joins_* returning false (documented limitation).
            None => out.push(c),
        }
        i += 1;
    }
    out
}

// ------------------------------------------------------------- bidi (UAX#9 core)
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bidi {
    L,
    R,
    En, // European number
    An, // Arabic number
    Et, // European terminator ($ % + -)
    Cs, // common separator (: / , .)
    On, // other neutral
    Ws, // whitespace
}

fn bidi_class(c: char) -> Bidi {
    let cp = c as u32;
    match cp {
        0x590..=0x5FF | 0xFB1D..=0xFB4F => {
            if (0x5D0..=0x5EA).contains(&cp) || (0xFB1D..=0xFB4F).contains(&cp) {
                Bidi::R
            } else {
                Bidi::On
            }
        }
        0x600..=0x6FF | 0x750..=0x77F | 0x8A0..=0x8FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => {
            if (0x660..=0x669).contains(&cp) {
                Bidi::An
            } else if (0x6F0..=0x6F9).contains(&cp) {
                Bidi::En // extended Arabic-Indic behaves as EN (fa digits)
            } else if is_arabic_letter(c) || cp >= 0xFB50 {
                Bidi::R
            } else {
                Bidi::On
            }
        }
        _ if c.is_ascii_digit() => Bidi::En,
        _ if c.is_alphabetic() => Bidi::L,
        _ if c.is_whitespace() => Bidi::Ws,
        _ if matches!(c, '$' | '%' | '+' | '-' | '€' | '£' | '¥' | '¢') => Bidi::Et,
        _ if matches!(c, ':' | '/' | ',' | '.') => Bidi::Cs,
        _ => Bidi::On,
    }
}

fn mirror(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        _ => c,
    }
}

/// Resolve embedding levels for one paragraph (no explicit controls).
#[allow(clippy::needless_range_loop)]
fn bidi_levels(chars: &[char], forced_rtl: Option<bool>) -> Vec<u8> {
    let classes: Vec<Bidi> = chars.iter().map(|&c| bidi_class(c)).collect();
    // P2/P3: paragraph direction from first strong; default LTR.
    // An isolate initiator (LRI/RLI/FSI) forces its segment direction.
    let para_rtl = forced_rtl.unwrap_or_else(|| {
        classes
            .iter()
            .find(|k| matches!(k, Bidi::L | Bidi::R))
            .map(|k| *k == Bidi::R)
            .unwrap_or(false)
    });
    let base: u8 = if para_rtl { 1 } else { 0 };
    // W2: EN after AL (Arabic strong) becomes AN. Track last strong.
    let mut cls = classes.clone();
    let mut last_strong: Option<Bidi> = None;
    for i in 0..cls.len() {
        match cls[i] {
            Bidi::L | Bidi::R => last_strong = Some(cls[i]),
            Bidi::En if last_strong == Some(Bidi::R) => {
                // Only Arabic-strong triggers AN in full UAX#9; Hebrew
                // keeps EN. Distinguish by the strong char's block.
                let strong_is_arabic = (0..i).rev().any(|j| {
                    bidi_class(chars[j]) == Bidi::R
                        && matches!(chars[j] as u32, 0x600..=0x6FF | 0xFB50..=0xFEFF)
                });
                if strong_is_arabic {
                    cls[i] = Bidi::An;
                }
            }
            _ => {}
        }
    }
    // W4/W5: single CS/ES between numbers joins them; ET adjacent to EN.
    for i in 0..cls.len() {
        if cls[i] == Bidi::Cs
            && i > 0
            && i + 1 < cls.len()
            && cls[i - 1] == cls[i + 1]
            && matches!(cls[i - 1], Bidi::En | Bidi::An)
        {
            cls[i] = cls[i - 1];
        }
    }
    for i in 0..cls.len() {
        if cls[i] == Bidi::Et
            && ((i > 0 && cls[i - 1] == Bidi::En) || (i + 1 < cls.len() && cls[i + 1] == Bidi::En))
        {
            cls[i] = Bidi::En;
        }
    }
    // Levels for strong/weak types (I1/I2).
    let mut levels: Vec<Option<u8>> = cls
        .iter()
        .map(|k| match k {
            Bidi::L => Some(if para_rtl { 2 } else { 0 }),
            Bidi::R => Some(1),
            Bidi::En | Bidi::An => Some(2),
            _ => None,
        })
        .collect();
    // EN/AN in a pure LTR paragraph with no RTL stays level 0 visually:
    // demote when paragraph is LTR and no R present at all.
    if !para_rtl && !cls.contains(&Bidi::R) {
        for (i, k) in cls.iter().enumerate() {
            if matches!(k, Bidi::En | Bidi::An) {
                levels[i] = Some(0);
            }
        }
    }
    // N1/N2: neutral runs take surrounding level if equal (numbers count
    // as R for this rule), else the paragraph embedding direction.
    let mut i = 0;
    while i < cls.len() {
        if levels[i].is_some() {
            i += 1;
            continue;
        }
        let start = i;
        while i < cls.len() && levels[i].is_none() {
            i += 1;
        }
        let before = if start == 0 {
            base
        } else {
            levels[start - 1].unwrap_or(base)
        };
        let after = if i >= cls.len() {
            base
        } else {
            levels[i].unwrap_or(base)
        };
        let lvl = if before == after { before } else { base };
        for l in levels.iter_mut().take(i).skip(start) {
            *l = Some(lvl);
        }
    }
    levels.into_iter().map(|l| l.unwrap_or(base)).collect()
}

// ------------------------------------------------------------- Indic / Thai
/// Pre-base matras that render before their consonant cluster.
fn is_pre_base_matra(c: char) -> bool {
    matches!(c as u32,
        0x93F          // Devanagari i
        | 0x9BF | 0x9C7 | 0x9C8        // Bengali i, e, ai
        | 0xA3F                         // Gurmukhi i
        | 0xABE | 0xAC9                 // Gujarati e, candra o (pre-base part)
        | 0xB47 | 0xB48                 // Odia e, ai
        | 0xBC6 | 0xBC7 | 0xBC8         // Tamil e, ee, ai
        | 0xC46 | 0xC47 | 0xC48         // Telugu e, ee, ai (above-base, reorder safe)
        | 0xCC6 | 0xCC7 | 0xCC8         // Kannada e, ee, ai
        | 0xD46 | 0xD47 | 0xD48         // Malayalam e, ee, ai
        | 0xD9A..=0xD9C                 // Sinhala (rare pre-base)
        | 0x0E40..=0x0E44               // Thai preposed vowels เ แ โ ใ ไ
    )
}

fn is_virama(c: char) -> bool {
    matches!(
        c as u32,
        0x94D
            | 0x9CD
            | 0xA4D
            | 0xACD
            | 0xB4D
            | 0xBCD
            | 0xC4D
            | 0xCCD
            | 0xD4D
            | 0xDCA
            | 0x17D1
            | 0x17D3
            | 0x1039
            | 0x103A
    )
}

/// Move each pre-base matra before its consonant cluster
/// (consonant (virama consonant)*). Basic Indic/Thai shaping; full
/// conjunct ligatures need GSUB, which the size budget excludes —
/// clusters render as visible virama forms, never tofu.
fn reorder_indic(chars: &[char]) -> Vec<char> {
    let mut out: Vec<char> = Vec::with_capacity(chars.len());
    for &c in chars {
        if is_pre_base_matra(c) && !out.is_empty() {
            // Find cluster start: walk back over (virama consonant) pairs
            // and combining marks attached to the last consonant.
            let mut start = out.len() - 1;
            while start >= 2 && is_virama(out[start - 1]) {
                start -= 2;
            }
            out.insert(start, c);
        } else {
            out.push(c);
        }
    }
    out
}

/// Logical-order text -> visual-order shaped text for the HUD.
///
/// UAX #9 isolates (LRI U+2066, RLI U+2067, FSI U+2068, PDI U+2069)
/// are honoured: the isolated segment is shaped/reordered with its
/// own direction (FSI = first strong inside) and enters the outer
/// paragraph as ONE neutral atomic cluster, so its direction cannot
/// leak into neighbours (BD13/X10 isolating run sequence). Explicit
/// embeddings/overrides (U+202A..U+202E) and marks stay stripped:
/// they are a spoofing vector and isolates supersede them.
pub fn shape_text(text: &str) -> String {
    let cleaned: Vec<char> = text
        .chars()
        .filter(|c| !matches!(*c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'))
        .collect();
    let mut out = String::new();
    for (pi, para) in cleaned.split(|c| *c == '\n').enumerate() {
        if pi > 0 {
            out.push('\n');
        }
        out.push_str(&shape_para(para, None));
    }
    out
}

/// Shape one paragraph; `forced_rtl` is set for isolate segments.
fn shape_para(para: &[char], forced_rtl: Option<bool>) -> String {
    // Split into plain runs and isolate segments (nesting counted,
    // unmatched PDI dropped, unmatched initiator runs to paragraph end).
    enum Seg {
        Plain(Vec<char>),
        Isolate(bool, Vec<char>),
    }
    let mut segs: Vec<Seg> = Vec::new();
    let mut plain: Vec<char> = Vec::new();
    let mut i = 0;
    while i < para.len() {
        let c = para[i];
        if matches!(c, '\u{2066}' | '\u{2067}' | '\u{2068}') {
            if !plain.is_empty() {
                segs.push(Seg::Plain(std::mem::take(&mut plain)));
            }
            let mut depth = 1usize;
            let mut j = i + 1;
            while j < para.len() && depth > 0 {
                match para[j] {
                    '\u{2066}' | '\u{2067}' | '\u{2068}' => depth += 1,
                    '\u{2069}' => depth -= 1,
                    _ => {}
                }
                if depth > 0 {
                    j += 1;
                }
            }
            let inner = &para[i + 1..j.min(para.len())];
            let rtl = match c {
                '\u{2066}' => false,
                '\u{2067}' => true,
                _ => inner
                    .iter()
                    .map(|&ch| bidi_class(ch))
                    .find(|k| matches!(k, Bidi::L | Bidi::R))
                    .map(|k| k == Bidi::R)
                    .unwrap_or(false),
            };
            segs.push(Seg::Isolate(rtl, inner.to_vec()));
            i = if j < para.len() { j + 1 } else { j };
        } else if c == '\u{2069}' {
            i += 1; // unmatched PDI: dropped
        } else {
            plain.push(c);
            i += 1;
        }
    }
    if !plain.is_empty() {
        segs.push(Seg::Plain(plain));
    }
    // Clusters: (chars, atomic). Isolate = one atomic neutral cluster
    // whose inner visual order is already final (no outer mirroring).
    let mut clusters: Vec<(Vec<char>, bool)> = Vec::new();
    for seg in segs {
        match seg {
            Seg::Plain(run) => {
                let shaped = shape_arabic(&run);
                for c in reorder_indic(&shaped) {
                    if (is_diacritic(c)
                        || matches!(c as u32, 0x900..=0x902 | 0x93A..=0x94F | 0x951..=0x957
                            | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E))
                        && let Some((last, false)) = clusters.last_mut()
                    {
                        last.push(c);
                        continue;
                    }
                    clusters.push((vec![c], false));
                }
            }
            Seg::Isolate(rtl, inner) => {
                let visual: Vec<char> = shape_para(&inner, Some(rtl)).chars().collect();
                if !visual.is_empty() {
                    clusters.push((visual, true));
                }
            }
        }
    }
    // Outer bidi runs on cluster heads; an isolate head is a neutral
    // placeholder (U+FFFC, class ON) so neighbours resolve around it.
    let heads: Vec<char> = clusters
        .iter()
        .map(|(cl, atomic)| if *atomic { '\u{FFFC}' } else { cl[0] })
        .collect();
    let levels = bidi_levels(&heads, forced_rtl);
    let perm = bidi_permutation(&heads, forced_rtl);
    let mut out = String::new();
    for idx in perm {
        let (cl, atomic) = &clusters[idx];
        for (j, &c) in cl.iter().enumerate() {
            out.push(if j == 0 && !atomic && levels[idx] % 2 == 1 {
                mirror(c)
            } else {
                c
            });
        }
    }
    out
}

/// Permutation that `bidi_reorder` applies, as indices.
fn bidi_permutation(chars: &[char], forced_rtl: Option<bool>) -> Vec<usize> {
    let levels = bidi_levels(chars, forced_rtl);
    let mut idx: Vec<usize> = (0..chars.len()).collect();
    if idx.is_empty() {
        return idx;
    }
    let max = *levels.iter().max().unwrap_or(&0);
    if let Some(min_odd) = levels.iter().copied().filter(|l| l % 2 == 1).min() {
        for lvl in (min_odd..=max).rev() {
            let mut i = 0;
            while i < idx.len() {
                if levels[idx[i]] >= lvl {
                    let start = i;
                    while i < idx.len() && levels[idx[i]] >= lvl {
                        i += 1;
                    }
                    idx[start..i].reverse();
                } else {
                    i += 1;
                }
            }
        }
    }
    idx
}

/// Callout label with leader line, anchored at a projected 3D point.
/// `rtl` right-aligns the label box. Returns items in draw order.
pub fn callout_items(
    anchor: [f32; 2],
    label: &str,
    rtl: bool,
    measure: impl Fn(&str, f32) -> f32,
    panel: [f32; 4],
    ink: [f32; 4],
    accent: [f32; 4],
) -> Vec<HudItem> {
    let size = 12.5;
    let tw = measure(label, size);
    let (bw, bh) = (tw + 16.0, 24.0);
    let bx = if rtl {
        anchor[0] - 18.0 - bw
    } else {
        anchor[0] + 18.0
    };
    let by = anchor[1] - bh - 14.0;
    let edge_x = if rtl { bx + bw } else { bx };
    vec![
        HudItem::Polygon {
            points: vec![anchor, [edge_x, by + bh - 2.0], [edge_x, by + bh + 2.0]],
            color: accent,
        },
        HudItem::Rect {
            x: bx,
            y: by,
            w: bw,
            h: bh,
            color: panel,
        },
        HudItem::Rect {
            x: anchor[0] - 3.0,
            y: anchor[1] - 3.0,
            w: 6.0,
            h: 6.0,
            color: accent,
        },
        HudItem::Text {
            x: bx + 8.0,
            y: by + 5.0,
            size,
            color: ink,
            text: label.into(),
        },
    ]
}

// Manual Pod/Zeroable (round 12: drops bytemuck_derive proc-macro;
// all fields are plain numeric arrays, repr(C), no padding).
unsafe impl bytemuck::Zeroable for HudVertex {}
unsafe impl bytemuck::Pod for HudVertex {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin_subset_covers_combining_marks_yoruba() {
        // Regression: yo UI strings use U+0300/U+0301 combining marks;
        // the Latin subset + raster ranges must include them (no tofu).
        let (bytes, ranges) = FONTS[0];
        assert!(ranges.iter().any(|&(lo, hi)| lo <= 0x300 && 0x301 <= hi));
        let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
            .expect("latin subset parses");
        assert_ne!(font.lookup_glyph_index('\u{300}'), 0);
        assert_ne!(font.lookup_glyph_index('\u{301}'), 0);
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn indic_gsub_conjunct_ligatures_parse() {
        // क्ष = ka + virama + ssa must be a GSUB ligature in the
        // Devanagari pack (akhn/half retained), not visible virama.
        let (bytes, _) = script_font_pack("Devanagari").unwrap();
        let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
            .expect("devanagari pack parses");
        let seq: Vec<u16> = ['\u{915}', '\u{94D}', '\u{937}']
            .iter()
            .map(|c| font.lookup_glyph_index(*c))
            .collect();
        assert!(seq.iter().all(|g| *g != 0));
        let ligs = gsub_ligatures(bytes);
        assert!(ligs.len() >= 100, "ligatures: {}", ligs.len());
        assert!(
            ligs.iter().any(|(s, _)| *s == seq),
            "ksha conjunct missing from {} ligatures",
            ligs.len()
        );
        // Malformed input fails closed, never panics.
        assert!(gsub_ligatures(&[]).is_empty());
        assert!(gsub_ligatures(&[0u8; 64]).is_empty());
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn gpos_kern_and_mark_parse_from_packs() {
        // Round 88: packs retain kern/mark/mkmk; native GPOS engine
        // must extract real pair kerns and mark attachments.
        let mut total_kern = 0usize;
        let mut total_mark = 0usize;
        for script in ["Arabic", "Devanagari", "Thai", "Hebrew"] {
            let (bytes, ranges) = script_font_pack(script).unwrap();
            let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
                .expect("pack parses");
            let gid_char: HashMap<u16, char> = ranges
                .iter()
                .flat_map(|&(lo, hi)| lo..=hi)
                .filter_map(char::from_u32)
                .filter_map(|ch| {
                    let gid = font.lookup_glyph_index(ch);
                    (gid != 0).then_some((gid, ch))
                })
                .collect();
            let (kern, _single, mark, _cursive) = gpos_positioning(bytes, &gid_char);
            total_kern += kern.len();
            total_mark += mark.len();
        }
        assert!(total_kern > 100, "kern pairs: {total_kern}");
        assert!(total_mark > 100, "mark attachments: {total_mark}");
        assert!(gpos_positioning(&[], &HashMap::new()).0.is_empty());
        assert!(gpos_positioning(&[0u8; 64], &HashMap::new()).2.is_empty());
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn contextual_gsub_gpos_parse_and_apply() {
        // Round 89: packs carry GPOS type 8 (Arabic/Indic/Khmer/
        // Myanmar) and GSUB type 5 + direct type 2 (Sinhala); the
        // native contextual engine must extract real rules.
        let mut total_rules = 0usize;
        let mut total_actions = 0usize;
        for script in ["Arabic", "Devanagari", "Sinhala", "Khmer", "Myanmar"] {
            let (bytes, ranges) = script_font_pack(script).unwrap();
            let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
                .expect("pack parses");
            let gid_char: HashMap<u16, char> = ranges
                .iter()
                .flat_map(|&(lo, hi)| lo..=hi)
                .filter_map(char::from_u32)
                .filter_map(|ch| {
                    let gid = font.lookup_glyph_index(ch);
                    (gid != 0).then_some((gid, ch))
                })
                .collect();
            let (_, _, mark, _) = gpos_positioning(bytes, &gid_char);
            let (rules, _outputs) = contextual_rules(bytes, &gid_char, &mark);
            total_rules += rules.len();
            total_actions += rules.iter().map(|r| r.actions.len()).sum::<usize>();
        }
        assert!(total_rules >= 20, "contextual rules: {total_rules}");
        assert!(total_actions >= 20, "contextual actions: {total_actions}");
        assert!(
            contextual_rules(&[], &HashMap::new(), &HashMap::new())
                .0
                .is_empty()
        );
        assert!(
            contextual_rules(&[0u8; 64], &HashMap::new(), &HashMap::new())
                .0
                .is_empty()
        );
        // Synthetic chaining rule: b -> sentinel only between a and c;
        // GPOS single adjustment only in the same context.
        let sentinel = '\u{E000}';
        let rules = vec![ContextRule {
            backtrack: vec![vec!['a']],
            input: vec![vec!['b']],
            lookahead: vec![vec!['c']],
            actions: vec![
                ContextAction::Substitute {
                    index: 0,
                    from: 'b',
                    to_gid: 42,
                },
                ContextAction::Single {
                    index: 0,
                    from: Some('b'),
                    adj: (1.0, 2.0, 3.0),
                },
            ],
            reverse: false,
        }];
        let sentinels: HashMap<u16, char> = [(42, sentinel)].into_iter().collect();
        assert_eq!(
            apply_contextual_subs("abc", &rules, &sentinels),
            "a\u{E000}c"
        );
        assert_eq!(apply_contextual_subs("xbc", &rules, &sentinels), "xbc");
        assert_eq!(apply_contextual_subs("abx", &rules, &sentinels), "abx");
        let chars: Vec<char> = "abc".chars().collect();
        let (adj, pair, mark) = contextual_adjustments(&chars, &rules);
        assert_eq!(adj[1], (1.0, 2.0, 3.0));
        assert_eq!(pair[1], 0.0);
        assert!(mark[1].is_none());
        let chars: Vec<char> = "xbc".chars().collect();
        let (adj, _, _) = contextual_adjustments(&chars, &rules);
        assert_eq!(adj[1], (0.0, 0.0, 0.0));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn cursive_gpos_type3_parse_and_layout() {
        // Round 90: Sinhala pack carries GPOS type 3 — entry anchors
        // on encoded consonants, exit anchors on unencoded ligature
        // glyphs; Kannada has exit-only anchors (no entry side).
        let (bytes, ranges) = script_font_pack("Sinhala").unwrap();
        let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
            .expect("pack parses");
        let gid_char: HashMap<u16, char> = ranges
            .iter()
            .flat_map(|&(lo, hi)| lo..=hi)
            .filter_map(char::from_u32)
            .filter_map(|ch| {
                let gid = font.lookup_glyph_index(ch);
                (gid != 0).then_some((gid, ch))
            })
            .collect();
        let (_, _, _, cursive) = gpos_positioning(bytes, &gid_char);
        let entries = cursive.iter().filter(|(_, a)| a.0.is_some()).count();
        let exits = cursive.iter().filter(|(_, a)| a.1.is_some()).count();
        assert_eq!(entries, 42, "sinhala entry anchors");
        assert_eq!(exits, 41, "sinhala exit anchors");
        // Every exit glyph is a GSUB ligature glyph (sentinel path).
        let lig_gids: std::collections::HashSet<u16> =
            gsub_ligatures(bytes).iter().map(|(_, g)| *g).collect();
        assert!(
            cursive
                .iter()
                .filter(|(_, a)| a.1.is_some())
                .all(|(gid, _)| lig_gids.contains(gid)),
            "exit anchors on ligature glyphs"
        );
        let (kbytes, kranges) = script_font_pack("Kannada").unwrap();
        let kfont = fontdue::Font::from_bytes(kbytes, fontdue::FontSettings::default())
            .expect("pack parses");
        let kgid_char: HashMap<u16, char> = kranges
            .iter()
            .flat_map(|&(lo, hi)| lo..=hi)
            .filter_map(char::from_u32)
            .filter_map(|ch| {
                let gid = kfont.lookup_glyph_index(ch);
                (gid != 0).then_some((gid, ch))
            })
            .collect();
        let (_, _, _, kcursive) = gpos_positioning(kbytes, &kgid_char);
        assert_eq!(kcursive.len(), 4, "kannada cursive glyphs");
        assert!(kcursive.iter().all(|(_, a)| a.0.is_none() && a.1.is_some()));
        // Malformed input fails closed.
        assert!(gpos_positioning(&[], &HashMap::new()).3.is_empty());
        assert!(gpos_positioning(&[0u8; 64], &HashMap::new()).3.is_empty());
        // Synthetic chain a-b-c: entry/exit x and cumulative y.
        let map: Vec<(char, CursiveAnchors)> = vec![
            ('a', (None, Some((10.0, 2.0)))),
            ('b', (Some((3.0, 0.5)), Some((12.0, 4.0)))),
            ('c', (Some((2.0, 1.0)), None)),
        ];
        let chars: Vec<char> = "abc".chars().collect();
        let layout = cursive_layout(&chars, &map);
        assert_eq!(layout[0], (0.0, Some(10.0), 0.0));
        assert_eq!(layout[1], (3.0, Some(12.0), 1.5));
        assert_eq!(layout[2], (2.0, None, 4.5));
        // Broken chain resets y and entry.
        let chars: Vec<char> = "axc".chars().collect();
        let layout = cursive_layout(&chars, &map);
        assert_eq!(layout[0], (0.0, None, 0.0));
        assert_eq!(layout[2], (0.0, None, 0.0));
        // Empty map: no allocation, no adjustments.
        assert!(cursive_layout(&chars, &[]).is_empty());
    }

    #[test]
    fn ltr_passes_through() {
        assert_eq!(shape_text("Step 1/7 — fan"), "Step 1/7 — fan");
    }

    #[test]
    fn persian_shapes_and_reverses() {
        // سلام: seen initial, lam-alef final ligature, meem isolated;
        // visual order is the reverse of logical.
        let shaped: Vec<char> = shape_text("سلام").chars().collect();
        assert_eq!(shaped, vec!['\u{FEE1}', '\u{FEFC}', '\u{FEB3}']);
        // پخش (Play): peh initial, khah medial, sheen final.
        let play: Vec<char> = shape_text("پخش").chars().collect();
        assert_eq!(play, vec!['\u{FEB6}', '\u{FEA8}', '\u{FB58}']);
    }

    #[test]
    fn zwnj_breaks_joining() {
        // می‌شود with ZWNJ: ye must not join to sheen.
        let shaped = shape_text("می‌شود");
        assert!(!shaped.contains('\u{200C}'));
        assert!(shaped.contains('\u{FBFD}') || shaped.contains('\u{FBFC}'));
    }

    #[test]
    fn digits_keep_order_inside_rtl() {
        let shaped = shape_text("گام 12");
        assert!(shaped.starts_with("12"), "visual: {shaped:?}");
    }

    #[test]
    fn persian_digits_keep_order_inside_rtl() {
        // Audit: U+06F1 U+06F2 must stay ۱۲, never reverse to ۲۱.
        let shaped = shape_text("گام ۱۲");
        assert!(shaped.starts_with("۱۲"), "visual: {shaped:?}");
        let shaped = shape_text("ساعت ۱۲:۳۰");
        assert!(shaped.contains("۱۲:۳۰"), "visual: {shaped:?}");
    }

    #[test]
    fn bidi_mixed_fa_en_digits_brackets() {
        // fa paragraph with embedded English + digits + brackets:
        // visual order starts with the fa run's end, brackets mirror.
        let v = shape_text("درس (Rust) گام 12");
        assert!(v.contains("(Rust)"), "visual: {v:?}");
        assert!(v.contains("12"), "visual: {v:?}");
        // LTR paragraph with embedded fa: fa run reversed internally,
        // English stays in place.
        let v = shape_text("Step سلام done");
        assert!(v.starts_with("Step "), "visual: {v:?}");
        assert!(v.ends_with(" done"), "visual: {v:?}");
        // Neutral between RTL runs resolves RTL; trailing neutral in
        // RTL paragraph goes to the left end.
        let v = shape_text("سلام!");
        assert!(v.starts_with('!'), "visual: {v:?}");
        // Hebrew + digits: digits keep order, sit left of Hebrew run end.
        let v = shape_text("שלום 12");
        assert!(v.starts_with("12"), "visual: {v:?}");
        // Percent terminator joins number; in RTL it renders left of
        // the digits (correct UAX#9 visual order).
        let v = shape_text("نرخ 70%");
        assert!(v.contains("%70"), "visual: {v:?}");
        // Bidi controls stripped (anti-spoofing).
        assert!(!shape_text("a\u{202e}b").contains('\u{202e}'));
    }

    #[test]
    fn bidi_isolates_honoured_not_stripped() {
        // FSI..PDI: the Arabic name is one neutral atom outside, so
        // ": 3" stays with the English sentence (UAX#9 BD13/X10).
        let v = shape_text("Order by \u{2068}محمد\u{2069}: 3 items");
        assert!(v.starts_with("Order by "), "visual: {v:?}");
        assert!(v.ends_with(": 3 items"), "visual: {v:?}");
        assert!(!v.contains('\u{2068}') && !v.contains('\u{2069}'));
        // LRI inside a Persian paragraph keeps "Rust 12" contiguous LTR.
        let v = shape_text("درس \u{2066}Rust 12\u{2069} گام");
        assert!(v.contains("Rust 12"), "visual: {v:?}");
        // RLI forces RTL segment: digits sit left of the fa run.
        let v = shape_text("x \u{2067}سلام 12\u{2069} y");
        assert!(v.contains("12"), "visual: {v:?}");
        assert!(v.starts_with("x ") && v.ends_with(" y"), "visual: {v:?}");
        // Nested isolates + unmatched PDI/initiator never panic/leak.
        let v = shape_text("a\u{2068}b\u{2066}سلام\u{2069}c\u{2069}d\u{2069}e\u{2066}f");
        assert!(
            !v.contains('\u{2066}') && !v.contains('\u{2069}'),
            "visual: {v:?}"
        );
        // Overrides still stripped (anti-spoofing).
        assert!(!shape_text("a\u{202e}b").contains('\u{202e}'));
    }

    #[test]
    fn urdu_pashto_joining_forms() {
        // بڑا (ur): beh initial, rreh final, alef isolated -> visual rev.
        let v: Vec<char> = shape_text("بڑا").chars().collect();
        assert_eq!(v, vec!['\u{FE8D}', '\u{FB8D}', '\u{FE91}']);
        // ٹھیک (ur): tteh initial, heh doachashmee medial, keheh final.
        let v = shape_text("ٹھیک");
        assert!(v.contains('\u{FB68}'), "visual: {v:?}");
        assert!(v.contains('\u{FBAD}'), "visual: {v:?}");
        // ې (ps e) joins both sides: بېب medial form FBE7 present.
        let v = shape_text("بېب");
        assert!(v.contains('\u{FBE7}'), "visual: {v:?}");
        // ہ (ur heh goal) initial form FBA8 in ہم.
        let v = shape_text("ہم");
        assert!(v.contains('\u{FBA8}'), "visual: {v:?}");
        // ے (ur yeh barree) final form FBAF in ہے.
        let v = shape_text("ہے");
        assert!(v.contains('\u{FBAF}'), "visual: {v:?}");
    }

    #[test]
    fn indic_prebase_matra_and_thai() {
        // कि = ka + i-matra -> visual i before ka.
        assert_eq!(shape_text("कि"), "\u{93F}\u{915}");
        // क्षि cluster: ka virama ssa i -> i before whole cluster.
        let v = shape_text("क्षि");
        assert!(v.starts_with('\u{93F}'), "visual: {v:?}");
        // Thai เก: preposed vowel already logical-first in Unicode;
        // shaping must not corrupt it.
        assert_eq!(shape_text("เก"), "เก");
        // Bengali কি reorders too.
        assert_eq!(shape_text("কি"), "\u{9BF}\u{995}");
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn cjk_packs_parse_and_rasterize_cff() {
        // Round 91: exact-charset CFF packs replace device-font-only
        // Han/Japanese/Hangul; fontdue must parse + rasterize them.
        for (script, probe) in [("Han", '中'), ("Japanese", 'あ'), ("Hangul", '한')] {
            let (bytes, ranges) = script_font_pack(script).unwrap();
            assert!(bytes.len() <= 80_500, "{script} pack {} bytes", bytes.len());
            assert_eq!(script_ranges(script), Some(ranges));
            let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
                .expect("cjk pack parses");
            assert_ne!(font.lookup_glyph_index(probe), 0, "{script} probe");
            let (m, bitmap) = font.rasterize(probe, ATLAS_PX);
            assert!(m.width > 0 && m.height > 0 && bitmap.iter().any(|a| *a > 0));
            let covered = ranges
                .iter()
                .flat_map(|&(lo, hi)| lo..=hi)
                .filter_map(char::from_u32)
                .filter(|ch| font.lookup_glyph_index(*ch) != 0)
                .count();
            assert!(covered >= 100, "{script} covered glyphs: {covered}");
        }
    }

    #[test]
    fn atlas_estimate_bounds() {
        let (need, cap) = atlas_estimate(100);
        assert!(need < cap);
        let (need, cap) = atlas_estimate(100_000);
        assert!(need > cap);
        assert!(!script_uses_device_font("Han"));
        assert!(!script_uses_device_font("Thai"));
    }

    #[test]
    fn hebrew_reverses_without_forms() {
        assert_eq!(shape_text("שלום"), "םולש");
    }
}
