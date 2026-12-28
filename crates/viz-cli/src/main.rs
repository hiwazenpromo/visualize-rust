//! visualize — CLI for Visualize-Rust. Replaces the original's 74 Node
//! scripts (12,538 lines .mjs) with one native Rust binary:
//! route / new / build / check / review / publish / version.
//!
//! A lesson is a directory with `lesson.json` (manifest), `model.rs`,
//! `scene.rs` and `.sources/`. `build` compiles the shared viz-web player
//! to WASM and packs lesson + player into ONE offline HTML file inside
//! the 1.5 MB phone budget; viz-web parses the embedded manifest at
//! runtime, so every lesson ships the same battle-tested player.

use viz_cli::{codemap, ingest, mcp, voice};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use viz_core::manifest::{lesson_from_json, lesson_to_json, pretty_json};
use viz_core::{
    Challenge, Claim, Control, Engine, Evidence, GraphEdge, GraphNode, GraphScene, Lesson, Mode,
    Step, Telemetry,
};

const PHONE_BUDGET: usize = 1_572_864; // 1.5 MB, enforced in CI and here

const HELP: &str = "\
visualize — Visualize-Rust lesson toolchain

USAGE:
  visualize route \"<topic>\"                 pick one of 8 engines for a topic
  visualize new <slug> --engine spatial|diagram|drawing|iso|unfold|graph|codemap|simulation [--topic \"...\"]
  visualize build <lesson-dir> [--out <file-or-dir>]
  visualize check <lesson-dir|lesson.html> [--shots <dir>]
  visualize review <lesson-dir>
  visualize publish <lesson.html>... [--docs docs]
  visualize ingest <file> [--lang fa-IR] [--engine auto|<one of 8 engines>]
  visualize voice <lesson-dir> [--lang fa|en] [--rate auto|16000|8000] [--budget-kb 350] [--speed 1.0]
  visualize voice-import <lesson-dir> <opus-dir> [--budget-kb 350]
  visualize codemap <repo-dir> [--out dir]   codebase PR map -> lesson scaffold
  visualize langs                           list the 50 supported languages
  visualize mcp                             MCP stdio server (125 tools)
  visualize usage                           usage accounting summary
  visualize export-svg <lesson-dir>         export lesson as SVG
  visualize version

A lesson dir holds lesson.json + model.rs + scene.rs + .sources/.
build packs one offline HTML (≤1.5 MB phone budget); check runs the
gates (validation, 28 evidence gates, CSP, size, external refs, screenshots)
screenshots); review emits the two-verifier packet; publish copies
lessons into the docs/ gallery and regenerates its index.
Run `visualize <command> --help` for per-command help.";

