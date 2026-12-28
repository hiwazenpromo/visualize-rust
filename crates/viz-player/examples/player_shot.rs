//! P2 gate proof: headless player UI composite (scene + native HUD chrome),
//! light + dark, phone-portrait aspect. Usage:
//! cargo run -p viz-player --example player_shot -- [out_dir]
use viz_player::Player;
use viz_player::turbofan::{TurbofanModel, turbofan_lesson};
use viz_render::{Camera, Renderer, Theme, apply_turbofan_params, demo_turbofan};

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "shots".into());
    std::fs::create_dir_all(&out).expect("create out dir");
    let renderer = viz_render::block_on(Renderer::new_headless(false))
        .or_else(|_| viz_render::block_on(Renderer::new_headless(true)))
        .expect("wgpu adapter");
    println!("adapter: {}", renderer.adapter_name);
    let (w, h) = (540u32, 960u32);
    for (name, theme) in [("light", Theme::Light), ("dark", Theme::Dark)] {
        let mut player = Player::new(turbofan_lesson());
        player.theme = theme;
        player.step = 3;
        player.challenge_open = true;
        let model = TurbofanModel;
        let mut scene = demo_turbofan(8.0);
        apply_turbofan_params(&mut scene, &player.outputs(&model));
        let items = player.hud_chrome(&model, w as f32, h as f32);
        let rgba = renderer.render_rgba_hud(&scene, &Camera::default(), theme, 0.5, w, h, &items);
        let buf = viz_render::encode_png_rgba(w, h, &rgba);
        let path = format!("{out}/player-{name}.png");
        std::fs::write(&path, &buf).expect("write png");
        println!("{path}: {} bytes", buf.len());
    }
}
