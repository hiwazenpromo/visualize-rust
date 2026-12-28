//! voice — recorded narration generation (`visualize voice`).
//!
//! Pure-Rust formant text-to-speech: grapheme-to-phoneme mapping
//! (English + Persian basics), then Klatt-style cascade formant
//! synthesis — a glottal pulse train through three formant resonators
//! plus a parallel frication noise branch, with prosody (pitch
//! declination, stress bumps, phrase-final fall/rise, per-phoneme
//! durations, punctuation pauses). Output is 16 kHz (or 8 kHz when the
//! budget demands) mono PCM16 WAV, encoded by hand. Fully
//! deterministic: same text + lang + rate = same bytes, no network,
//! no model files, no Node.
//!
//! Honest quality boundary: this is an intelligible *robotic formant
//! voice*, not Kokoro/neural quality and not a human recording. Its
//! job is guaranteed offline narration coverage — including fa-IR on
//! phones with no Persian device voice. Device `SpeechSynthesis`
//! (viz-web) remains the quality path where a matching voice exists;
//! these recorded tracks are the fallback that always works, and the
//! manifest durations let the player sync steps to the voice.
//!
//! Budget: tracks are embedded as G.711 mu-law + deflate + base64 in
//! the single-file lesson (PCM16 WAV deflates to only ~0.72x and
//! cannot fit a full lesson; mu-law at 8 kHz can), so generation
//! enforces an
//! embedded-size budget (default 350 KB of the 1.5 MB phone file)
//! using viz-player's deflate estimator. At 16 kHz over budget it
//! retries at 8 kHz; still over, it fails with the numbers and writes
//! nothing.

use std::path::{Path, PathBuf};
use viz_core::Lesson;

/// Narration language for grapheme mapping. Other lesson languages
/// fall back to English grapheme rules (Latin script) or Persian
/// rules when the text itself is Arabic-script — the phonemizer is
/// script-driven per word, so mixed text (e.g. "LRU" inside fa)
/// still synthesizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceLang {
    En,
    Fa,
}

impl VoiceLang {
    pub fn code(self) -> &'static str {
        match self {
            VoiceLang::En => "en",
            VoiceLang::Fa => "fa-IR",
        }
    }

    /// Parse `--lang` values: `fa`, `fa-IR`, `en`, `en-US`, ...
    pub fn parse(s: &str) -> Option<VoiceLang> {
        let lower = s.to_lowercase();
        if lower == "fa" || lower.starts_with("fa-") {
            Some(VoiceLang::Fa)
        } else if lower == "en" || lower.starts_with("en-") {
            Some(VoiceLang::En)
        } else {
            None
        }
    }

    /// Auto-detect from a lesson manifest `lang` tag.
    pub fn from_lesson_lang(tag: &str) -> VoiceLang {
        VoiceLang::parse(tag).unwrap_or(VoiceLang::En)
    }

    fn base_f0(self) -> f32 {
        match self {
            VoiceLang::En => 112.0,
            VoiceLang::Fa => 106.0,
        }
    }
}

/// Phoneme inventory shared by English and Persian mapping.
/// Vowels use IPA-ish names: I=/i/, Ih=/ɪ/, E=/e/, Ae=/æ/, A=/a/,
/// Aa=/ɑ/, Ao=/ɔ/, O=/o/, Uh=/ʊ/, U=/u/, Uh2=/ʌ/, Er=/ɜr/.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ph {
    I,
    Ih,
    E,
    Ae,
    A,
    Aa,
    Ao,
    O,
    Uh,
    U,
    Uh2,
    Schwa,
    Er,
    Ai,
    Au,
    Oi,
    Ei,
    Ou,
    P,
    B,
    T,
    D,
    K,
    G,
    F,
    V,
    S,
    Z,
    Sh,
    Zh,
    Th,
    Dh,
    H,
    Kh, // /x/ Persian خ
    Gh, // /ɣ/ Persian غ
    M,
    N,
    Ng,
    L,
    R,
    W,
    Y,
    Ch,
    Jh,
}

impl Ph {
    pub fn is_vowel(self) -> bool {
        matches!(
            self,
            Ph::I
                | Ph::Ih
                | Ph::E
                | Ph::Ae
                | Ph::A
                | Ph::Aa
                | Ph::Ao
                | Ph::O
                | Ph::Uh
                | Ph::U
                | Ph::Uh2
                | Ph::Schwa
                | Ph::Er
                | Ph::Ai
                | Ph::Au
                | Ph::Oi
                | Ph::Ei
                | Ph::Ou
        )
    }

    fn is_stop(self) -> bool {
        matches!(self, Ph::P | Ph::B | Ph::T | Ph::D | Ph::K | Ph::G)
    }

    fn is_voiced_stop(self) -> bool {
        matches!(self, Ph::B | Ph::D | Ph::G)
    }

    fn base_duration_ms(self) -> f32 {
        match self {
            Ph::Ai | Ph::Au | Ph::Oi | Ph::Ei | Ph::Ou => 122.0,
            Ph::I | Ph::U | Ph::Ao | Ph::Aa | Ph::A | Ph::Er => 84.0,
            Ph::Schwa => 44.0,
            Ph::Ih | Ph::E | Ph::Ae | Ph::Uh | Ph::Uh2 | Ph::O => 65.0,
            Ph::S | Ph::Z => 88.0,
            Ph::Sh | Ph::Zh => 88.0,
            Ph::F | Ph::V | Ph::Th | Ph::Dh | Ph::Kh | Ph::Gh => 74.0,
            Ph::H => 52.0,
            Ph::Ch | Ph::Jh => 116.0,
            Ph::P | Ph::B | Ph::T | Ph::D | Ph::K | Ph::G => 66.0,
            Ph::M | Ph::N | Ph::Ng => 60.0,
            Ph::L | Ph::R => 58.0,
            Ph::W | Ph::Y => 52.0,
        }
    }
}

/// One timed unit of speech (or silence when `ph` is None).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub ph: Option<Ph>,
    pub dur_ms: f32,
    /// Pitch multiplier target (prosody contour), 1.0 = base F0.
    pub f0_mul: f32,
    pub stressed: bool,
}

impl Segment {
    fn pause(dur_ms: f32) -> Segment {
        Segment {
            ph: None,
            dur_ms,
            f0_mul: 1.0,
            stressed: false,
        }
    }
}

// ------------------------------------------------------------ phonemize

fn is_arabic_script(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{06FF}' | '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
}

/// English function words: unstressed, several with reduced vowels.
fn en_exception(word: &str) -> Option<&'static [Ph]> {
    use Ph::*;
    Some(match word {
        "the" => &[Dh, Schwa],
        "a" => &[Schwa],
        "an" => &[Ae, N],
        "and" => &[Schwa, N, D],
        "of" => &[Uh2, V],
        "to" => &[T, U],
        "do" => &[D, U],
        "does" => &[D, Uh2, Z],
        "done" => &[D, Uh2, N],
        "have" => &[H, Ae, V],
        "has" => &[H, Ae, Z],
        "are" => &[Aa, R],
        "was" => &[W, Uh2, Z],
        "were" => &[W, Er],
        "is" => &[Ih, Z],
        "it" => &[Ih, T],
        "its" => &[Ih, T, S],
        "this" => &[Dh, Ih, S],
        "that" => &[Dh, Ae, T],
        "these" => &[Dh, I, Z],
        "those" => &[Dh, Ou, Z],
        "with" => &[W, Ih, Dh],
        "from" => &[F, R, Uh2, M],
        "one" => &[W, Uh2, N],
        "two" => &[T, U],
        "through" => &[Th, R, U],
        "enough" => &[Ih, N, Uh2, F],
        "people" => &[P, I, P, Schwa, L],
        "cache" => &[K, Ae, Sh],
        "caches" => &[K, Ae, Sh, Ih, Z],
        "machine" => &[M, Schwa, Sh, I, N],
        "key" => &[K, I],
        "keys" => &[K, I, Z],
        "who" => &[H, U],
        "what" => &[W, Uh2, T],
        "where" => &[W, E, R],
        "there" => &[Dh, E, R],
        "their" => &[Dh, E, R],
        "you" => &[Y, U],
        "your" => &[Y, Ao, R],
        "we" => &[W, I],
        "he" => &[H, I],
        "she" => &[Sh, I],
        "they" => &[Dh, Ei],
        "get" => &[G, E, T],
        "give" => &[G, Ih, V],
        "given" => &[G, Ih, V, Schwa, N],
        "girl" => &[G, Er, L],
        "put" => &[P, Uh, T],
        "full" => &[F, Uh, L],
        "pull" => &[P, Uh, L],
        "busy" => &[B, Ih, Z, I],
        "build" => &[B, Ih, L, D],
        "read" => &[R, I, D],
        "said" => &[S, E, D],
        "says" => &[S, E, Z],
        "again" => &[Schwa, G, E, N],
        "against" => &[Schwa, G, E, N, S, T],
        "move" => &[M, U, V],
        "live" => &[L, Ih, V],
        "lives" => &[L, Ih, V, Z],
        "use" => &[Y, U, Z],
        "used" => &[Y, U, Z, D],
        "every" => &[E, V, R, I],
        "many" => &[M, E, N, I],
        "any" => &[E, N, I],
        "only" => &[Ou, N, L, I],
        "also" => &[Ao, L, S, Ou],
        "into" => &[Ih, N, T, U],
        "over" => &[Ou, V, Er],
        "other" => &[Uh2, Dh, Er],
        "each" => &[I, Ch],
        "both" => &[B, Ou, Th],
        "first" => &[F, Er, S, T],
        "work" => &[W, Er, K],
        "world" => &[W, Er, L, D],
        "word" => &[W, Er, D],
        "value" => &[V, Ae, L, Y, U],
        "data" => &[D, Ei, T, Schwa],
        "percent" => &[P, Er, S, E, N, T],
        _ => return None,
    })
}

