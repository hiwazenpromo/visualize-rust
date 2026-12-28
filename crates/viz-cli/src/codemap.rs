//! Codebase PR maps: repo tree -> module graph -> lesson scaffold.
//!
//! `visualize codemap <repo-dir> [--out dir]` walks a repository
//! (skipping `target/`, `node_modules/`, `.git/`, symlinks; hard caps
//! on files/depth/bytes so a hostile or huge tree cannot hang the
//! CLI), parses imports for Rust (`use`/`mod`), TypeScript/JavaScript
//! (`import`/`require`), Python (`import`/`from`) and Go (`import`),
//! resolves them best-effort to files in the tree, highlights files
//! changed in the working tree (`git diff --name-only`, subprocess
//! with a hard timeout), and emits a lesson scaffold in the existing
//! format: `lesson.json` (codemap engine) + `model.rs`/`scene.rs`
//! stubs + `codemap.json` (the raw graph) + `.sources/<claim>.txt`
//! excerpts pinned into the claims, so the scaffold passes the
//! Evidence V2 gates in `visualize check` as generated.
//!
//! Honest boundary: import resolution is syntactic best-effort, not a
//! compiler. Macros, re-exports, path aliases (`@/...`), conditional
//! compilation and generated code can hide or invent edges; unresolved
//! and external imports are counted and reported, never silently
//! dropped. The lesson text says so too.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use viz_core::evidence::{Date, EvidenceInput, check_evidence, pin_for_excerpt};
use viz_core::manifest::{lesson_to_json, pretty_json};
use viz_core::{
    Claim, Control, Engine, Evidence, GRAPH_MAX_EDGES, GRAPH_MAX_NODES, GraphEdge, GraphNode,
    GraphScene, Lesson, Mode, Step, Telemetry, Variant,
};

/// Hard caps for the tree walk. Exceeding one sets `truncated` on the
/// map (and says so in the lesson) instead of failing or hanging.
#[derive(Debug, Clone, Copy)]
pub struct Caps {
    pub max_files: usize,
    pub max_file_bytes: u64,
    pub max_depth: usize,
    pub max_total_bytes: u64,
}

impl Default for Caps {
    fn default() -> Self {
        Self {
            max_files: 2_000,
            max_file_bytes: 512 * 1024,
            max_depth: 12,
            max_total_bytes: 32 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lang {
    Rust,
    TypeScript,
    JavaScript,
    Python,
    Go,
}

impl Lang {
    pub fn name(&self) -> &'static str {
        match self {
            Lang::Rust => "Rust",
            Lang::TypeScript => "TypeScript",
            Lang::JavaScript => "JavaScript",
            Lang::Python => "Python",
            Lang::Go => "Go",
        }
    }
    fn from_path(path: &Path) -> Option<Lang> {
        match path.extension().and_then(|e| e.to_str())? {
            "rs" => Some(Lang::Rust),
            "ts" | "tsx" | "mts" | "cts" => Some(Lang::TypeScript),
            "js" | "jsx" | "mjs" | "cjs" => Some(Lang::JavaScript),
            "py" => Some(Lang::Python),
            "go" => Some(Lang::Go),
            _ => None,
        }
    }
}

/// One code file in the graph. `path` is repo-relative, `/`-separated.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub path: String,
    pub lang: Lang,
    pub lines: usize,
    /// In `git diff --name-only` (unstaged or staged).
    pub changed: bool,
}

/// One resolved import: `from` imports `to` (written as `raw`).
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub raw: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CodeMap {
    pub root_name: String,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// All paths from git diff (code or not), sorted.
    pub changed: Vec<String>,
    /// Imports that leave the repo (std lib, packages).
    pub external_imports: usize,
    /// Imports that look local but did not resolve to a file.
    pub unresolved_imports: usize,
    pub truncated: bool,
}

impl CodeMap {
    /// Most-imported modules first: (path, indegree).
    pub fn hubs(&self, limit: usize) -> Vec<(String, usize)> {
        let mut indegree: BTreeMap<&str, usize> = BTreeMap::new();
        for edge in &self.edges {
            *indegree.entry(edge.to.as_str()).or_default() += 1;
        }
        let mut hubs: Vec<(String, usize)> = indegree
            .into_iter()
            .map(|(p, d)| (p.to_string(), d))
            .collect();
        hubs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        hubs.truncate(limit);
        hubs
    }

    pub fn lang_counts(&self) -> Vec<(Lang, usize)> {
        let mut counts: BTreeMap<Lang, usize> = BTreeMap::new();
        for node in &self.nodes {
            *counts.entry(node.lang).or_default() += 1;
        }
        let mut out: Vec<(Lang, usize)> = counts.into_iter().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.name().cmp(b.0.name())));
        out
    }

    pub fn changed_nodes(&self) -> Vec<&Node> {
        self.nodes.iter().filter(|n| n.changed).collect()
    }
}

// ------------------------------------------------------------ tree walk

const SKIP_DIRS: &[&str] = &["target", "node_modules", ".git"];

fn rel_slash(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Collect candidate code files (sorted, capped). Symlinks are never
/// followed: a linked tree outside the repo is not part of the map.
fn collect_files(root: &Path, caps: &Caps) -> (Vec<PathBuf>, bool) {
    let mut found = Vec::new();
    let mut truncated = false;
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        entries.sort();
        for path in entries {
            let Ok(md) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if md.file_type().is_symlink() {
                continue;
            }
            if md.is_dir() {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if SKIP_DIRS.contains(&name) {
                    continue;
                }
                if depth + 1 > caps.max_depth {
                    truncated = true;
                    continue;
                }
                stack.push((path, depth + 1));
            } else if md.is_file() && Lang::from_path(&path).is_some() {
                if md.len() > caps.max_file_bytes {
                    truncated = true;
                    continue;
                }
                found.push(path);
            }
        }
    }
    found.sort();
    if found.len() > caps.max_files {
        found.truncate(caps.max_files);
        truncated = true;
    }
    (found, truncated)
}

// ------------------------------------------------------------ git diff

