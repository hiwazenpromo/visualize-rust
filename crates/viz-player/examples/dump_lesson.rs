//! Print a built-in lesson manifest (pretty JSON) — used to seed
//! lessons/<slug>/lesson.json from the golden/built-in lessons.
//! Usage: cargo run -p viz-player --example dump_lesson -- lru-cache
fn main() {
    let slug = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "lru-cache".into());
    let lesson = match slug.as_str() {
        "lru-cache" => viz_player::lru::lru_lesson(),
        "turbofan" => viz_player::turbofan::turbofan_lesson(),
        other => {
            eprintln!("unknown built-in lesson '{other}'");
            std::process::exit(1);
        }
    };
    let json = viz_core::manifest::lesson_to_json(&lesson);
    print!(
        "{}",
        viz_core::manifest::pretty_json(&json).expect("pretty")
    );
}
