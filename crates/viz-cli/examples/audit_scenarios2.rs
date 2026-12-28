//! Round-2 audit harness (owner order 2026-12-27): another 10,000,000
//! scenarios, newer/deeper classes than the 100M round. Base round =
//! 1,000,000; scale=10 across threads = 10,000,000.
//! Classes: interaction sequences, boundary lesson shapes, hostile
//! unicode, deep-link fuzz, ingest hostile docs, all-50 native content,
//! package tamper, camera orbit sequences, adversarial routing.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use viz_core::i18n::{LANGUAGES, is_rtl, ui};
use viz_core::manifest::{lesson_from_json, lesson_to_json};
use viz_core::{Control, Engine, Lesson, Mode, Step, route};
use viz_player::{AnyModel, Player};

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
        (self.next() % n.max(1) as u64) as usize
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
    families: BTreeMap<&'static str, (u64, u64)>,
}
impl Stats {
    fn scenario(&mut self, fam: &'static str) {
        self.total += 1;
        self.families.entry(fam).or_default().0 += 1;
    }
    fn viol(&mut self, fam: &'static str, class: &'static str, ex: String) {
        *self.violations.entry(class).or_default() += 1;
        self.families.entry(fam).or_default().1 += 1;
        self.examples.entry(class).or_insert(ex);
    }
    fn check(&mut self, fam: &'static str, class: &'static str, ok: bool, ex: String) {
        if !ok {
            self.viol(fam, class, ex);
        }
    }
    fn merge(&mut self, o: Stats) {
        self.total += o.total;
        for (k, v) in o.violations {
            *self.violations.entry(k).or_default() += v;
        }
        for (k, v) in o.examples {
            self.examples.entry(k).or_insert(v);
        }
        for (k, (s, v)) in o.families {
            let e = self.families.entry(k).or_default();
            e.0 += s;
            e.1 += v;
        }
    }
}

const SPECIALS: [f64; 10] = [
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
    0.0,
    -0.0,
    1e308,
    -1e308,
    1e-308,
    6.0,
    -6.0,
];

const HOSTILE: &[&str] = &[
    "\u{202e}reversed\u{202c}",
    "\u{2066}isolate\u{2069}text",
    "a\u{200b}b\u{200c}c\u{200d}d\u{feff}e",
    "p\u{0430}ypal homoglyph",
    "𝕳𝖊𝖑𝖑𝖔 𝕎𝕠𝕣𝕝𝕕",
    "e\u{301}\u{302}\u{303} stacked",
    "👨‍👩‍👧‍👦 family zwj",
    "🏳️‍🌈 flag",
    "سلام\u{202e}123\u{202c}دنیا",
    "مرحبا بالعالم ١٢٣",
    "שלום עולם 456",
    "हिन्दी क्षत्रिय ज्ञ",
    "ภาษาไทยสวัสดี",
    "中文漢字日本語漢字",
    "한국어 한글",
    "</ScRiPt><svg onload=alert(1)>",
    "<img src=x onerror=alert(1)>",
    "javascript:alert(1)",
    "data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==",
    "{{7*7}} ${7*7} #{7*7}",
    "'; DROP TABLE lessons;--",
    "../../etc/passwd",
    "..\\..\\windows\\system32",
    "%2e%2e%2fetc%2fpasswd",
    "\u{0}\u{1}\u{2}controls\u{7f}",
    "line\u{2028}sep\u{2029}para",
    "null\u{0}byte",
    "a\u{0300}\u{0301}\u{0302}\u{0303}\u{0304}\u{0305}",
    "नमस्ते दुनिया",
    "বাংলা ভাষা",
    "தமிழ் வணக்கம்",
    "සිංහල ආයුබෝවන්",
    "አማርኛ ሰላም",
    "မြန်မာ မင်္ဂလာပါ",
    "ខ្មែរ សួស្តី",
    "ਪੰਜਾਬੀ ਸਤਿ ਸ੍ਰੀ ਅਕਾਲ",
    "اردو زبان ٹھیک ہے",
    "پښتو ژبه",
    "Қазақ тілі",
    "Українська мова",
    "Ελληνικά γλώσσα",
    "ქართული ენა",
];