fn en_is_function(word: &str) -> bool {
    matches!(
        word,
        "the"
            | "a"
            | "an"
            | "and"
            | "or"
            | "but"
            | "of"
            | "to"
            | "in"
            | "on"
            | "at"
            | "for"
            | "with"
            | "by"
            | "is"
            | "are"
            | "was"
            | "were"
            | "be"
            | "been"
            | "it"
            | "its"
            | "this"
            | "that"
            | "as"
            | "if"
            | "then"
            | "than"
            | "so"
            | "such"
            | "into"
            | "over"
            | "under"
            | "per"
            | "via"
            | "not"
            | "no"
            | "yes"
            | "can"
            | "will"
            | "would"
            | "should"
            | "each"
            | "every"
            | "any"
            | "all"
            | "one"
            | "two"
    )
}

/// English letter names for acronyms (LRU, CPU, ...).
fn en_letter_name(c: char) -> &'static [Ph] {
    use Ph::*;
    match c {
        'a' => &[Ei],
        'b' => &[B, I],
        'c' => &[S, I],
        'd' => &[D, I],
        'e' => &[I],
        'f' => &[E, F],
        'g' => &[Jh, I],
        'h' => &[Ei, Ch],
        'i' => &[Ai],
        'j' => &[Jh, Ei],
        'k' => &[K, Ei],
        'l' => &[E, L],
        'm' => &[E, M],
        'n' => &[E, N],
        'o' => &[Ou],
        'p' => &[P, I],
        'q' => &[K, Y, U],
        'r' => &[Aa, R],
        's' => &[E, S],
        't' => &[T, I],
        'u' => &[Y, U],
        'v' => &[V, I],
        'w' => &[D, Uh2, B, Schwa, L, Y, U],
        'x' => &[E, K, S],
        'y' => &[W, Ai],
        'z' => &[Z, I],
        _ => &[],
    }
}

/// Rule-based English grapheme scan. Basic but real: digraphs, vowel
/// teams, silent-e lengthening, r-controlled vowels, soft c/g,
/// common suffixes. Not a pronouncing dictionary.
fn en_word(word: &str) -> Vec<Ph> {
    use Ph::*;
    if let Some(ph) = en_exception(word) {
        return ph.to_vec();
    }
    // Suffixes first (stem may drop a silent e: making -> mak + ing).
    for (suffix, tail) in [
        ("tion", &[Sh, Schwa, N][..]),
        ("sion", &[Zh, Schwa, N][..]),
        ("ness", &[N, Schwa, S][..]),
        ("ment", &[M, Schwa, N, T][..]),
        ("ing", &[Ih, Ng][..]),
        ("est", &[Schwa, S, T][..]),
        ("ful", &[F, Schwa, L][..]),
        ("less", &[L, Schwa, S][..]),
        ("ly", &[L, I][..]),
    ] {
        if let Some(stem) = word.strip_suffix(suffix) {
            if stem.len() >= 2 {
                let mut out = en_word(stem);
                out.extend_from_slice(tail);
                return out;
            }
        }
    }
    if let Some(stem) = word.strip_suffix("ed") {
        if stem.len() >= 2 {
            let mut out = en_word(stem);
            match out.last() {
                Some(T) | Some(D) => out.extend([Ih, D]),
                Some(P) | Some(K) | Some(F) | Some(S) | Some(Sh) | Some(Ch) => out.push(T),
                _ => out.push(D),
            }
            return out;
        }
    }
    if let Some(stem) = word.strip_suffix("es") {
        if stem.len() >= 2
            && (stem.ends_with(['s', 'x', 'z']) || stem.ends_with("sh") || stem.ends_with("ch"))
        {
            let mut out = en_word(stem);
            out.extend([Ih, Z]);
            return out;
        }
    }
    if let Some(stem) = word.strip_suffix('s') {
        if stem.len() >= 2 && !stem.ends_with('s') {
            let mut out = en_word(stem);
            match out.last() {
                Some(P) | Some(T) | Some(K) | Some(F) | Some(Th) => out.push(S),
                _ => out.push(Z),
            }
            return out;
        }
    }

    let ch: Vec<char> = word.chars().collect();
    let n = ch.len();
    let at = |i: usize| -> char { if i < n { ch[i] } else { '\0' } };
    let mut out: Vec<Ph> = Vec::new();
    let mut i = 0usize;
    while i < n {
        let c = ch[i];
        let rest: String = ch[i..].iter().collect();
        // Trigraphs / long patterns.
        if rest.starts_with("tch") {
            out.push(Ch);
            i += 3;
            continue;
        }
        if rest.starts_with("dge") {
            out.push(Jh);
            i += 3;
            continue;
        }
        if rest.starts_with("eigh") || rest.starts_with("aigh") {
            out.push(Ei);
            i += 4;
            continue;
        }
        if rest.starts_with("igh") {
            out.push(Ai);
            i += 3;
            continue;
        }
        if rest.starts_with("augh") {
            out.push(Ao);
            i += 4;
            continue;
        }
        if rest.starts_with("ough") {
            out.push(Ou);
            i += 4;
            continue;
        }
        // Silent initial clusters.
        if i == 0 && (rest.starts_with("kn") || rest.starts_with("gn")) {
            out.push(N);
            i += 2;
            continue;
        }
        if i == 0 && rest.starts_with("wr") {
            out.push(R);
            i += 2;
            continue;
        }
        // Digraph consonants.
        let two: String = ch[i..(i + 2).min(n)].iter().collect();
        let digraph = match two.as_str() {
            "ch" => Some(Ch),
            "sh" => Some(Sh),
            "th" => Some(Th),
            "ph" => Some(F),
            "wh" => Some(W),
            "ck" => Some(K),
            "qu" => None, // handled below (two phonemes)
            _ => None,
        };
        if let Some(ph) = digraph {
            out.push(ph);
            i += 2;
            continue;
        }
        if two == "qu" {
            out.extend([K, W]);
            i += 2;
            continue;
        }
        if two == "ng" {
            out.push(Ng);
            // finger-type: g sounds when a vowel follows and it is not
            // a suffix boundary (singer, bringing).
            let after = at(i + 2);
            if matches!(after, 'a' | 'e' | 'i' | 'o' | 'u')
                && !rest[2..].starts_with("er")
                && !rest[2..].starts_with("ing")
            {
                out.push(G);
            }
            i += 2;
            continue;
        }
        if two == "gh" {
            if i == 0 {
                out.push(G);
            } // else silent (high, through handled above/by exception)
            i += 2;
            continue;
        }
        // R-controlled vowels.
        if matches!(c, 'a' | 'e' | 'i' | 'o' | 'u') && at(i + 1) == 'r' {
            let after_r = at(i + 2);
            let r_sounds = after_r == '\0' || !matches!(after_r, 'a' | 'e' | 'i' | 'o' | 'u');
            if r_sounds {
                match c {
                    'a' => out.extend([Aa, R]),
                    'o' => out.extend([Ao, R]),
                    _ => {
                        if i + 2 == n {
                            out.extend([Schwa, R]); // final -er
                        } else {
                            out.push(Er);
                        }
                    }
                }
                i += 2;
                continue;
            }
        }
        // Vowel teams.
        let team: Option<Ph> = match two.as_str() {
            "ea" | "ee" | "ie" if i + 2 < n => Some(I),
            "ei" | "ey" | "ai" | "ay" => Some(Ei),
            "oa" => Some(Ou),
            "oo" => Some(U),
            "ou" => Some(Au),
            "oi" | "oy" => Some(Oi),
            "au" | "aw" => Some(Ao),
            "eu" | "ew" => None, // Y+U below
            "ow" => Some(if i + 2 == n { Ou } else { Au }),
            "ue" | "ui" => Some(U),
            _ => None,
        };
        if let Some(ph) = team {
            out.push(ph);
            i += 2;
            continue;
        }
        if two == "eu" || two == "ew" {
            out.extend([Y, U]);
            i += 2;
            continue;
        }
        // Silent-e lengthening: vowel + consonant + final e.
        if matches!(c, 'a' | 'i' | 'o' | 'u')
            && i + 2 < n
            && !matches!(at(i + 1), 'a' | 'e' | 'i' | 'o' | 'u')
            && at(i + 2) == 'e'
            && i + 3 == n
        {
            match c {
                'a' => out.push(Ei),
                'i' => out.push(Ai),
                'o' => out.push(Ou),
                _ => out.extend([Y, U]),
            }
            out.push(en_consonant(at(i + 1), '\0'));
            i += 3;
            continue;
        }
        // Final -le / -re after a consonant.
        if c == 'l' && at(i + 1) == 'e' && i + 2 == n && i > 0 {
            out.extend([Schwa, L]);
            i += 2;
            continue;
        }
        // Doubled consonants collapse.
        if i > 0 && c == ch[i - 1] && !matches!(c, 'a' | 'e' | 'i' | 'o' | 'u') {
            i += 1;
            continue;
        }
        match c {
            'a' => {
                if i + 1 == n {
                    out.push(Schwa);
                } else if at(i + 1) == 'l'
                    && (i + 2 == n || !matches!(at(i + 2), 'a' | 'e' | 'i' | 'o' | 'u'))
                {
                    out.push(Ao); // small, also
                } else {
                    out.push(Ae);
                }
            }
            'e' => {
                if i + 1 == n && n > 2 {
                    // silent final e
                } else {
                    out.push(E);
                }
            }
            'i' => out.push(Ih),
            'o' => {
                if at(i + 1) == 'l' && matches!(at(i + 2), 'd' | 'l') {
                    out.push(Ou); // old, roll
                } else {
                    out.push(Aa);
                }
            }
            'u' => out.push(Uh2),
            'y' => {
                if i == 0 {
                    out.push(Y);
                } else if i + 1 == n {
                    out.push(I);
                } else {
                    out.push(Ih);
                }
            }
            'c' => out.push(if matches!(at(i + 1), 'e' | 'i' | 'y') {
                S
            } else {
                K
            }),
            'g' => out.push(if matches!(at(i + 1), 'e' | 'i' | 'y') {
                Jh
            } else {
                G
            }),
            'x' => {
                if i == 0 {
                    out.push(Z);
                } else {
                    out.extend([K, S]);
                }
            }
            'm' if at(i + 1) == 'b' && i + 2 == n => {
                out.push(M);
                i += 1; // swallow silent b (extra advance below)
            }
            _ => {
                let ph = en_consonant(c, at(i + 1));
                out.push(ph);
            }
        }
        i += 1;
    }
    out
}

