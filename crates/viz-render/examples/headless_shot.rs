//! P1 gate proof: render the demo turbofan headless, light + dark, to PNG.
//! Usage: cargo run -p viz-render --example headless_shot -- [out_dir]
use viz_render::{Camera, Renderer, Theme, demo_turbofan};

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "shots".into());
    std::fs::create_dir_all(&out).expect("create out dir");
    let renderer = viz_render::block_on(Renderer::new_headless(false))
        .or_else(|_| viz_render::block_on(Renderer::new_headless(true)))
        .expect("wgpu adapter (install mesa-vulkan-drivers / libegl1 for software rendering)");
    println!("adapter: {}", renderer.adapter_name);
    let scene = demo_turbofan(8.0);
    for (name, theme) in [("light", Theme::Light), ("dark", Theme::Dark)] {
        let png = renderer.render_png(&scene, &Camera::default(), theme, 0.5, 960, 600);
        let path = format!("{out}/turbofan-{name}.png");
        std::fs::write(&path, &png).expect("write png");
        println!("{path}: {} bytes", png.len());
    }
}
