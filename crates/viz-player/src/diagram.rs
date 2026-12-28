//! Engine drawing as HUD items: Engine C strip/graph instruments plus
//! the drawing/iso/unfold/simulation fallback renderers, shared by
//! the phone player (viz-web) and `visualize check` headless screenshots.
//! Layout math comes from viz-diagram; colors are the locked tokens.

use std::collections::BTreeMap;
use viz_render::Theme;
use viz_render::hud::HudItem;

fn colors(theme: Theme) -> ([f32; 4], [f32; 4], [f32; 4], [f32; 4]) {
    // (cell, cell_hot, text, muted)
    match theme {
        Theme::Light => (
            [0.88, 0.87, 0.84, 1.0],
            [0.10, 0.45, 0.85, 1.0],
            [0.10, 0.10, 0.11, 1.0],
            [0.38, 0.38, 0.40, 1.0],
        ),
        Theme::Dark => (
            [0.16, 0.17, 0.20, 1.0],
            [0.15, 0.55, 0.95, 1.0],
            [0.94, 0.94, 0.92, 1.0],
            [0.65, 0.66, 0.68, 1.0],
        ),
    }
}

/// Draw the cache strip between `top` and `bottom` (points, CSS space):
/// capacity cells MRU -> LRU, key letters, hit-rate bar. Falls back to an
/// empty strip for generic diagram lessons without cell outputs.
pub fn diagram_items(
    outputs: &BTreeMap<String, f64>,
    width: f32,
    top: f32,
    bottom: f32,
    theme: Theme,
    lang: &str,
    hit_label: &str,
) -> Vec<HudItem> {
    let rtl = viz_core::i18n::is_rtl(lang);
    let (cell, hot, text, muted) = colors(theme);
    let mut items = Vec::new();
    let capacity_raw = outputs.get("capacity").copied().unwrap_or(4.0);
    let capacity = if capacity_raw.is_finite() {
        capacity_raw.round().clamp(1.0, 12.0) as usize
    } else {
        4
    };
    let margin = 16.0;
    let gap = 8.0;
    let avail = (width - margin * 2.0).max(80.0);
    let cell_w = ((avail - gap * (capacity - 1) as f32) / capacity as f32).clamp(0.0, 84.0);
    let strip_w = cell_w * capacity as f32 + gap * (capacity - 1) as f32;
    let x0 = (width - strip_w) / 2.0;
    let mid = (top + bottom) / 2.0;
    // Tall narrow phone viewport (round 134 owner shot): grow cells
    // into the available height instead of a thin strip floating in
    // dead space; group (labels + cells + hit bar) stays centered.
    let avail_h = (bottom - top).max(80.0);
    let cell_h = (cell_w * 1.15)
        .max(avail_h * 0.30)
        .min(170.0)
        .min((avail_h - 90.0).max(40.0));
    let y0 = mid - cell_h / 2.0 - 18.0;

    // MRU at the reading-start edge (right in RTL), LRU at the far edge.
    let (mru_x, lru_x) = if rtl {
        (x0 + strip_w - 34.0, x0)
    } else {
        (x0, (x0 + strip_w - 118.0).max(x0))
    };
    items.push(HudItem::Text {
        x: mru_x,
        y: y0 - 26.0,
        size: 13.0,
        color: muted,
        text: "MRU".into(),
    });
    items.push(HudItem::Text {
        x: lru_x,
        y: y0 - 26.0,
        size: 13.0,
        color: muted,
        text: "LRU — evicted next".into(),
    });

    let mut rects = viz_diagram::strip((x0, y0), cell_w, cell_h, gap, capacity);
    if rtl {
        rects.reverse();
    }
    for (i, r) in rects.iter().enumerate() {
        let key = outputs.get(&format!("cell{i}")).copied().unwrap_or(-1.0);
        let resident = key >= 0.0;
        items.push(HudItem::Rect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            color: if i == 0 && resident { hot } else { cell },
        });
        let label = if resident && key.is_finite() && key < 26.0 {
            ((b'A' + key as u8) as char).to_string()
        } else {
            "·".into()
        };
        items.push(HudItem::Text {
            x: r.x + r.w / 2.0 - 9.0,
            y: r.y + r.h / 2.0 - 15.0,
            size: 30.0,
            color: if i == 0 && resident {
                [1.0, 1.0, 1.0, 1.0]
            } else {
                text
            },
            text: label,
        });
    }

    // Hit-rate bar under the strip.
    if let Some(rate) = outputs.get("hitRate") {
        let bar_y = y0 + cell_h + 22.0;
        items.push(HudItem::Rect {
            x: x0,
            y: bar_y,
            w: strip_w,
            h: 10.0,
            color: cell,
        });
        let rate = if rate.is_finite() { *rate } else { 0.0 };
        let fill_w = strip_w * (rate as f32 / 100.0).clamp(0.0, 1.0);
        items.push(HudItem::Rect {
            x: if rtl { x0 + strip_w - fill_w } else { x0 },
            y: bar_y,
            w: fill_w,
            h: 10.0,
            color: [0.05, 0.62, 0.60, 1.0],
        });
        items.push(HudItem::Text {
            x: if rtl { x0 + strip_w - 110.0 } else { x0 },
            y: bar_y + 16.0,
            size: 13.0,
            color: text,
            text: format!("{hit_label} {rate:.0}%"),
        });
    }
    items
}