fn cmd_help(cmd: &str) -> String {
    match cmd {
        "route" => "visualize route \"<topic>\"\n  Prints the engine for a topic. Ambiguous topics fail: pass --engine to `new`.".into(),
        "new" => "visualize new <slug> --engine spatial|diagram|drawing|iso|unfold|graph|codemap|simulation [--topic \"...\"] [--lang fa-IR] [--dir lessons]\n  Scaffolds lessons/<slug>/ from templates in one of the 50 languages\n  (see `visualize langs`; fa = Iranian Persian fa-IR). Refuses to overwrite.".into(),
        "voice" => "visualize voice <lesson-dir> [--lang fa|en] [--rate auto|16000|8000] [--budget-kb 350] [--speed 1.0]\n  Generates recorded narration tracks (voice/step-N.wav + voice/manifest.json)\n  with the pure-Rust formant TTS: deterministic, offline, en + fa. Robotic\n  formant quality, not neural; device SpeechSynthesis stays the quality\n  path where a matching voice exists. Embedded (mu-law+deflate+base64) audio must\n  fit the budget inside the 1.5 MB phone file: auto rate drops 16 kHz to\n  8 kHz before failing with the numbers. Lang auto-detects from lesson.json.".into(),
        "voice-import" => "visualize voice-import <lesson-dir> <opus-dir> [--budget-kb 350]\n  Imports pre-rendered neural narration step-N.opus (one per step) into\n  voice/ after Ogg Opus validation (RFC 7845 CRC/duration/bitrate) and\n  embedded-budget check (base85). Timbre path without embedding a TTS\n  model; playback via browser native Opus decoder, ear test is owner's.".into(),
        "codemap" => "visualize codemap <repo-dir> [--out dir]\n  Walks the repo (skips target/node_modules/.git, capped), parses rs/ts/js/py/go\n  imports into a module graph, highlights git-diff changed files, and emits an\n  codemap-engine lesson scaffold (lesson.json + model.rs/scene.rs + codemap.json +\n  pinned .sources excerpts). Default out: lessons/<repo>-codemap. Refuses to\n  overwrite. Resolution is syntactic best-effort, not a compiler.".into(),
        "langs" => "visualize langs\n  Lists the 50 supported languages: code, names, script, RTL, speakers,\n  and whether the phone HUD embeds that script's font subset today.".into(),
        "ingest" => "visualize ingest <file> [--lang fa-IR] [--engine auto|spatial|diagram|drawing|iso|unfold|graph|codemap|simulation] [--dir lessons]\n  Converts educational material (17 formats: txt/md/html/csv/json/pdf/docx/pptx/epub/xlsx/odt/rtf/ods/srt/vtt/ipynb/tex)\n  into a lesson scaffold: detected language, 5-7 steps from the source,\n  evidence claims pinned to the source file hash. A faithful structured\n  draft — refine model/scene for full 3D fidelity, then check/build.".into(),
        "build" => "visualize build <lesson-dir> [--out <file-or-dir>]\n  Compiles viz-web to WASM (opt-level=z), packs one offline HTML with\n  the lesson manifest embedded, fails if over the 1.5 MB phone budget.\n  Needs the Visualize-Rust workspace (cwd inside it, or VISUALIZE_RUST_HOME)\n  and wasm-bindgen CLI on PATH.".into(),
        "check" => "visualize check <lesson-dir|lesson.html> [--shots <dir>]\n  Gates: manifest parse, lesson validation, 28 named evidence gates,\n  model outputs, HTML CSP/size/external-refs/digest/status-bar, headless\n  light+dark screenshots (skipped with a warning if no GPU adapter).".into(),
        "mcp" => "visualize mcp\n  MCP stdio server (JSON-RPC 2.0): 125 tools wrapping route/langs/\n  check/evidence/talk/voice-plan/model-eval/deep-link/registries.\n  Read/plan only; the CLI commands do the writing.".into(),
        "review" => "visualize review <lesson-dir>\n  Writes review-packet.md: lesson summary, claims, gate checklist and\n  the two independent verifier prompts (concept/evidence, visual).".into(),
        "publish" => "visualize publish <lesson.html>... [--docs docs]\n  Copies built lessons into docs/lessons/ and regenerates docs/index.html\n  gallery cards from the embedded manifests.".into(),
        _ => HELP.into(),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        println!("{HELP}");
        return ExitCode::FAILURE;
    };
    if matches!(cmd, "--help" | "-h" | "help") {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let rest = &args[1..];
    if rest.iter().any(|a| a == "--help" || a == "-h") {
        println!("{}", cmd_help(cmd));
        return ExitCode::SUCCESS;
    }
    // Strict argument validation (audit M4): unknown flags, missing flag
    // values and --flag=value are handled explicitly, never silently.
    let flag_spec: &[&str] = match cmd {
        "new" => &["--engine", "--topic", "--lang", "--dir"],
        "ingest" => &["--lang", "--engine", "--dir"],
        "build" => &["--out", "--lang"],
        "check" => &["--shots"],
        "publish" => &["--docs"],
        "export-svg" => &["--out"],
        "voice" => &["--lang", "--rate", "--budget-kb", "--speed"],
        "voice-import" => &["--budget-kb"],
        "codemap" => &["--out"],
        _ => &[],
    };
    if let Err(e) = validate_args(rest, flag_spec) {
        eprintln!("error: {e}");
        return ExitCode::FAILURE;
    }
    let result = match cmd {
        "route" => cmd_route(rest),
        "langs" => cmd_langs(rest),
        "ingest" => cmd_ingest(rest),
        "new" => cmd_new(rest),
        "build" => cmd_build(rest),
        "check" => cmd_check(rest),
        "review" => cmd_review(rest),
        "publish" => cmd_publish(rest),
        "mcp" => cmd_mcp(rest),
        "usage" => cmd_usage(rest),
        "export-svg" => cmd_export_svg(rest),
        "voice" => cmd_voice(rest),
        "voice-import" => cmd_voice_import(rest),
        "codemap" => cmd_codemap(rest),
        "version" | "--version" => {
            println!("visualize-rust {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        other => Err(format!("unknown command '{other}'\n\n{HELP}")),
    };
    record_usage(cmd, result.is_ok());
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

// ------------------------------------------------------------------ helpers

fn validate_args(args: &[String], allowed: &[&str]) -> Result<(), String> {
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(flag) = a.strip_prefix("--") {
            let (name, inline) = match flag.split_once('=') {
                Some((n, v)) => (format!("--{n}"), Some(v)),
                None => (a.clone(), None),
            };
            if !allowed.contains(&name.as_str()) {
                return Err(format!("unknown flag '{name}' for this command"));
            }
            if inline.is_none() {
                match args.get(i + 1) {
                    Some(v) if !v.starts_with("--") => i += 1,
                    _ => return Err(format!("flag '{name}' needs a value")),
                }
            }
        }
        i += 1;
    }
    Ok(())
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    for (i, a) in args.iter().enumerate() {
        if a == name {
            return args.get(i + 1).map(String::as_str);
        }
        if let Some(v) = a.strip_prefix(&format!("{name}=")) {
            return Some(v);
        }
    }
    None
}

fn positional(args: &[String]) -> Vec<&str> {
    let mut out = Vec::new();
    let mut skip_next = false;
    for a in args {
        if skip_next {
            skip_next = false;
        } else if a.starts_with("--") {
            skip_next = !a.contains('=');
        } else {
            out.push(a.as_str());
        }
    }
    out
}

/// HTML-escape text/attribute interpolation (audit H2: gallery XSS).
fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Refuse to write through a symlink (audit M3: dangling-symlink overwrite
/// from a cloned repo).
fn refuse_symlink(path: &Path) -> Result<(), String> {
    if let Ok(md) = std::fs::symlink_metadata(path) {
        if md.file_type().is_symlink() {
            return Err(format!(
                "refusing to write through symlink {}",
                path.display()
            ));
        }
    }
    Ok(())
}

/// Read a file with a hard size cap (audit M5/H4).
fn read_capped(path: &Path, cap: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let md = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if md.len() > cap {
        return Err(format!(
            "{} is {} bytes, over the {cap}-byte cap",
            path.display(),
            md.len()
        ));
    }
    let mut buf = Vec::with_capacity(md.len() as usize);
    std::fs::File::open(path)
        .and_then(|f| f.take(cap + 1).read_to_end(&mut buf))
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    if buf.len() as u64 > cap {
        return Err(format!("{} exceeds the {cap}-byte cap", path.display()));
    }
    Ok(buf)
}

/// Resolve a lesson argument: a dir with lesson.json, or lessons/<slug>.
fn lesson_dir(arg: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(arg);
    if p.join("lesson.json").is_file() {
        return Ok(p);
    }
    let nested = PathBuf::from("lessons").join(arg);
    if nested.join("lesson.json").is_file() {
        return Ok(nested);
    }
    Err(format!(
        "no lesson.json in '{arg}' (or lessons/{arg}) — scaffold with `visualize new {arg} --engine ...`"
    ))
}

fn read_lesson(dir: &Path) -> Result<Lesson, String> {
    let path = dir.join("lesson.json");
    let bytes = read_capped(&path, 4 * 1024 * 1024)?;
    let text =
        String::from_utf8(bytes).map_err(|_| format!("{} is not valid UTF-8", path.display()))?;
    lesson_from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn validate_or_err(lesson: &Lesson) -> Result<(), String> {
    lesson.validate().map_err(|errs| {
        let list: Vec<String> = errs.iter().map(|e| format!("  - {e}")).collect();
        format!(
            "lesson '{}' failed validation:\n{}",
            lesson.slug,
            list.join("\n")
        )
    })
}

/// The Visualize-Rust workspace root (holds crates/viz-web): env override,
/// then walk up from cwd, then from the executable.
fn workspace_root() -> Result<PathBuf, String> {
    let mut starts: Vec<PathBuf> = Vec::new();
    if let Ok(home) = std::env::var("VISUALIZE_RUST_HOME") {
        starts.push(PathBuf::from(home));
    }
    if let Ok(cwd) = std::env::current_dir() {
        starts.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe() {
        starts.push(exe);
    }
    for start in starts {
        let mut dir: Option<&Path> = Some(&start);
        while let Some(d) = dir {
            if d.join("crates/viz-web/Cargo.toml").is_file() && d.join("Cargo.toml").is_file() {
                return Ok(d.to_path_buf());
            }
            dir = d.parent();
        }
    }
    Err("Visualize-Rust workspace not found: run inside the repo or set VISUALIZE_RUST_HOME".into())
}

/// Sandboxed subprocess for build steps (audit residual M6): hard
/// timeout, cargo offline (no network fetch during lesson builds),
/// bounded parallelism, proxy/credential env cleared. Residual risk,
/// documented: cargo still executes build scripts of workspace
/// dependencies — inherent to building from source; run `build` only
/// in a workspace you trust, exactly like `cargo build` itself.
fn scrub_build_env(cmd: &mut Command) {
    cmd.env("CARGO_NET_OFFLINE", "true")
        .env("CARGO_BUILD_JOBS", "2");
    // Round 85 cargo-trust hardening, round 125 shared by EVERY
    // cargo subprocess (metadata included): build subprocesses
    // inherit no proxy and no credential-shaped environment, so a
    // build script cannot exfiltrate tokens it was never given.
    for key in [
        "http_proxy",
        "https_proxy",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "all_proxy",
        "GITHUB_TOKEN",
        "GH_TOKEN",
        "AWS_ACCESS_KEY_ID",
        "AWS_SECRET_ACCESS_KEY",
        "AWS_SESSION_TOKEN",
        "CARGO_REGISTRY_TOKEN",
        "NPM_TOKEN",
        "OPENAI_API_KEY",
        "ANTHROPIC_API_KEY",
    ] {
        cmd.env_remove(key);
    }
}

fn run(cmd: &mut Command, what: &str) -> Result<(), String> {
    const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);
    scrub_build_env(cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("{what}: cannot start ({e})"))?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return if status.success() {
                    Ok(())
                } else {
                    Err(format!("{what} failed with {status}"))
                };
            }
            Ok(None) => {
                if start.elapsed() > TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "{what}: timed out after {}s (sandbox cap)",
                        TIMEOUT.as_secs()
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(e) => return Err(format!("{what}: wait failed ({e})")),
        }
    }
}

/// Cargo-trust gate (round 88): lesson builds must never execute
/// workspace build scripts or cargo config hooks. The workspace ships
/// none; if one appears, fail closed before invoking cargo. Locked
/// dependency build scripts remain inherent to building from source
/// (offline + env-cleared subprocess above).
fn workspace_build_hooks(root: &std::path::Path) -> Vec<String> {
    let mut hooks = Vec::new();
    if root.join(".cargo/config.toml").is_file() || root.join(".cargo/config").is_file() {
        hooks.push(".cargo/config".into());
    }
    if let Ok(entries) = std::fs::read_dir(root.join("crates")) {
        for e in entries.flatten() {
            if e.path().join("build.rs").is_file() {
                hooks.push(format!(
                    "crates/{}/build.rs",
                    e.file_name().to_string_lossy()
                ));
            }
        }
    }
    hooks.sort();
    hooks
}

/// All learner-visible lesson text, for the font-coverage gate.
fn lesson_text(lesson: &Lesson) -> String {
    let mut text = format!("{} {}", lesson.topic, lesson.about);
    for st in &lesson.steps {
        text.push(' ');
        text.push_str(&st.title);
        text.push(' ');
        text.push_str(&st.caption);
        text.push(' ');
        text.push_str(&st.narration);
    }
    text
}

// ------------------------------------------------------------------ route

fn cmd_route(args: &[String]) -> Result<(), String> {
    let topic = positional(args).join(" ");
    if topic.trim().is_empty() {
        return Err("usage: visualize route \"<topic>\"".into());
    }
    match viz_core::route(&topic) {
        Some(engine) => println!("{} ({})", engine.label(), engine.name()),
        None => {
            println!(
                "ambiguous: pass --engine <{}> to `visualize new`",
                Engine::ALL
                    .iter()
                    .map(|e| e.name())
                    .collect::<Vec<_>>()
                    .join("|")
            );
            return Err("ambiguous topic".into());
        }
    }
    Ok(())
}

fn cmd_langs(_args: &[String]) -> Result<(), String> {
    // writeln! + ignore: `visualize langs | head` must not panic on EPIPE.
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let _ = writeln!(
        out,
        "50 supported languages (speaker order; fa-IR = Iranian Persian):"
    );
    for l in viz_core::i18n::LANGUAGES {
        let _ = writeln!(
            out,
            "  {:6} {:20} {:24} {:12} {} ~{}M speakers{}",
            l.code,
            l.english,
            l.native,
            l.script.name(),
            if l.rtl { "RTL" } else { "LTR" },
            l.speakers_m,
            match l.script.font_path() {
                "embedded" => "",
                "pack" => "  [font pack]",
                _ => "  [device font]",
            }
        );
    }
    Ok(())
}

// ------------------------------------------------------------------ new

fn scaffold_lesson(slug: &str, topic: &str, engine: Engine, lang: &str) -> Lesson {
    let step = |i: usize| Step {
        title: format!("Step {}", i + 1),
        caption: "TODO: one-line caption for this step.".into(),
        narration: "TODO: narration the Studio voice reads; one causal beat.".into(),
        focus: vec![],
        accents: vec![],
        sim: BTreeMap::new(),
        claims: vec!["c1".into()],
        level_captions: Default::default(),
    };
    Lesson {
        slug: slug.into(),
        lang: lang.into(),
        topic: topic.into(),
        about: "TODO: one sentence on what the learner will be able to explain.".into(),
        engine,
        mode: Mode::Studio,
        controls: vec![Control {
            id: "value".into(),
            label: "Value".into(),
            min: 0.0,
            max: 100.0,
            step: 1.0,
            default: 50.0,
            unit: None,
            stops: vec![],
        }],
        variants: vec![],
        steps: (0..5).map(step).collect(),
        telemetry: vec![Telemetry {
            key: "value".into(),
            label: "Value".into(),
            unit: None,
            decimals: 0,
        }],
        challenge: Some(Challenge {
            prompt: "TODO: a target the learner reaches by moving controls.".into(),
            output_key: "value".into(),
            target_min: 80.0,
            target_max: 100.0,
        }),
        evidence: Evidence {
            claims: vec![Claim {
                id: "c1".into(),
                text: "TODO: a material claim, grounded in a primary source.".into(),
                source_title: "TODO: source title".into(),
                source_url: None,
                excerpt_sha256: None,
                assumption: None,
            }],
            refresh_by: None,
            domain: None,
        },
        pedagogy: Default::default(),
        // Graph/codemap lessons must carry a graph scene (validate);
        // seed a step chain the author replaces with real nodes.
        graph: if engine.needs_graph_scene() {
            Some(GraphScene {
                nodes: (0..5)
                    .map(|i| GraphNode {
                        id: format!("step-{}", i + 1),
                        label: format!("Step {}", i + 1),
                        x: 0.1 + 0.2 * i as f64,
                        y: if i % 2 == 0 { 0.35 } else { 0.65 },
                        changed: false,
                        hub: i == 0,
                        weight: 1.0 - 0.15 * i as f64,
                    })
                    .collect(),
                edges: (0..4).map(|i| GraphEdge { from: i, to: i + 1 }).collect(),
            })
        } else {
            None
        },
    }
}

fn cmd_new(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    let slug = pos
        .first()
        .ok_or("usage: visualize new <slug> --engine <one of 8 engines>")?;
    if slug.is_empty()
        || !slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(format!(
            "slug '{slug}' must be lowercase letters, digits, dashes"
        ));
    }
    let topic = flag(args, "--topic").unwrap_or(slug).to_string();
    let engine = match flag(args, "--engine") {
        Some(name) => Engine::from_name(name).ok_or_else(|| {
            format!(
                "--engine must be one of {}, got '{name}'",
                Engine::ALL
                    .iter()
                    .map(|e| e.name())
                    .collect::<Vec<_>>()
                    .join("|")
            )
        })?,
        None => viz_core::route(&topic)
            .ok_or("ambiguous topic: pass --engine <name> (see `visualize route`)")?,
    };
    let lang = match flag(args, "--lang") {
        Some(code) => viz_core::i18n::language(code)
            .map(|l| l.code)
            .ok_or_else(|| format!("unknown --lang '{code}' — run `visualize langs`"))?,
        None => "en",
    };
    let base = PathBuf::from(flag(args, "--dir").unwrap_or("lessons"));
    let dir = base.join(slug);
    refuse_symlink(&dir)?;
    if dir.exists() {
        return Err(format!(
            "{} already exists — refusing to overwrite",
            dir.display()
        ));
    }
    std::fs::create_dir_all(dir.join(".sources"))
        .map_err(|e| format!("create {}: {e}", dir.display()))?;
    let lesson = scaffold_lesson(slug, &topic, engine, lang);
    validate_or_err(&lesson)?;
    let manifest = pretty_json(&lesson_to_json(&lesson))?;
    let engine_name = engine.name();
    let fill = |tmpl: &str| {
        tmpl.replace("{{SLUG}}", slug)
            .replace("{{TOPIC}}", &topic)
            .replace("{{ENGINE}}", engine_name)
    };
    let files: [(&str, String); 5] = [
        ("lesson.json", manifest),
        ("model.rs", fill(include_str!("../templates/model.rs.tmpl"))),
        ("scene.rs", fill(include_str!("../templates/scene.rs.tmpl"))),
        (
            "README.md",
            fill(include_str!("../templates/README.md.tmpl")),
        ),
        (".sources/.gitkeep", String::new()),
    ];
    for (name, content) in files {
        std::fs::write(dir.join(name), content)
            .map_err(|e| format!("write {}/{name}: {e}", dir.display()))?;
    }
    println!(
        "scaffolded {} (engine: {engine_name}, lang: {lang})",
        dir.display()
    );
    println!(
        "next: edit lesson.json + model.rs, then `visualize check {}`",
        dir.display()
    );
    Ok(())
}

// ------------------------------------------------------------------ ingest

fn cmd_ingest(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    let file = pos.first().ok_or(
        "usage: visualize ingest <file> [--lang fa-IR] [--engine auto|<engine>] [--dir lessons]",
    )?;
    let lang = match flag(args, "--lang") {
        Some(code) => Some(
            viz_core::i18n::language(code)
                .map(|l| l.code)
                .ok_or_else(|| format!("unknown --lang '{code}' — run `visualize langs`"))?,
        ),
        None => None,
    };
    let engine = match flag(args, "--engine") {
        None | Some("auto") => None,
        Some(name) => Some(Engine::from_name(name).ok_or_else(|| {
            format!(
                "--engine must be auto|{}, got '{name}'",
                Engine::ALL
                    .iter()
                    .map(|e| e.name())
                    .collect::<Vec<_>>()
                    .join("|")
            )
        })?),
    };
    let mut outcome = ingest::ingest_file(Path::new(file), lang, engine)?;
    // Normalize detected codes (fa -> fa-IR Iranian Persian).
    if let Some(l) = viz_core::i18n::language(&outcome.lesson.lang) {
        outcome.lesson.lang = l.code.to_string();
    }
    let lesson = &outcome.lesson;
    validate_or_err(lesson)?;
    let base = PathBuf::from(flag(args, "--dir").unwrap_or("lessons"));
    let dir = base.join(&lesson.slug);
    refuse_symlink(&dir)?;
    if dir.exists() {
        return Err(format!(
            "{} already exists — refusing to overwrite",
            dir.display()
        ));
    }
    std::fs::create_dir_all(dir.join(".sources"))
        .map_err(|e| format!("create {}: {e}", dir.display()))?;
    let engine_name = lesson.engine.name();
    let fill = |tmpl: &str| {
        tmpl.replace("{{SLUG}}", &lesson.slug)
            .replace("{{TOPIC}}", &lesson.topic)
            .replace("{{ENGINE}}", engine_name)
    };
    let files: [(&str, String); 5] = [
        ("lesson.json", pretty_json(&lesson_to_json(lesson))?),
        ("model.rs", fill(include_str!("../templates/model.rs.tmpl"))),
        ("scene.rs", fill(include_str!("../templates/scene.rs.tmpl"))),
        (
            "README.md",
            fill(include_str!("../templates/README.md.tmpl")),
        ),
        (".sources/excerpt.txt", outcome.excerpt.clone()),
    ];
    for (name, content) in files {
        std::fs::write(dir.join(name), content)
            .map_err(|e| format!("write {}/{name}: {e}", dir.display()))?;
    }
    println!(
        "ingested {} ({}) -> {} : {} steps, lang {} (detected {}), engine {engine_name}",
        file,
        outcome.format,
        dir.display(),
        lesson.steps.len(),
        lesson.lang,
        outcome.detected_lang
    );
    println!(
        "source sha256 {} (claims pinned to it)",
        outcome.source_sha256
    );
    println!(
        "draft scaffold: refine model.rs/scene.rs for full 3D fidelity, then          `visualize check {}` and `visualize build {}`",
        dir.display(),
        dir.display()
    );
    Ok(())
}

// ------------------------------------------------------------------ build

/// Round 76: if the lesson carries imported pre-rendered Opus
/// narration (`voice/manifest.json` engine `prerendered-opus` +
/// `voice/step-N.opus`, one per step), validate every track again
/// at build time and frame them into the embedded voice payload.
/// Any mismatch fails the build closed — a lesson never ships with
/// half its narration. No voice dir / formant manifest: `None`,
/// device SpeechSynthesis stays the playback path.
fn opus_voice_payload(dir: &Path, steps: usize) -> Result<Option<Vec<u8>>, String> {
    let manifest_path = dir.join("voice/manifest.json");
    if !manifest_path.exists() {
        return Ok(None);
    }
    let manifest = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("read {}: {e}", manifest_path.display()))?;
    if !manifest.contains("\"engine\": \"prerendered-opus\"") {
        return Ok(None);
    }
    let mut tracks = Vec::with_capacity(steps);
    let mut total = 0usize;
    for i in 0..steps {
        let path = dir.join(format!("voice/step-{}.opus", i + 1));
        let bytes = read_capped(&path, viz_player::audio::MAX_OPUS_BYTES as u64)?;
        viz_player::audio::inspect_ogg_opus(&bytes)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        total += bytes.len();
        tracks.push(bytes);
    }
    let embedded = viz_player::audio::opus_embedded_estimate_bytes(total);
    let budget = viz_player::audio::DEFAULT_AUDIO_BUDGET_BYTES;
    if embedded > budget {
        return Err(format!(
            "pre-rendered opus embedded estimate {embedded} bytes over {budget}-byte audio budget — re-import at lower bitrate"
        ));
    }
    let payload = viz_player::audio::pack_opus_payload(&tracks)
        .map_err(|e| format!("pack opus voice payload: {e}"))?;
    println!(
        "embedding pre-rendered opus narration: {} tracks, {total} bytes, ~{embedded} embedded (timbre: owner ear test)",
        tracks.len()
    );
    Ok(Some(payload))
}

fn cmd_build(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    let arg = pos
        .first()
        .ok_or("usage: visualize build <lesson-dir> [--out <file-or-dir>]")?;
    let dir = lesson_dir(arg)?;
    let mut lesson = read_lesson(&dir)?;
    if let Some(code) = flag(args, "--lang") {
        lesson.lang = viz_core::i18n::language(code)
            .map(|l| l.code.to_string())
            .ok_or_else(|| format!("unknown --lang '{code}' — run `visualize langs`"))?;
    }
    validate_or_err(&lesson)?;
    let root = workspace_root()?;
    let hooks = workspace_build_hooks(&root);
    if !hooks.is_empty() {
        return Err(format!(
            "refusing to build: workspace build hooks present ({}) — audit them first",
            hooks.join(", ")
        ));
    }
    // Supply-chain allowlist gate (round 121): Cargo.lock external
    // packages must match the reviewed name+version+checksum set in
    // viz_cli::supply; any drift fails closed before cargo executes
    // dependency build scripts / proc-macros.
    let lock_text = std::fs::read_to_string(root.join("Cargo.lock"))
        .map_err(|e| format!("read Cargo.lock: {e}"))?;
    let unreviewed = viz_cli::supply::unreviewed_external(&lock_text)?;
    if !unreviewed.is_empty() {
        let names: Vec<String> = unreviewed
            .iter()
            .map(|p| format!("{} {}", p.name, p.version))
            .collect();
        return Err(format!(
            "refusing to build: {} unreviewed external package(s) in Cargo.lock ({}) — review them and update viz_cli::supply::REVIEWED_EXTERNAL",
            names.len(),
            names.join(", ")
        ));
    }
    // Build-execution inventory gate (round 122): the exact set of
    // external packages that can execute code on the build host
    // (build.rs + proc-macros, 41 reviewed rows) is pinned in
    // viz_cli::supply; drift fails closed before cargo runs any of
    // them. `cargo metadata` itself executes no build scripts.
    let mut metadata_cmd = Command::new("cargo");
    metadata_cmd.current_dir(&root).args([
        "metadata",
        "--locked",
        "--offline",
        "--format-version",
        "1",
    ]);
    scrub_build_env(&mut metadata_cmd);
    let metadata = metadata_cmd
        .output()
        .map_err(|e| format!("cargo metadata: cannot start ({e})"))?;
    if !metadata.status.success() {
        return Err(format!(
            "refusing to build: cargo metadata failed ({})",
            String::from_utf8_lossy(&metadata.stderr).trim()
        ));
    }
    let metadata_json = String::from_utf8_lossy(&metadata.stdout);
    let unreviewed_exec = viz_cli::supply::unreviewed_build_execution(&metadata_json)?;
    if !unreviewed_exec.is_empty() {
        let names: Vec<String> = unreviewed_exec
            .iter()
            .map(|(n, v, k)| format!("{n} {v} ({k})"))
            .collect();
        return Err(format!(
            "refusing to build: {} unreviewed build-execution package(s) ({}) — a new build script or proc-macro is a security review; update viz_cli::supply::REVIEWED_BUILD_EXECUTION only after review",
            names.len(),
            names.join(", ")
        ));
    }
    println!(
        "supply chain: {} reviewed external packages, {} reviewed build-execution rows",
        viz_cli::supply::REVIEWED_EXTERNAL.len(),
        viz_cli::supply::REVIEWED_BUILD_EXECUTION.len()
    );
    // Font-coverage gate (round 121): name lesson-content glyphs
    // outside the embedded script pack instead of silently relying
    // on the device font.
    if let Some(lang) = viz_core::i18n::language(&lesson.lang) {
        let text = lesson_text(&lesson);
        let gaps = viz_cli::fontcov::uncovered_chars(lang.script.name(), &text);
        if gaps.is_empty() {
            println!(
                "font coverage: all lesson glyphs covered ({} script)",
                lang.script.name()
            );
        } else {
            println!(
                "font coverage: {} glyph(s) outside the {} static pack (dynamic subset will be generated at embed time): {}",
                gaps.len(),
                lang.script.name(),
                gaps.iter().collect::<String>()
            );
            println!(
                "dynamic-subset charset (exact non-ASCII lesson glyphs): {}",
                viz_cli::fontcov::subset_charset(&text)
            );
        }
    }

    // Skip the cargo invocation entirely when every input that can
    // change viz-web WASM is byte-identical to the last build
    // (source-hash cache, round 82 build-time residual). Any doubt
    // (missing hash file, missing WASM, unreadable tree) rebuilds.
    let raw_wasm_path = root.join("target/wasm32-unknown-unknown/wasm/viz_web.wasm");
    let src_hash = web_source_hash(&root);
    let hash_file = root.join("target/viz-dist/.web-src-hash");
    let cached_hash = std::fs::read_to_string(&hash_file).unwrap_or_default();
    if raw_wasm_path.exists() && !src_hash.is_empty() && cached_hash.trim() == src_hash {
        println!("viz-web WASM cache hit (sources unchanged)");
    } else {
        println!("building viz-web WASM (profile wasm, opt-level=z)…");
        run(
            Command::new("cargo").current_dir(&root).args([
                "build",
                "--locked",
                "--offline",
                "--profile",
                "wasm",
                "--target",
                "wasm32-unknown-unknown",
                "-p",
                "viz-web",
            ]),
            "cargo build (wasm)",
        )?;
        if !src_hash.is_empty() {
            if let Some(parent) = hash_file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&hash_file, &src_hash);
        }
    }
    // wasm-bindgen output is a pure function of the raw WASM bytes:
    // cache it keyed by their SHA-256 so warm lesson rebuilds skip
    // the ~1.5 s bindgen pass (round 82 build-time residual).
    let raw_wasm = std::fs::read(&raw_wasm_path).map_err(|e| format!("read raw wasm: {e}"))?;
    let bindgen_key = bindgen_cache_key(&raw_wasm);
    let staging = root
        .join("target/viz-dist")
        .join(format!(".bindgen-{bindgen_key}"));
    if staging.join("viz_web_bg.wasm").exists() && staging.join("viz_web.js").exists() {
        println!("wasm-bindgen cache hit ({bindgen_key})");
    } else {
        std::fs::create_dir_all(&staging).map_err(|e| format!("create staging: {e}"))?;
        run(
            Command::new("wasm-bindgen")
                .args(["--target", "web", "--out-dir"])
                .arg(&staging)
                .arg(&raw_wasm_path),
            "wasm-bindgen (install: cargo install wasm-bindgen-cli --locked)",
        )?;
    }
    let wasm = std::fs::read(staging.join("viz_web_bg.wasm"))
        .map_err(|e| format!("read built wasm: {e}"))?;
    let glue = std::fs::read_to_string(staging.join("viz_web.js"))
        .map_err(|e| format!("read generated glue: {e}"))?;
    // Per-lesson script font pack: only the lesson's own script rides
    // in the file (17 scripts incl. exact-charset CJK packs).
    // Dynamic per-lesson CJK subset (round 123): a Han/Japanese/
    // Hangul lesson whose content glyphs fall outside the static
    // exact-charset pack gets a fresh verified exact-charset pack
    // for this lesson; on any failure the static pack + warning
    // path above stands (fail-closed).
    let dynamic_font = viz_core::i18n::language(&lesson.lang).and_then(|l| {
        match viz_cli::fontcov::dynamic_subset_pack(
            l.script.name(),
            &lesson.lang,
            &lesson_text(&lesson),
        ) {
            Ok(pack) => pack,
            Err(e) => {
                println!("dynamic CJK subset unavailable ({e}); static pack kept");
                None
            }
        }
    });
    if let Some(bytes) = &dynamic_font {
        println!(
            "dynamic CJK subset pack generated ({} bytes, verified coverage)",
            bytes.len()
        );
    }
    let font_payload = dynamic_font.or_else(|| {
        viz_core::i18n::language(&lesson.lang)
            .and_then(|l| viz_render::hud::script_font_pack(l.script.name()))
            .map(|(bytes, _)| bytes.to_vec())
    });
    if let Some(bytes) = &font_payload {
        println!(
            "embedding {} script font pack ({} bytes)",
            lesson.lang,
            bytes.len()
        );
    }
    let voice_payload = opus_voice_payload(&dir, lesson.steps.len())?;
    let pkg = viz_compiler::LessonPackage {
        title: lesson.topic.clone(),
        slug: lesson.slug.clone(),
        wasm,
        glue_js: glue,
        manifest_json: lesson_to_json(&lesson),
        font_payload,
        voice_payload,
    };
    let html = pkg.to_single_html();
    if html.len() > PHONE_BUDGET {
        return Err(format!(
            "lesson HTML is {} bytes, over the {PHONE_BUDGET}-byte phone budget — not written",
            html.len()
        ));
    }
    let out = match flag(args, "--out") {
        Some(o) if o.ends_with(".html") => PathBuf::from(o),
        Some(o) => PathBuf::from(o).join(format!("{}.html", lesson.slug)),
        None => dir.join("dist").join(format!("{}.html", lesson.slug)),
    };
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    std::fs::write(&out, &html).map_err(|e| format!("write {}: {e}", out.display()))?;
    println!(
        "{}: {} bytes single-file HTML (budget {PHONE_BUDGET}), wasm sha256 {}",
        out.display(),
        html.len(),
        pkg.digest()
    );
    Ok(())
}

