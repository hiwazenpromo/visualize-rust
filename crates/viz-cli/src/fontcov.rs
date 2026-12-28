//! Font-coverage gate (round 121, CJK-content residual).
//!
//! Exact-charset script packs cover UI strings, but arbitrary
//! lesson-content glyphs beyond a pack silently fell back to the
//! device font. This names every uncovered char explicitly so a
//! lesson author sees exactly which glyphs depend on the device.
//! Lives in viz-cli (native-only) so the phone WASM is untouched.

/// Distinct non-ASCII chars in `text` that the script's embedded
/// font pack does NOT cover (glyph index 0), sorted. Latin/ASCII
/// is always covered by the embedded Latin font and excluded.
pub fn uncovered_chars(script: &str, text: &str) -> Vec<char> {
    let Some((bytes, _)) = viz_render::hud::script_font_pack(script) else {
        return Vec::new();
    };
    let Ok(font) = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()) else {
        return Vec::new();
    };
    let mut out: Vec<char> = text
        .chars()
        .filter(|c| !c.is_ascii() && font.lookup_glyph_index(*c) == 0)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Exact dynamic-subset charset for a lesson: every distinct
/// non-ASCII char in `text`, sorted — the input a per-lesson
/// font subsetter (the CJK-content closure path) must cover so
/// no glyph depends on the device font. Round 122 measured the
/// path with fontTools against the system Noto Sans CJK: an
/// exact-charset subset is tens of KB, not the 7-20 MB full
/// font, so it fits the lesson budget when generated per lesson.
pub fn subset_charset(text: &str) -> String {
    let mut chars: Vec<char> = text.chars().filter(|c| !c.is_ascii()).collect();
    chars.sort_unstable();
    chars.dedup();
    chars.into_iter().collect()
}

/// (covered, total) distinct non-ASCII glyph counts for `script`.
pub fn coverage_counts(script: &str, text: &str) -> (usize, usize) {
    let total = subset_charset(text).chars().count();
    let gaps = uncovered_chars(script, text).len();
    (total.saturating_sub(gaps), total)
}

/// Pack-size guard shared with the static script packs.
pub const PACK_GUARD: usize = 80_500;