/// Draw a graph scene (codemap module graph) as HUD items between `top`
/// and `bottom`: directed edges as thin quads with arrowheads, nodes as
/// squares sized by weight, changed nodes in ember, hubs in accent.
/// `outputs` carries the codemap controls: `modules` caps how many
/// nodes show (nodes are importance-ordered at scaffold time) and
/// `changedOnly` >= 0.5 shows changed nodes plus their neighbours.
/// Labels show for hub/changed nodes, and for every node when the
/// visible count is small enough to stay readable on a phone.
/// Built only on UI-state-key change (viz-web cache), never per frame.
pub fn graph_items(
    graph: &viz_core::GraphScene,
    outputs: &BTreeMap<String, f64>,
    width: f32,
    top: f32,
    bottom: f32,
    theme: Theme,
) -> Vec<HudItem> {
    let (cell, hot, text, muted) = colors(theme);
    let ember = [0.90, 0.35, 0.10, 1.0];
    let height = (bottom - top).max(40.0);
    let width = width.max(40.0);
    let cap = outputs
        .get("modules")
        .copied()
        .filter(|v| v.is_finite())
        .map(|v| (v.round() as i64).clamp(1, graph.nodes.len().max(1) as i64) as usize)
        .unwrap_or(graph.nodes.len());
    let changed_only = outputs.get("changedOnly").copied().unwrap_or(0.0) >= 0.5;
    let mut visible = vec![false; graph.nodes.len()];
    if changed_only && graph.nodes.iter().any(|n| n.changed) {
        for (i, n) in graph.nodes.iter().enumerate() {
            if n.changed {
                visible[i] = true;
            }
        }
        // Neighbours of changed nodes only — snapshot first so the
        // expansion does not cascade through the whole graph.
        let changed: Vec<bool> = visible.clone();
        for e in &graph.edges {
            if e.from < changed.len() && e.to < changed.len() && (changed[e.from] || changed[e.to])
            {
                visible[e.from] = true;
                visible[e.to] = true;
            }
        }
    } else {
        for v in visible.iter_mut().take(cap) {
            *v = true;
        }
    }
    let shown = visible.iter().filter(|v| **v).count();
    let center = |i: usize| -> [f32; 2] {
        let n = &graph.nodes[i];
        [
            (n.x as f32).clamp(0.0, 1.0) * width,
            top + (n.y as f32).clamp(0.0, 1.0) * height,
        ]
    };
    let mut items = Vec::new();
    // Edges first (under nodes): 1.6pt quad + arrowhead triangle.
    for e in &graph.edges {
        if e.from >= graph.nodes.len() || e.to >= graph.nodes.len() {
            continue;
        }
        if !visible[e.from] || !visible[e.to] {
            continue;
        }
        let (a, b) = (center(e.from), center(e.to));
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt().max(1e-6);
        let (ux, uy) = (dx / len, dy / len);
        let (px, py) = (-uy * 0.8, ux * 0.8);
        let touches_changed = graph.nodes[e.from].changed || graph.nodes[e.to].changed;
        let color = if touches_changed { ember } else { muted };
        items.push(HudItem::Polygon {
            points: vec![
                [a[0] + px, a[1] + py],
                [b[0] + px, b[1] + py],
                [b[0] - px, b[1] - py],
                [a[0] - px, a[1] - py],
            ],
            color,
        });
        let tip = [b[0] - ux * 7.0, b[1] - uy * 7.0];
        let base = [b[0] - ux * 14.0, b[1] - uy * 14.0];
        items.push(HudItem::Polygon {
            points: vec![
                tip,
                [base[0] - uy * 3.5, base[1] + ux * 3.5],
                [base[0] + uy * 3.5, base[1] - ux * 3.5],
            ],
            color,
        });
    }
    // Nodes + labels.
    for (i, n) in graph.nodes.iter().enumerate() {
        if !visible[i] {
            continue;
        }
        let c = center(i);
        let size = 9.0 + 13.0 * (n.weight as f32).clamp(0.0, 1.0);
        let color = if n.changed {
            ember
        } else if n.hub {
            hot
        } else {
            cell
        };
        items.push(HudItem::Rect {
            x: c[0] - size / 2.0,
            y: c[1] - size / 2.0,
            w: size,
            h: size,
            color,
        });
        if shown <= 28 || n.hub || n.changed {
            // Short label: file basename, truncated for the phone.
            let short: String = n.label.chars().take(22).collect();
            items.push(HudItem::Text {
                x: (c[0] + size / 2.0 + 3.0).min(width - 70.0).max(2.0),
                y: c[1] - 7.0,
                size: 11.0,
                color: text,
                text: short,
            });
        }
    }
    items
}