// ------------------------------------------------------------------ check

struct Gates {
    failures: usize,
}

impl Gates {
    fn pass(&self, name: &str, detail: &str) {
        println!("PASS {name}: {detail}");
    }
    fn warn(&self, name: &str, detail: &str) {
        println!("WARN {name}: {detail}");
    }
    fn fail(&mut self, name: &str, detail: &str) {
        self.failures += 1;
        println!("FAIL {name}: {detail}");
    }
}

fn extract_manifest(html: &str) -> Option<String> {
    let start = html.find("id=\"viz-manifest\"")?;
    let open = html[start..].find('>')? + start + 1;
    // Case-insensitive end-tag search (audit H1); new builds escape < as
    // \u003c inside the JSON, so no literal end tag can appear inside.
    let lower = html[open..].to_lowercase();
    let close = lower.find("</script")? + open;
    Some(html[open..close].replace("<\\/script", "</script"))
}

fn check_html(gates: &mut Gates, path: &Path, expect_slug: Option<&str>) {
    let html = match read_capped(path, (PHONE_BUDGET * 2) as u64)
        .and_then(|b| String::from_utf8(b).map_err(|_| "not valid UTF-8".to_string()))
    {
        Ok(h) => h,
        Err(e) => {
            gates.fail("html-read", &format!("{}: {e}", path.display()));
            return;
        }
    };
    if html.len() <= PHONE_BUDGET {
        gates.pass(
            "size",
            &format!("{} bytes ≤ {PHONE_BUDGET} phone budget", html.len()),
        );
    } else {
        gates.fail(
            "size",
            &format!("{} bytes > {PHONE_BUDGET} phone budget", html.len()),
        );
    }
    // Content-Security-Policy: exact strict policy from viz-compiler.
    // A stripped/weakened CSP (or a pre-CSP build) fails closed.
    match viz_compiler::csp_of(&html) {
        Some(csp) if csp == viz_compiler::LESSON_CSP => gates.pass(
            "csp",
            "strict Content-Security-Policy present (default-src 'none', connect-src 'none')",
        ),
        Some(_) => gates.fail(
            "csp",
            "Content-Security-Policy differs from the strict lesson policy — rebuild the lesson",
        ),
        None => gates.fail(
            "csp",
            "no Content-Security-Policy meta — rebuild the lesson with the current toolchain",
        ),
    }
    // The embedded manifest may legitimately contain source URLs; strip it
    // before scanning for external references the file would fetch.
    let manifest = extract_manifest(&html);
    let stripped = match &manifest {
        Some(m) => html.replace(m.as_str(), ""),
        None => html.clone(),
    };
    let mut external = Vec::new();
    // Fetchable references only: generated glue legitimately contains
    // https:// documentation URLs in comments, which fetch nothing.
    // Normalize case + whitespace around '=' so <SCRIPT SRC = "https://..">
    // cannot slip past (audit M1).
    let norm: String = stripped
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    for bad in [
        "src=\"http",
        "href=\"http",
        "src='http",
        "href='http",
        "src=http",
        "href=http",
        "srcset=\"http",
        "srcset='http",
        "from\"http",
        "import(\"http",
        "import('http",
        "import(`http",
        "fetch(\"http",
        "fetch('http",
        "fetch(`http",
        "@import",
        "url(http",
        "url('http",
        "url(\"http",
        "src=\"//",
        "href=\"//",
        "http-equiv=\"refresh",
        "http-equiv='refresh",
        "src=\"javascript:",
        "href=\"javascript:",
        "src=\"data:text/html",
    ] {
        if norm.contains(bad) {
            external.push(bad);
        }
    }
    if external.is_empty() {
        gates.pass("offline", "no external references outside the manifest");
    } else {
        gates.fail(
            "offline",
            &format!("external references found: {}", external.join(", ")),
        );
    }
    for (name, needle) in [
        ("status-bar", "id=\"viz-status\""),
        ("deflate-raw", "DecompressionStream('deflate-raw')"),
        // Round-10 payload imports compressed glue from a blob URL;
        // legacy files inline it with the init binding. Either boots.
        ("init-binding", "await import(glueUrl)"),
        ("digest-seal", "name=\"viz-wasm-sha256\""),
        ("package-seal", "name=\"viz-package-sha256\""),
        ("touch-action", "touch-action:none"),
    ] {
        if html.contains(needle)
            || (name == "init-binding" && html.contains("const init = __wbg_init;"))
        {
            gates.pass(name, "present");
        } else {
            gates.fail(name, &format!("missing {needle}"));
        }
    }
    // Whole-package seal: recompute over title/slug/manifest/glue/WASM/font
    // from the file alone; any tampering fails (audit residual M1 closed).
    match viz_compiler::verify_single_html(&html) {
        Ok(d) => gates.pass("package-digest", &format!("seal verified {}", &d[..16])),
        Err(e) => gates.fail("package-digest", &e),
    }
    match manifest.and_then(|m| lesson_from_json(&m).ok()) {
        Some(lesson) => {
            if let Some(slug) = expect_slug {
                if lesson.slug != slug {
                    gates.fail(
                        "manifest",
                        &format!("embedded slug '{}' != '{slug}'", lesson.slug),
                    );
                    return;
                }
            }
            match lesson.validate() {
                Ok(()) => gates.pass(
                    "manifest",
                    &format!("embedded lesson '{}' parses and validates", lesson.slug),
                ),
                Err(errs) => gates.fail(
                    "manifest",
                    &format!("embedded lesson invalid: {} errors", errs.len()),
                ),
            }
            // Font-coverage gate (round 121): uncovered content
            // glyphs are named, never silently device-dependent.
            if let Some(lang) = viz_core::i18n::language(&lesson.lang) {
                let gaps =
                    viz_cli::fontcov::uncovered_chars(lang.script.name(), &lesson_text(&lesson));
                if gaps.is_empty() {
                    gates.pass(
                        "font-coverage",
                        &format!("all glyphs covered ({} script)", lang.script.name()),
                    );
                } else {
                    gates.warn(
                        "font-coverage",
                        &format!(
                            "{} glyph(s) outside the {} pack use the device font: {}",
                            gaps.len(),
                            lang.script.name(),
                            gaps.iter().collect::<String>()
                        ),
                    );
                }
            }
        }
        None => gates.fail("manifest", "no parseable embedded lesson manifest"),
    }
}