fn lesson_with(rng: &mut Rng, n_steps: usize, n_controls: usize) -> Lesson {
    let mut l = viz_player::lru::lru_lesson();
    l.lang = LANGUAGES[rng.below(LANGUAGES.len())].code.into();
    l.engine = if rng.below(2) == 0 {
        Engine::Spatial
    } else {
        Engine::Diagram
    };
    l.controls = (0..n_controls)
        .map(|i| Control {
            id: format!("c{i}"),
            label: format!("Control {i}"),
            min: -10.0,
            max: 10.0,
            step: 0.5,
            default: 0.0,
            unit: None,
            stops: vec![],
        })
        .collect();
    l.variants.clear();
    l.steps = (0..n_steps)
        .map(|i| Step {
            title: format!("Step {i} {}", rng.pick(HOSTILE)),
            caption: "cap ".repeat(rng.below(50)),
            narration: format!("narrate {i}"),
            focus: vec![],
            accents: vec![],
            sim: BTreeMap::new(),
            claims: vec![],
            level_captions: Default::default(),
        })
        .collect();
    l
}

fn main() {
    let scale: f64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.0);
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
    let tv: u64 = st.violations.values().sum();
    println!("TOTAL violations: {tv}");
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
    std::process::exit(if tv == 0 { 0 } else { 1 });
}