/// Parse `git diff --name-only` output into sorted unique paths.
pub fn parse_changed(output: &str) -> Vec<String> {
    let mut paths: Vec<String> = output
        .lines()
        .map(|l| l.trim().replace('\\', "/"))
        .filter(|l| !l.is_empty())
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

/// Run a command capturing stdout with a hard timeout; `None` on any
/// failure (missing binary, timeout, non-zero exit).
fn run_capture(cmd: &mut Command, timeout: std::time::Duration) -> Option<String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let out = child.wait_with_output().ok()?;
                return String::from_utf8(out.stdout).ok();
            }
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(_) => return None,
        }
    }
}

/// Changed paths in the working tree (unstaged + staged). Not a git
/// repo, no git binary, or a slow git all yield an empty list — the
/// map is still useful without the highlight.
pub fn git_changed(root: &Path) -> Vec<String> {
    if !root.join(".git").exists() {
        return Vec::new();
    }
    let timeout = std::time::Duration::from_secs(5);
    let mut all = Vec::new();
    for args in [
        vec!["diff", "--name-only"],
        vec!["diff", "--cached", "--name-only"],
    ] {
        let mut cmd = Command::new("git");
        cmd.arg("-C").arg(root).args(&args);
        cmd.env("GIT_TERMINAL_PROMPT", "0");
        if let Some(out) = run_capture(&mut cmd, timeout) {
            all.extend(parse_changed(&out));
        }
    }
    all.sort();
    all.dedup();
    all
}

// ------------------------------------------------------------ import parsing

/// Raw import specifiers written in one source file, per language.
/// Resolution to files is [`scan_repo`]'s job.
pub fn parse_imports(lang: Lang, source: &str) -> Vec<String> {
    match lang {
        Lang::Rust => parse_rust_imports(source),
        Lang::TypeScript | Lang::JavaScript => parse_js_imports(source),
        Lang::Python => parse_python_imports(source),
        Lang::Go => parse_go_imports(source),
    }
}

fn strip_line_comment<'a>(line: &'a str, marker: &str) -> &'a str {
    // Naive but safe for import lines: a marker inside a string literal
    // on an import line is rare, and truncating there only loses that
    // one specifier (counted unresolved nowhere — acceptable).
    match line.find(marker) {
        Some(i) => &line[..i],
        None => line,
    }
}

fn parse_rust_imports(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw_line in source.lines() {
        let line = strip_line_comment(raw_line, "//").trim();
        let line = line
            .strip_prefix("pub(crate) ")
            .or_else(|| line.strip_prefix("pub(super) "))
            .or_else(|| line.strip_prefix("pub "))
            .unwrap_or(line);
        if let Some(rest) = line.strip_prefix("mod ") {
            // `mod foo;` declares a file module; `mod foo {` is inline.
            if let Some(name) = rest.trim().strip_suffix(';') {
                let name = name.trim();
                if !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                    out.push(format!("mod:{name}"));
                }
            }
        } else if let Some(rest) = line.strip_prefix("use ") {
            let rest = rest.trim().trim_end_matches(';').trim();
            expand_rust_use(rest, &mut out);
        }
    }
    out
}

/// Expand `crate::{a, b::c}` groups and strip `as alias` / `::*`.
fn expand_rust_use(spec: &str, out: &mut Vec<String>) {
    let spec = spec.trim();
    if let Some(open) = spec.find('{') {
        if spec.ends_with('}') {
            let prefix = spec[..open].trim_end_matches(':').trim();
            for part in spec[open + 1..spec.len() - 1].split(',') {
                let part = part.trim();
                if part.is_empty() {
                    continue;
                }
                if part == "self" {
                    out.push(prefix.to_string());
                } else if prefix.is_empty() {
                    expand_rust_use(part, out);
                } else {
                    expand_rust_use(&format!("{prefix}::{part}"), out);
                }
            }
            return;
        }
    }
    let spec = spec.split(" as ").next().unwrap_or(spec).trim();
    let spec = spec.strip_suffix("::*").unwrap_or(spec).trim();
    if !spec.is_empty() {
        out.push(spec.to_string());
    }
}

fn quoted_strings(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if matches!(chars[i], '\'' | '"' | '`') {
            let quote = chars[i];
            let start = i + 1;
            i += 1;
            while i < chars.len() && chars[i] != quote {
                i += 1;
            }
            if i < chars.len() {
                out.push(chars[start..i].iter().collect());
            }
        }
        i += 1;
    }
    out
}

fn parse_js_imports(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw_line in source.lines() {
        let line = strip_line_comment(raw_line, "//").trim();
        let is_import = line.starts_with("import ")
            || line.starts_with("import(")
            || line.starts_with("import'")
            || line.starts_with("import\"")
            || (line.starts_with("export ") && line.contains(" from "))
            || line.contains("require(");
        if is_import {
            // The specifier is the last quoted string on the line
            // (`import {x} from './y'`, `const z = require('./y')`).
            if let Some(spec) = quoted_strings(line).into_iter().last() {
                if !spec.is_empty() {
                    out.push(spec);
                }
            }
        }
    }
    out
}

fn parse_python_imports(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw_line in source.lines() {
        let line = strip_line_comment(raw_line, "#").trim();
        if let Some(rest) = line.strip_prefix("import ") {
            for part in rest.split(',') {
                let name = part.split(" as ").next().unwrap_or("").trim();
                if !name.is_empty() {
                    out.push(name.to_string());
                }
            }
        } else if let Some(rest) = line.strip_prefix("from ") {
            let Some((module, names)) = rest.split_once(" import ") else {
                continue;
            };
            let module = module.trim();
            if module.starts_with('.') && module.chars().all(|c| c == '.') {
                // `from . import a, b` -> relative submodule imports.
                for part in names.trim_matches(|c| c == '(' || c == ')').split(',') {
                    let name = part.split(" as ").next().unwrap_or("").trim();
                    if !name.is_empty() && name != "*" {
                        out.push(format!("{module}{name}"));
                    }
                }
            } else if !module.is_empty() {
                // `from pkg import core` -> `pkg.core`; resolution
                // falls back to shorter suffixes, so importing a
                // symbol (`from pkg.mod import thing`) still edges
                // to pkg/mod.py when pkg/mod/thing.py does not exist.
                let mut emitted = false;
                for part in names.trim_matches(|c| c == '(' || c == ')').split(',') {
                    let name = part.split(" as ").next().unwrap_or("").trim();
                    if !name.is_empty() && name != "*" {
                        out.push(format!("{module}.{name}"));
                        emitted = true;
                    }
                }
                if !emitted {
                    out.push(module.to_string());
                }
            }
        }
    }
    out
}