fn check_screenshots(gates: &mut Gates, lesson: &Lesson, shots_dir: &Path) {
    let renderer = viz_render::block_on(viz_render::Renderer::new_headless(false))
        .or_else(|_| viz_render::block_on(viz_render::Renderer::new_headless(true)));
    let renderer = match renderer {
        Ok(r) => r,
        Err(e) => {
            gates.warn("screenshots", &format!("skipped, no GPU adapter ({e})"));
            return;
        }
    };
    if let Err(e) = std::fs::create_dir_all(shots_dir) {
        gates.fail(
            "screenshots",
            &format!("create {}: {e}", shots_dir.display()),
        );
        return;
    }
    let model = viz_player::AnyModel::for_lesson(lesson);
    let player = viz_player::Player::new(lesson.clone());
    let outputs = player.outputs(&model);
    let (w, h) = (540u32, 960u32);
    for (name, theme) in [
        ("light", viz_render::Theme::Light),
        ("dark", viz_render::Theme::Dark),
    ] {
        let scene = if lesson.engine == Engine::Spatial {
            let mut s = viz_render::demo_turbofan(8.0);
            viz_render::apply_turbofan_params(&mut s, &outputs);
            s
        } else {
            viz_render::Scene::default()
        };
        // Every non-spatial engine renders through engine_items
        // (diagram/graph/drawing/iso/unfold/codemap/simulation HUD).
        let mut items = if lesson.engine == Engine::Spatial {
            Vec::new()
        } else {
            viz_player::diagram::engine_items(
                lesson,
                &model,
                &outputs,
                0,
                w as f32,
                90.0,
                h as f32 - 320.0,
                theme,
            )
        };
        {
            use viz_render::hud::HudItem;
            let ink = if theme == viz_render::Theme::Dark {
                [0.94, 0.94, 0.92, 1.0]
            } else {
                [0.10, 0.10, 0.11, 1.0]
            };
            let ui = viz_core::i18n::ui(&lesson.lang);
            let rtl = viz_core::i18n::is_rtl(&lesson.lang);
            let text = |items: &mut Vec<HudItem>,
                        edge: f32,
                        y: f32,
                        size: f32,
                        color: [f32; 4],
                        t: String| {
                let x = if rtl {
                    edge - renderer.hud_measure(&t, size)
                } else {
                    edge
                };
                items.push(HudItem::Text {
                    x,
                    y,
                    size,
                    color,
                    text: t,
                });
            };
            let start = if rtl { w as f32 - 16.0 } else { 16.0 };
            text(&mut items, start, 18.0, 17.0, ink, lesson.topic.clone());
            // Localized chrome row: Interactive / Studio / Play / Evidence.
            let chrome = [
                ui.interactive,
                ui.studio,
                ui.play,
                ui.evidence,
                ui.challenge,
            ];
            let mut bx = 16.0f32;
            if rtl {
                let total: f32 = chrome
                    .iter()
                    .map(|l| renderer.hud_measure(l, 13.0) + 24.0)
                    .sum();
                bx = (w as f32 - 16.0 - total + 6.0).max(16.0);
            }
            for label in chrome {
                let bw = renderer.hud_measure(label, 13.0) + 18.0;
                items.push(HudItem::Rect {
                    x: bx,
                    y: 48.0,
                    w: bw,
                    h: 30.0,
                    color: if theme == viz_render::Theme::Dark {
                        [0.16, 0.17, 0.20, 1.0]
                    } else {
                        [0.88, 0.87, 0.84, 1.0]
                    },
                });
                items.push(HudItem::Text {
                    x: bx + 9.0,
                    y: 54.0,
                    size: 13.0,
                    color: ink,
                    text: label.into(),
                });
                bx += bw + 6.0;
            }
            if let Some(step) = lesson.steps.first() {
                text(
                    &mut items,
                    start,
                    h as f32 - 300.0,
                    14.0,
                    ink,
                    format!("{} 1/{}  {}", ui.step, lesson.steps.len(), step.title),
                );
                for (i, line) in renderer
                    .hud_wrap(&step.caption, 13.0, w as f32 - 32.0)
                    .iter()
                    .enumerate()
                {
                    text(
                        &mut items,
                        start,
                        h as f32 - 276.0 + i as f32 * 17.0,
                        13.0,
                        ink,
                        line.clone(),
                    );
                }
            }
            let telemetry = lesson
                .telemetry
                .iter()
                .filter_map(|t| {
                    outputs.get(&t.key).map(|v| {
                        format!(
                            "{} {:.*}{}",
                            t.label,
                            t.decimals as usize,
                            v,
                            t.unit.as_deref().unwrap_or("")
                        )
                    })
                })
                .collect::<Vec<_>>()
                .join("  ·  ");
            text(&mut items, start, h as f32 - 220.0, 13.0, ink, telemetry);
        }
        let rgba = renderer.render_rgba_hud(
            &scene,
            &viz_render::Camera::default(),
            theme,
            0.5,
            w,
            h,
            &items,
        );
        // Non-blank gate: more than a handful of distinct colors.
        let mut colors = std::collections::HashSet::new();
        for px in rgba.chunks_exact(4).step_by(131) {
            colors.insert([px[0], px[1], px[2]]);
        }
        let path = shots_dir.join(format!("{}-{name}.png", lesson.slug));
        let buf = viz_render::encode_png_rgba(w, h, &rgba);
        if let Err(e) = std::fs::write(&path, &buf) {
            gates.fail("screenshots", &format!("write {}: {e}", path.display()));
            return;
        }
        if colors.len() > 6 {
            gates.pass(
                "screenshot",
                &format!(
                    "{} ({} bytes, {} sampled colors)",
                    path.display(),
                    buf.len(),
                    colors.len()
                ),
            );
        } else {
            gates.fail(
                "screenshot",
                &format!(
                    "{} looks blank ({} sampled colors)",
                    path.display(),
                    colors.len()
                ),
            );
        }
    }
}

