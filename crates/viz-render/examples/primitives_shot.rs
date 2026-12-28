//! Combined primitives scene, rendered headless: globe + markers,
//! draped cloth, poked tissue membrane, mid-unfold box, and a biconvex
//! lens with Snell-traced rays (as ribbons). Proves the drawing /
//! unfold / primitives engines feed the existing Renderer API with no
//! renderer changes. Meshes are offset on the CPU because DrawItem's
//! model matrix type (viz_render::math::Mat4);
//! a cloned demo item supplies the identity transform.
//!
//! Usage: cargo run -p viz-render --example primitives_shot -- [out_dir]

use viz_geometry::Mesh;
use viz_geometry::drawing::{Vec2, stroke_to_ribbon};
use viz_geometry::primitives::{Cloth, Lens, Tissue, globe_mesh, marker_mesh, parallel_rays};
use viz_geometry::unfold::unfold_box;
use viz_render::{
    Camera, ClayMaterial, DrawItem, DrawKind, Renderer, Scene, Theme, demo_turbofan, tokens,
};

fn translated(mut mesh: Mesh, dx: f32, dy: f32, dz: f32) -> Mesh {
    for v in &mut mesh.vertices {
        v.pos.0 += dx;
        v.pos.1 += dy;
        v.pos.2 += dz;
    }
    mesh
}

fn scaled(mut mesh: Mesh, s: f32) -> Mesh {
    for v in &mut mesh.vertices {
        v.pos.0 *= s;
        v.pos.1 *= s;
        v.pos.2 *= s;
    }
    mesh
}

fn build_scene() -> Scene {
    // Template item carries the identity model matrix.
    let template = demo_turbofan(8.0).items.into_iter().next().unwrap();
    let mut scene = Scene::default();
    let mut push = |mesh: Mesh, color: u32, kind: DrawKind| {
        scene.items.push(DrawItem {
            mesh,
            material: ClayMaterial::clay(color),
            kind,
            ..template.clone()
        });
    };

    // Globe (left) with two surface markers.
    push(
        translated(globe_mesh(1.05, 36, 72), -2.7, 0.75, -0.7),
        tokens::COBALT,
        DrawKind::Solid,
    );
    for (lat, lon) in [(35.0, 51.0), (-20.0, -40.0), (0.0, 100.0)] {
        push(
            translated(marker_mesh(lat, lon, 1.05, 0.09), -2.7, 0.75, -0.7),
            tokens::ORANGE,
            DrawKind::Solid,
        );
    }

    // Cloth (center): pinned back edge, draped by 2 simulated seconds.
    let mut cloth = Cloth::new(24, 24, 2.3, 1.9);
    cloth.wind = viz_geometry::Vec3(0.6, 0.0, 0.4);
    for _ in 0..120 {
        cloth.step(1.0 / 60.0);
    }
    push(
        translated(cloth.mesh(), 0.1, 1.35, 0.5),
        tokens::TEAL,
        DrawKind::Solid,
    );

    // Tissue membrane (right): poked, caught mid-oscillation.
    let mut tissue = Tissue::new(28, 28, 2.1, 2.1);
    tissue.poke(0.5, 0.5, 0.45);
    for _ in 0..7 {
        tissue.step(1.0 / 60.0);
    }
    push(
        translated(tissue.mesh(), 3.0, 0.35, -1.1),
        tokens::GOLD,
        DrawKind::Solid,
    );

    // Box mid-unfold (front right), net opening toward the viewer.
    push(
        translated(
            scaled(unfold_box(1.1, 1.1, 1.1, 0.65), 0.85),
            2.5,
            -1.55,
            1.1,
        ),
        tokens::CLAY_MID,
        DrawKind::Solid,
    );

    // Lens + converging rays (front left). Rays are XY-plane polylines,
    // so the drawing engine's ribbon turns them into renderable strips.
    let lens = Lens::new(2.0, 0.42, 0.85, 1.5);
    push(
        translated(lens.mesh(64, 16), -2.45, -1.45, 1.0),
        tokens::CLAY_LIGHT,
        DrawKind::Solid,
    );
    for ray in parallel_rays(&lens, 5, -1.9, 2.6) {
        let pts: Vec<Vec2> = ray.iter().map(|p| Vec2::new(p.0, p.1)).collect();
        push(
            translated(stroke_to_ribbon(&pts, 0.045), -2.45, -1.45, 1.02),
            tokens::EMBER,
            DrawKind::Solid,
        );
    }

    scene
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "shots".into());
    std::fs::create_dir_all(&out).expect("create out dir");
    let renderer = viz_render::block_on(Renderer::new_headless(false))
        .or_else(|_| viz_render::block_on(Renderer::new_headless(true)))
        .expect("wgpu adapter (install mesa-vulkan-drivers / libegl1 for software rendering)");
    println!("adapter: {}", renderer.adapter_name);
    let scene = build_scene();
    println!(
        "scene: {} items, {} triangles",
        scene.items.len(),
        scene
            .items
            .iter()
            .map(|i| i.mesh.triangle_count())
            .sum::<usize>()
    );
    for (name, theme) in [("light", Theme::Light), ("dark", Theme::Dark)] {
        let png = renderer.render_png(&scene, &Camera::default(), theme, 0.5, 960, 600);
        let path = format!("{out}/primitives-{name}.png");
        std::fs::write(&path, &png).expect("write png");
        println!("{path}: {} bytes", png.len());
    }
}
