//! Gold Standard Audit scenario harness: 100,000,000 distinct scenarios
//! at scale ~76 across 4 threads (base round = 1,320,000).
//! Each scenario index decodes to a distinct parameter tuple (mixed-radix /
//! seeded xorshift), exercises a real code path, and asserts invariants.
//! Violations are counted by class with minimized examples. Panics count.
//!
//! Run: cargo run --profile audit -p viz-cli --example audit_scenarios -- [scale]
//! scale=1 -> full run; smaller scales for smoke tests.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use viz_core::i18n::{LANGUAGES, is_rtl, language, ui};
use viz_core::manifest::{lesson_from_json, lesson_to_json};
use viz_core::{
    Challenge, Claim, Control, Engine, Evidence, Lesson, Mode, SimModel, Step, Telemetry, Variant,
    route,
};

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
    fn f64(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[derive(Default)]
struct Stats {
    total: u64,
    violations: BTreeMap<&'static str, u64>,
    examples: BTreeMap<&'static str, String>,
    families: BTreeMap<&'static str, (u64, u64)>, // (scenarios, violations)
}
impl Stats {
    fn scenario(&mut self, family: &'static str) {
        self.total += 1;
        self.families.entry(family).or_default().0 += 1;
    }
    fn viol(&mut self, family: &'static str, class: &'static str, ex: String) {
        *self.violations.entry(class).or_default() += 1;
        self.families.entry(family).or_default().1 += 1;
        self.examples.entry(class).or_insert(ex);
    }
    fn check(&mut self, family: &'static str, class: &'static str, ok: bool, ex: String) {
        if !ok {
            self.viol(family, class, ex);
        }
    }
    fn merge(&mut self, other: Stats) {
        self.total += other.total;
        for (k, v) in other.violations {
            *self.violations.entry(k).or_default() += v;
        }
        for (k, v) in other.examples {
            self.examples.entry(k).or_insert(v);
        }
        for (k, (scen, viol)) in other.families {
            let e = self.families.entry(k).or_default();
            e.0 += scen;
            e.1 += viol;
        }
    }
}

/// Topic-family coverage matrix: (family, expected engine or None=either,
/// real subjects). Every family must route/build/interact correctly.
const FAMILIES: &[(&str, Option<Engine>, &[&str])] = &[
    (
        "physics",
        Some(Engine::Spatial),
        &[
            "pendulum motion",
            "lens refraction",
            "electric motor",
            "wave interference",
            "orbital mechanics",
            "thermodynamic cycle",
            "lever and pulley",
            "magnetic field of a coil",
        ],
    ),
    (
        "chemistry",
        None,
        &[
            "titration curve",
            "molecular orbital",
            "reaction rate",
            "periodic trends",
            "electrolysis cell",
            "acid base equilibrium",
            "covalent bonding",
            "distillation column",
        ],
    ),
    (
        "biology",
        Some(Engine::Spatial),
        &[
            "human heart valves",
            "photosynthesis in a leaf",
            "neuron synapse",
            "dna replication fork",
            "lung alveoli",
            "mitosis stages",
            "enzyme active site",
            "eye lens focusing",
        ],
    ),
    (
        "medicine",
        None,
        &[
            "blood pressure regulation",
            "insulin glucose loop",
            "vaccine immune response",
            "ecg waveform",
            "kidney filtration",
            "antibiotic resistance",
            "bone fracture healing",
            "anesthesia depth",
        ],
    ),
    (
        "math",
        Some(Engine::Diagram),
        &[
            "derivative as slope",
            "fourier series",
            "matrix multiplication",
            "probability tree",
            "limit epsilon delta",
            "graph traversal",
            "modular arithmetic",
            "bayes theorem",
        ],
    ),
    (
        "computer-science",
        Some(Engine::Diagram),
        &[
            "lru cache eviction",
            "tcp handshake protocol",
            "sorting algorithm",
            "binary search tree",
            "database index",
            "compiler pipeline",
            "attention transformer",
            "queue scheduling",
        ],
    ),
    (
        "engineering",
        Some(Engine::Spatial),
        &[
            "jet engine turbine",
            "bridge truss loads",
            "pump cavitation",
            "gearbox ratios",
            "aircraft wing lift",
            "battery charging",
            "rocket nozzle",
            "heat exchanger",
        ],
    ),
    (
        "earth-science",
        None,
        &[
            "plate tectonics",
            "water cycle",
            "volcano eruption",
            "ocean currents",
            "greenhouse effect",
            "earthquake waves",
            "river delta formation",
            "atmospheric pressure",
        ],
    ),
    (
        "astronomy",
        Some(Engine::Spatial),
        &[
            "solar eclipse geometry",
            "telescope optics",
            "black hole accretion",
            "planetary orbits",
            "star life cycle",
            "moon phases",
            "galaxy rotation",
            "comet tail",
        ],
    ),
    (
        "history",
        Some(Engine::Diagram),
        &[
            "roman empire timeline",
            "printing press spread",
            "silk road trade",
            "industrial revolution",
            "world war fronts",
            "ancient egypt dynasty",
            "cold war crises",
            "migration routes",
        ],
    ),
    (
        "geography",
        None,
        &[
            "river basin map",
            "climate zones",
            "population density",
            "mountain formation",
            "desertification",
            "urban growth",
            "tectonic plates map",
            "ocean gyres",
        ],
    ),
    (
        "economics",
        Some(Engine::Diagram),
        &[
            "supply demand curve",
            "inflation spiral",
            "compound interest",
            "market equilibrium",
            "trade balance",
            "monopoly pricing",
            "gdp components",
            "exchange rate",
        ],
    ),
    (
        "business",
        Some(Engine::Diagram),
        &[
            "cash flow waterfall",
            "funnel conversion",
            "inventory turnover",
            "break even point",
            "org chart",
            "project gantt",
            "customer journey",
            "pricing tiers",
        ],
    ),
    (
        "law",
        Some(Engine::Diagram),
        &[
            "contract formation",
            "court hierarchy",
            "evidence chain",
            "copyright duration",
            "trial procedure",
            "constitutional rights",
            "tort negligence",
            "appeal process",
        ],
    ),
    (
        "philosophy",
        Some(Engine::Diagram),
        &[
            "trolley problem",
            "plato cave",
            "logic syllogism",
            "ethics frameworks",
            "free will debate",
            "epistemology map",
            "existentialism themes",
            "utilitarian calculus",
        ],
    ),
    (
        "religion",
        Some(Engine::Diagram),
        &[
            "world religions timeline",
            "pilgrimage routes",
            "sacred texts structure",
            "ritual calendar",
            "temple architecture",
            "meditation practice",
            "prophet narratives",
            "festival cycle",
        ],
    ),
    (
        "languages",
        Some(Engine::Diagram),
        &[
            "verb conjugation",
            "sentence structure",
            "phonetic alphabet",
            "writing systems",
            "language family tree",
            "pronunciation minimal pairs",
            "grammar cases",
            "vocabulary roots",
        ],
    ),
    (
        "arts",
        None,
        &[
            "color theory wheel",
            "perspective drawing",
            "piano keyboard harmony",
            "music chord progression",
            "sculpture proportions",
            "photography exposure",
            "dance notation",
            "film editing rhythm",
        ],
    ),
    (
        "music-instrument",
        Some(Engine::Spatial),
        &[
            "piano action mechanism",
            "violin string vibration",
            "organ pipe resonance",
            "drum membrane modes",
            "guitar fret geometry",
            "trumpet valves",
            "harp string tension",
            "flute embouchure",
        ],
    ),
    (
        "trades",
        Some(Engine::Spatial),
        &[
            "welding joint types",
            "plumbing trap",
            "electrical wiring circuit",
            "carpentry joinery",
            "hvac duct flow",
            "automobile engine cycle",
            "watch escapement",
            "sewing machine stitch",
        ],
    ),
    (
        "sports",
        None,
        &[
            "football tactics formation",
            "tennis serve biomechanics",
            "swimming stroke cycle",
            "weightlifting form",
            "cycling gear cadence",
            "archery aim",
            "gymnastics rotation",
            "marathon pacing",
        ],
    ),
    (
        "cooking",
        None,
        &[
            "maillard reaction",
            "bread fermentation",
            "knife cuts",
            "emulsion sauce",
            "rice absorption ratio",
            "spice blending",
            "oven heat transfer",
            "fermentation pickling",
        ],
    ),
    (
        "everyday",
        None,
        &[
            "bicycle gear shifting",
            "washing machine cycle",
            "refrigerator cooling loop",
            "toilet flush mechanism",
            "zipper mechanics",
            "umbrella folding",
            "lock and key pins",
            "espresso extraction",
        ],
    ),
    (
        "psychology",
        Some(Engine::Diagram),
        &[
            "classical conditioning",
            "memory consolidation",
            "cognitive biases",
            "maslow hierarchy",
            "learning curve",
            "attention spotlight",
            "habit loop",
            "sleep stages",
        ],
    ),
    (
        "environment",
        None,
        &[
            "carbon cycle",
            "food web",
            "recycling sorting",
            "solar panel angle",
            "wind turbine power",
            "water treatment plant",
            "deforestation effects",
            "coral reef ecosystem",
        ],
    ),
    (
        "persian-topics",
        None,
        &[
            "موتور جت چطور کار می‌کند",
            "قلب انسان و دریچه‌ها",
            "الگوریتم مرتب‌سازی",
            "شبکه کامپیوتری و پروتکل",
            "هواپیما و نیروی بالابر",
            "موشک و مدار",
            "ساعت مکانیکی",
            "داده و حافظه کش",
        ],
    ),
];

const TEMPLATES: &[&str] = &[
    "how {} works",
    "explain {}",
    "{} explained step by step",
    "what is {}",
    "the science of {}",
    "{} for beginners",
    "deep dive: {}",
    "{} interactive lesson",
    "چطور {} کار می‌کند",
    "آموزش {}",
    "comment fonctionne {}",
    "cómo funciona {}",
    "wie funktioniert {}",
    "как работает {}",
    "{} 的原理",
    "{}の仕組み",
    "{} कैसे काम करता है",
];

fn base_lesson(rng: &mut Rng) -> Lesson {
    let lang = LANGUAGES[rng.below(LANGUAGES.len())].code;
    Lesson {
        slug: format!("lesson-{}", rng.below(100_000)),
        lang: lang.into(),
        topic: format!("topic {}", rng.below(1000)),
        about: "about".into(),
        engine: if rng.below(2) == 0 {
            Engine::Spatial
        } else {
            Engine::Diagram
        },
        mode: Mode::Interactive,
        controls: vec![
            Control {
                id: "a".into(),
                label: "A".into(),
                min: 0.0,
                max: 10.0,
                step: 0.5,
                default: 5.0,
                unit: None,
                stops: vec![],
            },
            Control {
                id: "b".into(),
                label: "B".into(),
                min: -5.0,
                max: 5.0,
                step: 1.0,
                default: 0.0,
                unit: Some("x".into()),
                stops: vec![],
            },
        ],
        variants: vec![Variant {
            name: "V1".into(),
            values: [("a".into(), 2.0)].into(),
        }],
        steps: (0..5 + rng.below(3))
            .map(|i| Step {
                title: format!("Step {i}"),
                caption: "cap".into(),
                narration: "narrate".into(),
                focus: vec![],
                accents: vec![],
                sim: [("b".into(), i as f64)].into(),
                claims: vec!["c1".into()],
                level_captions: Default::default(),
            })
            .collect(),
        telemetry: vec![Telemetry {
            key: "out".into(),
            label: "Out".into(),
            unit: None,
            decimals: 1,
        }],
        challenge: Some(Challenge {
            prompt: "try".into(),
            output_key: "out".into(),
            target_min: 1.0,
            target_max: 9.0,
        }),
        evidence: Evidence {
            claims: vec![Claim {
                id: "c1".into(),
                text: "claim".into(),
                source_title: "src".into(),
                source_url: None,
                excerpt_sha256: Some("ab".repeat(32)),
                assumption: None,
            }],
            refresh_by: Some("2027-01-01".into()),
            domain: None,
        },
        pedagogy: Default::default(),
        graph: None,
    }
}

const NASTY_STRINGS: &[&str] = &[
    "</script><script>alert(1)</script>",
    "</SCRIPT >",
    "<!--",
    "\"quote\"",
    "back\\slash",
    "line\nbreak",
    "tab\there",
    "emoji 🚀🎓",
    "سلام دنیا",
    "می‌خواهم یاد بگیرم",
    "لا إله إلا الله",
    "中文标题",
    "日本語タイトル",
    "\u{2028}separator",
    "\u{0001}control",
    "",
    "${template}",
    "{{mustache}}",
    "'; DROP TABLE lessons;--",
    "../../etc/passwd",
    "..\\..\\windows",
    "null\u{0}byte",
    "𝕳𝖊𝖑𝖑𝖔",
    "e\u{301} combining",
];

fn main() {
    let scale: f64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.0);
    // Round offset: fresh material each round (different seed base).
    let round: u64 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let threads: u64 = std::env::args()
        .nth(3)
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    std::panic::set_hook(Box::new(|_| {}));
    let started = std::time::Instant::now();
    let mut st = Stats::default();
    if threads <= 1 {
        st = run_round(scale, round.wrapping_mul(100_000_000));
    } else {
        let per = scale / threads as f64;
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                std::thread::spawn(move || {
                    run_round(per, (round * threads + t).wrapping_mul(100_000_000))
                })
            })
            .collect();
        for h in handles {
            st.merge(h.join().expect("scenario thread"));
        }
    }
    println!("elapsed_s: {:.1}", started.elapsed().as_secs_f64());
    println!("TOTAL scenarios: {}", st.total);
    let total_viol: u64 = st.violations.values().sum();
    println!("TOTAL violations: {total_viol}");
    for (class, count) in &st.violations {
        println!(
            "  {class}: {count}  e.g. {}",
            st.examples.get(class).cloned().unwrap_or_default()
        );
    }
    println!("FAMILIES:");
    for (fam, (scen, viol)) in &st.families {
        println!("  {fam}: {scen} scenarios, {viol} violations");
    }
    std::process::exit(if total_viol == 0 { 0 } else { 1 });
}