fn today() -> viz_core::evidence::Date {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    viz_core::evidence::Date::from_unix_seconds(secs)
}

/// Evidence gates (viz-core::evidence) wired into `check`: all 28
/// named gates are evaluated and printed with the counts each saw
/// (pinning, freshness, coverage, duplicates, contradictions, source
/// URL, excerpt presence, assumption flag, refresh date/window,
/// domain, claim-id format/uniqueness, step/callout claim refs,
/// challenge evidence, numeric origin, quote length, ...).
/// Fail-closed for release-ready lessons; draft lessons get the same
/// findings as warnings so the scaffold workflow stays usable —
/// except `excerpt-hash` (a present excerpt that mismatches its
/// pin), which always fails.
fn check_evidence_v2(gates: &mut Gates, dir: &Path, lesson: &Lesson) {
    use viz_core::evidence::{GateStatus, evaluate_gates};
    let input = mcp::evidence_input(dir, lesson);
    let report = evaluate_gates(lesson, &input);
    let release = lesson.evidence.is_release_ready();
    for result in &report.results {
        let name = format!("evidence-v2/{}", result.name);
        match result.status {
            GateStatus::Pass => gates.pass(&name, &result.detail),
            GateStatus::Warn => gates.warn(&name, &result.detail),
            GateStatus::Fail => {
                // Attach the concrete violations for this gate.
                let mut detail = result.detail.clone();
                for err in report.errors.iter().filter(|e| e.gate() == result.name) {
                    detail.push_str(&format!("; {err}"));
                }
                if release || result.name == "excerpt-hash" {
                    gates.fail(&name, &detail);
                } else {
                    gates.warn(&name, &format!("draft: {detail}"));
                }
            }
        }
    }
    let r = &report.report;
    gates.pass(
        "evidence-v2",
        &format!(
            "{}/{} gates pass ({} warn, {} fail): {} claims ({} hash-pinned, {} simulated), {} excerpts verified, coverage {}/{} steps, refresh-by {}",
            report.passed(),
            report.results.len(),
            report.warned(),
            report.failed(),
            r.claims,
            r.hash_pinned,
            r.simulated,
            r.excerpts_verified,
            r.steps_with_claims + r.steps_marked_unknown,
            r.steps,
            r.refresh_by
                .map(|d| d.to_string())
                .unwrap_or_else(|| "unset".into())
        ),
    );
}