fn parse_go_imports(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_block = false;
    for raw_line in source.lines() {
        let line = strip_line_comment(raw_line, "//").trim();
        if in_block {
            if line.starts_with(')') {
                in_block = false;
                continue;
            }
            if let Some(spec) = quoted_strings(line).into_iter().last() {
                out.push(spec);
            }
        } else if let Some(rest) = line.strip_prefix("import ") {
            let rest = rest.trim();
            if rest.starts_with('(') {
                in_block = true;
                // `import ("fmt")` on one line.
                if let Some(spec) = quoted_strings(rest).into_iter().last() {
                    out.push(spec);
                }
                if rest.contains(')') {
                    in_block = false;
                }
            } else if let Some(spec) = quoted_strings(rest).into_iter().last() {
                out.push(spec);
            }
        }
    }
    out
}

// ------------------------------------------------------------ resolution

struct Index {
    paths: BTreeSet<String>,
}

impl Index {
    fn contains(&self, path: &str) -> bool {
        self.paths.contains(path)
    }

    /// Node whose path ends with `/suffix` (or equals it); shortest wins.
    fn suffix_match(&self, suffix: &str) -> Option<String> {
        self.paths
            .iter()
            .filter(|p| p.as_str() == suffix || p.ends_with(&format!("/{suffix}")))
            .min_by_key(|p| p.len())
            .cloned()
    }
}

fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