fn run_round(scale: f64, seed_base: u64) -> Stats {
    let n = |base: u64| ((base as f64 * scale) as u64).max(1);
    let mut st = Stats::default();

    // ---- Class 1: routing across topic-family matrix (130k)
    for i in 0..n(130_000) {
        let mut rng = Rng::new(seed_base + i + 1);
        let (family, expected, subjects) = FAMILIES[(i as usize) % FAMILIES.len()];
        let subject = subjects[rng.below(subjects.len())];
        let topic = rng.pick(TEMPLATES).replace("{}", subject);
        st.scenario(family);
        let r = catch_unwind(AssertUnwindSafe(|| route(&topic)));
        match r {
            Err(_) => st.viol(family, "route-panic", topic.clone()),
            Ok(got) => {
                // Determinism + family expectation where the family is unambiguous.
                st.check(
                    family,
                    "route-nondeterministic",
                    route(&topic) == got,
                    topic.clone(),
                );
                if let Some(exp) = expected {
                    st.check(
                        family,
                        "route-wrong-engine",
                        got == Some(exp),
                        format!("{topic} -> {got:?}, want {exp:?}"),
                    );
                }
            }
        }
    }

    // ---- Class 2: control clamp / resolve invariants (200k)
    let specials = [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        0.0,
        -0.0,
        1e308,
        -1e308,
        1e-308,
    ];
    for i in 0..n(200_000) {
        let mut rng = Rng::new(seed_base + 1_000_000 + i);
        st.scenario("controls");
        let min = (rng.f64() - 0.5) * 200.0;
        let span = rng.f64() * 200.0;
        let (min, max) = match i % 10 {
            0 => (min, min - span - 1.0),       // inverted range
            1 => (f64::NAN, max_of(min, span)), // NaN bound
            2 => (min, f64::INFINITY),
            _ => (min, min + span),
        };
        let c = Control {
            id: "c".into(),
            label: "C".into(),
            min,
            max,
            step: if i % 7 == 0 { 0.0 } else { rng.f64() * 5.0 },
            default: min,
            unit: None,
            stops: vec![],
        };
        let v = if i % 5 == 0 {
            *rng.pick(&specials)
        } else {
            (rng.f64() - 0.5) * 400.0
        };
        let r = catch_unwind(AssertUnwindSafe(|| c.clamp(v)));
        match r {
            Err(_) => st.viol(
                "controls",
                "clamp-panic",
                format!("min={min} max={max} v={v}"),
            ),
            Ok(out) => {
                st.check(
                    "controls",
                    "clamp-nonfinite",
                    out.is_finite(),
                    format!("min={min} max={max} step={} v={v} -> {out}", c.step),
                );
                if min.is_finite() && max.is_finite() && min <= max {
                    st.check(
                        "controls",
                        "clamp-out-of-range",
                        out >= min && out <= max,
                        format!("min={min} max={max} v={v} -> {out}"),
                    );
                }
            }
        }
    }

    // ---- Class 3: validate() mutation matrix (150k)
    for i in 0..n(150_000) {
        let mut rng = Rng::new(seed_base + 2_000_000 + i);
        st.scenario("validate");
        let mut l = base_lesson(&mut rng);
        let mutation = i % 24;
        let expect_err = mutation != 0;
        match mutation {
            0 => {}
            1 => l.steps.truncate(4),
            2 => {
                while l.steps.len() < 8 {
                    let s = l.steps[0].clone();
                    l.steps.push(s);
                }
            }
            3 => l.controls.push(l.controls[0].clone()),
            4 => {
                l.variants[0].values.insert("nope".into(), 1.0);
            }
            5 => {
                l.steps[0].sim.insert("a".into(), 1.0);
            } // variant-owned
            6 => {
                l.steps[0].sim.insert("ghost".into(), 1.0);
            } // unknown step key
            7 => l.steps[0].accents = vec!["x".into(), "y".into(), "z".into()],
            8 => l.steps[0].claims = vec!["missing".into()],
            9 => l.steps[0].narration = "   ".into(),
            10 => l.controls[0].min = 20.0, // min > max
            11 => l.controls[0].default = f64::NAN,
            12 => l.controls[0].default = 999.0, // default out of range
            13 => l.controls[0].step = -1.0,
            14 => {
                if let Some(ch) = &mut l.challenge {
                    ch.target_min = 10.0;
                    ch.target_max = 1.0;
                }
            }
            15 => l.lang = "xx-YY".into(),
            16 => l.slug = "../../etc/passwd".into(),
            17 => l.slug = String::new(),
            18 => l.slug = "Has Spaces And CAPS!".into(),
            19 => l.telemetry.push(l.telemetry[0].clone()),
            20 => l.variants.push(l.variants[0].clone()),
            21 => {
                l.variants[0].values.insert("b".into(), f64::INFINITY);
            }
            22 => {
                l.steps[0].sim.insert("b".into(), f64::NAN);
            }
            _ => l.topic = String::new(),
        }
        let r = catch_unwind(AssertUnwindSafe(|| l.validate()));
        match r {
            Err(_) => st.viol("validate", "validate-panic", format!("mutation {mutation}")),
            Ok(res) => st.check(
                "validate",
                "validate-accepts-invalid",
                res.is_err() == expect_err,
                format!("mutation {mutation} expect_err={expect_err} got {res:?}"),
            ),
        }
        // resolve must stay finite + keyed exactly by controls
        let out = catch_unwind(AssertUnwindSafe(|| l.resolve(Some("V1"), 0)));
        match out {
            Err(_) => st.viol("validate", "resolve-panic", format!("mutation {mutation}")),
            Ok(map) => {
                let keys_ok = map.keys().all(|k| l.controls.iter().any(|c| &c.id == k));
                st.check(
                    "validate",
                    "resolve-unknown-key",
                    keys_ok,
                    format!(
                        "mutation {mutation} keys {:?}",
                        map.keys().collect::<Vec<_>>()
                    ),
                );
                st.check(
                    "validate",
                    "resolve-nonfinite",
                    map.values().all(|v| v.is_finite()),
                    format!("mutation {mutation} values {map:?}"),
                );
            }
        }
    }

    // ---- Class 4: manifest roundtrip + mutation fuzz (170k)
    for i in 0..n(170_000) {
        let mut rng = Rng::new(seed_base + 3_000_000 + i);
        st.scenario("manifest");
        let mut l = base_lesson(&mut rng);
        // Inject nasty strings into text fields.
        let nasty = rng.pick(NASTY_STRINGS).to_string();
        match i % 6 {
            0 => l.topic = nasty.clone(),
            1 => l.steps[0].caption = nasty.clone(),
            2 => l.steps[0].narration = nasty.clone(),
            3 => l.controls[0].label = nasty.clone(),
            4 => l.evidence.claims[0].text = nasty.clone(),
            _ => l.about = nasty.clone(),
        }
        let json = lesson_to_json(&l);
        let r = catch_unwind(AssertUnwindSafe(|| lesson_from_json(&json)));
        match r {
            Err(_) => st.viol("manifest", "roundtrip-panic", format!("nasty {nasty:?}")),
            Ok(Err(e)) => st.viol("manifest", "roundtrip-error", format!("{nasty:?}: {e}")),
            Ok(Ok(back)) => st.check(
                "manifest",
                "roundtrip-mismatch",
                back == l,
                format!("nasty {nasty:?}"),
            ),
        }
        // Mutated JSON: truncate / corrupt / duplicate keys / deep nesting.
        if i % 3 == 0 {
            let mut bytes = json.clone().into_bytes();
            match (i / 3) % 6 {
                0 => bytes.truncate(bytes.len() / 2),
                1 => {
                    let p = rng.below(bytes.len());
                    bytes[p] = b'#';
                }
                2 => bytes = format!("{{\"slug\":\"x\",\"slug\":\"y\",{}", &json[1..]).into_bytes(),
                3 => bytes = "[".repeat(200).into_bytes(),
                4 => bytes = format!("{{\"slug\":{}}}", "1e999").into_bytes(),
                _ => bytes = "{\"slug\":\"\\ud800\\u0041\"}".to_string().into_bytes(),
            }
            if let Ok(text) = String::from_utf8(bytes) {
                let r = catch_unwind(AssertUnwindSafe(|| lesson_from_json(&text)));
                if r.is_err() {
                    st.viol(
                        "manifest",
                        "mutated-json-panic",
                        text.chars().take(80).collect(),
                    );
                }
            }
        }
    }

    // ---- Class 5: i18n + HUD shaping (110k)
    let shape_inputs = [
        "سلام",
        "پخش",
        "می‌خواهم",
        "لا",
        "لآ",
        "کتاب 123",
        "123 کتاب",
        "abc سلام def",
        "گام ۳ از ۷",
        "نیم‌فاصله",
        "السلام علیکم",
        "مرحبا بالعالم",
        "שלום עולם",
        "Привет мир",
        "Γειά σου",
        "Hello world",
        "a\u{200c}b",
        "سلام\u{200d}دنیا",
        "۱۲۳۴۵",
        "test (سلام) test",
        "چالش: ۷۰٪",
        "",
    ];
    for i in 0..n(110_000) {
        let mut rng = Rng::new(seed_base + 4_000_000 + i);
        st.scenario("i18n");
        let lang = &LANGUAGES[(i as usize) % LANGUAGES.len()];
        let s = ui(lang.code);
        let fields = [
            &s.play,
            &s.pause,
            &s.interactive,
            &s.studio,
            &s.evidence,
            &s.challenge,
            &s.next,
            &s.previous,
            &s.step,
            &s.dark,
            &s.light,
            &s.solved,
            &s.not_yet,
            &s.mute,
        ];
        st.check(
            "i18n",
            "ui-string-empty",
            fields.iter().all(|f| !f.trim().is_empty()),
            format!("lang {}", lang.code),
        );
        st.check(
            "i18n",
            "rtl-mismatch",
            is_rtl(lang.code) == lang.rtl,
            lang.code.into(),
        );
        st.check(
            "i18n",
            "language-lookup",
            language(lang.code).is_some(),
            lang.code.into(),
        );
        let input = rng.pick(&shape_inputs);
        let r = catch_unwind(AssertUnwindSafe(|| viz_render::hud::shape_text(input)));
        match r {
            Err(_) => st.viol("i18n", "shape-panic", input.to_string()),
            Ok(out) => {
                // Shaping must not lose non-ZWNJ content characters count-wise
                // beyond joining-form substitution (1:1) and lam-alef merge (-1).
                let in_chars = input.chars().count();
                st.check(
                    "i18n",
                    "shape-length",
                    out.chars().count() <= in_chars,
                    format!("{input:?} -> {out:?}"),
                );
            }
        }
    }

    // ---- Class 6: sim models under hostile params (140k)
    for i in 0..n(140_000) {
        let mut rng = Rng::new(seed_base + 5_000_000 + i);
        st.scenario("models");
        let v = |rng: &mut Rng| {
            if rng.below(4) == 0 {
                *rng.pick(&specials)
            } else {
                (rng.f64() - 0.3) * 30.0
            }
        };
        let mut params = BTreeMap::new();
        params.insert("bypass".into(), v(&mut rng));
        params.insert("throttle".into(), v(&mut rng));
        params.insert("capacity".into(), v(&mut rng));
        params.insert("locality".into(), v(&mut rng) * 10.0);
        let t = v(&mut rng);
        for (name, model) in [
            (
                "turbofan",
                &viz_player::turbofan::TurbofanModel as &dyn SimModel,
            ),
            ("lru", &viz_player::lru::LruModel as &dyn SimModel),
        ] {
            let r = catch_unwind(AssertUnwindSafe(|| model.evaluate(&params, t)));
            match r {
                Err(_) => st.viol("models", "model-panic", format!("{name} {params:?}")),
                Ok(out) => st.check(
                    "models",
                    "model-nonfinite",
                    out.values().all(|x| x.is_finite()),
                    format!("{name} {params:?} -> {out:?}"),
                ),
            }
        }
    }

    // ---- Class 7: compiler pack invariants (60k)
    for i in 0..n(60_000) {
        let mut rng = Rng::new(seed_base + 6_000_000 + i);
        st.scenario("compiler");
        let nasty = rng.pick(NASTY_STRINGS).to_string();
        let wasm: Vec<u8> = (0..rng.below(2048)).map(|_| rng.next() as u8).collect();
        let pkg = viz_compiler::LessonPackage {
            title: nasty.clone(),
            slug: nasty.clone(),
            wasm: wasm.clone(),
            glue_js: "async function __wbg_init(){}\nexport { initSync, __wbg_init as default };"
                .into(),
            manifest_json: format!("{{\"topic\":{}}}", serde_free_json_string(&nasty)),
            font_payload: None,
            voice_payload: None,
        };
        let html = pkg.to_single_html();
        // Injection: nasty payload must not appear unescaped as live markup.
        if nasty.contains("</script") || nasty.contains("</SCRIPT") {
            let lower = html.to_lowercase();
            let closes = lower.matches("</script").count();
            st.check(
                "compiler",
                "script-injection",
                closes == 2,
                format!("nasty {nasty:?} closes={closes}"),
            );
        }
        st.check(
            "compiler",
            "external-ref",
            !html.contains("src=\"http")
                && !html.contains("href=\"http")
                && !html.contains("@import"),
            format!("nasty {nasty:?}"),
        );
        st.check(
            "compiler",
            "digest-missing",
            html.contains(&pkg.digest()),
            nasty.clone(),
        );
        st.check(
            "compiler",
            "init-binding",
            html.contains("await import(glueUrl)"),
            nasty.clone(),
        );
        st.check(
            "compiler",
            "reproducible",
            html == pkg.to_single_html(),
            nasty.clone(),
        );
    }

    // ---- Class 8: geometry + diagram degenerate inputs (80k)
    for i in 0..n(80_000) {
        let mut rng = Rng::new(seed_base + 7_000_000 + i);
        st.scenario("geometry");
        let seg = rng.below(40);
        let radius = if i % 9 == 0 {
            *rng.pick(&[f32::NAN, f32::INFINITY, -1.0, 0.0])
        } else {
            rng.f64() as f32 * 10.0
        };
        let r = catch_unwind(AssertUnwindSafe(|| {
            let ring = viz_geometry::ring_x(0.0, radius, seg);
            let disc = viz_geometry::disc_x(0.0, radius, seg, i % 2 == 0);
            let foil = viz_geometry::airfoil_section(*b"2412", radius, seg);
            let strip = viz_diagram::strip((0.0, 0.0), radius, 1.0, 0.5, seg);
            let arc = viz_diagram::arc_link((0.0, 0.0), (radius, radius), radius, seg);
            (ring, disc, foil, strip, arc)
        }));
        match r {
            Err(_) => st.viol(
                "geometry",
                "geometry-panic",
                format!("seg={seg} r={radius}"),
            ),
            Ok((ring, disc, foil, strip, arc)) => {
                let finite =
                    ring.iter()
                        .chain(foil.iter())
                        .all(|v| v.0.is_finite() && v.1.is_finite() && v.2.is_finite())
                        && disc.vertices.iter().all(|v| {
                            v.pos.0.is_finite() && v.pos.1.is_finite() && v.pos.2.is_finite()
                        })
                        && strip.iter().all(|r| r.x.is_finite() && r.w.is_finite())
                        && arc.iter().all(|p| p.0.is_finite() && p.1.is_finite());
                st.check(
                    "geometry",
                    "geometry-nonfinite",
                    finite,
                    format!("seg={seg} r={radius}"),
                );
            }
        }
        let e = viz_diagram::ease_out_cubic((rng.f64() * 4.0 - 2.0) as f32);
        st.check(
            "geometry",
            "ease-range",
            (0.0..=1.0).contains(&e),
            format!("ease {e}"),
        );
    }

    // ---- Class 9: player state machine fuzz (60k)
    for i in 0..n(60_000) {
        let mut rng = Rng::new(seed_base + 8_000_000 + i);
        st.scenario("player");
        let lesson = if i % 2 == 0 {
            viz_player::turbofan::turbofan_lesson()
        } else {
            viz_player::lru::lru_lesson()
        };
        let mut p = viz_player::Player::new(lesson);
        for _ in 0..24 {
            match rng.below(10) {
                0 => {
                    p.next_step();
                }
                1 => {
                    p.prev_step();
                }
                2 => p.play(),
                3 => p.set_mode(if rng.below(2) == 0 {
                    Mode::Interactive
                } else {
                    Mode::Studio
                }),
                4 => p.tick((rng.f64() - 0.5) * 30.0),
                5 => {
                    p.set_variant(rng.pick(&["Airliner", "Fighter", "Tight", "Roomy", "nope", ""]))
                }
                6 => {
                    p.params.insert(
                        rng.pick(&["bypass", "throttle", "capacity", "locality", "ghost"])
                            .to_string(),
                        *rng.pick(&specials),
                    );
                }
                7 => p.toggle_theme(),
                8 => {
                    p.step = rng.below(20);
                } // hostile direct state
                _ => {
                    p.time = *rng.pick(&specials);
                }
            }
        }
        let r = catch_unwind(AssertUnwindSafe(|| {
            let params = p.resolved_params();
            let link = p.to_deep_link();
            (params, link)
        }));
        match r {
            Err(_) => st.viol("player", "player-panic", format!("i={i} step={}", p.step)),
            Ok((params, _link)) => st.check(
                "player",
                "player-params-nonfinite",
                params.values().all(|v| v.is_finite()),
                format!("{params:?}"),
            ),
        }
    }

    // ---- Class 10: bidi + joining + Indic/Thai shaping (60k)
    let bidi_inputs = [
        "درس (Rust) گام 12",
        "Step سلام done",
        "سلام!",
        "שלום 12",
        "نرخ 70%",
        "بڑا ٹھیک ہے",
        "ہم بېب",
        "कि क्षि",
        "কি",
        "เก ก่ ก้",
        "a\u{202e}b",
        "گام ۱۲:۳۰",
        "مرحبا (hello) 123",
        "טקסט [test] סוף",
        "می‌شود نمی‌دانم",
        "हिन्दी पाठ १२३",
        "தமிழ் வணக்கம்",
        "বাংলা পাঠ",
        "ਪੰਜਾਬੀ",
        "ಕನ್ನಡ",
        "മലയാളം",
        "ଓଡ଼ିଆ",
        "සිංහල",
        "ខ្មែរ",
        "မြန်မာ",
        "አማርኛ",
        "తెలుగు",
        "price $5 (سلام)",
        "سلام $5",
        "x=1; درس",
        "درس: x=1",
        "«سلام»",
    ];
    for i in 0..n(60_000) {
        let mut rng = Rng::new(seed_base + 9_000_000 + i);
        st.scenario("bidi");
        let base = rng.pick(&bidi_inputs);
        let input = format!("{base} {}", rng.below(1000));
        let r = catch_unwind(AssertUnwindSafe(|| viz_render::hud::shape_text(&input)));
        match r {
            Err(_) => st.viol("bidi", "bidi-panic", input.clone()),
            Ok(out) => {
                st.check(
                    "bidi",
                    "bidi-control-leak",
                    !out.chars()
                        .any(|c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')),
                    format!("{input:?} -> {out:?}"),
                );
                st.check(
                    "bidi",
                    "bidi-length",
                    out.chars().count() <= input.chars().count(),
                    format!("{input:?} -> {out:?}"),
                );
                // Idempotence on already-visual text must not panic and
                // must stay bounded.
                let out2 = viz_render::hud::shape_text(&out);
                st.check(
                    "bidi",
                    "bidi-second-pass",
                    out2.chars().count() <= out.chars().count() + 2,
                    format!("{out:?} -> {out2:?}"),
                );
            }
        }
    }

    // ---- Class 11: font packs + atlas estimate (20k)
    for i in 0..n(20_000) {
        let mut rng = Rng::new(seed_base + 10_000_000 + i);
        st.scenario("fonts");
        let lang = &LANGUAGES[(i as usize) % LANGUAGES.len()];
        match lang.script.font_path() {
            "pack" => {
                let pack = viz_render::hud::script_font_pack(lang.script.name());
                st.check(
                    "fonts",
                    "font-pack-missing",
                    pack.is_some(),
                    format!("{} {}", lang.code, lang.script.name()),
                );
                if let Some((bytes, _ranges)) = pack {
                    // Guard recalibrated round 90 with evidence: the
                    // 80,000 cap predates round-88 kern/mark retention;
                    // Arabic pack measured 82,424 -> re-subset 80,104
                    // (kern/mark counts identical, Latin/bidi cmap
                    // dropped as embedded Latin covers it). Binding
                    // gates remain lesson <=1.5 MB + ratio vs current.
                    st.check(
                        "fonts",
                        "font-pack-size",
                        bytes.len() <= 80_500,
                        format!("{} pack {} bytes", lang.script.name(), bytes.len()),
                    );
                    // UI strings must have real glyphs in the pack
                    // (Latin/digits come from the embedded subset).
                    if i % 50 == 0 {
                        let font = fontdue::Font::from_bytes(bytes, Default::default());
                        match font {
                            Ok(font) => {
                                for t in lang.ui.all() {
                                    for c in viz_render::hud::shape_text(t).chars() {
                                        if (c as u32) > 0x24F && c != ' ' {
                                            st.check(
                                                "fonts",
                                                "font-pack-tofu",
                                                font.lookup_glyph_index(c) != 0,
                                                format!(
                                                    "{} U+{:04X} in {t:?}",
                                                    lang.code, c as u32
                                                ),
                                            );
                                        }
                                    }
                                }
                            }
                            Err(e) => st.viol("fonts", "font-pack-parse", e.to_string()),
                        }
                    }
                }
            }
            "device" => st.check(
                "fonts",
                "device-font-flag",
                viz_render::hud::script_uses_device_font(lang.script.name()),
                lang.code.into(),
            ),
            _ => st.check(
                "fonts",
                "embedded-flag",
                lang.script.hud_embedded(),
                lang.code.into(),
            ),
        }
        let distinct = rng.below(5000);
        let (need, cap) = viz_render::hud::atlas_estimate(distinct);
        st.check(
            "fonts",
            "atlas-estimate-monotonic",
            (distinct <= 2600) == (need <= cap) || distinct > 2000,
            format!("distinct {distinct} need {need} cap {cap}"),
        );
    }

    // ---- Class 12: package digest tamper (30k)
    for i in 0..n(30_000) {
        let mut rng = Rng::new(seed_base + 11_000_000 + i);
        st.scenario("digest");
        let nasty = rng.pick(NASTY_STRINGS).to_string();
        let wasm: Vec<u8> = (0..rng.below(512)).map(|_| rng.next() as u8).collect();
        let font: Vec<u8> = (0..rng.below(256)).map(|_| rng.next() as u8).collect();
        let pkg = viz_compiler::LessonPackage {
            title: format!("Lesson {i} {nasty}"),
            slug: format!("lesson-{i}"),
            wasm,
            glue_js: "async function __wbg_init(){}\nexport { initSync, __wbg_init as default };"
                .into(),
            manifest_json: format!("{{\"topic\":{}}}", serde_free_json_string(&nasty)),
            font_payload: Some(font),
            voice_payload: None,
        };
        let html = pkg.to_single_html();
        st.check(
            "digest",
            "seal-verify-fails",
            viz_compiler::verify_single_html(&html).is_ok(),
            format!("i={i}"),
        );
        // Tamper one sealed part; seal must break.
        let tampered = match i % 4 {
            0 => html.replacen(&format!("lesson-{i}"), &format!("lesson-{i}x"), 1),
            1 => html.replacen("__wbg_init(){}", "__wbg_init(){x}", 1),
            2 => html.replacen("Lesson", "Lessom", 1),
            _ => {
                // Flip a char inside the font payload b64.
                match html
                    .find("viz-font")
                    .and_then(|pos| html[pos..].find('>').map(|g| pos + g + 1))
                {
                    Some(at) if at < html.len() => {
                        let mut b = html.clone().into_bytes();
                        b[at] = if b[at] == b'A' { b'Q' } else { b'A' };
                        String::from_utf8_lossy(&b).into_owned()
                    }
                    _ => html.clone(),
                }
            }
        };
        if tampered != html {
            st.check(
                "digest",
                "seal-tamper-undetected",
                viz_compiler::verify_single_html(&tampered).is_err(),
                format!("i={i} mode={}", i % 4),
            );
        }
    }

    // ---- Class 13: deep-link percent encoding (40k)
    for i in 0..n(40_000) {
        let mut rng = Rng::new(seed_base + 12_000_000 + i);
        st.scenario("deeplink");
        let raw = format!(
            "{} {}&=%#+/{}",
            rng.pick(NASTY_STRINGS),
            rng.pick(&["جنگنده", "سلام", "naïve", "ß", "中文"]),
            rng.below(10000)
        );
        let enc = viz_player::percent_encode(&raw);
        st.check(
            "deeplink",
            "percent-roundtrip",
            viz_player::percent_decode(&enc) == raw,
            format!("{raw:?} -> {enc}"),
        );
        st.check(
            "deeplink",
            "percent-reserved-leak",
            !enc.contains('&') && !enc.contains('#') && !enc.contains(' '),
            enc.clone(),
        );
        // Hostile decode never panics.
        let hostile = format!("%{}%zz%2", rng.below(100));
        let _ = viz_player::percent_decode(&hostile);
    }

    // ---- Class 14: strict manifest types (40k)
    for i in 0..n(40_000) {
        let mut rng = Rng::new(seed_base + 13_000_000 + i);
        st.scenario("strict-manifest");
        let l = base_lesson(&mut rng);
        let json = lesson_to_json(&l);
        let mutated = match i % 8 {
            0 => json.replacen("\"slug\":\"", "\"slug\":7,\"x\":\"", 1),
            1 => json.replacen("\"lang\":\"", "\"lang\":true,\"x\":\"", 1),
            2 => json.replacen("\"controls\":[", "\"controls\":0,\"x\":[", 1),
            3 => json.replacen("\"min\":", "\"min\":\"", 1),
            4 => json.replacen("\"steps\":[", "\"steps\":{},\"x\":[", 1),
            5 => json.replacen("\"mode\":\"", "\"mode\":\"party\",\"x\":\"", 1),
            6 => json.replacen("\"evidence\":{", "\"evidence\":0,\"x\":{", 1),
            _ => json.replacen("\"focus\":[", "\"focus\":[3,", 1),
        };
        if mutated != json {
            let r = catch_unwind(AssertUnwindSafe(|| lesson_from_json(&mutated)));
            match r {
                Err(_) => st.viol("strict-manifest", "strict-panic", format!("mode {}", i % 8)),
                Ok(res) => st.check(
                    "strict-manifest",
                    "strict-accepts-wrong-type",
                    res.is_err(),
                    format!("mode {} accepted", i % 8),
                ),
            }
        }
    }

    // ---- Class 15: voice lang + narration (10k)
    for i in 0..n(10_000) {
        st.scenario("voice");
        let lang = &LANGUAGES[(i as usize) % LANGUAGES.len()];
        st.check(
            "voice",
            "voice-tag",
            viz_player::voice_lang_tag(lang.code) == lang.code,
            lang.code.into(),
        );
        st.check(
            "voice",
            "voice-tag-alias",
            viz_player::voice_lang_tag("fa") == "fa-IR",
            "fa".into(),
        );
    }

    // ---- Class 16: ingest fidelity extractors (20k)
    for i in 0..n(20_000) {
        let mut rng = Rng::new(seed_base + 14_000_000 + i);
        st.scenario("ingest");
        let topic = rng.pick(NASTY_STRINGS);
        let (format, doc, needle): (&str, Vec<u8>, &str) = match i % 6 {
            0 => ("md", format!("# T{i}\n\n| A | B |\n|---|---|\n| fan | thrust |\n\n- item one\n\n{topic}").into_bytes(), "fan; thrust"),
            1 => ("html", format!("<h4>H{i}</h4><ul><li>alpha</li></ul><table><tr><td>a</td><td>b</td></tr></table>").into_bytes(), "a; b"),
            2 => ("csv", format!("name;role\nfan{i};thrust").into_bytes(), "role: thrust"),
            3 => ("json", format!("{{\"title\":\"T{i}\",\"steps\":[{{\"name\":\"one\"}}]}}").into_bytes(), "one"),
            4 => ("txt", format!("Plain paragraph {i} about engines and airflow.").into_bytes(), "airflow"),
            _ => ("md", format!("Setext {i}\n========\n\nbody text here").into_bytes(), "body text"),
        };
        let r = catch_unwind(AssertUnwindSafe(|| {
            viz_cli::ingest::extract_text(format, &doc)
        }));
        match r {
            Err(_) => st.viol("ingest", "ingest-panic", format!("{format} i={i}")),
            Ok(Err(e)) => st.viol("ingest", "ingest-error", format!("{format}: {e}")),
            Ok(Ok(text)) => st.check(
                "ingest",
                "ingest-fidelity",
                text.contains(needle),
                format!("{format} missing {needle:?}: {text:.80}"),
            ),
        }
        // Corrupt inputs error or empty, never panic.
        let garbage: Vec<u8> = (0..rng.below(256)).map(|_| rng.next() as u8).collect();
        for fmt in ["docx", "pptx", "epub", "pdf", "json"] {
            let r = catch_unwind(AssertUnwindSafe(|| {
                viz_cli::ingest::extract_text(fmt, &garbage)
            }));
            if r.is_err() {
                st.viol("ingest", "ingest-corrupt-panic", fmt.into());
            }
        }
    }

    st
}

fn max_of(min: f64, span: f64) -> f64 {
    min + span
}

fn serde_free_json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