// ---------------------------------------------------------- engine items
/// Player fallback rendering for every engine kind, shared by the
/// phone player (viz-web) and `visualize check` screenshots:
///
/// - Spatial: empty (the wgpu 3D scene renders instead).
/// - Diagram: strip instrument, or the graph scene when present.
/// - Graph / Codemap: the manifest graph scene (synthesized from
///   steps if a hand-authored lesson omitted it, though validation
///   requires it).
/// - Drawing: guide strokes with the revealed fraction growing per
///   step (stroke-order teaching).
/// - Iso: isometric cube, three shaded faces, step-highlighted face.
/// - Unfold: cube net whose flaps fold flat as steps advance.
/// - Simulation: the running model swept over its first control,
///   plotted with the challenge band and current-value marker.
///
/// Built only on UI-state-key change (viz-web cache), never per frame;
/// the simulation sweep is 49 model evaluations of a pure function.
#[allow(clippy::too_many_arguments)] // lesson+model+outputs+step+viewport+theme, mirrors graph_items
pub fn engine_items(
    lesson: &viz_core::Lesson,
    model: &dyn viz_core::SimModel,
    outputs: &BTreeMap<String, f64>,
    step: usize,
    width: f32,
    top: f32,
    bottom: f32,
    theme: Theme,
) -> Vec<HudItem> {
    use viz_core::Engine;
    match lesson.engine {
        Engine::Spatial => Vec::new(),
        Engine::Diagram => {
            if let Some(graph) = &lesson.graph {
                graph_items(graph, outputs, width, top, bottom, theme)
            } else {
                diagram_items(
                    outputs,
                    width,
                    top,
                    bottom,
                    theme,
                    &lesson.lang,
                    lesson
                        .telemetry
                        .iter()
                        .find(|t| t.key == "hitRate")
                        .map(|t| t.label.as_str())
                        .unwrap_or("Hit rate"),
                )
            }
        }
        Engine::Graph | Engine::Codemap => {
            let graph = lesson.graph.clone().unwrap_or_else(|| step_graph(lesson));
            graph_items(&graph, outputs, width, top, bottom, theme)
        }
        Engine::Drawing => drawing_items(lesson, step, width, top, bottom, theme),
        Engine::Iso => iso_items(lesson, step, width, top, bottom, theme),
        Engine::Unfold => unfold_items(lesson, step, width, top, bottom, theme),
        Engine::Simulation => {
            simulation_items(lesson, model, outputs, step, width, top, bottom, theme)
        }
    }
}

/// Fallback graph scene from lesson steps (chain layout), used only
/// when a graph/codemap lesson somehow lacks manifest graph data.
fn step_graph(lesson: &viz_core::Lesson) -> viz_core::GraphScene {
    let n = lesson.steps.len().max(1);
    viz_core::GraphScene {
        nodes: lesson
            .steps
            .iter()
            .enumerate()
            .map(|(i, s)| viz_core::GraphNode {
                id: format!("step-{}", i + 1),
                label: s.title.clone(),
                x: if n == 1 {
                    0.5
                } else {
                    0.12 + 0.76 * i as f64 / (n - 1) as f64
                },
                y: 0.5 + if i % 2 == 0 { -0.18 } else { 0.18 },
                changed: false,
                hub: i == 0,
                weight: 0.5,
            })
            .collect(),
        edges: (0..n.saturating_sub(1))
            .map(|i| viz_core::GraphEdge { from: i, to: i + 1 })
            .collect(),
    }
}