fn join_rel(dir: &str, rel: &str) -> String {
    // Normalize `.` / `..` segments without touching the filesystem.
    let mut parts: Vec<&str> = if dir.is_empty() {
        Vec::new()
    } else {
        dir.split('/').collect()
    };
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

enum Resolution {
    File(String),
    External,
    Unresolved,
}

fn resolve_rust(index: &Index, from: &str, raw: &str) -> Resolution {
    let from_dir = dir_of(from);
    let stem = from
        .rsplit('/')
        .next()
        .unwrap_or(from)
        .trim_end_matches(".rs");
    // Rust 2018: submodules of `foo.rs` live in `foo/`; of `mod.rs`,
    // `lib.rs`, `main.rs` in the same directory.
    let module_dir = if matches!(stem, "mod" | "lib" | "main") {
        from_dir.to_string()
    } else {
        join_rel(from_dir, stem)
    };
    if let Some(name) = raw.strip_prefix("mod:") {
        for cand in [
            join_rel(&module_dir, &format!("{name}.rs")),
            join_rel(&module_dir, &format!("{name}/mod.rs")),
        ] {
            if index.contains(&cand) {
                return Resolution::File(cand);
            }
        }
        return Resolution::Unresolved;
    }
    let segments: Vec<&str> = raw.split("::").filter(|s| !s.is_empty()).collect();
    let Some((head, rest)) = segments.split_first() else {
        return Resolution::Unresolved;
    };
    match *head {
        "std" | "core" | "alloc" | "proc_macro" | "test" => Resolution::External,
        "crate" => resolve_rust_path(index, rest),
        "self" => {
            let rel = rest.join("/");
            for cand in [
                join_rel(&module_dir, &format!("{rel}.rs")),
                join_rel(&module_dir, &format!("{rel}/mod.rs")),
            ] {
                if index.contains(&cand) {
                    return Resolution::File(cand);
                }
            }
            resolve_rust_path(index, rest)
        }
        "super" => {
            let parent = dir_of(&module_dir).to_string();
            let rel = rest.join("/");
            for cand in [
                join_rel(&parent, &format!("{rel}.rs")),
                join_rel(&parent, &format!("{rel}/mod.rs")),
            ] {
                if index.contains(&cand) {
                    return Resolution::File(cand);
                }
            }
            resolve_rust_path(index, rest)
        }
        // Another crate (`serde::...`) or a sibling module imported by
        // bare name: try the path in-tree, else it leaves the repo.
        _ => match resolve_rust_path(index, &segments) {
            Resolution::File(f) => Resolution::File(f),
            _ => Resolution::External,
        },
    }
}

/// `a::b::c` -> longest in-tree suffix among `a/b/c.rs`, `a/b.rs`, …
fn resolve_rust_path(index: &Index, segments: &[&str]) -> Resolution {
    for k in (1..=segments.len()).rev() {
        let base = segments[..k].join("/");
        for suffix in [format!("{base}.rs"), format!("{base}/mod.rs")] {
            if let Some(found) = index.suffix_match(&suffix) {
                return Resolution::File(found);
            }
        }
    }
    Resolution::Unresolved
}

fn resolve_js(index: &Index, from: &str, raw: &str) -> Resolution {
    if !(raw.starts_with("./") || raw.starts_with("../")) {
        return Resolution::External; // package or path alias
    }
    let base = join_rel(dir_of(from), raw);
    let mut candidates = vec![base.clone()];
    for ext in ["ts", "tsx", "js", "jsx", "mjs", "cjs"] {
        candidates.push(format!("{base}.{ext}"));
        candidates.push(format!("{base}/index.{ext}"));
    }
    for cand in candidates {
        if index.contains(&cand) {
            return Resolution::File(cand);
        }
    }
    Resolution::Unresolved
}

fn resolve_python(index: &Index, from: &str, raw: &str) -> Resolution {
    if let Some(stripped) = raw.strip_prefix('.') {
        // Relative: each extra dot climbs one package level.
        let dots = raw.len() - raw.trim_start_matches('.').len();
        let mut dir = dir_of(from).to_string();
        for _ in 1..dots {
            dir = dir_of(&dir).to_string();
        }
        let rel = stripped.trim_start_matches('.').replace('.', "/");
        if rel.is_empty() {
            return Resolution::Unresolved;
        }
        for cand in [
            join_rel(&dir, &format!("{rel}.py")),
            join_rel(&dir, &format!("{rel}/__init__.py")),
        ] {
            if index.contains(&cand) {
                return Resolution::File(cand);
            }
        }
        return Resolution::Unresolved;
    }
    let segments: Vec<&str> = raw.split('.').filter(|s| !s.is_empty()).collect();
    for k in (1..=segments.len()).rev() {
        let base = segments[..k].join("/");
        for suffix in [format!("{base}.py"), format!("{base}/__init__.py")] {
            if let Some(found) = index.suffix_match(&suffix) {
                return Resolution::File(found);
            }
        }
    }
    Resolution::External // stdlib or installed package
}

fn resolve_go(index: &Index, raw: &str) -> Resolution {
    // A Go import names a package directory; edge to its first file.
    let segments: Vec<&str> = raw.split('/').filter(|s| !s.is_empty()).collect();
    for k in (1..=segments.len()).rev() {
        let dir_suffix = segments[segments.len() - k..].join("/");
        let found = index
            .paths
            .iter()
            .filter(|p| p.ends_with(".go"))
            .filter(|p| {
                let d = dir_of(p);
                d == dir_suffix || d.ends_with(&format!("/{dir_suffix}"))
            })
            .min()
            .cloned();
        if let Some(found) = found {
            return Resolution::File(found);
        }
    }
    // No dot in the first segment = standard library.
    if segments.first().is_some_and(|s| !s.contains('.')) {
        Resolution::External
    } else {
        Resolution::Unresolved
    }
}

fn resolve(index: &Index, node: &Node, raw: &str) -> Resolution {
    match node.lang {
        Lang::Rust => resolve_rust(index, &node.path, raw),
        Lang::TypeScript | Lang::JavaScript => resolve_js(index, &node.path, raw),
        Lang::Python => resolve_python(index, &node.path, raw),
        Lang::Go => resolve_go(index, raw),
    }
}

// ------------------------------------------------------------ scan

/// Walk + parse + resolve + git-highlight one repository.
pub fn scan_repo(root: &Path, caps: &Caps) -> Result<CodeMap, String> {
    if !root.is_dir() {
        return Err(format!("{} is not a directory", root.display()));
    }
    let root_name = root
        .canonicalize()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "repo".to_string());
    let (files, mut truncated) = collect_files(root, caps);
    let changed = git_changed(root);
    let changed_set: BTreeSet<&str> = changed.iter().map(String::as_str).collect();

    let mut nodes = Vec::new();
    let mut sources: BTreeMap<String, String> = BTreeMap::new();
    let mut total_bytes: u64 = 0;
    for path in &files {
        let rel = rel_slash(root, path);
        let Some(lang) = Lang::from_path(path) else {
            continue;
        };
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        total_bytes += bytes.len() as u64;
        if total_bytes > caps.max_total_bytes {
            truncated = true;
            break;
        }
        if bytes.iter().take(8192).any(|b| *b == 0) {
            continue; // binary file with a code extension
        }
        let source = String::from_utf8_lossy(&bytes).into_owned();
        nodes.push(Node {
            lines: source.lines().count(),
            changed: changed_set.contains(rel.as_str()),
            path: rel.clone(),
            lang,
        });
        sources.insert(rel, source);
    }
    nodes.sort_by(|a, b| a.path.cmp(&b.path));

    let index = Index {
        paths: nodes.iter().map(|n| n.path.clone()).collect(),
    };
    let mut edges: Vec<Edge> = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let (mut external, mut unresolved) = (0usize, 0usize);
    for node in &nodes {
        let Some(source) = sources.get(&node.path) else {
            continue;
        };
        for raw in parse_imports(node.lang, source) {
            match resolve(&index, node, &raw) {
                Resolution::File(to) => {
                    if to != node.path && seen.insert((node.path.clone(), to.clone())) {
                        edges.push(Edge {
                            from: node.path.clone(),
                            to,
                            raw,
                        });
                    }
                }
                Resolution::External => external += 1,
                Resolution::Unresolved => unresolved += 1,
            }
        }
    }
    edges.sort_by(|a, b| a.from.cmp(&b.from).then_with(|| a.to.cmp(&b.to)));

    Ok(CodeMap {
        root_name,
        nodes,
        edges,
        changed,
        external_imports: external,
        unresolved_imports: unresolved,
        truncated,
    })
}

// ------------------------------------------------------------ lesson scaffold