// ------------------------------------------------------------------ codemap

fn cmd_codemap(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    let repo = pos
        .first()
        .ok_or("usage: visualize codemap <repo-dir> [--out dir]")?;
    let map = codemap::scan_repo(Path::new(repo), &codemap::Caps::default())?;
    if map.nodes.is_empty() {
        return Err(format!(
            "no rs/ts/js/py/go code files found under {repo} (skipped target/node_modules/.git)"
        ));
    }
    let today = today();
    let out = match flag(args, "--out") {
        Some(dir) => PathBuf::from(dir),
        None => {
            let (lesson, _) = codemap::build_lesson(&map, today);
            PathBuf::from("lessons").join(lesson.slug)
        }
    };
    codemap::write_scaffold(&map, &out, today)?;
    println!(
        "codemap {}: {} modules, {} resolved edges, {} external, {} unresolved, {} changed code files{}",
        map.root_name,
        map.nodes.len(),
        map.edges.len(),
        map.external_imports,
        map.unresolved_imports,
        map.changed_nodes().len(),
        if map.truncated {
            " (TRUNCATED at caps)"
        } else {
            ""
        }
    );
    for (path, degree) in map.hubs(5) {
        println!("  hub {path} (imported by {degree})");
    }
    println!(
        "scaffolded {} (engine: codemap)\nnext: `visualize check {}` then `visualize build {}`",
        out.display(),
        out.display(),
        out.display()
    );
    Ok(())
}

fn cmd_check(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    let arg = pos
        .first()
        .ok_or("usage: visualize check <lesson-dir|lesson.html> [--shots <dir>]")?;
    let mut gates = Gates { failures: 0 };
    if arg.ends_with(".html") {
        check_html(&mut gates, Path::new(arg), None);
    } else {
        let dir = lesson_dir(arg)?;
        let lesson = read_lesson(&dir)?;
        gates.pass("manifest", &format!("lesson '{}' parses", lesson.slug));
        match lesson.validate() {
            Ok(()) => gates.pass(
                "validation",
                &format!(
                    "{} steps, {} controls, {} variants",
                    lesson.steps.len(),
                    lesson.controls.len(),
                    lesson.variants.len()
                ),
            ),
            Err(errs) => {
                for e in &errs {
                    gates.fail("validation", &e.to_string());
                }
            }
        }
        if lesson.evidence.is_release_ready() {
            gates.pass(
                "evidence",
                &format!(
                    "{} claims pinned, refresh-by set",
                    lesson.evidence.claims.len()
                ),
            );
        } else {
            let draft = lesson
                .evidence
                .claims
                .iter()
                .filter(|c| c.excerpt_sha256.is_none())
                .count();
            gates.warn(
                "evidence",
                &format!(
                    "draft: {draft} unpinned claims, refresh-by {:?} — not release-ready",
                    lesson.evidence.refresh_by
                ),
            );
        }
        check_evidence_v2(&mut gates, &dir, &lesson);
        let model = viz_player::AnyModel::for_lesson(&lesson);
        let player = viz_player::Player::new(lesson.clone());
        let outputs = player.outputs(&model);
        if outputs.is_empty() {
            gates.fail("model", "model produced no outputs at defaults");
        } else {
            gates.pass("model", &format!("{} outputs at defaults", outputs.len()));
        }
        match viz_core::i18n::language(&lesson.lang) {
            Some(lang) => {
                // Atlas-overflow hard gate: distinct lesson+UI glyphs
                // must fit the HUD atlas (conservative cell estimate).
                let mut charset: Vec<char> = Vec::new();
                let mut collect = |t: &str| {
                    for c in viz_render::hud::shape_text(t).chars() {
                        if c != ' ' && !charset.contains(&c) {
                            charset.push(c);
                        }
                    }
                };
                for t in lang.ui.all() {
                    collect(t);
                }
                collect(&lesson.topic);
                for step in &lesson.steps {
                    collect(&step.title);
                    collect(&step.caption);
                }
                let (need, cap) = viz_render::hud::atlas_estimate(charset.len() + 1600);
                if need <= cap {
                    gates.pass(
                        "atlas",
                        &format!(
                            "{} distinct lesson glyphs fit atlas (est {need}/{cap} px)",
                            charset.len()
                        ),
                    );
                } else {
                    gates.fail(
                        "atlas",
                        &format!(
                            "{} distinct lesson glyphs overflow atlas (est {need}/{cap} px)",
                            charset.len()
                        ),
                    );
                }
                if lang.script.font_path() == "device" {
                    gates.pass(
                        "glyphs",
                        &format!(
                            "{} ({}) renders via device-font Canvas2D fallback; {} UI strings registered",
                            lang.code,
                            lang.script.name(),
                            lang.ui.all().len()
                        ),
                    );
                } else {
                    let renderer = viz_render::block_on(viz_render::Renderer::new_headless(false))
                        .or_else(|_| {
                            viz_render::block_on(viz_render::Renderer::new_headless(true))
                        });
                    match renderer {
                        Ok(r) => {
                            if let Some((bytes, ranges)) =
                                viz_render::hud::script_font_pack(lang.script.name())
                            {
                                match r.hud_add_font(bytes, ranges) {
                                    Ok(n) => gates.pass(
                                        "font-pack",
                                        &format!(
                                            "{} pack rasterized {n} glyphs",
                                            lang.script.name()
                                        ),
                                    ),
                                    Err(e) => gates.fail("font-pack", &e),
                                }
                            }
                            let missing: Vec<&str> = lang
                                .ui
                                .all()
                                .into_iter()
                                .filter(|t| !r.hud_covers(t))
                                .collect();
                            if missing.is_empty() {
                                gates.pass(
                                    "glyphs",
                                    &format!(
                                        "{} UI strings all covered by {} subset (no tofu)",
                                        lang.code,
                                        lang.script.name()
                                    ),
                                );
                            } else {
                                gates.fail(
                                    "glyphs",
                                    &format!(
                                        "{} UI strings missing glyphs: {:?}",
                                        lang.code, missing
                                    ),
                                );
                            }
                        }
                        Err(e) => gates.warn("glyphs", &format!("skipped, no GPU adapter ({e})")),
                    }
                }
            }
            None => gates.fail(
                "lang",
                &format!(
                    "unknown lesson lang '{}' — run `visualize langs`",
                    lesson.lang
                ),
            ),
        }
        if let Some(ch) = &lesson.challenge {
            if outputs.contains_key(&ch.output_key) {
                gates.pass(
                    "challenge",
                    &format!("output '{}' is produced by the model", ch.output_key),
                );
            } else {
                gates.fail(
                    "challenge",
                    &format!("output '{}' never produced by the model", ch.output_key),
                );
            }
        }
        let built = dir.join("dist").join(format!("{}.html", lesson.slug));
        if built.is_file() {
            check_html(&mut gates, &built, Some(&lesson.slug));
        } else {
            gates.warn(
                "html",
                &format!(
                    "{} not built yet — run `visualize build {}`",
                    built.display(),
                    dir.display()
                ),
            );
        }
        let shots = flag(args, "--shots")
            .map(PathBuf::from)
            .unwrap_or_else(|| dir.join("shots"));
        check_screenshots(&mut gates, &lesson, &shots);
    }
    if gates.failures > 0 {
        return Err(format!("check failed: {} gate(s) red", gates.failures));
    }
    println!("check: all gates green (warnings above are not failures)");
    Ok(())
}