fn en_consonant(c: char, _next: char) -> Ph {
    use Ph::*;
    match c {
        'b' => B,
        'c' => K,
        'd' => D,
        'f' => F,
        'g' => G,
        'h' => H,
        'j' => Jh,
        'k' => K,
        'l' => L,
        'm' => M,
        'n' => N,
        'p' => P,
        'r' => R,
        's' => S,
        't' => T,
        'v' => V,
        'w' => W,
        'z' => Z,
        _ => Schwa,
    }
}

/// Persian grapheme mapping. Short vowels are unwritten in Persian
/// script, so a heuristic inserts /e/ where a consonant cluster would
/// otherwise be unsyllabifiable (word-initial CC, or CCC). This is
/// approximate by nature — کش -> kesh is right, قفسه -> qefse is not
/// ghafase — and is the main intelligibility limit of the fa voice.
fn fa_word(word: &str) -> Vec<Ph> {
    use Ph::*;
    // Token: consonant or vowel phoneme, in reading order.
    #[derive(Clone, Copy, PartialEq)]
    enum Tok {
        C(Ph),
        V(Ph),
    }
    let chars: Vec<char> = word.chars().collect();
    let n = chars.len();
    let mut toks: Vec<Tok> = Vec::new();
    for (i, &c) in chars.iter().enumerate() {
        let prev = if i > 0 { Some(chars[i - 1]) } else { None };
        let next = chars.get(i + 1).copied();
        let tok = match c {
            'ب' => Some(Tok::C(B)),
            'پ' => Some(Tok::C(P)),
            'ت' | 'ط' => Some(Tok::C(T)),
            'ث' | 'س' | 'ص' => Some(Tok::C(S)),
            'ج' => Some(Tok::C(Jh)),
            'چ' => Some(Tok::C(Ch)),
            'ح' => Some(Tok::C(H)),
            'خ' => Some(Tok::C(Kh)),
            'د' => Some(Tok::C(D)),
            'ذ' | 'ز' | 'ض' | 'ظ' => Some(Tok::C(Z)),
            'ر' => Some(Tok::C(R)),
            'ژ' => Some(Tok::C(Zh)),
            'ش' => Some(Tok::C(Sh)),
            'ع' => None, // glottal carrier: vowel insertion covers it
            'غ' => Some(Tok::C(Gh)),
            'ف' => Some(Tok::C(F)),
            'ق' => Some(Tok::C(G)), // Tehran qaf ~ /ɢ/~/ɣ/; G is closest stop
            'ک' | 'ك' => Some(Tok::C(K)),
            'گ' => Some(Tok::C(G)),
            'ل' => Some(Tok::C(L)),
            'م' => Some(Tok::C(M)),
            'ن' => Some(Tok::C(N)),
            'آ' | 'ى' => Some(Tok::V(Aa)),
            'ا' => Some(Tok::V(if i == 0 { A } else { Aa })),
            'ؤ' => Some(Tok::V(O)),
            'ئ' => Some(Tok::V(I)),
            'ة' => Some(Tok::V(E)),
            'ه' => {
                if i + 1 == n && i > 0 {
                    Some(Tok::V(E)) // final ه = /e/ (قفسه)
                } else {
                    Some(Tok::C(H))
                }
            }
            'و' => {
                // /v/ initially and after vowels; /o/~/u/ between
                // consonants or word-finally (بود، خود، تو).
                let prev_is_cons = prev
                    .map(|p| !matches!(p, 'ا' | 'آ' | 'و' | 'ی'))
                    .unwrap_or(false);
                if i == 0 {
                    // او = u, ولی = vali: initial و before consonant
                    // after nothing is /v/ except the word او itself.
                    if n == 1 {
                        Some(Tok::V(U))
                    } else {
                        Some(Tok::C(V))
                    }
                } else if prev_is_cons {
                    Some(Tok::V(O))
                } else {
                    Some(Tok::C(V))
                }
            }
            'ی' | 'ي' => {
                if i == 0 {
                    Some(Tok::C(Y))
                } else if next.is_none()
                    || next
                        .map(|x| !matches!(x, 'ا' | 'آ' | 'و' | 'ی'))
                        .unwrap_or(false)
                {
                    // After a consonant, ی is usually /i/ (می، سریع);
                    // after a vowel letter it is the glide /j/.
                    let prev_is_vowel_letter =
                        prev.map(|p| matches!(p, 'ا' | 'آ' | 'و')).unwrap_or(false);
                    if prev_is_vowel_letter {
                        Some(Tok::C(Y))
                    } else {
                        Some(Tok::V(I))
                    }
                } else {
                    Some(Tok::C(Y))
                }
            }
            // Short-vowel diacritics when present.
            '\u{064E}' => Some(Tok::V(A)),      // fatha
            '\u{064F}' => Some(Tok::V(O)),      // damma
            '\u{0650}' => Some(Tok::V(E)),      // kasra
            '\u{0651}' => toks.last().copied(), // shadda: double previous
            '\u{0652}' | '\u{064B}' | '\u{064C}' | '\u{064D}' | '\u{0640}' | 'ء' => None,
            _ => None,
        };
        if let Some(t) = tok {
            toks.push(t);
        }
    }
    // Insert the unwritten short vowel /e/: Persian never starts a
    // word with a consonant cluster (کش kesh, دست dast, کلید kelid),
    // and a CCC run mid-word needs a vowel after its first consonant.
    // Final CC after a vowel is a legal coda and is left alone.
    if toks.len() >= 2 && matches!(toks[0], Tok::C(_)) && matches!(toks[1], Tok::C(_)) {
        toks.insert(1, Tok::V(E));
    }
    let mut out: Vec<Ph> = Vec::new();
    let mut run = 0usize; // consecutive consonants since last vowel
    for tok in toks {
        match tok {
            Tok::V(ph) => {
                out.push(ph);
                run = 0;
            }
            Tok::C(ph) => {
                run += 1;
                if run == 3 {
                    let last = out.pop().unwrap();
                    out.push(E);
                    out.push(last);
                    run = 2;
                }
                out.push(ph);
            }
        }
    }
    out
}

fn en_number_words(mut n: u64) -> Vec<&'static str> {
    const ONES: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 10] = [
        "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    if n == 0 {
        return vec!["zero"];
    }
    let mut out = Vec::new();
    if n >= 1000 {
        out.extend(en_number_words(n / 1000));
        out.push("thousand");
        n %= 1000;
    }
    if n >= 100 {
        out.push(ONES[(n / 100) as usize]);
        out.push("hundred");
        n %= 100;
    }
    if n >= 20 {
        out.push(TENS[(n / 10) as usize]);
        if n % 10 > 0 {
            out.push(ONES[(n % 10) as usize]);
        }
    } else if n > 0 {
        out.push(ONES[n as usize]);
    }
    out
}

fn fa_number_words(n: u64) -> Vec<&'static str> {
    const ONES: [&str; 20] = [
        "صفر",
        "یک",
        "دو",
        "سه",
        "چهار",
        "پنج",
        "شش",
        "هفت",
        "هشت",
        "نه",
        "ده",
        "یازده",
        "دوازده",
        "سیزده",
        "چهارده",
        "پانزده",
        "شانزده",
        "هفده",
        "هجده",
        "نوزده",
    ];
    const TENS: [&str; 10] = [
        "",
        "",
        "بیست",
        "سی",
        "چهل",
        "پنجاه",
        "شصت",
        "هفتاد",
        "هشتاد",
        "نود",
    ];
    if n == 0 {
        return vec!["صفر"];
    }
    let mut out = Vec::new();
    let mut n = n;
    if n >= 1000 {
        out.extend(fa_number_words(n / 1000));
        out.push("هزار");
        n %= 1000;
    }
    if n >= 100 {
        out.push(ONES[(n / 100) as usize]);
        out.push("صد");
        n %= 100;
    }
    if n >= 20 {
        out.push(TENS[(n / 10) as usize]);
        if n % 10 > 0 {
            out.push(ONES[(n % 10) as usize]);
        }
    } else if n > 0 {
        out.push(ONES[n as usize]);
    }
    out
}

fn digit_value(c: char) -> Option<u64> {
    match c {
        '0'..='9' => Some(c as u64 - '0' as u64),
        '\u{06F0}'..='\u{06F9}' => Some(c as u64 - 0x06F0), // Persian digits
        '\u{0660}'..='\u{0669}' => Some(c as u64 - 0x0660), // Arabic-Indic
        _ => None,
    }
}