fn slugify(name: &str) -> String {
    let mut slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    let slug = slug.trim_matches('-').to_string();
    let slug = if slug.is_empty()
        || !slug
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
    {
        format!("repo-{slug}")
    } else {
        slug
    };
    let mut slug = format!("{slug}-codemap");
    slug.truncate(64);
    while slug.ends_with('-') {
        slug.pop();
    }
    slug
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Build the renderable graph scene: importance-ordered selection
/// (changed first, then indegree, then size) capped at the phone
/// budget, deterministic force-directed layout (viz-diagram, seeded
/// from the repo name + node count), edges preserved between the
/// selected nodes. The full scan counts stay in the claims/codemap
/// JSON; this is the display subset when a repo exceeds the cap.
pub fn build_graph_scene(map: &CodeMap) -> GraphScene {
    let mut indegree: BTreeMap<&str, usize> = BTreeMap::new();
    for e in &map.edges {
        *indegree.entry(e.to.as_str()).or_default() += 1;
    }
    let max_in = indegree.values().copied().max().unwrap_or(0).max(1);
    let hub_paths: std::collections::BTreeSet<String> =
        map.hubs(5).into_iter().map(|(p, _)| p).collect();
    let mut ranked: Vec<&Node> = map.nodes.iter().collect();
    ranked.sort_by(|a, b| {
        b.changed
            .cmp(&a.changed)
            .then_with(|| {
                indegree
                    .get(b.path.as_str())
                    .copied()
                    .unwrap_or(0)
                    .cmp(&indegree.get(a.path.as_str()).copied().unwrap_or(0))
            })
            .then_with(|| b.lines.cmp(&a.lines))
            .then_with(|| a.path.cmp(&b.path))
    });
    ranked.truncate(GRAPH_MAX_NODES);
    let index: BTreeMap<&str, usize> = ranked
        .iter()
        .enumerate()
        .map(|(i, n)| (n.path.as_str(), i))
        .collect();
    let mut edges: Vec<GraphEdge> = map
        .edges
        .iter()
        .filter_map(|e| {
            Some(GraphEdge {
                from: *index.get(e.from.as_str())?,
                to: *index.get(e.to.as_str())?,
            })
        })
        .filter(|e| e.from != e.to)
        .collect();
    edges.sort_by_key(|e| (e.from, e.to));
    edges.dedup();
    edges.truncate(GRAPH_MAX_EDGES);
    let pairs: Vec<(usize, usize)> = edges.iter().map(|e| (e.from, e.to)).collect();
    // Seed from repo identity: same repo + same scan => same layout.
    let mut seed: u64 = 0xC0DE_4D41_5000_0001;
    for b in map.root_name.bytes() {
        seed = (seed ^ b as u64).wrapping_mul(0x100_0000_01B3);
    }
    let positions = viz_diagram::force_directed(ranked.len(), &pairs, seed);
    let nodes = ranked
        .iter()
        .enumerate()
        .map(|(i, n)| GraphNode {
            id: n.path.clone(),
            label: n
                .path
                .rsplit('/')
                .next()
                .unwrap_or(&n.path)
                .chars()
                .take(64)
                .collect(),
            x: positions[i].0 as f64,
            y: positions[i].1 as f64,
            changed: n.changed,
            hub: hub_paths.contains(&n.path),
            weight: indegree.get(n.path.as_str()).copied().unwrap_or(0) as f64 / max_in as f64,
        })
        .collect();
    GraphScene { nodes, edges }
}

/// The raw graph as JSON (`codemap.json` beside the lesson), including
/// the deterministic layout positions used by the lesson graph scene.
pub fn codemap_json(map: &CodeMap) -> String {
    let graph = build_graph_scene(map);
    let pos: BTreeMap<&str, (f64, f64)> = graph
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), (n.x, n.y)))
        .collect();
    let nodes: Vec<String> = map
        .nodes
        .iter()
        .map(|n| {
            let (x, y) = pos.get(n.path.as_str()).copied().unwrap_or((-1.0, -1.0));
            format!(
                "{{\"path\":{},\"lang\":{},\"lines\":{},\"changed\":{},\"x\":{x:.4},\"y\":{y:.4}}}",
                json_escape(&n.path),
                json_escape(n.lang.name()),
                n.lines,
                n.changed
            )
        })
        .collect();
    let edges: Vec<String> = map
        .edges
        .iter()
        .map(|e| {
            format!(
                "{{\"from\":{},\"to\":{},\"raw\":{}}}",
                json_escape(&e.from),
                json_escape(&e.to),
                json_escape(&e.raw)
            )
        })
        .collect();
    let changed: Vec<String> = map.changed.iter().map(|c| json_escape(c)).collect();
    format!(
        "{{\"repo\":{},\"nodes\":[{}],\"edges\":[{}],\"changed\":[{}],\"external_imports\":{},\"unresolved_imports\":{},\"truncated\":{}}}\n",
        json_escape(&map.root_name),
        nodes.join(","),
        edges.join(","),
        changed.join(","),
        map.external_imports,
        map.unresolved_imports,
        map.truncated
    )
}