// ------------------------------------------------------------------ review

fn cmd_review(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    let arg = pos.first().ok_or("usage: visualize review <lesson-dir>")?;
    let dir = lesson_dir(arg)?;
    let lesson = read_lesson(&dir)?;
    validate_or_err(&lesson)?;
    let manifest_text = std::fs::read_to_string(dir.join("lesson.json"))
        .map_err(|e| format!("read lesson.json: {e}"))?;
    let digest = viz_compiler::sha256_hex(manifest_text.as_bytes());
    let mut md = String::new();
    md.push_str(&format!("# Review packet: {}\n\n", lesson.topic));
    md.push_str(&format!(
        "- slug: `{}`\n- engine: {:?}\n- mode: {:?}\n- manifest sha256: `{digest}`\n- evidence release-ready: {}\n\n",
        lesson.slug,
        lesson.engine,
        lesson.mode,
        lesson.evidence.is_release_ready()
    ));
    md.push_str("## Steps\n\n");
    for (i, s) in lesson.steps.iter().enumerate() {
        md.push_str(&format!(
            "{}. **{}** — {}\n   - narration: {}\n   - claims: {}\n",
            i + 1,
            s.title,
            s.caption,
            s.narration,
            s.claims.join(", ")
        ));
    }
    md.push_str("\n## Claims\n\n");
    for c in &lesson.evidence.claims {
        md.push_str(&format!(
            "- `{}` {} (source: {}; excerpt: {}; assumption: {})\n",
            c.id,
            c.text,
            c.source_title,
            c.excerpt_sha256.as_deref().unwrap_or("DRAFT — unpinned"),
            c.assumption.as_deref().unwrap_or("none")
        ));
    }
    if let Some(ch) = &lesson.challenge {
        md.push_str(&format!(
            "\n## Challenge\n\n{} (output `{}` in [{}, {}])\n",
            ch.prompt, ch.output_key, ch.target_min, ch.target_max
        ));
    }
    md.push_str(
        "\n## Verifier 1 — concept, evidence, physics (fresh context)\n\n\
         You did not write this lesson. Check every material number against \
         the claims and their pinned excerpts; flag unsupported claims, wrong \
         causality between steps, and a challenge that is unreachable or \
         pre-solved. Recompute model outputs at defaults and at one held-out \
         input. Report defects with step/claim ids; do not edit files.\n\n\
         ## Verifier 2 — visual design (fresh context)\n\n\
         Open the built HTML and the light/dark screenshots. Check: subject \
         and result visible together, controls change the model visibly, \
         callout limits (spatial ≤2, diagram ≤1), palette discipline \
         (monochrome structure, accents only for focus), phone portrait \
         layout, no blank or clipped regions. Report defects with \
         screenshots; do not edit files.\n\n\
         ## Gate checklist\n\n\
         - [ ] `visualize check` all gates green\n\
         - [ ] `cargo test --workspace` green (replay + held-out cases)\n\
         - [ ] Built HTML ≤ 1.5 MB, opens offline\n\
         - [ ] Phone-verified live on a real device (screenshot)\n\
         - [ ] Both verifiers reported, defects fixed or explicitly accepted\n",
    );
    let out = dir.join("review-packet.md");
    refuse_symlink(&out)?;
    std::fs::write(&out, &md).map_err(|e| format!("write {}: {e}", out.display()))?;
    println!(
        "{} ({} bytes, manifest sha256 {digest})",
        out.display(),
        md.len()
    );
    Ok(())
}

// ------------------------------------------------------------------ publish

fn gallery_index(cards: &[(Lesson, usize, String)]) -> String {
    let mut card_html = String::new();
    for (lesson, bytes, file_stem) in cards {
        let engine = lesson.engine.label();
        let img = if Path::new(&format!("docs/assets/{}-light.png", lesson.slug)).is_file()
            || Path::new(&format!("assets/{}-light.png", lesson.slug)).is_file()
        {
            format!(
                "      <img src=\"assets/{}-light.png\" alt=\"{}\">\n",
                escape_html(&lesson.slug),
                escape_html(&lesson.topic)
            )
        } else {
            String::new()
        };
        card_html.push_str(&format!(
            "    <a class=\"card\" href=\"lessons/{slug}.html\">\n{img}      <div class=\"body\">\n        <h2>{topic}</h2>\n        <p>{about}</p>\n        <span class=\"tag\">{engine}</span>\n        <span class=\"tag\">{mb:.2} MB</span>\n      </div>\n    </a>\n",
            slug = escape_html(file_stem),
            topic = escape_html(&lesson.topic),
            about = escape_html(&lesson.about),
            mb = *bytes as f64 / 1_000_000.0,
        ));
    }
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>Visualize-Rust — visual lessons in 100% Rust</title>\n\
         <meta name=\"description\" content=\"Step-through visual lessons rendered with wgpu/WebGPU from Rust compiled to WebAssembly. One offline HTML file per lesson; works on phone and desktop.\">\n\
         <style>\n  :root{{--paper:#f6f5f0;--ink:#111317;--muted:#5c5e63;--card:#fff;--line:#e2e0d8;--accent:#e67321}}\n  \
         @media (prefers-color-scheme:dark){{:root{{--paper:#111317;--ink:#f1f0ea;--muted:#a7a49b;--card:#1a1d22;--line:#2a2e35}}}}\n  \
         *{{box-sizing:border-box}}body{{margin:0;background:var(--paper);color:var(--ink);font:16px/1.65 system-ui,-apple-system,\"Segoe UI\",sans-serif}}\n  \
         main{{max-width:880px;margin:0 auto;padding:48px 20px 72px}}\n  \
         h1{{font-size:clamp(30px,6vw,46px);line-height:1.15;margin:0 0 10px}}\n  \
         .sub{{color:var(--muted);font-size:18px;margin:0 0 8px}}\n  \
         .badges{{color:var(--muted);font-size:14px;margin-bottom:36px}}\n  \
         .grid{{display:grid;grid-template-columns:repeat(auto-fill,minmax(260px,1fr));gap:18px}}\n  \
         .card{{background:var(--card);border:1px solid var(--line);border-radius:16px;overflow:hidden;text-decoration:none;color:inherit;display:block}}\n  \
         .card img{{width:100%;aspect-ratio:16/10;object-fit:cover;display:block}}
  .card .body{{padding:16px 18px}}\n  .card h2{{margin:0 0 6px;font-size:19px}}\n  \
         .card p{{margin:0;color:var(--muted);font-size:14.5px}}\n  \
         .tag{{display:inline-block;margin-top:12px;padding:2px 10px;border:1px solid var(--line);border-radius:999px;font-size:12.5px;color:var(--muted)}}\n  \
         footer{{margin-top:48px;color:var(--muted);font-size:14px}}a{{color:var(--accent)}}\n</style>\n</head>\n<body>\n<main>\n  \
         <h1>Visualize-Rust</h1>\n  \
         <p class=\"sub\">Learn anything visually: a step-through lesson with a running model, live controls, narration captions, evidence and a practice challenge — in one offline HTML file.</p>\n  \
         <p class=\"badges\">100% Rust application code · wgpu / WebGPU with WebGL2 fallback · phone-first budgets (≤1.5 MB per lesson) · MIT</p>\n  \
         <div class=\"grid\">\n{card_html}  </div>\n  \
         <footer>A Rust rewrite and upgrade of <a href=\"https://github.com/Aaryan1524/Visualize\">Aaryan1524/Visualize</a> (MIT). Source and install instructions are in the repository README.</footer>\n\
         </main>\n</body>\n</html>\n"
    )
}

fn cmd_publish(args: &[String]) -> Result<(), String> {
    let docs = PathBuf::from(flag(args, "--docs").unwrap_or("docs"));
    let lessons_dir = docs.join("lessons");
    std::fs::create_dir_all(&lessons_dir)
        .map_err(|e| format!("create {}: {e}", lessons_dir.display()))?;
    let inputs = positional(args);
    if inputs.is_empty() {
        return Err("usage: visualize publish <lesson.html>... [--docs docs]".into());
    }
    for input in inputs {
        let src = Path::new(input);
        // Audit M2: never silently no-op or copy arbitrary files.
        if !src.is_file() {
            return Err(format!(
                "publish: '{input}' does not exist or is not a file"
            ));
        }
        if src.extension().is_none_or(|x| x != "html") {
            return Err(format!("publish: '{input}' is not an .html lesson file"));
        }
        let bytes = read_capped(src, (PHONE_BUDGET * 2) as u64)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| format!("publish: '{input}' is not valid UTF-8"))?;
        let lesson = extract_manifest(&text)
            .and_then(|m| lesson_from_json(&m).ok())
            .ok_or_else(|| format!("publish: '{input}' has no parseable lesson manifest"))?;
        validate_or_err(&lesson)?;
        let name = src
            .file_name()
            .ok_or_else(|| format!("bad lesson path '{input}'"))?;
        let dst = lessons_dir.join(name);
        refuse_symlink(&dst)?;
        let same =
            src.canonicalize().ok().is_some() && src.canonicalize().ok() == dst.canonicalize().ok();
        if !same {
            std::fs::copy(src, &dst)
                .map_err(|e| format!("copy {} -> {}: {e}", src.display(), dst.display()))?;
        }
        println!("published {}", dst.display());
    }
    // Regenerate the gallery from every lesson already in docs/lessons/.
    let mut cards: Vec<(Lesson, usize, String)> = Vec::new();
    let entries = std::fs::read_dir(&lessons_dir)
        .map_err(|e| format!("read {}: {e}", lessons_dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|x| x == "html") {
            let html = match read_capped(&path, (PHONE_BUDGET * 2) as u64)
                .and_then(|b| String::from_utf8(b).map_err(|_| "not UTF-8".to_string()))
            {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("warning: skipping {}: {e}", path.display());
                    continue;
                }
            };
            match extract_manifest(&html).and_then(|m| lesson_from_json(&m).ok()) {
                Some(lesson) if lesson.validate().is_ok() => cards.push((
                    lesson,
                    html.len(),
                    path.file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                )),
                _ => eprintln!(
                    "warning: {} has no parseable/valid manifest — left out of the gallery",
                    path.display()
                ),
            }
        }
    }
    cards.sort_by(|a, b| a.0.slug.cmp(&b.0.slug));
    let index = docs.join("index.html");
    refuse_symlink(&index)?;
    std::fs::write(&index, gallery_index(&cards))
        .map_err(|e| format!("write {}: {e}", index.display()))?;
    println!(
        "{} regenerated with {} lesson(s)",
        index.display(),
        cards.len()
    );
    Ok(())
}