fn run_round(scale: f64, seed_base: u64) -> Stats {
    let n = |base: u64| ((base as f64 * scale) as u64).max(1);
    let mut st = Stats::default();

    // ---- Class A: player interaction sequences (250k)
    // Random tap/drag/slider/variant/step/play/mute/evidence/challenge/
    // theme/deep-link sequences; invariants after every sequence.
    for i in 0..n(250_000) {
        let mut rng = Rng::new(seed_base + 1 + i);
        st.scenario("interaction");
        let lesson = match i % 4 {
            0 => viz_player::turbofan::turbofan_lesson(),
            1 => viz_player::lru::lru_lesson(),
            2 => {
                let (a, b) = (5 + rng.below(3), rng.below(6));
                lesson_with(&mut rng, a, b)
            }
            _ => {
                let (a, b) = (rng.below(12), rng.below(10));
                lesson_with(&mut rng, a, b)
            }
        };
        let n_steps = lesson.steps.len();
        let model = AnyModel::for_lesson(&lesson);
        let mut p = Player::new(lesson);
        let ops = 8 + rng.below(40);
        let r = catch_unwind(AssertUnwindSafe(|| {
            for _ in 0..ops {
                match rng.below(16) {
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
                    4 => p.tick(*rng.pick(&SPECIALS)),
                    5 => p.tick(rng.f64() * 120.0),
                    6 => p.set_variant(
                        rng.pick(&["Airliner", "Fighter", "Tight", "Roomy", "nope", "", "سلام"]),
                    ),
                    7 => {
                        p.params.insert(
                            rng.pick(&[
                                "bypass", "throttle", "capacity", "locality", "c0", "ghost",
                            ])
                            .to_string(),
                            *rng.pick(&SPECIALS),
                        );
                    }
                    8 => {
                        p.params
                            .insert(format!("c{}", rng.below(12)), (rng.f64() - 0.5) * 1e6);
                    }
                    9 => p.toggle_theme(),
                    10 => p.muted = !p.muted,
                    11 => p.evidence_open = !p.evidence_open,
                    12 => p.challenge_open = !p.challenge_open,
                    13 => p.apply_deep_link(rng.pick(&[
                        "#mode=studio&step=3",
                        "#step=999999&mute=1",
                        "#p.bypass=NaN&p.throttle=inf",
                        "#variant=%D8%B3%D9%84%D8%A7%D9%85",
                        "garbage",
                        "#step=-1&mode=studio&step=2",
                        "",
                        "#",
                        "#p.c0=1e308&p.c1=-1e308",
                    ])),
                    14 => {
                        let link = p.to_deep_link();
                        let mut q = Player::new(p.lesson.clone());
                        q.apply_deep_link(&link);
                    }
                    _ => {
                        let _ = viz_player::narration_text(&p);
                        let _ = viz_player::voice_lang_tag(&p.lesson.lang);
                    }
                }
            }
            let params = p.resolved_params();
            let out = p.outputs(&model);
            let verdict = p.challenge_solved(&model);
            let key1 = viz_player::ui_state_key(&p, &out, 800.0, 600.0, 0.0);
            let key2 = viz_player::ui_state_key(&p, &out, 800.0, 600.0, 0.0);
            (params, out, verdict, key1 == key2, p.step, p.time)
        }));
        match r {
            Err(_) => st.viol("interaction", "interaction-panic", format!("i={i}")),
            Ok((params, out, verdict, key_ok, step, time)) => {
                st.check(
                    "interaction",
                    "interaction-params-nonfinite",
                    params.values().all(|v| v.is_finite()),
                    format!("{params:?}"),
                );
                st.check(
                    "interaction",
                    "interaction-outputs-nonfinite",
                    out.values().all(|v| v.is_finite()),
                    format!("{out:?}"),
                );
                st.check(
                    "interaction",
                    "interaction-step-oob",
                    n_steps == 0 || step < n_steps,
                    format!("step {step} of {n_steps}"),
                );
                st.check(
                    "interaction",
                    "interaction-time-nonfinite",
                    time.is_finite(),
                    format!("time {time}"),
                );
                st.check(
                    "interaction",
                    "interaction-ui-key",
                    key_ok,
                    format!("i={i}"),
                );
                // Verdict consistency: recompute from outputs.
                if let (Some(v), Some(ch)) = (verdict, &p.lesson.challenge) {
                    if let Some(val) = out.get(&ch.output_key) {
                        st.check(
                            "interaction",
                            "interaction-verdict",
                            v == ch.solved_by(*val),
                            format!("verdict {v} val {val}"),
                        );
                    }
                }
            }
        }
    }

    // ---- Class B: boundary lesson shapes (150k)
    for i in 0..n(150_000) {
        let mut rng = Rng::new(seed_base + 2_000_000 + i);
        st.scenario("boundary");
        let n_steps = *rng.pick(&[0usize, 1, 2, 4, 5, 6, 7, 8, 20, 100]);
        let n_controls = *rng.pick(&[0usize, 1, 2, 5, 20, 50]);
        let lesson = lesson_with(&mut rng, n_steps, n_controls);
        let r = catch_unwind(AssertUnwindSafe(|| {
            let valid = lesson.validate();
            let json = lesson_to_json(&lesson);
            let back = lesson_from_json(&json);
            let mut p = Player::new(lesson.clone());
            p.play();
            p.tick(1000.0);
            for _ in 0..10 {
                p.next_step();
                p.prev_step();
            }
            (valid, json, back)
        }));
        match r {
            Err(_) => st.viol(
                "boundary",
                "boundary-panic",
                format!("steps={n_steps} controls={n_controls}"),
            ),
            Ok((valid, json, back)) => {
                // validate() step-count rule: 5..=7 required.
                if !(5..=7).contains(&n_steps) {
                    st.check(
                        "boundary",
                        "boundary-stepcount-accepted",
                        valid.is_err(),
                        format!("steps={n_steps} validated ok"),
                    );
                }
                st.check(
                    "boundary",
                    "boundary-json-script",
                    !json.to_lowercase().contains("</script"),
                    format!("steps={n_steps}"),
                );
                match back {
                    Ok(l2) => st.check(
                        "boundary",
                        "boundary-roundtrip",
                        l2.steps.len() == n_steps && l2.controls.len() == n_controls,
                        format!(
                            "steps {n_steps}->{} controls {n_controls}->{}",
                            l2.steps.len(),
                            l2.controls.len()
                        ),
                    ),
                    Err(e) => st.viol("boundary", "boundary-roundtrip-error", e),
                }
            }
        }
    }

    // ---- Class C: hostile unicode through manifest/compiler/bidi (150k)
    for i in 0..n(150_000) {
        let mut rng = Rng::new(seed_base + 4_000_000 + i);
        st.scenario("hostile-unicode");
        let s = rng.pick(HOSTILE);
        let combo = format!("{s} {} {}", rng.pick(HOSTILE), rng.below(10000));
        let r = catch_unwind(AssertUnwindSafe(|| {
            let mut l = viz_player::lru::lru_lesson();
            l.topic = combo.clone();
            l.about = combo.clone();
            for step in &mut l.steps {
                step.title = combo.clone();
                step.caption = combo.clone();
                step.narration = combo.clone();
            }
            let json = lesson_to_json(&l);
            let back = lesson_from_json(&json).map(|l2| l2.topic == combo);
            let shaped = viz_render::hud::shape_text(&combo);
            let enc = viz_player::percent_encode(&combo);
            let dec = viz_player::percent_decode(&enc);
            (json, back, shaped, dec == combo)
        }));
        match r {
            Err(_) => st.viol("hostile-unicode", "unicode-panic", format!("{combo:?}")),
            Ok((json, back, shaped, pct_ok)) => {
                st.check(
                    "hostile-unicode",
                    "unicode-json-script",
                    !json.to_lowercase().contains("</script"),
                    format!("{combo:?}"),
                );
                st.check(
                    "hostile-unicode",
                    "unicode-roundtrip",
                    back == Ok(true),
                    format!("{combo:?} -> {back:?}"),
                );
                st.check(
                    "hostile-unicode",
                    "unicode-shape-empty",
                    combo.is_empty() || !shaped.is_empty(),
                    format!("{combo:?}"),
                );
                st.check(
                    "hostile-unicode",
                    "unicode-percent",
                    pct_ok,
                    format!("{combo:?}"),
                );
            }
        }
    }

    // ---- Class D: deep-link fuzz (100k)
    for i in 0..n(100_000) {
        let mut rng = Rng::new(seed_base + 6_000_000 + i);
        st.scenario("deeplink-fuzz");
        let alphabet: &[u8] = b"#&=%.+abcstepmodvariantp0123456789eE+-NaInfity\xd8\xb3\xd9\x84";
        let len = rng.below(200);
        let link: String = (0..len)
            .map(|_| alphabet[rng.below(alphabet.len())] as char)
            .collect();
        let lesson = if i % 2 == 0 {
            viz_player::turbofan::turbofan_lesson()
        } else {
            viz_player::lru::lru_lesson()
        };
        let n_steps = lesson.steps.len();
        let mut p = Player::new(lesson);
        let r = catch_unwind(AssertUnwindSafe(|| {
            p.apply_deep_link(&link);
            let params = p.resolved_params();
            let out_link = p.to_deep_link();
            // Re-applying own link is idempotent on step/mode/mute.
            let (s1, m1, mu1) = (p.step, p.mode, p.muted);
            p.apply_deep_link(&out_link);
            (
                params,
                s1 == p.step && m1 == p.mode && mu1 == p.muted,
                p.step,
            )
        }));
        match r {
            Err(_) => st.viol("deeplink-fuzz", "deeplink-panic", link),
            Ok((params, idem, step)) => {
                st.check(
                    "deeplink-fuzz",
                    "deeplink-nonfinite",
                    params.values().all(|v| v.is_finite()),
                    link.clone(),
                );
                st.check("deeplink-fuzz", "deeplink-idempotent", idem, link.clone());
                st.check(
                    "deeplink-fuzz",
                    "deeplink-step-oob",
                    step < n_steps,
                    format!("{link} step={step}"),
                );
            }
        }
    }

    // ---- Class E: ingest hostile documents (100k)
    for i in 0..n(100_000) {
        let mut rng = Rng::new(seed_base + 8_000_000 + i);
        st.scenario("ingest-hostile");
        let base: Vec<u8> = match i % 6 {
            0 => format!("# Title {i}\n\n## Section\n\nBody {} text.\n\n| A | B |\n|---|---|\n| x | y |\n", rng.pick(HOSTILE)).into_bytes(),
            1 => format!("<html><head><title>T{i}</title><script>alert(1)</script></head><body><h1>H</h1><p>{}</p></body></html>", rng.pick(HOSTILE)).into_bytes(),
            2 => format!("name,value\n\"a,b\",{}\nplain,2\n", rng.below(1000)).into_bytes(),
            3 => format!("{{\"title\":\"T{i}\",\"nested\":{{\"a\":[1,2,{}]}}}}", rng.below(100)).into_bytes(),
            4 => format!("Plain text {i} about {} and systems.\n\nSecond paragraph here.", rng.pick(HOSTILE)).into_bytes(),
            _ => {
                // polyglot / binary garbage with zip magic
                let mut v = b"PK\x03\x04".to_vec();
                v.extend((0..rng.below(512)).map(|_| rng.next() as u8));
                v
            }
        };
        // Mutate: truncate / flip bytes / append garbage.
        let mut doc = base.clone();
        match rng.below(4) {
            0 => doc.truncate(rng.below(doc.len().max(1))),
            1 => {
                for _ in 0..rng.below(20) {
                    if !doc.is_empty() {
                        let pos = rng.below(doc.len());
                        doc[pos] = rng.next() as u8;
                    }
                }
            }
            2 => doc.extend((0..rng.below(256)).map(|_| rng.next() as u8)),
            _ => {}
        }
        let fmt = *rng.pick(&[
            "md", "html", "csv", "json", "txt", "docx", "pptx", "epub", "pdf",
        ]);
        let r = catch_unwind(AssertUnwindSafe(|| {
            viz_cli::ingest::extract_text(fmt, &doc)
        }));
        match r {
            Err(_) => st.viol(
                "ingest-hostile",
                "ingest-hostile-panic",
                format!("{fmt} i={i}"),
            ),
            Ok(Ok(text)) => {
                st.check(
                    "ingest-hostile",
                    "ingest-output-unbounded",
                    text.len() <= 16 * 1024 * 1024,
                    format!("{fmt} out {}", text.len()),
                );
                // Script bodies must be stripped from HTML; the same
                // bytes as plain text/csv are inert content, not a leak.
                if fmt == "html"
                    && String::from_utf8_lossy(&doc).contains("<script>alert(1)</script>")
                {
                    st.check(
                        "ingest-hostile",
                        "ingest-script-leak",
                        !text.lines().any(|l| l.trim() == "alert(1)"),
                        format!("{fmt}: {text:.80}"),
                    );
                }
            }
            Ok(Err(_)) => {} // clean error is a valid outcome
        }
        // Language detection never panics, returns registry code.
        let text = String::from_utf8_lossy(&doc).into_owned();
        let lang = viz_cli::ingest::detect_language(&text);
        st.check(
            "ingest-hostile",
            "detect-lang-registry",
            LANGUAGES.iter().any(|l| l.code == lang),
            format!("detected {lang}"),
        );
    }

    // ---- Class F: all-50 native content (100k)
    for i in 0..n(100_000) {
        let mut rng = Rng::new(seed_base + 10_000_000 + i);
        st.scenario("lang50");
        let lang = &LANGUAGES[(i as usize) % LANGUAGES.len()];
        let strings = ui(lang.code);
        let content = format!(
            "{} {} {} {}",
            strings.play, strings.next, strings.challenge, lang.native
        );
        let r = catch_unwind(AssertUnwindSafe(|| {
            let mut l = viz_player::lru::lru_lesson();
            l.lang = lang.code.into();
            l.topic = content.clone();
            for step in &mut l.steps {
                step.caption = content.clone();
                step.narration = content.clone();
            }
            let valid = l.validate().is_ok();
            let json = lesson_to_json(&l);
            let back = lesson_from_json(&json).map(|l2| l2.lang == lang.code);
            let shaped = viz_render::hud::shape_text(&content);
            (valid, back, shaped)
        }));
        match r {
            Err(_) => st.viol("lang50", "lang50-panic", lang.code.into()),
            Ok((valid, back, shaped)) => {
                st.check("lang50", "lang50-validate", valid, lang.code.into());
                st.check(
                    "lang50",
                    "lang50-roundtrip",
                    back == Ok(true),
                    lang.code.into(),
                );
                st.check(
                    "lang50",
                    "lang50-shape",
                    !shaped.is_empty(),
                    lang.code.into(),
                );
                st.check(
                    "lang50",
                    "lang50-voice",
                    viz_player::voice_lang_tag(lang.code) == lang.code,
                    lang.code.into(),
                );
                st.check(
                    "lang50",
                    "lang50-rtl",
                    is_rtl(lang.code) == lang.rtl,
                    lang.code.into(),
                );
                let _ = rng.next();
            }
        }
    }

    // ---- Class G: package tamper variants (50k)
    for i in 0..n(50_000) {
        let mut rng = Rng::new(seed_base + 12_000_000 + i);
        st.scenario("tamper");
        let pkg = viz_compiler::LessonPackage {
            title: format!("T{i} {}", rng.pick(HOSTILE)),
            slug: format!("lesson-{i}"),
            wasm: (0..256).map(|_| rng.next() as u8).collect(),
            glue_js: "export { initSync, __wbg_init as default }; function __wbg_init(){}".into(),
            manifest_json: format!("{{\"slug\":\"lesson-{i}\",\"topic\":\"{}\"}}", i),
            font_payload: if i % 3 == 0 {
                Some((0..128).map(|_| rng.next() as u8).collect())
            } else {
                None
            },
            voice_payload: None,
        };
        let html = pkg.to_single_html();
        let clean = viz_compiler::verify_single_html(&html);
        st.check(
            "tamper",
            "tamper-clean-fails",
            clean.is_ok(),
            format!("i={i}: {clean:?}"),
        );
        st.check(
            "tamper",
            "tamper-external-ref",
            !html.contains("http://") && !html.contains("https://"),
            format!("i={i}"),
        );
        // Flip a character inside the manifest topic region.
        let mut bytes = html.clone().into_bytes();
        if let Some(pos) = html.find("\"topic\"") {
            let at = pos + 10;
            if at < bytes.len() {
                bytes[at] = if bytes[at] == b'X' { b'Y' } else { b'X' };
            }
        }
        let tampered = String::from_utf8_lossy(&bytes).into_owned();
        let r = catch_unwind(AssertUnwindSafe(|| {
            viz_compiler::verify_single_html(&tampered)
        }));
        match r {
            Err(_) => st.viol("tamper", "tamper-panic", format!("i={i}")),
            Ok(res) => st.check(
                "tamper",
                "tamper-undetected",
                res.is_err(),
                format!("i={i} tamper accepted"),
            ),
        }
    }

    // ---- Class H: camera orbit sequences (50k)
    for i in 0..n(50_000) {
        let mut rng = Rng::new(seed_base + 14_000_000 + i);
        st.scenario("camera");
        let mut cam = viz_render::Camera::default();
        let r = catch_unwind(AssertUnwindSafe(|| {
            for _ in 0..32 {
                match rng.below(4) {
                    0 => cam.orbit(
                        ((rng.f64() - 0.5) * 20.0) as f32,
                        ((rng.f64() - 0.5) * 20.0) as f32,
                    ),
                    1 => cam.zoom_by((rng.f64() * 4.0) as f32),
                    2 => cam.orbit(f32::NAN, f32::INFINITY),
                    _ => cam.zoom_by(f32::NAN),
                }
            }
            let vp = cam.view_proj(1.6);
            let proj = cam.project(viz_render::Vec3::ZERO, 800.0, 600.0);
            (vp, proj, cam.zoom, cam.position)
        }));
        match r {
            Err(_) => st.viol("camera", "camera-panic", format!("i={i}")),
            Ok((vp, proj, zoom, pos)) => {
                st.check(
                    "camera",
                    "camera-viewproj-nonfinite",
                    vp.to_cols_array().iter().all(|v| v.is_finite()),
                    format!("i={i} zoom={zoom} pos={pos:?}"),
                );
                st.check(
                    "camera",
                    "camera-zoom-range",
                    zoom.is_finite() && (0.45..=4.2).contains(&zoom),
                    format!("zoom {zoom}"),
                );
                if let Some(p) = proj {
                    st.check(
                        "camera",
                        "camera-project-nonfinite",
                        p.iter().all(|v| v.is_finite()),
                        format!("{p:?}"),
                    );
                }
            }
        }
    }

    // ---- Class I: adversarial routing (50k)
    for i in 0..n(50_000) {
        let mut rng = Rng::new(seed_base + 16_000_000 + i);
        st.scenario("route-adv");
        let topic = match i % 8 {
            0 => String::new(),
            1 => " ".repeat(rng.below(1000)),
            2 => rng.pick(HOSTILE).to_string(),
            3 => format!("{} {}", rng.pick(HOSTILE), "engine ".repeat(rng.below(100))),
            4 => "موتور جت و الگوریتم مرتب‌سازی".into(),
            5 => format!("how does {} work", rng.pick(HOSTILE)),
            6 => "a".repeat(10_000),
            _ => format!(
                "{} {} {}",
                rng.below(1000),
                rng.pick(HOSTILE),
                rng.below(1000)
            ),
        };
        let r = catch_unwind(AssertUnwindSafe(|| route(&topic)));
        match r {
            Err(_) => st.viol(
                "route-adv",
                "route-adv-panic",
                format!("len {}", topic.len()),
            ),
            Ok(got) => st.check(
                "route-adv",
                "route-adv-nondeterministic",
                route(&topic) == got,
                format!("len {}", topic.len()),
            ),
        }
    }

    st
}