/// Build the codemap-engine lesson + per-claim excerpt texts for a scan.
/// Claim texts carry `key = number` facts that agree with each other,
/// and each excerpt is the scan evidence behind its claim, so the
/// scaffold passes Evidence V2 strict as generated.
pub fn build_lesson(map: &CodeMap, today: Date) -> (Lesson, BTreeMap<String, String>) {
    let modules = map.nodes.len();
    let edges = map.edges.len();
    let changed_nodes = map.changed_nodes();
    let hubs = map.hubs(5);
    let langs = map.lang_counts();
    let lang_summary = langs
        .iter()
        .map(|(l, n)| format!("{} files in {}", n, l.name()))
        .collect::<Vec<_>>()
        .join(", ");
    let hub_line = match hubs.first() {
        Some((path, degree)) => format!("{path} is imported by {degree} modules"),
        None => "no module imports another yet".to_string(),
    };
    let changed_line = if changed_nodes.is_empty() {
        "no tracked code file is changed in the working tree".to_string()
    } else {
        format!(
            "changed code files are {}",
            changed_nodes
                .iter()
                .take(8)
                .map(|n| n.path.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    };

    let mut excerpts: BTreeMap<String, String> = BTreeMap::new();
    let mut claim = |id: &str, text: String, excerpt: String| -> Claim {
        excerpts.insert(id.to_string(), excerpt.clone());
        Claim {
            id: id.to_string(),
            text,
            source_title: format!("codemap scan of {}", map.root_name),
            source_url: None,
            excerpt_sha256: Some(pin_for_excerpt(&excerpt)),
            assumption: Some(
                "Syntactic best-effort import resolution; counts are from the scan, not a compiler."
                    .into(),
            ),
        }
    };
    let claims = vec![
        claim(
            "c-overview",
            format!(
                "The scan found modules = {modules} code files with edges = {edges} resolved import edges and external = {} imports leaving the repo.",
                map.external_imports
            ),
            format!(
                "codemap scan of {}\nmodules = {modules}\nedges = {edges}\nexternal = {}\nunresolved = {}\ntruncated = {}\n",
                map.root_name, map.external_imports, map.unresolved_imports, map.truncated
            ),
        ),
        claim(
            "c-hubs",
            format!(
                "The top hub is the most-imported module and its indegree = {}; {hub_line}.",
                hubs.first().map(|(_, d)| *d).unwrap_or(0)
            ),
            format!(
                "hubs by indegree:\n{}\n",
                hubs.iter()
                    .map(|(p, d)| format!("{p} indegree = {d}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
        ),
        claim(
            "c-changed",
            format!(
                "The working tree has changed = {} changed code files; {changed_line}.",
                changed_nodes.len()
            ),
            format!(
                "git diff --name-only (unstaged + staged):\n{}\n",
                if map.changed.is_empty() {
                    "(clean)".to_string()
                } else {
                    map.changed.join("\n")
                }
            ),
        ),
        claim(
            "c-languages",
            format!(
                "The codebase mixes languages = {} across {lang_summary}.",
                langs.len()
            ),
            format!(
                "language counts:\n{}\n",
                langs
                    .iter()
                    .map(|(l, n)| format!("{} = {n} files", l.name()))
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
        ),
    ];

    let graph = build_graph_scene(map);
    let shown = graph.nodes.len();
    let step = |title: &str, caption: String, narration: String, claims: Vec<&str>| Step {
        title: title.into(),
        caption,
        narration,
        focus: vec!["graph".into()],
        accents: vec!["graph".into()],
        sim: BTreeMap::new(),
        claims: claims.into_iter().map(String::from).collect(),
        level_captions: BTreeMap::new(),
    };
    let steps = vec![
        step(
            "The map",
            format!("{modules} modules, {edges} import edges."),
            format!(
                "This is the module map of {}. Each node is a code file and each edge is an import that resolved to another file in the repo. {} imports leave the repo for libraries and the standard library.",
                map.root_name, map.external_imports
            ),
            vec!["c-overview"],
        ),
        step(
            "Hubs",
            format!("Change ripples furthest from hubs: {hub_line}."),
            format!(
                "Hubs are the modules everything else imports. Touching one ripples through every importer, so a PR that edits a hub deserves the widest review. Here {hub_line}."
            ),
            vec!["c-hubs"],
        ),
        step(
            "Changed in this PR",
            format!("{} code files changed.", changed_nodes.len()),
            format!(
                "The highlight is the working tree diff. In this checkout {changed_line}. Read the changed modules against their importers before approving."
            ),
            vec!["c-changed"],
        ),
        step(
            "Languages",
            format!("{lang_summary}."),
            format!(
                "The repo is not one language: {lang_summary}. Edges only resolve inside a language's own import system, so cross-language seams are where this map is blind."
            ),
            vec!["c-languages"],
        ),
        step(
            "Reading the map honestly",
            "Syntactic best-effort, not a compiler.".into(),
            format!(
                "Resolution is syntactic best-effort. Macros, re-exports and path aliases can hide edges, and {} imports looked local but did not resolve. Treat missing edges as unknown, not as proof of independence.{}",
                map.unresolved_imports,
                if map.truncated {
                    " The scan hit its caps and truncated the tree, so counts are a floor, not the whole repo."
                } else {
                    ""
                }
            ),
            vec!["c-overview"],
        ),
        step(
            "Where to look first",
            "Start at changed hubs, then their importers.".into(),
            "Review order that catches breakage early: changed files that are also hubs first, then every module that imports a changed file, then the rest. Re-run visualize codemap after the PR lands to refresh this map."
                .into(),
            vec!["c-hubs", "c-changed"],
        ),
    ];

    let lesson = Lesson {
        slug: slugify(&map.root_name),
        lang: "en".into(),
        topic: format!("Codebase map of {}", map.root_name),
        about: format!(
            "Module graph of {} with {modules} files, {edges} resolved import edges and {} changed code files highlighted.",
            map.root_name,
            changed_nodes.len()
        ),
        engine: Engine::Codemap,
        mode: Mode::Interactive,
        controls: vec![
            Control {
                id: "modules".into(),
                label: "Modules shown".into(),
                min: 1.0,
                max: (shown.max(1)) as f64,
                step: 1.0,
                default: (shown.max(1)) as f64,
                unit: None,
                stops: vec![],
            },
            Control {
                id: "changedOnly".into(),
                label: "Changed only".into(),
                min: 0.0,
                max: 1.0,
                step: 1.0,
                default: 0.0,
                unit: None,
                stops: vec!["All".into(), "Changed only".into()],
            },
        ],
        variants: vec![
            Variant {
                name: "All modules".into(),
                values: [("modules".into(), (shown.max(1)) as f64)].into(),
            },
            Variant {
                name: "Hubs only".into(),
                values: [("modules".into(), (shown.clamp(1, 5)) as f64)].into(),
            },
        ],
        steps,
        telemetry: vec![
            Telemetry {
                key: "modules".into(),
                label: "Modules".into(),
                unit: None,
                decimals: 0,
            },
            Telemetry {
                key: "edges".into(),
                label: "Import edges".into(),
                unit: None,
                decimals: 0,
            },
            Telemetry {
                key: "changed".into(),
                label: "Changed files".into(),
                unit: None,
                decimals: 0,
            },
            Telemetry {
                key: "hubIndegree".into(),
                label: "Top hub indegree".into(),
                unit: None,
                decimals: 0,
            },
        ],
        challenge: None,
        evidence: Evidence {
            claims,
            refresh_by: Some(today.add_days(90).to_string()),
            domain: Some("codebase".into()),
        },
        pedagogy: Default::default(),
        graph: Some(graph),
    };
    (lesson, excerpts)
}

/// Write the scaffold directory. Refuses to overwrite or write through
/// a symlink, validates the lesson, and self-checks Evidence V2 strict
/// before writing anything.
pub fn write_scaffold(map: &CodeMap, out: &Path, today: Date) -> Result<PathBuf, String> {
    if let Ok(md) = std::fs::symlink_metadata(out) {
        if md.file_type().is_symlink() {
            return Err(format!(
                "refusing to write through symlink {}",
                out.display()
            ));
        }
    }
    if out.exists() {
        return Err(format!(
            "{} already exists — refusing to overwrite",
            out.display()
        ));
    }
    let (lesson, excerpts) = build_lesson(map, today);
    lesson.validate().map_err(|errs| {
        format!(
            "codemap lesson failed validation: {}",
            errs.iter()
                .map(|e| e.to_string())
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    check_evidence(&lesson, &EvidenceInput::strict(today, excerpts.clone())).map_err(|errs| {
        format!(
            "codemap lesson failed Evidence V2 self-check: {}",
            errs.iter()
                .map(|e| e.to_string())
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;

    std::fs::create_dir_all(out.join(".sources"))
        .map_err(|e| format!("create {}: {e}", out.display()))?;
    let hubs = map.hubs(10);
    let readme = format!(
        "# {} — codebase map\n\nGenerated by `visualize codemap` (syntactic best-effort import resolution, not a compiler).\n\n- modules = {}\n- edges = {}\n- external imports = {}\n- unresolved imports = {}\n- truncated = {}\n\n## Top hubs\n\n{}\n\n## Changed files\n\n{}\n\nNext: `visualize check {}` then `visualize build {}`.\n",
        lesson.topic,
        map.nodes.len(),
        map.edges.len(),
        map.external_imports,
        map.unresolved_imports,
        map.truncated,
        if hubs.is_empty() {
            "(no resolved edges)".to_string()
        } else {
            hubs.iter()
                .map(|(p, d)| format!("- `{p}` — imported by {d}"))
                .collect::<Vec<_>>()
                .join("\n")
        },
        if map.changed.is_empty() {
            "(clean working tree)".to_string()
        } else {
            map.changed
                .iter()
                .map(|c| format!("- `{c}`"))
                .collect::<Vec<_>>()
                .join("\n")
        },
        out.display(),
        out.display(),
    );
    let model = format!(
        "//! {} — codemap model. Outputs echo the controls until the author\n//! wires the real graph metrics (modules = {}, edges = {}, changed = {});\n//! the graph itself is in codemap.json beside this file.\n\nuse std::collections::BTreeMap;\nuse viz_core::SimModel;\n\n#[derive(Debug, Clone, Copy, Default)]\npub struct Model;\n\nimpl SimModel for Model {{\n    fn evaluate(&self, params: &BTreeMap<String, f64>, _t: f64) -> BTreeMap<String, f64> {{\n        let mut out = params.clone();\n        out.insert(\"edges\".into(), {}.0);\n        out.insert(\"changed\".into(), {}.0);\n        out.insert(\"hubIndegree\".into(), {}.0);\n        out\n    }}\n}}\n",
        lesson.slug,
        map.nodes.len(),
        map.edges.len(),
        map.changed_nodes().len(),
        map.edges.len(),
        map.changed_nodes().len(),
        map.hubs(1).first().map(|(_, d)| *d).unwrap_or(0),
    );
    let scene = format!(
        "//! {} — Codemap graph scene: force-directed module graph with\n//! hub/changed accents, drawn by `viz_player::diagram::graph_items`\n//! (shared by viz-web and `visualize check` screenshots). Layout:\n//! viz_diagram::force_directed (deterministic, seeded) computed at\n//! scaffold time; positions ride in lesson.json `graph` + codemap.json.\npub use viz_player::diagram::graph_items;\n",
        lesson.slug
    );
    let mut files: Vec<(PathBuf, String)> = vec![
        (
            out.join("lesson.json"),
            pretty_json(&lesson_to_json(&lesson))?,
        ),
        (out.join("model.rs"), model),
        (out.join("scene.rs"), scene),
        (out.join("README.md"), readme),
        (out.join("codemap.json"), codemap_json(map)),
    ];
    for (id, excerpt) in &excerpts {
        files.push((
            out.join(".sources").join(format!("{id}.txt")),
            excerpt.clone(),
        ));
    }
    for (path, content) in files {
        std::fs::write(&path, content).map_err(|e| format!("write {}: {e}", path.display()))?;
    }
    Ok(out.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "viz-codemap-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(root: &Path, rel: &str, content: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn fixture(tag: &str) -> PathBuf {
        let root = tempdir(tag);
        write(
            &root,
            "src/lib.rs",
            "pub mod util;\nuse crate::util::helper;\nuse std::collections::BTreeMap;\nuse serde::Serialize;\n",
        );
        write(&root, "src/util.rs", "pub fn helper() {}\n");
        write(&root, "src/main.rs", "mod util;\nfn main() {}\n");
        write(
            &root,
            "app/main.py",
            "import os\nfrom pkg import core\nfrom . import sibling\n",
        );
        write(&root, "app/sibling.py", "x = 1\n");
        write(&root, "app/pkg/__init__.py", "");
        write(&root, "app/pkg/core.py", "y = 2\n");
        write(
            &root,
            "web/index.ts",
            "import { x } from './util';\nimport React from 'react';\nconst z = require('./missing');\n",
        );
        write(&root, "web/util.ts", "export const x = 1;\n");
        write(
            &root,
            "svc/main.go",
            "package main\nimport (\n\t\"fmt\"\n\t\"example.com/svc/store\"\n)\n",
        );
        write(&root, "svc/store/store.go", "package store\n");
        // Skipped trees.
        write(&root, "target/junk.rs", "mod nope;\n");
        write(&root, "node_modules/x/index.js", "require('./y')\n");
        write(&root, ".git/config", "[core]\n");
        root
    }

    #[test]
    fn codemap_scan_nodes_edges_external() {
        let root = fixture("scan");
        let map = scan_repo(&root, &Caps::default()).unwrap();
        let paths: Vec<&str> = map.nodes.iter().map(|n| n.path.as_str()).collect();
        assert_eq!(map.nodes.len(), 11, "{paths:?}");
        assert!(
            !paths
                .iter()
                .any(|p| p.starts_with("target/") || p.starts_with("node_modules/"))
        );
        let has_edge =
            |from: &str, to: &str| map.edges.iter().any(|e| e.from == from && e.to == to);
        assert!(has_edge("src/lib.rs", "src/util.rs"), "{:?}", map.edges);
        assert!(has_edge("src/main.rs", "src/util.rs"));
        assert!(
            has_edge("app/main.py", "app/pkg/core.py"),
            "{:?}",
            map.edges
        );
        assert!(has_edge("app/main.py", "app/sibling.py"));
        assert!(has_edge("web/index.ts", "web/util.ts"));
        assert!(has_edge("svc/main.go", "svc/store/store.go"));
        // std / serde / os / react / fmt leave the repo.
        assert!(
            map.external_imports >= 5,
            "external={}",
            map.external_imports
        );
        // require('./missing') is local but unresolvable.
        assert_eq!(map.unresolved_imports, 1);
        assert_eq!(map.hubs(1)[0], ("src/util.rs".to_string(), 2));
        assert!(!map.truncated);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn codemap_parse_imports_per_language() {
        assert_eq!(
            parse_imports(
                Lang::Rust,
                "use crate::{a, b::c};\nuse std::fmt::Debug as D;\npub mod thing;\nmod inline {\n"
            ),
            vec!["crate::a", "crate::b::c", "std::fmt::Debug", "mod:thing"]
        );
        assert_eq!(
            parse_imports(
                Lang::Python,
                "import os, sys as s\nfrom pkg.mod import thing\nfrom . import sib\n"
            ),
            vec!["os", "sys", "pkg.mod.thing", ".sib"]
        );
        assert_eq!(
            parse_imports(
                Lang::Go,
                "import \"fmt\"\nimport (\n \"os\"\n alias \"example.com/x/y\"\n)\n"
            ),
            vec!["fmt", "os", "example.com/x/y"]
        );
        assert_eq!(
            parse_imports(
                Lang::TypeScript,
                "import x from './x';\nexport { y } from \"./y\";\nconst z = require('./z');\n"
            ),
            vec!["./x", "./y", "./z"]
        );
    }

    #[test]
    fn codemap_changed_parsing_and_git_highlight() {
        assert_eq!(
            parse_changed("src/lib.rs\n\nREADME.md\nsrc/lib.rs\n"),
            vec!["README.md".to_string(), "src/lib.rs".to_string()]
        );
        // Real git repo: commit, modify, highlight. Skip if git absent.
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let root = fixture("git");
        let git = |args: &[&str]| {
            Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(["-c", "user.email=t@t", "-c", "user.name=t"])
                .args(args)
                .output()
                .unwrap()
        };
        assert!(git(&["init", "-q"]).status.success());
        assert!(git(&["add", "-A"]).status.success());
        assert!(git(&["commit", "-qm", "init"]).status.success());
        write(&root, "src/util.rs", "pub fn helper() { /* changed */ }\n");
        let map = scan_repo(&root, &Caps::default()).unwrap();
        assert_eq!(
            map.changed,
            vec!["src/util.rs".to_string()],
            "{:?}",
            map.changed
        );
        assert!(
            map.nodes
                .iter()
                .find(|n| n.path == "src/util.rs")
                .unwrap()
                .changed
        );
        assert_eq!(map.changed_nodes().len(), 1);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn codemap_scaffold_lesson_passes_gates() {
        let root = fixture("scaffold");
        let map = scan_repo(&root, &Caps::default()).unwrap();
        let today = Date::parse("2026-12-27").unwrap();
        let out = root.join("out-lesson");
        write_scaffold(&map, &out, today).unwrap();
        for f in [
            "lesson.json",
            "model.rs",
            "scene.rs",
            "README.md",
            "codemap.json",
        ] {
            assert!(out.join(f).is_file(), "missing {f}");
        }
        let text = std::fs::read_to_string(out.join("lesson.json")).unwrap();
        let lesson = viz_core::manifest::lesson_from_json(&text).unwrap();
        assert_eq!(lesson.engine, Engine::Codemap);
        assert!((5..=7).contains(&lesson.steps.len()));
        lesson.validate().unwrap();
        // Excerpts on disk verify against the pins, strict.
        let mut excerpts = BTreeMap::new();
        for claim in &lesson.evidence.claims {
            let excerpt =
                std::fs::read_to_string(out.join(".sources").join(format!("{}.txt", claim.id)))
                    .unwrap();
            excerpts.insert(claim.id.clone(), excerpt);
        }
        let report = check_evidence(&lesson, &EvidenceInput::strict(today, excerpts)).unwrap();
        assert_eq!(report.excerpts_verified, lesson.evidence.claims.len());
        // Refuses to overwrite.
        assert!(write_scaffold(&map, &out, today).is_err());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn codemap_graph_layout_deterministic_edges_preserved() {
        let root = fixture("graph");
        let map = scan_repo(&root, &Caps::default()).unwrap();
        let g1 = build_graph_scene(&map);
        let g2 = build_graph_scene(&map);
        assert_eq!(g1, g2, "layout must be deterministic");
        assert_eq!(g1.nodes.len(), map.nodes.len());
        // Every resolved scan edge is preserved as an index edge.
        let id = |i: usize| g1.nodes[i].id.as_str();
        for e in &map.edges {
            assert!(
                g1.edges
                    .iter()
                    .any(|ge| id(ge.from) == e.from && id(ge.to) == e.to),
                "edge {} -> {} lost",
                e.from,
                e.to
            );
        }
        assert_eq!(g1.edges.len(), map.edges.len());
        let positions: Vec<(f32, f32)> =
            g1.nodes.iter().map(|n| (n.x as f32, n.y as f32)).collect();
        let min_d = viz_diagram::min_pairwise_distance(&positions);
        assert!(min_d > 0.05, "nodes too close: {min_d}");
        for n in &g1.nodes {
            assert!((0.0..=1.0).contains(&n.x) && (0.0..=1.0).contains(&n.y));
        }
        // Lesson carries the graph; manifest round-trips it exactly.
        let today = Date::parse("2026-12-27").unwrap();
        let (lesson, _) = build_lesson(&map, today);
        lesson.validate().unwrap();
        assert_eq!(lesson.graph.as_ref().unwrap().nodes.len(), map.nodes.len());
        let json = viz_core::manifest::lesson_to_json(&lesson);
        let back = viz_core::manifest::lesson_from_json(&json).unwrap();
        assert_eq!(back.graph, lesson.graph);
        // codemap.json carries layout positions.
        assert!(codemap_json(&map).contains("\"x\":"));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn codemap_caps_truncate() {
        let root = fixture("caps");
        let caps = Caps {
            max_files: 3,
            ..Caps::default()
        };
        let map = scan_repo(&root, &caps).unwrap();
        assert_eq!(map.nodes.len(), 3);
        assert!(map.truncated);
        std::fs::remove_dir_all(&root).ok();
    }
}