// ------------------------------------------------------- v5 parity: MCP,
// usage accounting, SVG export.

fn usage_log_path() -> PathBuf {
    mcp::usage_log_path()
}

// ------------------------------------------------------------------ voice

fn cmd_voice(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    let arg = pos.first().ok_or(
        "usage: visualize voice <lesson-dir> [--lang fa|en] [--rate auto|16000|8000] [--budget-kb 350] [--speed 1.0]",
    )?;
    let dir = lesson_dir(arg)?;
    let lesson = read_lesson(&dir)?;
    let lang = match flag(args, "--lang") {
        Some(code) => Some(
            voice::VoiceLang::parse(code)
                .ok_or_else(|| format!("--lang must be fa|en (recorded voice), got '{code}'"))?,
        ),
        None => None,
    };
    let sample_rate = match flag(args, "--rate") {
        None | Some("auto") => None,
        Some("16000") => Some(16_000),
        Some("8000") => Some(8_000),
        Some(other) => {
            return Err(format!("--rate must be auto|16000|8000, got '{other}'"));
        }
    };
    let budget_bytes = match flag(args, "--budget-kb") {
        Some(kb) => kb
            .parse::<usize>()
            .map(|kb| kb * 1024)
            .map_err(|_| format!("--budget-kb must be a whole number, got '{kb}'"))?,
        None => viz_player::audio::DEFAULT_AUDIO_BUDGET_BYTES,
    };
    let speed = match flag(args, "--speed") {
        Some(v) => v
            .parse::<f32>()
            .ok()
            .filter(|s| (0.5..=2.0).contains(s))
            .ok_or_else(|| format!("--speed must be 0.5..=2.0, got '{v}'"))?,
        None => 1.0,
    };
    let opts = voice::VoiceOptions {
        lang,
        sample_rate,
        budget_bytes,
        speed,
    };
    let report = voice::generate_lesson_voice(&dir, &lesson, &opts)?;
    for t in &report.tracks {
        println!(
            "voice/{}: {} ms, {} bytes, sha256 {}",
            t.file,
            t.duration_ms,
            t.bytes,
            &t.sha256[..16]
        );
    }
    println!(
        "{}: {} tracks, lang {}, {} Hz{}, total {} bytes / {} ms, embedded estimate {} bytes (budget {})",
        report.voice_dir.display(),
        report.tracks.len(),
        report.lang.code(),
        report.sample_rate,
        if report.downgraded {
            " (downgraded from 16000 for budget)"
        } else {
            ""
        },
        report.total_bytes,
        report.total_duration_ms,
        report.embedded_estimate_bytes,
        report.budget_bytes
    );
    println!(
        "formant voice: intelligible robotic narration, not neural quality;          device SpeechSynthesis remains the quality path where available"
    );
    Ok(())
}

fn cmd_voice_import(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    let (Some(dir_arg), Some(opus_arg)) = (pos.first(), pos.get(1)) else {
        return Err(
            "usage: visualize voice-import <lesson-dir> <opus-dir> [--budget-kb 350]".into(),
        );
    };
    let dir = lesson_dir(dir_arg)?;
    let lesson = read_lesson(&dir)?;
    let budget_bytes = match flag(args, "--budget-kb") {
        Some(kb) => kb
            .parse::<usize>()
            .map(|kb| kb * 1024)
            .map_err(|_| format!("--budget-kb must be a whole number, got '{kb}'"))?,
        None => viz_player::audio::DEFAULT_AUDIO_BUDGET_BYTES,
    };
    let report = voice::import_opus_tracks(&dir, &lesson, Path::new(opus_arg), budget_bytes)?;
    for t in &report.tracks {
        println!(
            "voice/{}: {} ms, {} bytes, {} bps, sha256 {}",
            t.file,
            t.duration_ms,
            t.bytes,
            t.bitrate_bps,
            &t.sha256[..16]
        );
    }
    println!(
        "{}: {} opus tracks, lang {}, total {} bytes / {} ms, embedded estimate {} bytes (budget {})",
        report.voice_dir.display(),
        report.tracks.len(),
        report.lang.code(),
        report.total_bytes,
        report.total_duration_ms,
        report.embedded_estimate_bytes,
        report.budget_bytes
    );
    println!(
        "pre-rendered opus: bytes/integrity proven; timbre quality is the owner ear test, not claimed"
    );
    Ok(())
}

/// Usage accounting (v5 parity, always on, local only, opt out with
/// VISUALIZE_NO_USAGE=1). One JSON line per command; no topic/content.
fn record_usage(cmd: &str, ok: bool) {
    if std::env::var_os("VISUALIZE_NO_USAGE").is_some() || cmd == "usage" {
        return;
    }
    let path = usage_log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let line = format!("{{\"ts\":{ts},\"cmd\":\"{cmd}\",\"ok\":{ok}}}\n");
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = f.write_all(line.as_bytes());
    }
}

fn cmd_usage(_args: &[String]) -> Result<(), String> {
    let (path, counts) = mcp::usage_counts();
    println!("usage log: {}", path.display());
    if counts.is_empty() {
        println!("(no recorded commands yet)");
    }
    for (cmd, (total, ok)) in counts {
        println!("{cmd}: {total} runs, {ok} ok");
    }
    Ok(())
}

/// MCP stdio server: JSON-RPC 2.0, 125 tools (viz_cli::mcp).
/// One request per line; notifications get no response.
fn cmd_mcp(_args: &[String]) -> Result<(), String> {
    use std::io::{BufRead, Write};
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(response) = mcp::handle(&line) {
            writeln!(stdout, "{response}").map_err(|e| e.to_string())?;
            stdout.flush().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Export a lesson as a standalone SVG (steps as nodes on a track).
fn cmd_export_svg(args: &[String]) -> Result<(), String> {
    let pos = positional(args);
    let dir = pos
        .first()
        .ok_or("usage: visualize export-svg <lesson-dir> [--out file.svg]")?;
    let lesson = read_lesson(&lesson_dir(dir)?)?;
    let svg = mcp::lesson_svg(&lesson);
    let out = flag(args, "--out")
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}.svg", lesson.slug));
    std::fs::write(&out, &svg).map_err(|e| format!("write {out}: {e}"))?;
    println!("{out}: {} bytes", svg.len());
    Ok(())
}

/// Cache key for wasm-bindgen output: first 16 hex of the raw WASM
/// SHA-256. Same bytes -> same key (reuse); any byte change -> new key.
fn bindgen_cache_key(raw_wasm: &[u8]) -> String {
    viz_core::evidence::sha256_hex(raw_wasm)[..16].to_string()
}

#[cfg(test)]
mod bindgen_cache_tests {
    use super::bindgen_cache_key;

    #[test]
    fn cache_key_stable_and_sensitive() {
        assert_eq!(bindgen_cache_key(b"wasm-a"), bindgen_cache_key(b"wasm-a"));
        assert_ne!(bindgen_cache_key(b"wasm-a"), bindgen_cache_key(b"wasm-b"));
        assert_eq!(bindgen_cache_key(b"wasm-a").len(), 16);
    }
}

/// SHA-256 over every file that can change the viz-web WASM: all
/// crate sources under `crates/*/src`, every `Cargo.toml`, and the
/// workspace `Cargo.lock`. Empty string on any read failure, which
/// forces a rebuild (fail-closed, never stale).
fn web_source_hash(root: &Path) -> String {
    fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> bool {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return false;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if !collect(&path, out) {
                    return false;
                }
            } else {
                out.push(path);
            }
        }
        true
    }
    let mut files = vec![root.join("Cargo.toml"), root.join("Cargo.lock")];
    let crates = root.join("crates");
    let Ok(entries) = std::fs::read_dir(&crates) else {
        return String::new();
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if dir.is_dir() {
            files.push(dir.join("Cargo.toml"));
            if !collect(&dir.join("src"), &mut files) {
                return String::new();
            }
        }
    }
    files.sort();
    let mut buf = Vec::new();
    for file in &files {
        let Ok(bytes) = std::fs::read(file) else {
            return String::new();
        };
        buf.extend_from_slice(file.to_string_lossy().as_bytes());
        buf.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        buf.extend_from_slice(&bytes);
    }
    viz_core::evidence::sha256_hex(&buf)
}

#[cfg(test)]
mod web_source_hash_tests {
    use super::web_source_hash;

    #[test]
    fn missing_tree_hashes_empty_forcing_rebuild() {
        assert_eq!(
            web_source_hash(std::path::Path::new("/nonexistent-r82")),
            ""
        );
    }
}