/// Phonemes for one word token, script-driven: Arabic-script words go
/// through Persian rules, Latin through English rules (all-caps short
/// tokens are spelled as acronyms), digit runs are expanded to number
/// words in the lesson language.
fn word_phonemes(word: &str, lang: VoiceLang) -> Vec<Ph> {
    if word.chars().all(|c| digit_value(c).is_some()) && !word.is_empty() {
        let value: u64 = word
            .chars()
            .fold(0u64, |acc, c| acc * 10 + digit_value(c).unwrap_or(0));
        let words = match lang {
            VoiceLang::En => en_number_words(value),
            VoiceLang::Fa => fa_number_words(value),
        };
        return words.iter().flat_map(|w| word_phonemes(w, lang)).collect();
    }
    if word.chars().any(is_arabic_script) {
        return fa_word(word);
    }
    let lower = word.to_lowercase();
    let letters: Vec<char> = lower.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        return Vec::new();
    }
    let is_acronym = word.chars().count() >= 2
        && word.chars().count() <= 5
        && word.chars().all(|c| c.is_ascii_uppercase());
    if is_acronym {
        return letters
            .iter()
            .flat_map(|c| en_letter_name(*c).iter().copied())
            .collect();
    }
    let cleaned: String = letters.into_iter().collect();
    en_word(&cleaned)
}

/// Convert text to timed segments with prosody: sentence declination,
/// stress on the first vowel of content words, phrase-final lengthening
/// and pitch fall (rise for questions), pauses at punctuation.
/// Deterministic; `speed` > 1 speaks faster (durations divide).
pub fn phonemize(text: &str, lang: VoiceLang, speed: f32) -> Vec<Segment> {
    let speed = speed.clamp(0.5, 2.0);
    // Split into sentences, keeping the terminator kind.
    #[derive(Clone, Copy, PartialEq)]
    enum End {
        Statement,
        Question,
        Exclaim,
        None,
    }
    let mut sentences: Vec<(String, End)> = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        match c {
            '.' | '۔' => {
                sentences.push((std::mem::take(&mut cur), End::Statement));
            }
            '?' | '؟' => {
                sentences.push((std::mem::take(&mut cur), End::Question));
            }
            '!' => {
                sentences.push((std::mem::take(&mut cur), End::Exclaim));
            }
            '\n' => cur.push(' '),
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        sentences.push((cur, End::None));
    }

    let mut segments: Vec<Segment> = Vec::new();
    segments.push(Segment::pause(40.0));
    for (sentence, end) in &sentences {
        // Tokenize: words and intra-sentence punctuation pauses.
        let mut sent: Vec<Segment> = Vec::new();
        let mut word = String::new();
        let flush = |word: &mut String, sent: &mut Vec<Segment>| {
            if word.is_empty() {
                return;
            }
            let w = std::mem::take(word);
            let phonemes = word_phonemes(&w, lang);
            let content = !en_is_function(&w.to_lowercase()) && w.chars().count() > 2;
            let mut stressed_done = false;
            for ph in phonemes {
                let stressed = content && ph.is_vowel() && !stressed_done;
                if stressed {
                    stressed_done = true;
                }
                let mut dur = ph.base_duration_ms();
                if stressed {
                    dur *= 1.22;
                }
                sent.push(Segment {
                    ph: Some(ph),
                    dur_ms: dur,
                    f0_mul: 1.0,
                    stressed,
                });
            }
            sent.push(Segment::pause(12.0)); // word gap
        };
        for c in sentence.chars() {
            match c {
                ',' | '،' => {
                    flush(&mut word, &mut sent);
                    sent.push(Segment::pause(120.0));
                }
                ';' | '؛' | ':' => {
                    flush(&mut word, &mut sent);
                    sent.push(Segment::pause(160.0));
                }
                '—' | '–' => {
                    flush(&mut word, &mut sent);
                    sent.push(Segment::pause(120.0));
                }
                '%' => {
                    flush(&mut word, &mut sent);
                    word = match lang {
                        VoiceLang::En => "percent".into(),
                        VoiceLang::Fa => "درصد".into(),
                    };
                    flush(&mut word, &mut sent);
                }
                c if c.is_alphanumeric() || is_arabic_script(c) || c == '\'' || c == '\u{200C}' => {
                    if c != '\u{200C}' {
                        word.push(c);
                    } else {
                        // ZWNJ: syllable boundary inside the word;
                        // flush so vowel insertion restarts cleanly,
                        // but with no audible gap.
                        let before = sent.len();
                        flush(&mut word, &mut sent);
                        if sent.len() > before {
                            sent.pop(); // drop the word gap
                        }
                    }
                }
                _ => flush(&mut word, &mut sent),
            }
        }
        flush(&mut word, &mut sent);
        // Drop trailing word gap; phrase-final lengthening instead.
        while matches!(sent.last(), Some(s) if s.ph.is_none() && s.dur_ms <= 12.0) {
            sent.pop();
        }
        if let Some(last) = sent.iter_mut().rev().find(|s| s.ph.is_some()) {
            last.dur_ms *= 1.35;
        }
        // Pitch contour over the sentence's voiced segments.
        let voiced: Vec<usize> = sent
            .iter()
            .enumerate()
            .filter(|(_, s)| s.ph.is_some())
            .map(|(i, _)| i)
            .collect();
        let total = voiced.len().max(1) as f32;
        for (rank, &idx) in voiced.iter().enumerate() {
            let frac = rank as f32 / total;
            let mut mul = 1.07 - 0.17 * frac; // declination
            if sent[idx].stressed {
                mul += 0.09;
            }
            if rank + 2 >= voiced.len() {
                mul = match end {
                    End::Question => mul + 0.16 * (rank + 2 - voiced.len()) as f32 + 0.10,
                    End::Exclaim => mul + 0.05,
                    _ => mul * 0.88, // final fall
                };
            }
            sent[idx].f0_mul = mul;
        }
        segments.extend(sent);
        segments.push(Segment::pause(match end {
            End::None => 80.0,
            _ => 200.0,
        }));
    }
    if segments.len() == 1 {
        // Empty text: just the lead-in pause becomes a short silence.
        segments[0].dur_ms = 200.0;
    }
    for s in &mut segments {
        s.dur_ms /= speed;
    }
    segments
}

/// Phoneme sequence only (no timing) — inspection/testing surface.
pub fn phonemes(text: &str, lang: VoiceLang) -> Vec<Ph> {
    phonemize(text, lang, 1.0)
        .into_iter()
        .filter_map(|s| s.ph)
        .collect()
}

// ------------------------------------------------------------ synthesis

#[derive(Clone, Copy)]
struct Params {
    formants: [f32; 3],
    bandwidths: [f32; 3],
    voiced: f32,     // glottal source amplitude into cascade
    noise: f32,      // frication branch amplitude
    noise_freq: f32, // frication bandpass center
    noise_bw: f32,
    aspiration: f32, // noise mixed into cascade input (h, stop release)
}

fn params(ph: Ph) -> Params {
    use Ph::*;
    let vowel = |f: [f32; 3]| Params {
        formants: f,
        bandwidths: [80.0, 100.0, 150.0],
        voiced: 1.0,
        noise: 0.0,
        noise_freq: 4000.0,
        noise_bw: 1200.0,
        aspiration: 0.0,
    };
    let cons = |f: [f32; 3], voiced: f32, noise: f32, nf: f32| Params {
        formants: f,
        bandwidths: [130.0, 180.0, 260.0],
        voiced,
        noise,
        noise_freq: nf,
        noise_bw: 1400.0,
        aspiration: 0.0,
    };
    match ph {
        I => vowel([270.0, 2290.0, 3010.0]),
        Ih => vowel([390.0, 1990.0, 2550.0]),
        E => vowel([530.0, 1840.0, 2480.0]),
        Ae => vowel([660.0, 1720.0, 2410.0]),
        A => vowel([730.0, 1220.0, 2440.0]),
        Aa => vowel([730.0, 940.0, 2440.0]),
        Ao => vowel([570.0, 840.0, 2410.0]),
        O => vowel([450.0, 800.0, 2600.0]),
        Uh => vowel([440.0, 1020.0, 2240.0]),
        U => vowel([300.0, 870.0, 2240.0]),
        Uh2 => vowel([640.0, 1190.0, 2390.0]),
        Schwa => vowel([500.0, 1400.0, 2500.0]),
        Er => vowel([490.0, 1350.0, 1690.0]),
        Ai => vowel([730.0, 1090.0, 2440.0]),
        Au => vowel([730.0, 1090.0, 2440.0]),
        Oi => vowel([570.0, 840.0, 2410.0]),
        Ei => vowel([530.0, 1840.0, 2480.0]),
        Ou => vowel([450.0, 800.0, 2600.0]),
        // Stops: formant loci for the release transition.
        P | B => cons([400.0, 800.0, 2200.0], 0.0, 0.0, 2500.0),
        T | D => cons([400.0, 1700.0, 2600.0], 0.0, 0.0, 4000.0),
        K | G => cons([400.0, 2300.0, 3000.0], 0.0, 0.0, 2500.0),
        F => cons([500.0, 1400.0, 2500.0], 0.0, 0.55, 6000.0),
        V => cons([400.0, 1200.0, 2400.0], 0.55, 0.30, 5000.0),
        S => cons([500.0, 1500.0, 2600.0], 0.0, 0.95, 6500.0),
        Z => cons([400.0, 1400.0, 2500.0], 0.55, 0.65, 6000.0),
        Sh => cons([500.0, 1800.0, 2600.0], 0.0, 0.95, 3500.0),
        Zh => cons([450.0, 1700.0, 2500.0], 0.55, 0.65, 3300.0),
        Th => cons([500.0, 1500.0, 2500.0], 0.0, 0.35, 6500.0),
        Dh => cons([400.0, 1400.0, 2400.0], 0.6, 0.15, 5500.0),
        H => Params {
            aspiration: 0.8,
            ..cons([500.0, 1400.0, 2500.0], 0.0, 0.0, 4000.0)
        },
        Kh => cons([450.0, 1200.0, 2400.0], 0.0, 0.7, 1500.0),
        Gh => cons([400.0, 1100.0, 2300.0], 0.6, 0.35, 1300.0),
        M => Params {
            bandwidths: [70.0, 160.0, 260.0],
            ..cons([250.0, 1000.0, 2100.0], 0.62, 0.0, 1000.0)
        },
        N => Params {
            bandwidths: [70.0, 170.0, 260.0],
            ..cons([250.0, 1700.0, 2600.0], 0.62, 0.0, 1200.0)
        },
        Ng => Params {
            bandwidths: [70.0, 180.0, 260.0],
            ..cons([250.0, 2300.0, 3000.0], 0.62, 0.0, 1200.0)
        },
        L => cons([350.0, 1200.0, 2600.0], 0.8, 0.0, 2000.0),
        R => cons([350.0, 1100.0, 1600.0], 0.85, 0.0, 1800.0),
        W => cons([300.0, 700.0, 2200.0], 0.85, 0.0, 1200.0),
        Y => cons([250.0, 2300.0, 3000.0], 0.85, 0.0, 2500.0),
        Ch => cons([500.0, 1800.0, 2600.0], 0.0, 0.0, 3500.0),
        Jh => cons([450.0, 1700.0, 2500.0], 0.0, 0.0, 3300.0),
    }
}