fn line_quad(a: [f32; 2], b: [f32; 2], width: f32, color: [f32; 4]) -> HudItem {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = (dx * dx + dy * dy).sqrt().max(1e-6);
    let (px, py) = (-dy / len * width * 0.5, dx / len * width * 0.5);
    HudItem::Polygon {
        points: vec![
            [a[0] + px, a[1] + py],
            [b[0] + px, b[1] + py],
            [b[0] - px, b[1] - py],
            [a[0] - px, a[1] - py],
        ],
        color,
    }
}

fn polyline_items(points: &[[f32; 2]], width: f32, color: [f32; 4], items: &mut Vec<HudItem>) {
    for pair in points.windows(2) {
        items.push(line_quad(pair[0], pair[1], width, color));
    }
}

fn drawing_items(
    lesson: &viz_core::Lesson,
    step: usize,
    width: f32,
    top: f32,
    bottom: f32,
    theme: Theme,
) -> Vec<HudItem> {
    let (cell, hot, text, muted) = colors(theme);
    let height = (bottom - top).max(40.0);
    let width = width.max(40.0);
    let steps = lesson.steps.len().max(1);
    let reveal = ((step + 1) as f32 / steps as f32).clamp(0.0, 1.0);
    let cx = width / 2.0;
    let cy = top + height / 2.0;
    let r = (width.min(height) * 0.34).max(20.0);
    // Three guide strokes: circle, sine wave, diagonal sweep.
    let circle: Vec<[f32; 2]> = (0..=64)
        .map(|i| {
            let a = i as f32 / 64.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect();
    let wave: Vec<[f32; 2]> = (0..=64)
        .map(|i| {
            let u = i as f32 / 64.0;
            [
                cx - r + 2.0 * r * u,
                cy + r * 0.45 * (u * std::f32::consts::TAU * 1.5).sin(),
            ]
        })
        .collect();
    let sweep: Vec<[f32; 2]> = (0..=32)
        .map(|i| {
            let u = i as f32 / 32.0;
            [cx - r + 2.0 * r * u, cy + r - 2.0 * r * u * u]
        })
        .collect();
    let mut items = Vec::new();
    for stroke in [&circle, &wave, &sweep] {
        polyline_items(stroke, 5.0, cell, &mut items);
        let shown = ((stroke.len() - 1) as f32 * reveal).ceil() as usize + 1;
        polyline_items(&stroke[..shown.min(stroke.len())], 5.0, hot, &mut items);
        if let Some(head) = stroke.get(shown.saturating_sub(1)) {
            items.push(HudItem::Rect {
                x: head[0] - 6.0,
                y: head[1] - 6.0,
                w: 12.0,
                h: 12.0,
                color: hot,
            });
        }
    }
    items.push(HudItem::Text {
        x: 16.0,
        y: top + 8.0,
        size: 13.0,
        color: text,
        text: format!(
            "Drawing · stroke {}% revealed (step {}/{})",
            (reveal * 100.0).round(),
            step + 1,
            steps
        ),
    });
    items.push(HudItem::Text {
        x: 16.0,
        y: bottom - 22.0,
        size: 12.0,
        color: muted,
        text: "guide strokes in gray, revealed stroke in accent".into(),
    });
    items
}

fn iso_items(
    lesson: &viz_core::Lesson,
    step: usize,
    width: f32,
    top: f32,
    bottom: f32,
    theme: Theme,
) -> Vec<HudItem> {
    let (cell, hot, text, muted) = colors(theme);
    let height = (bottom - top).max(40.0);
    let width = width.max(40.0);
    let s = width.min(height) * 0.30;
    let (cx, cy) = (width / 2.0, top + height / 2.0 + s * 0.2);
    // Isometric projection: x right-down, z left-down, y up
    // (120 degrees between axes, viz-geometry unfold::iso_project).
    let project = |x: f32, y: f32, z: f32| -> [f32; 2] {
        [
            cx + (x - z) * 0.866_025_4 * s,
            cy + (x + z) * 0.5 * s - y * s,
        ]
    };
    // Unit cube corners; three visible faces.
    let top_face = [
        project(0.0, 1.0, 0.0),
        project(1.0, 1.0, 0.0),
        project(1.0, 1.0, 1.0),
        project(0.0, 1.0, 1.0),
    ];
    let right_face = [
        project(1.0, 1.0, 0.0),
        project(1.0, 0.0, 0.0),
        project(1.0, 0.0, 1.0),
        project(1.0, 1.0, 1.0),
    ];
    let left_face = [
        project(0.0, 1.0, 1.0),
        project(1.0, 1.0, 1.0),
        project(1.0, 0.0, 1.0),
        project(0.0, 0.0, 1.0),
    ];
    let shades = [
        [cell[0] * 1.15, cell[1] * 1.15, cell[2] * 1.15, 1.0],
        cell,
        [cell[0] * 0.72, cell[1] * 0.72, cell[2] * 0.72, 1.0],
    ];
    let faces = [top_face, right_face, left_face];
    let highlighted = step % 3;
    let mut items = Vec::new();
    for (i, face) in faces.iter().enumerate() {
        items.push(HudItem::Polygon {
            points: face.to_vec(),
            color: if i == highlighted { hot } else { shades[i] },
        });
        let mut loop_pts = face.to_vec();
        loop_pts.push(face[0]);
        polyline_items(&loop_pts, 2.0, muted, &mut items);
    }
    for (label, p) in [
        ("y", project(0.0, 1.25, 0.0)),
        ("x", project(1.3, 0.0, 0.0)),
        ("z", project(0.0, 0.0, 1.3)),
    ] {
        items.push(HudItem::Text {
            x: p[0] - 4.0,
            y: p[1] - 7.0,
            size: 14.0,
            color: text,
            text: label.into(),
        });
    }
    items.push(HudItem::Text {
        x: 16.0,
        y: top + 8.0,
        size: 13.0,
        color: text,
        text: format!(
            "Isometric · {} face (step {}/{})",
            ["top", "right", "left"][highlighted],
            step + 1,
            lesson.steps.len().max(1)
        ),
    });
    items
}

fn unfold_items(
    lesson: &viz_core::Lesson,
    step: usize,
    width: f32,
    top: f32,
    bottom: f32,
    theme: Theme,
) -> Vec<HudItem> {
    let (cell, hot, text, muted) = colors(theme);
    let height = (bottom - top).max(40.0);
    let width = width.max(40.0);
    let steps = lesson.steps.len().max(1);
    // Fold fraction: first step flat net, last step folded cube.
    let fold = if steps == 1 {
        0.0
    } else {
        (step as f32 / (steps - 1) as f32).clamp(0.0, 1.0)
    };
    let flap = (fold * std::f32::consts::FRAC_PI_2).cos(); // 1 flat -> 0 folded
    let s = (width.min(height) / 4.6).max(12.0);
    let (cx, cy) = (width / 2.0, top + height / 2.0 + s * 0.4);
    let square = |x: f32, y: f32, w: f32, h: f32, color: [f32; 4]| HudItem::Rect {
        x,
        y,
        w: w.max(0.0),
        h: h.max(0.0),
        color,
    };
    let shade = |base: [f32; 4], f: f32| [base[0] * f, base[1] * f, base[2] * f, 1.0];
    let mut items = vec![
        // Center (base) face.
        square(cx - s / 2.0, cy - s / 2.0, s, s, hot),
        // Four side flaps shrink toward the base as they fold up.
        square(
            cx - s / 2.0 - s * flap,
            cy - s / 2.0,
            s * flap,
            s,
            shade(cell, 0.85),
        ),
        square(cx + s / 2.0, cy - s / 2.0, s * flap, s, shade(cell, 0.85)),
        square(cx - s / 2.0, cy - s / 2.0 - s * flap, s, s * flap, cell),
        square(cx - s / 2.0, cy + s / 2.0, s, s * flap, shade(cell, 0.7)),
        // Lid flap beyond the top flap.
        square(
            cx - s / 2.0,
            cy - s / 2.0 - s * flap - s * flap * flap,
            s,
            s * flap * flap,
            shade(cell, 1.1),
        ),
    ];
    // Net outline guides (flat extent) in muted thin rects.
    for (x, y, w, h) in [
        (cx - 1.5 * s, cy - s / 2.0, 3.0 * s, 2.0),
        (cx - s / 2.0, cy - 2.5 * s, 2.0, 4.0 * s),
    ] {
        items.push(square(x, y, w, h, muted));
    }
    items.push(HudItem::Text {
        x: 16.0,
        y: top + 8.0,
        size: 13.0,
        color: text,
        text: format!(
            "Cube net · {}% folded (step {}/{})",
            (fold * 100.0).round(),
            step + 1,
            steps
        ),
    });
    items
}

#[allow(clippy::too_many_arguments)]
fn simulation_items(
    lesson: &viz_core::Lesson,
    model: &dyn viz_core::SimModel,
    outputs: &BTreeMap<String, f64>,
    step: usize,
    width: f32,
    top: f32,
    bottom: f32,
    theme: Theme,
) -> Vec<HudItem> {
    let (cell, hot, text, muted) = colors(theme);
    let height = (bottom - top).max(40.0);
    let width = width.max(40.0);
    let mut items = Vec::new();
    let Some(control) = lesson.controls.first() else {
        items.push(HudItem::Text {
            x: 16.0,
            y: top + 8.0,
            size: 13.0,
            color: text,
            text: "Simulation · no control to sweep".into(),
        });
        return items;
    };
    let output_key = lesson
        .challenge
        .as_ref()
        .map(|c| c.output_key.clone())
        .or_else(|| lesson.telemetry.first().map(|t| t.key.clone()))
        .unwrap_or_else(|| control.id.clone());
    // Sweep the running model over the first control (49 samples).
    let base = lesson.resolve(None, step);
    let mut samples: Vec<(f64, f64)> = Vec::with_capacity(49);
    for i in 0..=48 {
        let u = i as f64 / 48.0;
        let v = control.min + (control.max - control.min) * u;
        let mut params = base.clone();
        params.insert(control.id.clone(), control.clamp(v));
        let out = model.evaluate(&params, 0.0);
        let y = out.get(&output_key).copied().unwrap_or(f64::NAN);
        if y.is_finite() {
            samples.push((v, y));
        }
    }
    let (x0, x1) = (52.0f32, (width - 24.0).max(80.0));
    let (y0, y1) = (top + 36.0, (bottom - 44.0).max(top + 80.0));
    let _ = height;
    // Axes + gridlines.
    for i in 0..=4 {
        let gy = y0 + (y1 - y0) * i as f32 / 4.0;
        items.push(HudItem::Rect {
            x: x0,
            y: gy,
            w: x1 - x0,
            h: 1.0,
            color: cell,
        });
    }
    items.push(HudItem::Rect {
        x: x0,
        y: y0,
        w: 2.0,
        h: y1 - y0,
        color: muted,
    });
    items.push(HudItem::Rect {
        x: x0,
        y: y1,
        w: x1 - x0,
        h: 2.0,
        color: muted,
    });
    if samples.len() >= 2 {
        let ymin = samples.iter().map(|s| s.1).fold(f64::INFINITY, f64::min);
        let ymax = samples
            .iter()
            .map(|s| s.1)
            .fold(f64::NEG_INFINITY, f64::max);
        let span = (ymax - ymin).max(1e-9);
        let px = |v: f64| {
            let u = if (control.max - control.min).abs() > 1e-12 {
                (v - control.min) / (control.max - control.min)
            } else {
                0.5
            };
            x0 + (x1 - x0) * u.clamp(0.0, 1.0) as f32
        };
        let py = |y: f64| y1 - (y1 - y0) * ((y - ymin) / span).clamp(0.0, 1.0) as f32;
        // Challenge band.
        if let Some(ch) = &lesson.challenge {
            let band_top = py(ch.target_max.max(ch.target_min));
            let band_bot = py(ch.target_min.min(ch.target_max));
            items.push(HudItem::Rect {
                x: x0,
                y: band_top.min(band_bot),
                w: x1 - x0,
                h: (band_bot - band_top).abs().max(3.0),
                color: [0.05, 0.62, 0.60, 0.35],
            });
        }
        let points: Vec<[f32; 2]> = samples.iter().map(|(v, y)| [px(*v), py(*y)]).collect();
        polyline_items(&points, 3.5, hot, &mut items);
        // Current-value marker from live outputs.
        if let (Some(cur_x), Some(cur_y)) = (
            base.get(&control.id).copied(),
            outputs.get(&output_key).copied(),
        ) && cur_y.is_finite()
        {
            items.push(HudItem::Rect {
                x: px(cur_x) - 6.0,
                y: py(cur_y) - 6.0,
                w: 12.0,
                h: 12.0,
                color: [0.90, 0.35, 0.10, 1.0],
            });
        }
        items.push(HudItem::Text {
            x: 8.0,
            y: y0 - 6.0,
            size: 12.0,
            color: text,
            text: format!("{ymax:.1}"),
        });
        items.push(HudItem::Text {
            x: 8.0,
            y: y1 - 8.0,
            size: 12.0,
            color: text,
            text: format!("{ymin:.1}"),
        });
    }
    items.push(HudItem::Text {
        x: 16.0,
        y: top + 8.0,
        size: 13.0,
        color: text,
        text: format!("Simulation · {output_key} vs {}", control.label),
    });
    items.push(HudItem::Text {
        x: x0,
        y: y1 + 10.0,
        size: 12.0,
        color: muted,
        text: format!(
            "{} {} … {} {}",
            control.min,
            control.unit.as_deref().unwrap_or(""),
            control.max,
            control.unit.as_deref().unwrap_or("")
        ),
    });
    items
}

#[cfg(test)]
mod graph_tests {
    use super::*;
    use viz_core::{GraphEdge, GraphNode, GraphScene};

    fn scene() -> GraphScene {
        let node = |id: &str, x: f64, y: f64, changed: bool, hub: bool| GraphNode {
            id: id.into(),
            label: id.into(),
            x,
            y,
            changed,
            hub,
            weight: if hub { 1.0 } else { 0.2 },
        };
        GraphScene {
            nodes: vec![
                node("a.rs", 0.2, 0.5, false, true),
                node("b.rs", 0.5, 0.3, true, false),
                node("c.rs", 0.8, 0.6, false, false),
                node("d.rs", 0.5, 0.8, false, false),
            ],
            edges: vec![
                GraphEdge { from: 0, to: 1 },
                GraphEdge { from: 1, to: 2 },
                GraphEdge { from: 0, to: 3 },
            ],
        }
    }

    fn count(items: &[HudItem]) -> (usize, usize, usize) {
        let (mut r, mut p, mut t) = (0, 0, 0);
        for i in items {
            match i {
                HudItem::Rect { .. } => r += 1,
                HudItem::Polygon { .. } => p += 1,
                HudItem::Text { .. } => t += 1,
            }
        }
        (r, p, t)
    }

    #[test]
    fn graph_items_edges_nodes_labels() {
        let items = graph_items(&scene(), &BTreeMap::new(), 400.0, 90.0, 500.0, Theme::Light);
        // 4 node rects, 3 edges x (quad+arrow), 4 labels (small graph).
        assert_eq!(count(&items), (4, 6, 4));
    }

    #[test]
    fn graph_items_changed_only_and_cap() {
        let out: BTreeMap<String, f64> = [("changedOnly".into(), 1.0)].into();
        let items = graph_items(&scene(), &out, 400.0, 90.0, 500.0, Theme::Dark);
        // Changed b + neighbours a,c; d hidden. Edges a->b, b->c.
        assert_eq!(count(&items), (3, 4, 3));
        let out: BTreeMap<String, f64> = [("modules".into(), 2.0)].into();
        let items = graph_items(&scene(), &out, 400.0, 90.0, 500.0, Theme::Light);
        assert_eq!(count(&items), (2, 2, 2));
        // Hostile outputs never panic.
        let out: BTreeMap<String, f64> = [
            ("modules".into(), f64::NAN),
            ("changedOnly".into(), f64::INFINITY),
        ]
        .into();
        assert!(!graph_items(&scene(), &out, 0.0, 0.0, 0.0, Theme::Light).is_empty());
    }

    fn engine_lesson(engine: viz_core::Engine) -> viz_core::Lesson {
        use viz_core::{Challenge, Claim, Control, Evidence, Mode, Step, Telemetry};
        viz_core::Lesson {
            slug: "demo".into(),
            lang: "en".into(),
            topic: "demo".into(),
            about: String::new(),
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
            steps: (0..5)
                .map(|i| Step {
                    title: format!("Step {}", i + 1),
                    caption: "c".into(),
                    narration: "n".into(),
                    focus: vec![],
                    accents: vec![],
                    sim: BTreeMap::new(),
                    claims: vec!["c1".into()],
                    level_captions: BTreeMap::new(),
                })
                .collect(),
            telemetry: vec![Telemetry {
                key: "value".into(),
                label: "Value".into(),
                unit: None,
                decimals: 0,
            }],
            challenge: Some(Challenge {
                prompt: "Reach 80".into(),
                output_key: "value".into(),
                target_min: 80.0,
                target_max: 100.0,
            }),
            evidence: Evidence {
                claims: vec![Claim {
                    id: "c1".into(),
                    text: "value = 80 is reachable".into(),
                    source_title: "s".into(),
                    source_url: None,
                    excerpt_sha256: Some("simulated".into()),
                    assumption: Some("teaching model".into()),
                }],
                refresh_by: Some("2027-01-01".into()),
                domain: Some("demo".into()),
            },
            pedagogy: Default::default(),
            graph: if engine == viz_core::Engine::Spatial {
                None
            } else {
                Some(scene())
            },
        }
    }

    #[test]
    fn engine_items_render_every_engine() {
        use viz_core::Engine;
        for engine in Engine::ALL {
            let lesson = engine_lesson(engine);
            assert!(lesson.validate().is_ok(), "{}", engine.name());
            let model = crate::AnyModel::for_lesson(&lesson);
            let outputs: BTreeMap<String, f64> = [("value".into(), 50.0)].into();
            let items = engine_items(
                &lesson,
                &model,
                &outputs,
                2,
                400.0,
                90.0,
                500.0,
                Theme::Light,
            );
            if engine == Engine::Spatial {
                assert!(items.is_empty(), "spatial renders via wgpu scene");
            } else {
                assert!(items.len() > 5, "{} items {}", engine.name(), items.len());
                // All geometry finite and roughly on-canvas.
                for item in &items {
                    match item {
                        HudItem::Rect { x, y, w, h, .. } => {
                            assert!(x.is_finite() && y.is_finite() && *w >= 0.0 && *h >= 0.0)
                        }
                        HudItem::Polygon { points, .. } => {
                            assert!(points.iter().all(|p| p[0].is_finite() && p[1].is_finite()))
                        }
                        HudItem::Text { text, .. } => assert!(!text.is_empty()),
                    }
                }
            }
        }
    }

    #[test]
    fn engine_items_progress_with_steps() {
        use viz_core::Engine;
        let outputs: BTreeMap<String, f64> = [("value".into(), 50.0)].into();
        // Drawing: revealed stroke grows with the step.
        let lesson = engine_lesson(Engine::Drawing);
        let model = crate::AnyModel::for_lesson(&lesson);
        let first = engine_items(
            &lesson,
            &model,
            &outputs,
            0,
            400.0,
            90.0,
            500.0,
            Theme::Light,
        );
        let last = engine_items(
            &lesson,
            &model,
            &outputs,
            4,
            400.0,
            90.0,
            500.0,
            Theme::Light,
        );
        assert!(
            last.len() > first.len(),
            "drawing reveal {} -> {}",
            first.len(),
            last.len()
        );
        // Unfold: total flap area shrinks as the net folds.
        let lesson = engine_lesson(Engine::Unfold);
        let model = crate::AnyModel::for_lesson(&lesson);
        let area = |items: &[HudItem]| -> f32 {
            items
                .iter()
                .map(|i| match i {
                    HudItem::Rect { w, h, .. } => w * h,
                    _ => 0.0,
                })
                .sum()
        };
        let flat = engine_items(
            &lesson,
            &model,
            &outputs,
            0,
            400.0,
            90.0,
            500.0,
            Theme::Light,
        );
        let folded = engine_items(
            &lesson,
            &model,
            &outputs,
            4,
            400.0,
            90.0,
            500.0,
            Theme::Light,
        );
        assert!(
            area(&folded) < area(&flat) * 0.6,
            "net folds: {} -> {}",
            area(&flat),
            area(&folded)
        );
        // Iso: three faces, highlighted face rotates with step.
        let lesson = engine_lesson(Engine::Iso);
        let model = crate::AnyModel::for_lesson(&lesson);
        let items = engine_items(
            &lesson,
            &model,
            &outputs,
            1,
            400.0,
            90.0,
            500.0,
            Theme::Dark,
        );
        let faces = items
            .iter()
            .filter(|i| matches!(i, HudItem::Polygon { points, .. } if points.len() == 4))
            .count();
        assert!(faces >= 3);
        // Simulation: curve polyline from sweeping the real model.
        let lesson = engine_lesson(Engine::Simulation);
        let model = crate::AnyModel::for_lesson(&lesson);
        let items = engine_items(
            &lesson,
            &model,
            &outputs,
            0,
            400.0,
            90.0,
            500.0,
            Theme::Light,
        );
        let segments = items
            .iter()
            .filter(|i| matches!(i, HudItem::Polygon { .. }))
            .count();
        assert_eq!(segments, 48, "49 samples -> 48 curve segments");
    }

    #[test]
    fn diagram_cells_grow_into_tall_phone_viewport() {
        // Round 134 owner Redmi shot (384x718): strip must not float
        // thin in dead space; cells take >=30% of available height.
        let out: BTreeMap<String, f64> = [
            ("capacity".into(), 5.0),
            ("hitRate".into(), 59.0),
            ("cell0".into(), 2.0),
        ]
        .into();
        let items = diagram_items(&out, 384.0, 122.0, 535.0, Theme::Light, "fa-IR", "نرخ");
        let max_h = items
            .iter()
            .filter_map(|i| match i {
                HudItem::Rect { h, .. } => Some(*h),
                _ => None,
            })
            .fold(0.0f32, f32::max);
        assert!(max_h >= 120.0, "cell height {max_h}");
    }
}