/// Dynamic per-lesson CJK subset (round 123, CJK-content residual
/// closure): when a Han/Japanese/Hangul lesson uses glyphs outside
/// its exact-charset static pack, generate a fresh exact-charset
/// pack for THIS lesson (lesson text + UI strings + native name)
/// from the system Noto Sans CJK via fontTools subsetting, verify
/// every charset glyph resolves in the result and the pack fits
/// the guard, and return it for embedding instead of the static
/// pack. Returns Ok(None) when no dynamic pack is needed (no
/// gaps / non-CJK script); Err when generation is unavailable or
/// verification fails — the caller then keeps the static pack and
/// the device-font warning (fail-closed, never embed unverified).
/// Build-time only; zero phone-WASM cost, zero locked crates.
pub fn dynamic_subset_pack(
    script: &str,
    lang_code: &str,
    text: &str,
) -> Result<Option<Vec<u8>>, String> {
    let face: usize = match script {
        "Japanese" => 0, // NotoSansCJK-Regular.ttc: JP, KR, SC, TC, HK
        "Hangul" => 1,
        "Han" => 2,
        _ => return Ok(None),
    };
    if uncovered_chars(script, text).is_empty() {
        return Ok(None);
    }
    let lang = viz_core::i18n::language(lang_code);
    let mut all = String::from(text);
    if let Some(l) = lang {
        all.push_str(l.native);
        for s in l.ui.all() {
            all.push_str(s);
        }
    }
    // CJK punctuation/fullwidth the HUD may render around content.
    all.push_str("，。、；：？！·…—「」『』（）【】《》〈〉～％");
    let charset = subset_charset(&all);
    let src = std::env::var("VIZ_CJK_FONT")
        .ok()
        .filter(|p| !p.is_empty())
        .or_else(|| {
            [
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            ]
            .iter()
            .find(|p| std::path::Path::new(p).exists())
            .map(|p| p.to_string())
        });
    let Some(src) = src else {
        return Err("no system Noto Sans CJK font found (set VIZ_CJK_FONT)".into());
    };
    let tmp = std::env::temp_dir().join(format!(
        "viz-cjk-subset-{}-{}.otf",
        std::process::id(),
        script
    ));
    let mut cmd = std::process::Command::new("python3");
    cmd.args(["-m", "fontTools.subset", &src]);
    if src.ends_with(".ttc") {
        cmd.arg(format!("--font-number={face}"));
    }
    cmd.arg(format!("--text={charset}"))
        .arg(format!("--output-file={}", tmp.display()))
        .args([
            "--layout-features=kern,mark,mkmk,dist",
            "--no-hinting",
            "--desubroutinize",
        ]);
    let out = cmd
        .output()
        .map_err(|e| format!("fontTools subset cannot start ({e})"))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "fontTools subset failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let bytes = std::fs::read(&tmp).map_err(|e| format!("read subset pack: {e}"))?;
    let _ = std::fs::remove_file(&tmp);
    if bytes.len() > PACK_GUARD {
        return Err(format!(
            "dynamic subset pack {} bytes over {PACK_GUARD}-byte guard",
            bytes.len()
        ));
    }
    let font = fontdue::Font::from_bytes(bytes.as_slice(), fontdue::FontSettings::default())
        .map_err(|e| format!("subset pack does not parse: {e}"))?;
    let missing: Vec<char> = charset
        .chars()
        .filter(|c| font.lookup_glyph_index(*c) == 0)
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "subset pack still missing {} glyph(s): {}",
            missing.len(),
            missing.iter().collect::<String>()
        ));
    }
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncovered_chars_names_pack_gaps() {
        // Covered CJK probe is not reported; glyphs outside the
        // exact-charset Han pack are named (measured round 121:
        // even common content chars beyond the UI charset gap).
        assert!(uncovered_chars("Han", "中").is_empty());
        assert!(!uncovered_chars("Han", "中文学习").is_empty());
        assert_eq!(uncovered_chars("Han", "龘龘 test"), vec!['龘']);
        assert!(uncovered_chars("Latin", "龘").is_empty());
    }

    #[test]
    fn dynamic_subset_covers_lesson_gaps_or_fails_closed() {
        // Non-CJK and gap-free lessons need no dynamic pack.
        assert!(matches!(dynamic_subset_pack("Latin", "en", "龘"), Ok(None)));
        assert!(matches!(dynamic_subset_pack("Han", "zh", "中"), Ok(None)));
        // Gap lesson: either a verified pack covering every glyph
        // (system font present) or a clean Err (caller keeps the
        // static pack + warning) — never an unverified pack.
        match dynamic_subset_pack("Han", "zh", "中文学习龘") {
            Ok(Some(bytes)) => {
                assert!(bytes.len() <= PACK_GUARD);
                let font =
                    fontdue::Font::from_bytes(bytes.as_slice(), fontdue::FontSettings::default())
                        .unwrap();
                for c in "中文学习龘".chars() {
                    assert_ne!(font.lookup_glyph_index(c), 0, "glyph {c} covered");
                }
            }
            Ok(None) => panic!("gap lesson must not return None"),
            Err(_) => {} // no system font on this machine: fail-closed
        }
    }

    #[test]
    fn subset_charset_is_exact_and_sorted() {
        assert_eq!(subset_charset("ab中文学习中"), "中习学文");
        assert_eq!(subset_charset("plain ascii"), "");
        let (covered, total) = coverage_counts("Han", "中文学习");
        assert_eq!(total, 4);
        assert!(covered < total, "measured pack gap must show");
    }
}