/// Diphthong glide targets (end of segment); others hold their target.
fn params_end(ph: Ph) -> Params {
    match ph {
        Ph::Ai | Ph::Oi | Ph::Ei => params(Ph::Ih),
        Ph::Au | Ph::Ou => params(Ph::Uh),
        _ => params(ph),
    }
}

#[derive(Clone, Copy, Default)]
struct Resonator {
    y1: f32,
    y2: f32,
}

impl Resonator {
    /// Klatt two-pole resonator, unity gain at DC.
    fn step(&mut self, x: f32, freq: f32, bw: f32, fs: f32) -> f32 {
        let f = freq.clamp(60.0, fs * 0.48);
        let r = (-std::f32::consts::PI * bw / fs).exp();
        let b = 2.0 * r * (2.0 * std::f32::consts::PI * f / fs).cos();
        let c = -r * r;
        let a = 1.0 - b - c;
        let y = a * x + b * self.y1 + c * self.y2;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Deterministic noise source (xorshift32, fixed seed).
struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// Rosenberg glottal pulse (flow), differentiated for the cascade
/// input. `phase` in [0,1): open 0..0.6, closing 0.6..0.78, closed.
fn glottal(phase: f32, prev: &mut f32) -> f32 {
    let flow = if phase < 0.6 {
        0.5 * (1.0 - (std::f32::consts::PI * phase / 0.6).cos())
    } else if phase < 0.78 {
        (std::f32::consts::PI * (phase - 0.6) / 0.36).cos().max(0.0)
    } else {
        0.0
    };
    let deriv = flow - *prev;
    *prev = flow;
    deriv * 6.0 + flow * 0.25
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_log(a: f32, b: f32, t: f32) -> f32 {
    (a.ln() + (b.ln() - a.ln()) * t).exp()
}

/// Synthesize segments to mono f32 PCM in [-1, 1], peak-normalized.
pub fn synthesize_segments(segments: &[Segment], lang: VoiceLang, sample_rate: u32) -> Vec<f32> {
    let fs = sample_rate as f32;
    let total_ms: f32 = segments.iter().map(|s| s.dur_ms).sum();
    let total = ((total_ms / 1000.0) * fs).ceil() as usize;
    let mut out: Vec<f32> = Vec::with_capacity(total);
    let mut resonators = [Resonator::default(); 3];
    let mut noise_res = Resonator::default();
    let mut noise = Noise(0x2545_F491);
    let mut phase = 0.0f32;
    let mut glottal_prev = 0.0f32;
    let mut f0 = lang.base_f0();
    let mut amp = 0.0f32;
    let mut prev_out = 0.0f32;
    let mut prev_params = params(Ph::Schwa);
    // Amplitude smoothing ~7 ms, pitch smoothing ~25 ms.
    let amp_k = 1.0 - (-1.0 / (0.007 * fs)).exp();
    let f0_k = 1.0 - (-1.0 / (0.025 * fs)).exp();

    for seg in segments {
        let samples = ((seg.dur_ms / 1000.0) * fs).round() as usize;
        if samples == 0 {
            continue;
        }
        let (start_p, end_p) = match seg.ph {
            Some(ph) => (prev_params, params_end(ph)),
            None => (prev_params, prev_params),
        };
        let mid_p = seg.ph.map(params).unwrap_or(prev_params);
        // Formant transition occupies the first ~45 ms (or the whole
        // segment when shorter); diphthongs glide across the segment.
        let is_diphthong = matches!(seg.ph, Some(Ph::Ai | Ph::Au | Ph::Oi | Ph::Ei | Ph::Ou));
        let trans = if is_diphthong {
            samples as f32
        } else {
            (0.045 * fs).min(samples as f32)
        };
        for i in 0..samples {
            let frac = i as f32 / samples as f32;
            let t = (i as f32 / trans.max(1.0)).min(1.0);
            // Two-stage target: prev -> phoneme target -> diphthong end.
            let target = if is_diphthong {
                let glide = (frac * 1.15).min(1.0);
                Params {
                    formants: [
                        lerp_log(mid_p.formants[0], end_p.formants[0], glide),
                        lerp_log(mid_p.formants[1], end_p.formants[1], glide),
                        lerp_log(mid_p.formants[2], end_p.formants[2], glide),
                    ],
                    ..mid_p
                }
            } else {
                mid_p
            };
            let mut p = Params {
                formants: [
                    lerp_log(start_p.formants[0], target.formants[0], t),
                    lerp_log(start_p.formants[1], target.formants[1], t),
                    lerp_log(start_p.formants[2], target.formants[2], t),
                ],
                bandwidths: [
                    lerp(start_p.bandwidths[0], target.bandwidths[0], t),
                    lerp(start_p.bandwidths[1], target.bandwidths[1], t),
                    lerp(start_p.bandwidths[2], target.bandwidths[2], t),
                ],
                voiced: lerp(start_p.voiced, target.voiced, t),
                noise: lerp(start_p.noise, target.noise, t),
                noise_freq: lerp_log(start_p.noise_freq, target.noise_freq, t),
                noise_bw: target.noise_bw,
                aspiration: lerp(start_p.aspiration, target.aspiration, t),
            };
            // Stop / affricate sub-structure: closure, burst, release.
            let mut amp_target = 1.0f32;
            match seg.ph {
                None => {
                    amp_target = 0.0;
                    p.voiced = 0.0;
                    p.noise = 0.0;
                    p.aspiration = 0.0;
                }
                Some(ph) if ph.is_stop() => {
                    if frac < 0.62 {
                        // Closure: voicing bar for voiced stops only.
                        p.voiced = if ph.is_voiced_stop() { 0.35 } else { 0.0 };
                        p.formants = [250.0, 900.0, 2100.0];
                        p.noise = 0.0;
                        amp_target = if ph.is_voiced_stop() { 0.5 } else { 0.0 };
                    } else if frac < 0.78 {
                        // Burst.
                        p.voiced = 0.0;
                        p.noise = 0.9;
                        amp_target = 1.0;
                    } else {
                        // Aspiration into the following vowel.
                        p.voiced = 0.25;
                        p.noise = 0.0;
                        p.aspiration = if ph.is_voiced_stop() { 0.15 } else { 0.55 };
                        amp_target = 0.9;
                    }
                }
                Some(Ph::Ch) | Some(Ph::Jh) => {
                    if frac < 0.30 {
                        p.voiced = if seg.ph == Some(Ph::Jh) { 0.3 } else { 0.0 };
                        p.formants = [250.0, 900.0, 2100.0];
                        p.noise = 0.0;
                        amp_target = if seg.ph == Some(Ph::Jh) { 0.45 } else { 0.0 };
                    } else {
                        p.voiced = if seg.ph == Some(Ph::Jh) { 0.5 } else { 0.0 };
                        p.noise = 0.9;
                        amp_target = 1.0;
                    }
                }
                _ => {}
            }
            // Pitch: smooth toward the segment's prosody target.
            let f0_target = lang.base_f0() * seg.f0_mul;
            f0 += (f0_target - f0) * f0_k;
            phase += f0 / fs;
            if phase >= 1.0 {
                phase -= 1.0;
            }
            amp += (amp_target - amp) * amp_k;

            let nz = noise.next();
            let source = glottal(phase, &mut glottal_prev) * p.voiced + nz * p.aspiration * 0.35;
            let mut y = source;
            for (r, (f, bw)) in resonators
                .iter_mut()
                .zip(p.formants.iter().zip(p.bandwidths.iter()))
            {
                y = r.step(y, *f, *bw, fs);
            }
            // Parallel frication branch (bandpass noise), scaled so
            // sibilants sit near vowel level after normalization.
            let fric = noise_res.step(nz, p.noise_freq, p.noise_bw, fs) * p.noise * 1.1;
            let mixed = (y * 1.6 + fric) * amp;
            // Lip radiation (+6 dB/oct) then gentle soft clip.
            let radiated = mixed - 0.70 * prev_out;
            prev_out = mixed;
            out.push(radiated / (1.0 + radiated.abs() * 0.6));
        }
        prev_params = end_p;
    }
    // Peak-normalize to 0.89; leave silence untouched.
    let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if peak > 1e-6 {
        let gain = 0.89 / peak;
        for s in &mut out {
            *s *= gain;
        }
    }
    out
}

/// Text -> mono f32 PCM at `sample_rate` (8000 or 16000 recommended).
pub fn synthesize(text: &str, lang: VoiceLang, sample_rate: u32, speed: f32) -> Vec<f32> {
    let segments = phonemize(text, lang, speed);
    synthesize_segments(&segments, lang, sample_rate)
}

/// Hand-written RIFF/WAVE encoder: PCM16 mono, canonical 44-byte header.
pub fn encode_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Text -> WAV bytes in one call.
pub fn synthesize_wav(text: &str, lang: VoiceLang, sample_rate: u32, speed: f32) -> Vec<u8> {
    encode_wav(&synthesize(text, lang, sample_rate, speed), sample_rate)
}

// ------------------------------------------------------- lesson voicing

#[derive(Debug, Clone)]
pub struct VoiceOptions {
    /// None = auto from the lesson manifest lang.
    pub lang: Option<VoiceLang>,
    /// None = auto (16 kHz, downgrade to 8 kHz if over budget).
    pub sample_rate: Option<u32>,
    /// Embedded (deflate+base64) audio budget in bytes.
    pub budget_bytes: usize,
    pub speed: f32,
}

impl Default for VoiceOptions {
    fn default() -> Self {
        VoiceOptions {
            lang: None,
            sample_rate: None,
            budget_bytes: viz_player::audio::DEFAULT_AUDIO_BUDGET_BYTES,
            speed: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackReport {
    /// 1-based step number.
    pub step: usize,
    pub file: String,
    pub duration_ms: u32,
    pub bytes: usize,
    /// Mu-law byte count: this track's slice of the embedded payload.
    pub mulaw_bytes: usize,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceReport {
    pub slug: String,
    pub lang: VoiceLang,
    pub sample_rate: u32,
    /// True when auto mode had to drop 16 kHz -> 8 kHz for budget.
    pub downgraded: bool,
    pub tracks: Vec<TrackReport>,
    pub total_bytes: usize,
    pub total_duration_ms: u32,
    pub deflate_estimate_bytes: usize,
    pub embedded_estimate_bytes: usize,
    pub budget_bytes: usize,
    pub voice_dir: PathBuf,
}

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

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// `voice/manifest.json` content for a generated report.
pub fn manifest_json(report: &VoiceReport) -> String {
    let mut tracks = String::new();
    for (i, t) in report.tracks.iter().enumerate() {
        if i > 0 {
            tracks.push_str(",\n");
        }
        tracks.push_str(&format!(
            "    {{\"step\": {}, \"file\": \"{}\", \"duration_ms\": {}, \"bytes\": {}, \"mulaw_bytes\": {}, \"sha256\": \"{}\"}}",
            t.step,
            json_escape(&t.file),
            t.duration_ms,
            t.bytes,
            t.mulaw_bytes,
            t.sha256
        ));
    }
    format!(
        "{{\n  \"version\": 1,\n  \"slug\": \"{}\",\n  \"lang\": \"{}\",\n  \"engine\": \"formant\",\n  \"embedded_format\": \"mulaw-deflate-base64\",\n  \"sample_rate\": {},\n  \"channels\": 1,\n  \"bits\": 16,\n  \"total_bytes\": {},\n  \"total_duration_ms\": {},\n  \"deflate_estimate_bytes\": {},\n  \"embedded_estimate_bytes\": {},\n  \"budget_bytes\": {},\n  \"tracks\": [\n{}\n  ]\n}}\n",
        json_escape(&report.slug),
        report.lang.code(),
        report.sample_rate,
        report.total_bytes,
        report.total_duration_ms,
        report.deflate_estimate_bytes,
        report.embedded_estimate_bytes,
        report.budget_bytes,
        tracks
    )
}

/// One imported pre-rendered Opus narration track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpusTrackReport {
    pub step: usize,
    pub file: String,
    pub duration_ms: u32,
    pub bytes: usize,
    pub bitrate_bps: u32,
    pub channels: u8,
    pub sha256: String,
}

/// Result of importing pre-rendered neural narration (round 75:
/// the byte-feasible timbre path measured in round 74).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpusImportReport {
    pub slug: String,
    pub lang: VoiceLang,
    pub tracks: Vec<OpusTrackReport>,
    pub total_bytes: usize,
    pub total_duration_ms: u32,
    /// Base85 embedded estimate (Opus is already compressed; no
    /// deflate gain claimed).
    pub embedded_estimate_bytes: usize,
    pub budget_bytes: usize,
    pub voice_dir: PathBuf,
}

/// Import `step-N.opus` files (1-based, one per lesson step) from
/// `source_dir` into `<lesson-dir>/voice/`, validating every track
/// as Ogg Opus (RFC 7845: OpusHead/OpusTags, page CRCs, granule
/// duration) and enforcing the embedded budget before writing
/// anything. This is how neural-timbre narration (e.g. rendered
/// offline by a fa voice pack) enters a lesson without embedding a
/// TTS model: round-74 measurement, median 53,871 B / max 156,071 B
/// per lesson at 24 kbps vs 246,181 B headroom. Playback is the
/// browser's native Opus decoder; owner ear test remains the gate
/// for timbre quality — import proves bytes/integrity, not sound.
pub fn import_opus_tracks(
    lesson_dir: &Path,
    lesson: &Lesson,
    source_dir: &Path,
    budget_bytes: usize,
) -> Result<OpusImportReport, String> {
    if lesson.steps.is_empty() {
        return Err(format!("lesson '{}' has no steps to voice", lesson.slug));
    }
    let mut loaded: Vec<(Vec<u8>, viz_player::audio::OpusInfo)> = Vec::new();
    for i in 0..lesson.steps.len() {
        let src = source_dir.join(format!("step-{}.opus", i + 1));
        if let Ok(md) = std::fs::symlink_metadata(&src) {
            if md.file_type().is_symlink() {
                return Err(format!("refusing symlinked opus source {}", src.display()));
            }
        }
        let bytes = std::fs::read(&src)
            .map_err(|e| format!("read {} (need step-N.opus per step): {e}", src.display()))?;
        let info = viz_player::audio::inspect_ogg_opus(&bytes)
            .map_err(|e| format!("{}: {e}", src.display()))?;
        loaded.push((bytes, info));
    }
    let total_bytes: usize = loaded.iter().map(|(b, _)| b.len()).sum();
    let embedded = viz_player::audio::opus_embedded_estimate_bytes(total_bytes);
    if embedded > budget_bytes {
        return Err(format!(
            "pre-rendered opus over budget: {total_bytes} bytes -> {embedded} embedded (base85) > {budget_bytes}-byte budget (re-render at lower bitrate, e.g. 16-24 kbps mono, or raise --budget-kb)"
        ));
    }
    let voice_dir = lesson_dir.join("voice");
    refuse_symlink(&voice_dir)?;
    std::fs::create_dir_all(&voice_dir)
        .map_err(|e| format!("create {}: {e}", voice_dir.display()))?;
    let mut tracks = Vec::new();
    for (i, (bytes, info)) in loaded.iter().enumerate() {
        let file = format!("step-{}.opus", i + 1);
        let path = voice_dir.join(&file);
        refuse_symlink(&path)?;
        std::fs::write(&path, bytes).map_err(|e| format!("write {}: {e}", path.display()))?;
        tracks.push(OpusTrackReport {
            step: i + 1,
            file,
            duration_ms: info.duration_ms,
            bytes: bytes.len(),
            bitrate_bps: info.bitrate_bps,
            channels: info.channels,
            sha256: viz_compiler::sha256_hex(bytes),
        });
    }
    // Remove stale opus tracks from a previous longer lesson.
    if let Ok(entries) = std::fs::read_dir(&voice_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(num) = name
                .strip_prefix("step-")
                .and_then(|s| s.strip_suffix(".opus"))
                .and_then(|s| s.parse::<usize>().ok())
            {
                if num == 0 || num > tracks.len() {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
    let report = OpusImportReport {
        slug: lesson.slug.clone(),
        lang: VoiceLang::from_lesson_lang(&lesson.lang),
        total_duration_ms: tracks.iter().map(|t| t.duration_ms).sum(),
        tracks,
        total_bytes,
        embedded_estimate_bytes: embedded,
        budget_bytes,
        voice_dir: voice_dir.clone(),
    };
    let manifest_path = voice_dir.join("manifest.json");
    refuse_symlink(&manifest_path)?;
    std::fs::write(&manifest_path, opus_manifest_json(&report))
        .map_err(|e| format!("write {}: {e}", manifest_path.display()))?;
    Ok(report)
}

/// `voice/manifest.json` for imported pre-rendered Opus tracks.
pub fn opus_manifest_json(report: &OpusImportReport) -> String {
    let mut tracks = String::new();
    for (i, t) in report.tracks.iter().enumerate() {
        if i > 0 {
            tracks.push_str(",\n");
        }
        tracks.push_str(&format!(
            "    {{\"step\": {}, \"file\": \"{}\", \"duration_ms\": {}, \"bytes\": {}, \"bitrate_bps\": {}, \"channels\": {}, \"sha256\": \"{}\"}}",
            t.step,
            json_escape(&t.file),
            t.duration_ms,
            t.bytes,
            t.bitrate_bps,
            t.channels,
            t.sha256
        ));
    }
    format!(
        "{{\n  \"version\": 2,\n  \"slug\": \"{}\",\n  \"lang\": \"{}\",\n  \"engine\": \"prerendered-opus\",\n  \"embedded_format\": \"opus-base85\",\n  \"sample_rate\": 48000,\n  \"total_bytes\": {},\n  \"total_duration_ms\": {},\n  \"embedded_estimate_bytes\": {},\n  \"budget_bytes\": {},\n  \"timbre_measured\": false,\n  \"tracks\": [\n{}\n  ]\n}}\n",
        json_escape(&report.slug),
        report.lang.code(),
        report.total_bytes,
        report.total_duration_ms,
        report.embedded_estimate_bytes,
        report.budget_bytes,
        tracks
    )
}

/// Generate per-step recorded narration for a lesson into
/// `<lesson-dir>/voice/step-N.wav` + `voice/manifest.json`.
///
/// Text per step: `narration`, falling back to `caption`, then
/// `title`. Budget is enforced on the embedded estimate
/// (mu-law + deflate + base64) of the concatenated tracks: auto mode
/// tries 16 kHz
/// then 8 kHz; if neither fits, returns an error with both numbers
/// and writes nothing.
pub fn generate_lesson_voice(
    lesson_dir: &Path,
    lesson: &Lesson,
    opts: &VoiceOptions,
) -> Result<VoiceReport, String> {
    if lesson.steps.is_empty() {
        return Err(format!("lesson '{}' has no steps to voice", lesson.slug));
    }
    let lang = opts
        .lang
        .unwrap_or_else(|| VoiceLang::from_lesson_lang(&lesson.lang));
    let texts: Vec<String> = lesson
        .steps
        .iter()
        .enumerate()
        .map(|(i, step)| {
            let text = if !step.narration.trim().is_empty() {
                step.narration.trim()
            } else if !step.caption.trim().is_empty() {
                step.caption.trim()
            } else {
                step.title.trim()
            };
            if text.is_empty() {
                Err(format!(
                    "step {} has no narration/caption/title text to voice",
                    i + 1
                ))
            } else {
                Ok(text.to_string())
            }
        })
        .collect::<Result<_, _>>()?;

    let rates: Vec<u32> = match opts.sample_rate {
        Some(rate) => {
            if rate != 8_000 && rate != 16_000 {
                return Err(format!("sample rate must be 8000 or 16000, got {rate}"));
            }
            vec![rate]
        }
        None => vec![16_000, 8_000],
    };

    let mut attempts: Vec<(u32, usize)> = Vec::new(); // (rate, embedded est)
    for (attempt, &rate) in rates.iter().enumerate() {
        let pcm: Vec<Vec<f32>> = texts
            .iter()
            .map(|t| synthesize(t, lang, rate, opts.speed))
            .collect();
        let wavs: Vec<Vec<u8>> = pcm.iter().map(|s| encode_wav(s, rate)).collect();
        // Embedded payload is mu-law (viz-player::audio), not WAV:
        // PCM16 deflates to ~0.72x and cannot fit a lesson in budget.
        let mulaw: Vec<Vec<u8>> = pcm
            .iter()
            .map(|s| viz_player::audio::mulaw_encode(s))
            .collect();
        let payload: Vec<u8> = mulaw.concat();
        let deflate_est = viz_player::audio::deflate_estimate_bytes(&payload);
        let embedded_est = deflate_est.div_ceil(3) * 4;
        attempts.push((rate, embedded_est));
        if embedded_est > opts.budget_bytes {
            continue;
        }
        // Within budget: write tracks + manifest.
        let voice_dir = lesson_dir.join("voice");
        refuse_symlink(&voice_dir)?;
        std::fs::create_dir_all(&voice_dir)
            .map_err(|e| format!("create {}: {e}", voice_dir.display()))?;
        let mut tracks = Vec::new();
        for (i, wav) in wavs.iter().enumerate() {
            let file = format!("step-{}.wav", i + 1);
            let path = voice_dir.join(&file);
            refuse_symlink(&path)?;
            std::fs::write(&path, wav).map_err(|e| format!("write {}: {e}", path.display()))?;
            let samples = (wav.len() - 44) / 2;
            tracks.push(TrackReport {
                step: i + 1,
                file,
                duration_ms: (samples as u64 * 1000 / rate as u64) as u32,
                bytes: wav.len(),
                mulaw_bytes: mulaw[i].len(),
                sha256: viz_compiler::sha256_hex(wav),
            });
        }
        // Remove stale tracks from a previous run with more steps.
        if let Ok(entries) = std::fs::read_dir(&voice_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if let Some(num) = name
                    .strip_prefix("step-")
                    .and_then(|s| s.strip_suffix(".wav"))
                    .and_then(|s| s.parse::<usize>().ok())
                {
                    if num == 0 || num > tracks.len() {
                        let _ = std::fs::remove_file(entry.path());
                    }
                }
            }
        }
        let report = VoiceReport {
            slug: lesson.slug.clone(),
            lang,
            sample_rate: rate,
            downgraded: attempt > 0,
            total_bytes: wavs.iter().map(|w| w.len()).sum(),
            total_duration_ms: tracks.iter().map(|t| t.duration_ms).sum(),
            deflate_estimate_bytes: deflate_est,
            embedded_estimate_bytes: embedded_est,
            budget_bytes: opts.budget_bytes,
            tracks,
            voice_dir: voice_dir.clone(),
        };
        let manifest_path = voice_dir.join("manifest.json");
        refuse_symlink(&manifest_path)?;
        std::fs::write(&manifest_path, manifest_json(&report))
            .map_err(|e| format!("write {}: {e}", manifest_path.display()))?;
        return Ok(report);
    }

    let detail: Vec<String> = attempts
        .iter()
        .map(|(rate, est)| format!("{rate} Hz embedded estimate {est} bytes"))
        .collect();
    Err(format!(
        "recorded voice over budget: {} > {}-byte embedded budget \
         (shorten narration, raise --budget-kb, or keep device SpeechSynthesis)",
        detail.join("; "),
        opts.budget_bytes
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use viz_core::{Engine, Evidence, Mode, Step};

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32).sqrt()
    }

    fn lesson(lang: &str, narrations: &[&str]) -> Lesson {
        Lesson {
            slug: "voice-test".into(),
            lang: lang.into(),
            topic: "Voice test".into(),
            about: "test".into(),
            engine: Engine::Diagram,
            mode: Mode::Studio,
            controls: vec![],
            variants: vec![],
            steps: narrations
                .iter()
                .map(|n| Step {
                    title: "Step".into(),
                    caption: "caption".into(),
                    narration: n.to_string(),
                    focus: vec![],
                    accents: vec![],
                    sim: BTreeMap::new(),
                    claims: vec![],
                    level_captions: BTreeMap::new(),
                })
                .collect(),
            telemetry: vec![],
            challenge: None,
            evidence: Evidence {
                claims: vec![],
                refresh_by: None,
                domain: None,
            },
            pedagogy: Default::default(),
            graph: None,
        }
    }

    fn tempdir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("viz-voice-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn wav_header_and_roundtrip() {
        let wav = synthesize_wav("Hello world.", VoiceLang::En, 16_000, 1.0);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(u16::from_le_bytes([wav[20], wav[21]]), 1); // PCM
        assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1); // mono
        assert_eq!(
            u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]),
            16_000
        );
        assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16); // bits
        assert_eq!(&wav[36..40], b"data");
        let data_len = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]) as usize;
        assert_eq!(data_len, wav.len() - 44);
        // Roundtrip through the player decoder.
        let track = viz_player::audio::decode_wav(&wav).expect("decode own wav");
        assert_eq!(track.sample_rate, 16_000);
        assert_eq!(track.samples.len(), data_len / 2);
        assert!(track.rms() > 0.03, "rms {}", track.rms());
        assert!(track.peak() <= 0.90 && track.peak() > 0.5);
    }

    #[test]
    fn synthesis_deterministic_and_non_silent() {
        let a = synthesize_wav("The cache holds a few keys.", VoiceLang::En, 16_000, 1.0);
        let b = synthesize_wav("The cache holds a few keys.", VoiceLang::En, 16_000, 1.0);
        assert_eq!(a, b, "same input must give same bytes");
        let samples = synthesize("The cache holds a few keys.", VoiceLang::En, 16_000, 1.0);
        assert!(rms(&samples) > 0.03, "rms {}", rms(&samples));
        // 8 kHz path also non-silent and roughly half the samples.
        let low = synthesize("The cache holds a few keys.", VoiceLang::En, 8_000, 1.0);
        assert!(rms(&low) > 0.03);
        assert!((low.len() as f32 / samples.len() as f32 - 0.5).abs() < 0.05);
    }

    #[test]
    fn duration_scales_with_text_and_pauses() {
        let short = synthesize("A hit.", VoiceLang::En, 16_000, 1.0).len();
        let long = synthesize(
            "A request for a resident key is a hit, and anything else is a miss.",
            VoiceLang::En,
            16_000,
            1.0,
        )
        .len();
        assert!(long > short * 3, "short {short} long {long}");
        // Punctuation pauses add real silence time.
        let plain = phonemize("one two three four", VoiceLang::En, 1.0)
            .iter()
            .map(|s| s.dur_ms)
            .sum::<f32>();
        let paused = phonemize("one, two; three. Four!", VoiceLang::En, 1.0)
            .iter()
            .map(|s| s.dur_ms)
            .sum::<f32>();
        assert!(paused > plain + 400.0, "plain {plain} paused {paused}");
        // Speed divides duration.
        let fast = synthesize("The cache holds a few keys.", VoiceLang::En, 16_000, 2.0).len();
        let slow = synthesize("The cache holds a few keys.", VoiceLang::En, 16_000, 1.0).len();
        assert!(fast < slow * 3 / 5, "fast {fast} slow {slow}");
    }

    #[test]
    fn english_grapheme_mapping() {
        assert_eq!(
            phonemes("cache", VoiceLang::En),
            vec![Ph::K, Ph::Ae, Ph::Sh]
        );
        assert_eq!(phonemes("the", VoiceLang::En), vec![Ph::Dh, Ph::Schwa]);
        // Silent-e lengthening + digraph.
        assert_eq!(phonemes("make", VoiceLang::En), vec![Ph::M, Ph::Ei, Ph::K]);
        assert_eq!(phonemes("ship", VoiceLang::En), vec![Ph::Sh, Ph::Ih, Ph::P]);
        // Acronym spelled out.
        assert_eq!(
            phonemes("LRU", VoiceLang::En),
            vec![Ph::E, Ph::L, Ph::Aa, Ph::R, Ph::Y, Ph::U]
        );
        // Suffix voicing.
        assert_eq!(phonemes("hits", VoiceLang::En).last(), Some(&Ph::S));
        assert_eq!(phonemes("keys", VoiceLang::En).last(), Some(&Ph::Z));
        // Numbers expand.
        assert!(phonemes("70", VoiceLang::En).len() >= 5);
    }

    #[test]
    fn persian_synthesis_and_mapping() {
        // کش = kesh (unwritten /e/ inserted), کلید = kelid-ish.
        assert_eq!(phonemes("کش", VoiceLang::Fa), vec![Ph::K, Ph::E, Ph::Sh]);
        let kelid = phonemes("کلید", VoiceLang::Fa);
        assert_eq!(kelid.first(), Some(&Ph::K));
        assert_eq!(kelid.last(), Some(&Ph::D));
        assert!(kelid.contains(&Ph::I));
        let text = "کش یک قفسه کوچک و سریع جلوی حافظه کند است.";
        let samples = synthesize(text, VoiceLang::Fa, 16_000, 1.0);
        assert!(rms(&samples) > 0.03, "fa rms {}", rms(&samples));
        // Duration in a sane narration range (2-12 s for one sentence).
        let secs = samples.len() as f32 / 16_000.0;
        assert!((2.0..12.0).contains(&secs), "fa duration {secs}s");
        // Mixed Latin acronym inside Persian text.
        let mixed = phonemes("LRU کلیدها را رتبه‌بندی می‌کند", VoiceLang::Fa);
        assert!(mixed.len() > 10);
        assert_eq!(&mixed[..2], &[Ph::E, Ph::L]);
    }

    #[test]
    fn generate_lesson_voice_writes_manifest() {
        let dir = tempdir("gen");
        let lesson = lesson(
            "en",
            &[
                "A cache is a small, fast shelf in front of slow storage.",
                "Ask for a key already on the shelf and that is a hit.",
            ],
        );
        let report =
            generate_lesson_voice(&dir, &lesson, &VoiceOptions::default()).expect("generate");
        assert_eq!(report.tracks.len(), 2);
        assert_eq!(report.lang, VoiceLang::En);
        assert!(report.embedded_estimate_bytes <= report.budget_bytes);
        for t in &report.tracks {
            let path = dir.join("voice").join(&t.file);
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(bytes.len(), t.bytes);
            assert_eq!(viz_compiler::sha256_hex(&bytes), t.sha256);
            assert!(t.duration_ms > 1000);
            let track = viz_player::audio::decode_wav(&bytes).unwrap();
            assert!(track.rms() > 0.03);
        }
        let manifest = std::fs::read_to_string(dir.join("voice/manifest.json")).unwrap();
        assert!(manifest.contains("\"step\": 1"));
        assert!(manifest.contains("\"file\": \"step-2.wav\""));
        assert!(manifest.contains(&report.tracks[0].sha256));
        assert!(manifest.contains("\"engine\": \"formant\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn budget_enforcement_downgrades_then_fails() {
        let dir = tempdir("budget");
        let long = "Real workloads have locality: a small hot set gets most of the \
                    requests, so the hot keys never go stale and the hit rate climbs.";
        let lesson = lesson("en", &[long, long, long, long, long, long]);
        // Generous budget: 16 kHz. (Six 170-char steps do not fit the
        // default 350 KB at either rate — that is the budget working.)
        let generous = VoiceOptions {
            budget_bytes: 1024 * 1024,
            ..Default::default()
        };
        let report = generate_lesson_voice(&dir, &lesson, &generous).unwrap();
        assert_eq!(report.sample_rate, 16_000);
        assert!(!report.downgraded);
        let embedded16 = report.embedded_estimate_bytes;
        // Budget just under the 16 kHz estimate: must downgrade to 8 kHz.
        let tight = VoiceOptions {
            budget_bytes: embedded16 - 1,
            ..Default::default()
        };
        let report8 = generate_lesson_voice(&dir, &lesson, &tight)
            .expect("8 kHz should fit a just-under-16k budget");
        assert_eq!(report8.sample_rate, 8_000);
        assert!(report8.downgraded);
        assert!(report8.embedded_estimate_bytes < embedded16);
        // Absurd budget: fails with numbers, writes nothing new.
        let dir2 = tempdir("budget-fail");
        let impossible = VoiceOptions {
            budget_bytes: 1024,
            ..Default::default()
        };
        let err = generate_lesson_voice(&dir2, &lesson, &impossible).unwrap_err();
        assert!(err.contains("over budget"), "{err}");
        assert!(err.contains("16000") && err.contains("8000"), "{err}");
        assert!(!dir2.join("voice").exists(), "nothing written on failure");
        // Explicit rate is honored even if it would not fit auto budget
        // checks at the other rate.
        let explicit = VoiceOptions {
            sample_rate: Some(8_000),
            budget_bytes: 1024 * 1024,
            ..Default::default()
        };
        let r = generate_lesson_voice(&dir, &lesson, &explicit).unwrap();
        assert_eq!(r.sample_rate, 8_000);
        assert!(!r.downgraded);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn fa_lesson_auto_lang() {
        let dir = tempdir("fa");
        let lesson = lesson(
            "fa-IR",
            &[
                "کش یک قفسه کوچک و سریع است.",
                "هر برخورد کلیدش را جلو می‌آورد.",
            ],
        );
        let report = generate_lesson_voice(&dir, &lesson, &VoiceOptions::default()).unwrap();
        assert_eq!(report.lang, VoiceLang::Fa);
        assert_eq!(report.tracks.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
    fn ogg_crc(data: &[u8]) -> u32 {
        let mut crc = 0u32;
        for &b in data {
            crc ^= (b as u32) << 24;
            for _ in 0..8 {
                crc = if crc & 0x8000_0000 != 0 {
                    (crc << 1) ^ 0x04c1_1db7
                } else {
                    crc << 1
                };
            }
        }
        crc
    }
    fn ogg_page(seq: u32, ty: u8, granule: i64, packet: &[u8]) -> Vec<u8> {
        let mut page = Vec::new();
        page.extend_from_slice(b"OggS");
        page.push(0);
        page.push(ty);
        page.extend_from_slice(&granule.to_le_bytes());
        page.extend_from_slice(&9u32.to_le_bytes());
        page.extend_from_slice(&seq.to_le_bytes());
        page.extend_from_slice(&0u32.to_le_bytes());
        page.push(1);
        page.push(packet.len() as u8);
        page.extend_from_slice(packet);
        let crc = ogg_crc(&page);
        page[22..26].copy_from_slice(&crc.to_le_bytes());
        page
    }
    fn opus_bytes() -> Vec<u8> {
        let mut head = b"OpusHead".to_vec();
        head.push(1);
        head.push(1);
        head.extend_from_slice(&312u16.to_le_bytes());
        head.extend_from_slice(&48_000u32.to_le_bytes());
        head.extend_from_slice(&0i16.to_le_bytes());
        head.push(0);
        let mut out = ogg_page(0, 0x02, 0, &head);
        out.extend(ogg_page(1, 0, 0, b"OpusTags\x04\0\0\0test\0\0\0\0"));
        out.extend(ogg_page(2, 0x04, 312 + 96_000, &[0xF8, 1, 2, 3]));
        out
    }

    #[test]
    fn opus_import_validates_budget_and_manifest() {
        let dir = tempdir("opus-import");
        let src = tempdir("opus-src");
        let lesson = lesson("fa-IR", &["گام یک", "گام دو"]);
        std::fs::write(src.join("step-1.opus"), opus_bytes()).unwrap();
        std::fs::write(src.join("step-2.opus"), opus_bytes()).unwrap();
        let report = import_opus_tracks(&dir, &lesson, &src, 350 * 1024).expect("import");
        assert_eq!(report.tracks.len(), 2);
        assert_eq!(report.total_duration_ms, 4000);
        assert!(report.embedded_estimate_bytes <= report.budget_bytes);
        let manifest = std::fs::read_to_string(dir.join("voice/manifest.json")).unwrap();
        assert!(manifest.contains("\"engine\": \"prerendered-opus\""));
        assert!(manifest.contains("\"timbre_measured\": false"));
        // Over-budget import fails before writing a new manifest.
        assert!(import_opus_tracks(&dir, &lesson, &src, 10).is_err());
        // Missing/corrupt track fails closed.
        std::fs::write(src.join("step-2.opus"), b"junk").unwrap();
        assert!(import_opus_tracks(&dir, &lesson, &src, 350 * 1024).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&src);
    }
}
