//! P3 gate proof: pack viz-web WASM + generated glue into one offline HTML.
//! Usage: pack_single_html <viz_web_bg.wasm> <viz_web.js> <out.html>
use viz_compiler::LessonPackage;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (wasm_path, glue_path, out) = (&args[1], &args[2], &args[3]);
    let pkg = LessonPackage {
        title: "How a jet engine works".into(),
        slug: "turbofan".into(),
        wasm: std::fs::read(wasm_path).expect("read wasm"),
        glue_js: std::fs::read_to_string(glue_path).expect("read glue"),
        manifest_json: "{\"slug\":\"turbofan\",\"engine\":\"spatial\",\"mode\":\"studio\"}".into(),
        font_payload: None,
        voice_payload: None,
    };
    let html = pkg.to_single_html();
    std::fs::write(out, &html).expect("write html");
    println!("wasm {} bytes sha256 {}", pkg.wasm.len(), pkg.digest());
    println!("{out}: {} bytes single-file HTML", html.len());
}
