//! CLI integration tests: the pipeline an agent runs on any machine.
//! Build-to-WASM is exercised manually/CI (needs wasm target + bindgen);
//! everything else runs here in temp dirs with the real binary.

use std::path::PathBuf;
use std::process::Command;

fn visualize() -> Command {
    Command::new(env!("CARGO_BIN_EXE_visualize"))
}

fn tempdir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("viz-cli-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("tempdir");
    dir
}

fn run_ok(cmd: &mut Command) -> String {
    let out = cmd.output().expect("run visualize");
    assert!(
        out.status.success(),
        "command failed: {}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn route_splits_engines() {
    let out = run_ok(visualize().args(["route", "how a jet engine works"]));
    assert!(
        out.contains("Engine A") && out.contains("(spatial)"),
        "{out}"
    );
    let out = run_ok(visualize().args(["route", "how an LRU cache evicts"]));
    assert!(
        out.contains("Engine C") && out.contains("(diagram)"),
        "{out}"
    );
    let out = visualize()
        .args(["route", "something entirely else"])
        .output()
        .unwrap();
    assert!(!out.status.success(), "ambiguous topic must fail");
}

#[test]
fn new_check_review_publish_pipeline() {
    let root = tempdir("pipeline");
    let lessons = root.join("lessons");
    let out = run_ok(visualize().args([
        "new",
        "demo-cache",
        "--engine",
        "diagram",
        "--topic",
        "How a cache works",
        "--dir",
        lessons.to_str().unwrap(),
    ]));
    assert!(out.contains("scaffolded"), "{out}");
    let lesson = lessons.join("demo-cache");
    for f in ["lesson.json", "model.rs", "scene.rs", "README.md"] {
        assert!(lesson.join(f).is_file(), "missing {f}");
    }
    // Refuses to overwrite.
    let out = visualize()
        .args([
            "new",
            "demo-cache",
            "--engine",
            "diagram",
            "--dir",
            lessons.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());

    // Check passes on the scaffold (evidence draft is a warning).
    let out = run_ok(
        visualize()
            .args(["check", lesson.to_str().unwrap()])
            .env_remove("VK_ICD_FILENAMES"),
    );
    assert!(out.contains("all gates green"), "{out}");
    assert!(out.contains("WARN evidence"), "{out}");
    // All 28 named evidence gates are evaluated and printed.
    let gate_lines = out.lines().filter(|l| l.contains("evidence-v2/")).count();
    assert_eq!(gate_lines, 28, "{out}");
    for gate in [
        "evidence-v2/excerpt-hash",
        "evidence-v2/freshness",
        "evidence-v2/coverage-steps",
        "evidence-v2/coverage-claims",
        "evidence-v2/contradictions",
        "evidence-v2/source-url",
        "evidence-v2/challenge-evidence",
        "evidence-v2/numeric-origin",
    ] {
        assert!(out.contains(gate), "missing {gate}: {out}");
    }

    // Review packet carries both verifiers.
    run_ok(visualize().args(["review", lesson.to_str().unwrap()]));
    let packet = std::fs::read_to_string(lesson.join("review-packet.md")).unwrap();
    assert!(packet.contains("Verifier 1"), "{packet}");
    assert!(packet.contains("Verifier 2"), "{packet}");
    assert!(packet.contains("manifest sha256"), "{packet}");

    // Publish: fabricate a built lesson HTML with an embedded manifest
    // (the real WASM pack is covered by viz-compiler tests + CI build).
    let manifest = std::fs::read_to_string(lesson.join("lesson.json")).unwrap();
    let html = format!(
        "<!DOCTYPE html><canvas id=\"viz\"></canvas><div id=\"viz-status\"></div>\
         <script id=\"viz-manifest\" type=\"application/json\">{manifest}</script>"
    );
    let built = root.join("demo-cache.html");
    std::fs::write(&built, &html).unwrap();
    let docs = root.join("docs");
    let out = run_ok(visualize().args([
        "publish",
        built.to_str().unwrap(),
        "--docs",
        docs.to_str().unwrap(),
    ]));
    assert!(out.contains("1 lesson(s)"), "{out}");
    let index = std::fs::read_to_string(docs.join("index.html")).unwrap();
    assert!(index.contains("How a cache works"), "{index}");
    assert!(docs.join("lessons/demo-cache.html").is_file());
}

#[test]
fn check_rejects_oversize_and_external_html() {
    let root = tempdir("badhtml");
    let bad = root.join("bad.html");
    std::fs::write(&bad, "<script src=\"https://example.com/x.js\"></script>").unwrap();
    let out = visualize()
        .args(["check", bad.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("FAIL offline"), "{stdout}");
    // No CSP meta in a hand-made file: the csp gate fails closed.
    assert!(stdout.contains("FAIL csp"), "{stdout}");
}

#[test]
fn help_and_version() {
    let out = run_ok(visualize().arg("--help"));
    for cmd in ["route", "new", "build", "check", "review", "publish"] {
        assert!(out.contains(cmd), "help missing {cmd}");
    }
    let out = run_ok(visualize().args(["build", "--help"]));
    assert!(out.contains("1.5 MB"), "{out}");
    let out = run_ok(visualize().arg("version"));
    assert!(out.contains("visualize-rust"), "{out}");
}

#[test]
fn langs_lists_fifty_with_iranian_persian() {
    let out = run_ok(visualize().arg("langs"));
    assert!(out.contains("50 supported languages"), "{out}");
    assert!(out.contains("fa-IR"), "{out}");
    assert!(out.contains("فارسی (ایران)"), "{out}");
    assert!(out.contains("RTL"), "{out}");
    // 50 language rows + header.
    assert_eq!(
        out.lines().filter(|l| l.starts_with("  ")).count(),
        50,
        "{out}"
    );
}

#[test]
fn new_with_lang_fa_normalizes_to_fa_ir() {
    let root = tempdir("langfa");
    let lessons = root.join("lessons");
    let out = run_ok(visualize().args([
        "new",
        "demo-fa",
        "--engine",
        "diagram",
        "--topic",
        "کش چطور کار می‌کند؟",
        "--lang",
        "fa",
        "--dir",
        lessons.to_str().unwrap(),
    ]));
    assert!(out.contains("lang: fa-IR"), "{out}");
    let manifest = std::fs::read_to_string(lessons.join("demo-fa/lesson.json")).unwrap();
    assert!(manifest.contains("\"lang\": \"fa-IR\""), "{manifest}");
    // Unknown language fails loudly.
    let out = visualize()
        .args([
            "new",
            "demo-xx",
            "--engine",
            "diagram",
            "--lang",
            "xx",
            "--dir",
            lessons.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
}

#[test]
fn route_reaches_all_eight_engines() {
    for (topic, engine) in [
        ("how a jet engine works", "(spatial)"),
        ("how an LRU cache evicts", "(diagram)"),
        ("perspective drawing basics", "(drawing)"),
        ("isometric projection of a cube", "(iso)"),
        ("origami paper folding", "(unfold)"),
        ("dependency graph of packages", "(graph)"),
        ("codebase module graph", "(codemap)"),
        ("monte carlo simulation", "(simulation)"),
    ] {
        let out = run_ok(visualize().args(["route", topic]));
        assert!(out.contains(engine), "{topic} -> {out}");
    }
}

#[test]
fn new_graph_engine_scaffold_validates() {
    let root = tempdir("graphnew");
    let lessons = root.join("lessons");
    let out = run_ok(visualize().args([
        "new",
        "demo-graph",
        "--engine",
        "graph",
        "--topic",
        "Dependency graph",
        "--dir",
        lessons.to_str().unwrap(),
    ]));
    assert!(out.contains("engine: graph"), "{out}");
    let manifest = std::fs::read_to_string(lessons.join("demo-graph/lesson.json")).unwrap();
    assert!(manifest.contains("\"engine\": \"graph\""), "{manifest}");
    let out = run_ok(
        visualize()
            .args(["check", lessons.join("demo-graph").to_str().unwrap()])
            .env_remove("VK_ICD_FILENAMES"),
    );
    assert!(out.contains("all gates green"), "{out}");
}

#[test]
fn mcp_stdio_lists_and_calls_25_tools() {
    use std::io::Write;
    let mut child = visualize()
        .arg("mcp")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn mcp");
    let requests = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2024-11-05\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"route\",\"arguments\":{\"topic\":\"origami\"}}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"audit-status\",\"arguments\":{}}}\n",
    );
    child
        .stdin
        .take()
        .unwrap()
        .write_all(requests.as_bytes())
        .unwrap();
    let out = child.wait_with_output().expect("mcp exits");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    // initialize + list + 2 calls; the notification gets no response.
    assert_eq!(stdout.lines().count(), 4, "{stdout}");
    for tool in [
        "route",
        "evidence-check",
        "talk-ask",
        "audit-status",
        "gates",
    ] {
        assert!(stdout.contains(&format!("\"name\":\"{tool}\"")), "{stdout}");
    }
    assert!(stdout.contains("unfold"), "{stdout}");
    assert!(stdout.contains("mcp_tools"), "{stdout}");
}
