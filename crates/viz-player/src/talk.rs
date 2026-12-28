//! Live talk-to-lesson: grounded Q&A + control commands, on-device.
//!
//! Honest boundary: this is **not a cloud LLM** and never calls one. It
//! is a small deterministic assistant that runs inside the phone player
//! (offline, zero network, no API key): retrieval over the lesson's own
//! steps/captions/claims by token overlap (IDF-weighted, fa+en
//! tokenization), a templated causal answer that cites claim ids and
//! step numbers, and a fa/en command parser for controls and steps.
//! It can only say what the lesson already says — if nothing in the
//! lesson matches, it answers [`TalkAction::Unknown`] with suggestions
//! instead of inventing text. That is the point: every sentence it
//! produces is traceable to a claim the evidence gates already checked.
//!
//! The player UI (integrator) renders `Answer.text`, applies
//! `AdjustControl` through the normal param path (values are already
//! clamped to the control's range here), jumps on `GotoStep`, and shows
//! `Unknown.suggestions` as tappable chips.

use viz_core::{Control, Lesson};

/// How a control should change.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ControlChange {
    /// Add this (signed) amount to the current value.
    Delta(f64),
    /// Set to this value (already clamped/snapped to the control).
    Value(f64),
}

/// A claim cited by an answer, with the first step that references it
/// (0-based, player convention).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Citation {
    pub claim_id: String,
    pub step: Option<usize>,
}

/// What the talk assistant decided to do with one user utterance.
#[derive(Debug, Clone, PartialEq)]
pub enum TalkAction {
    /// Grounded answer composed from lesson text, with citations.
    /// `step` is the best-matching step (0-based) so the UI can offer
    /// "show me" navigation alongside the text.
    Answer {
        text: String,
        citations: Vec<Citation>,
        step: Option<usize>,
    },
    AdjustControl {
        id: String,
        change: ControlChange,
    },
    /// 0-based step index, clamped into range.
    GotoStep {
        step: usize,
    },
    /// Nothing in the lesson matched; suggestions are example
    /// utterances that would work for this lesson.
    Unknown {
        suggestions: Vec<String>,
    },
}

// ------------------------------------------------------------ normalization

/// Fold text for matching: lowercase, Persian/Arabic digit and letter
/// variants unified (ي→ی, ك→ک, ة→ه), ZWNJ/tatweel/diacritics removed.
/// Display text is never taken from the folded form.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            'ي' => out.push('ی'),
            'ك' => out.push('ک'),
            'ة' => out.push('ه'),
            '۰'..='۹' => {
                out.push(char::from_u32('0' as u32 + c as u32 - '۰' as u32).unwrap_or(c))
            }
            '٠'..='٩' => {
                out.push(char::from_u32('0' as u32 + c as u32 - '٠' as u32).unwrap_or(c))
            }
            '\u{200c}' | '\u{0640}' => out.push(' '),
            '\u{066b}' => out.push('.'), // Arabic decimal separator ٫
            '\u{066c}' => {}             // Arabic thousands separator ٬
            '\u{064b}'..='\u{0652}' => {}
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// Tokenize folded text into alphanumeric runs (fa + en). Decimal
/// numbers stay one token (`8.5`); a leading `-` is kept when it
/// directly precedes digits at a token boundary.
pub fn tokenize(text: &str) -> Vec<String> {
    let folded = fold(text);
    let chars: Vec<char> = folded.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let starts_number = c.is_ascii_digit()
            || (c == '-' && chars.get(i + 1).is_some_and(|n| n.is_ascii_digit()));
        if c.is_alphanumeric() || starts_number {
            let start = i;
            if c == '-' {
                i += 1;
            }
            let mut seen_dot = false;
            while i < chars.len() {
                let ch = chars[i];
                if ch.is_alphanumeric() {
                    i += 1;
                } else if ch == '.'
                    && !seen_dot
                    && chars.get(i + 1).is_some_and(|n| n.is_ascii_digit())
                    && chars[start..i]
                        .iter()
                        .all(|p| p.is_ascii_digit() || *p == '-')
                {
                    seen_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            tokens.push(chars[start..i].iter().collect());
        } else {
            i += 1;
        }
    }
    tokens
}

fn is_number(token: &str) -> Option<f64> {
    token.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn is_persian(text: &str) -> bool {
    text.chars().any(|c| ('\u{0600}'..='\u{06ff}').contains(&c))
}

const STOP_EN: &[&str] = &[
    "the", "a", "an", "is", "are", "was", "were", "what", "why", "how", "when", "where", "which",
    "who", "does", "do", "did", "of", "to", "in", "on", "for", "and", "or", "it", "this", "that",
    "me", "please", "tell", "explain", "happens", "happen", "with", "if", "i", "you", "can",
];
const STOP_FA: &[&str] = &[
    "را",
    "به",
    "از",
    "در",
    "که",
    "چه",
    "چرا",
    "چطور",
    "چگونه",
    "است",
    "می",
    "شود",
    "با",
    "برای",
    "این",
    "آن",
    "رو",
    "و",
    "یا",
    "اگر",
    "لطفا",
    "لطفاً",
    "بگو",
    "توضیح",
    "بده",
    "میشه",
    "می‌شه",
];

fn is_stop(token: &str) -> bool {
    STOP_EN.contains(&token) || STOP_FA.contains(&token)
}

// ------------------------------------------------------------ control match

/// Split a control id into matchable tokens: camelCase, snake_case and
/// kebab-case all become words (`bypassRatio` -> [bypass, ratio]).
fn id_tokens(id: &str) -> Vec<String> {
    let mut spaced = String::with_capacity(id.len() + 4);
    let mut prev_lower = false;
    for c in id.chars() {
        if c.is_uppercase() && prev_lower {
            spaced.push(' ');
        }
        prev_lower = c.is_lowercase() || c.is_ascii_digit();
        spaced.push(c);
    }
    tokenize(&spaced)
}

/// Best control mentioned in the utterance, if unambiguous. A control
/// matches on its id tokens or label tokens; more matched tokens wins,
/// id matches break ties. Two controls tied at the top = ambiguous.
fn match_control<'a>(lesson: &'a Lesson, tokens: &[String]) -> Option<&'a Control> {
    let mut best: Option<(&Control, usize, usize)> = None; // (control, matched, id_matched)
    let mut tied = false;
    for control in &lesson.controls {
        let ids = id_tokens(&control.id);
        let labels = tokenize(&control.label);
        let id_matched = ids.iter().filter(|t| tokens.contains(t)).count();
        let label_matched = labels
            .iter()
            .filter(|t| !ids.contains(t) && tokens.contains(t))
            .count();
        let matched = id_matched + label_matched;
        if matched == 0 {
            continue;
        }
        match best {
            None => {
                best = Some((control, matched, id_matched));
                tied = false;
            }
            Some((_, bm, bid)) => {
                if (matched, id_matched) > (bm, bid) {
                    best = Some((control, matched, id_matched));
                    tied = false;
                } else if (matched, id_matched) == (bm, bid) {
                    tied = true;
                }
            }
        }
    }
    if tied { None } else { best.map(|(c, _, _)| c) }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Verb {
    Increase,
    Decrease,
    Set,
}

fn detect_verb(tokens: &[String]) -> Option<Verb> {
    let has = |stems: &[&str]| {
        tokens
            .iter()
            .any(|t| stems.iter().any(|s| t == s || t.starts_with(s)))
    };
    // fa stems first: زیادش/کمش carry suffixes, hence prefix matching.
    let exact = |words: &[&str]| tokens.iter().any(|t| words.contains(&t.as_str()));
    if has(&["زیاد", "بیشتر", "افزایش", "بالاتر"])
        || has(&["increas", "raise", "higher"])
        || exact(&["more", "up"])
    {
        return Some(Verb::Increase);
    }
    if has(&["کمتر", "کاهش", "پایین"])
        || has(&["decreas", "lower", "reduce"])
        || exact(&["less", "down"])
        || tokens
            .windows(2)
            .any(|w| w[0].starts_with("کم") && w[1] == "کن")
        || tokens.iter().any(|t| t == "کمش")
    {
        return Some(Verb::Decrease);
    }
    if has(&["set", "برسون", "برسان", "بذار", "بگذار"]) {
        return Some(Verb::Set);
    }
    None
}

/// Parse a control command, if the utterance is one. Requires a matched
/// control plus a verb or an explicit number, so plain questions that
/// merely mention a control ("why does bypass matter?") fall through
/// to retrieval.
fn parse_control_command(lesson: &Lesson, tokens: &[String]) -> Option<TalkAction> {
    let control = match_control(lesson, tokens)?;
    let verb = detect_verb(tokens);
    let numbers: Vec<f64> = tokens.iter().filter_map(|t| is_number(t)).collect();
    let number = numbers.first().copied();
    // "to N" / "به N" marks an absolute target even with a direction verb.
    let absolute_marker = tokens
        .windows(2)
        .any(|w| (w[0] == "to" || w[0] == "به" || w[0] == "روی") && is_number(&w[1]).is_some());
    let by_marker = tokens
        .windows(2)
        .any(|w| w[0] == "by" && is_number(&w[1]).is_some())
        || tokens
            .windows(2)
            .any(|w| is_number(&w[0]).is_some() && (w[1] == "تا" || w[1] == "واحد"));

    let default_step = if control.step.is_finite() && control.step > 0.0 {
        control.step
    } else {
        ((control.max - control.min).abs() / 10.0).max(f64::EPSILON)
    };
    let span = (control.max - control.min).abs();

    let change = match (verb, number) {
        (Some(Verb::Increase), Some(n)) if absolute_marker && !by_marker => {
            ControlChange::Value(control.clamp(n))
        }
        (Some(Verb::Decrease), Some(n)) if absolute_marker && !by_marker => {
            ControlChange::Value(control.clamp(n))
        }
        (Some(Verb::Increase), Some(n)) => ControlChange::Delta(if span > 0.0 {
            n.abs().min(span)
        } else {
            n.abs()
        }),
        (Some(Verb::Decrease), Some(n)) => ControlChange::Delta(-if span > 0.0 {
            n.abs().min(span)
        } else {
            n.abs()
        }),
        (Some(Verb::Increase), None) => ControlChange::Delta(default_step),
        (Some(Verb::Decrease), None) => ControlChange::Delta(-default_step),
        (Some(Verb::Set), Some(n)) => ControlChange::Value(control.clamp(n)),
        (Some(Verb::Set), None) => return None,
        // "bypass 10" / "bypass را ۱۰ کن": control + number, no verb.
        (None, Some(n)) => ControlChange::Value(control.clamp(n)),
        (None, None) => return None,
    };
    Some(TalkAction::AdjustControl {
        id: control.id.clone(),
        change,
    })
}

// ------------------------------------------------------------ step commands

fn parse_step_command(
    lesson: &Lesson,
    current_step: usize,
    tokens: &[String],
) -> Option<TalkAction> {
    if lesson.steps.is_empty() {
        return None;
    }
    let last = lesson.steps.len() - 1;
    let has = |words: &[&str]| tokens.iter().any(|t| words.contains(&t.as_str()));
    if has(&["next", "بعدی", "بعد"]) && (has(&["step", "مرحله"]) || tokens.len() <= 3) {
        return Some(TalkAction::GotoStep {
            step: (current_step + 1).min(last),
        });
    }
    if has(&["previous", "prev", "قبلی", "قبل"]) && (has(&["step", "مرحله"]) || tokens.len() <= 3)
    {
        return Some(TalkAction::GotoStep {
            step: current_step.saturating_sub(1),
        });
    }
    if has(&["step", "مرحله"])
        && let Some(n) = tokens.iter().filter_map(|t| is_number(t)).next()
        && n >= 1.0
    {
        return Some(TalkAction::GotoStep {
            step: ((n as usize) - 1).min(last),
        });
    }
    None
}

// ------------------------------------------------------------ retrieval

struct Doc {
    /// (token, field weight) pairs, deduplicated per field.
    weighted: Vec<(String, f64)>,
}

fn doc_from(fields: &[(&str, f64)]) -> Doc {
    let mut weighted: Vec<(String, f64)> = Vec::new();
    for (text, weight) in fields {
        for token in tokenize(text) {
            if is_stop(&token) || is_number(&token).is_some() {
                continue;
            }
            match weighted.iter_mut().find(|(t, _)| *t == token) {
                Some((_, w)) => *w = w.max(*weight),
                None => weighted.push((token, *weight)),
            }
        }
    }
    Doc { weighted }
}

/// Grounded answer: best step + best claims by IDF-weighted token
/// overlap, composed into a causal template citing claim ids. Returns
/// `None` when no content token of the question appears in the lesson.
fn answer_question(lesson: &Lesson, input: &str, tokens: &[String]) -> Option<TalkAction> {
    let query: Vec<&String> = tokens
        .iter()
        .filter(|t| !is_stop(t) && is_number(t).is_none())
        .collect();
    if query.is_empty() {
        return None;
    }
    let step_docs: Vec<Doc> = lesson
        .steps
        .iter()
        .map(|s| {
            let levels: Vec<&str> = s.level_captions.values().map(String::as_str).collect();
            let mut fields: Vec<(&str, f64)> = vec![
                (s.title.as_str(), 2.0),
                (s.caption.as_str(), 1.5),
                (s.narration.as_str(), 1.0),
            ];
            for level in levels {
                fields.push((level, 1.2));
            }
            doc_from(&fields)
        })
        .collect();
    let claim_docs: Vec<Doc> = lesson
        .evidence
        .claims
        .iter()
        .map(|c| doc_from(&[(c.text.as_str(), 1.5), (c.source_title.as_str(), 0.5)]))
        .collect();

    // Document frequency across steps+claims for IDF weights.
    let total = (step_docs.len() + claim_docs.len()).max(1) as f64;
    let idf = |token: &str| -> f64 {
        let df = step_docs
            .iter()
            .chain(claim_docs.iter())
            .filter(|d| d.weighted.iter().any(|(t, _)| t == token))
            .count() as f64;
        if df == 0.0 {
            0.0
        } else {
            (1.0 + total / df).ln()
        }
    };
    let score = |doc: &Doc| -> f64 {
        query
            .iter()
            .map(|q| {
                doc.weighted
                    .iter()
                    .find(|(t, _)| t == *q)
                    .map(|(_, w)| w * idf(q))
                    .unwrap_or(0.0)
            })
            .sum()
    };

    let best_step = step_docs
        .iter()
        .enumerate()
        .map(|(i, d)| (i, score(d)))
        .filter(|(_, s)| *s > 0.0)
        .max_by(|a, b| a.1.total_cmp(&b.1));
    let mut claim_scores: Vec<(usize, f64)> = claim_docs
        .iter()
        .enumerate()
        .map(|(i, d)| (i, score(d)))
        .filter(|(_, s)| *s > 0.0)
        .collect();
    claim_scores.sort_by(|a, b| b.1.total_cmp(&a.1));

    if best_step.is_none() && claim_scores.is_empty() {
        return None;
    }

    // Citations: top matched claims, plus the best step's own claims
    // (the step's evidence) — deduplicated, capped at 3 for the phone.
    let mut cited: Vec<usize> = Vec::new();
    for (i, _) in claim_scores.iter().take(2) {
        if !cited.contains(i) {
            cited.push(*i);
        }
    }
    if let Some((step_i, _)) = best_step {
        for id in &lesson.steps[step_i].claims {
            if let Some(pos) = lesson.evidence.claims.iter().position(|c| &c.id == id)
                && !cited.contains(&pos)
                && cited.len() < 3
            {
                cited.push(pos);
            }
        }
    }
    let citations: Vec<Citation> = cited
        .iter()
        .map(|&i| Citation {
            claim_id: lesson.evidence.claims[i].id.clone(),
            step: lesson
                .steps
                .iter()
                .position(|s| s.claims.contains(&lesson.evidence.claims[i].id)),
        })
        .collect();

    let fa = is_persian(input) || lesson.lang.starts_with("fa");
    let mut text = String::new();
    if let Some((step_i, _)) = best_step {
        let step = &lesson.steps[step_i];
        if fa {
            text.push_str(&format!(
                "مرحلهٔ {} ({}): {} {}",
                step_i + 1,
                step.title,
                step.caption,
                step.narration
            ));
        } else {
            text.push_str(&format!(
                "Step {} ({}): {} {}",
                step_i + 1,
                step.title,
                step.caption,
                step.narration
            ));
        }
    }
    if !cited.is_empty() {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(if fa { "دلیل: " } else { "Because: " });
        let parts: Vec<String> = cited
            .iter()
            .map(|&i| {
                let claim = &lesson.evidence.claims[i];
                format!("{} [claim:{}]", claim.text.trim(), claim.id)
            })
            .collect();
        text.push_str(&parts.join(" "));
    }
    Some(TalkAction::Answer {
        text: text.trim().to_string(),
        citations,
        step: best_step.map(|(i, _)| i),
    })
}

// ------------------------------------------------------------ entry point

/// Example utterances that work for this lesson (Unknown chips + help).
pub fn suggestions(lesson: &Lesson) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(control) = lesson.controls.first() {
        out.push(format!("increase {}", control.id));
        out.push(format!("{} را زیاد کن", control.id));
    }
    if let Some(step) = lesson.steps.first() {
        out.push(format!("what happens in {}?", step.title));
    }
    if lesson.steps.len() > 1 {
        out.push("go to step 2".to_string());
    }
    out.truncate(4);
    out
}

/// One utterance -> one action. Command parsing runs before retrieval,
/// but a command needs a verb or explicit number, so questions that
/// mention controls/steps still reach retrieval.
pub fn respond(lesson: &Lesson, current_step: usize, input: &str) -> TalkAction {
    let tokens = tokenize(input);
    if tokens.is_empty() {
        return TalkAction::Unknown {
            suggestions: suggestions(lesson),
        };
    }
    if let Some(action) = parse_step_command(lesson, current_step, &tokens) {
        // "what happens in step 2?" is a question, not navigation:
        // question words send it to retrieval instead.
        let question = tokens
            .iter()
            .any(|t| ["what", "why", "how", "چه", "چرا", "چطور"].contains(&t.as_str()));
        if !question {
            return action;
        }
    }
    if let Some(action) = parse_control_command(lesson, &tokens) {
        return action;
    }
    if let Some(action) = answer_question(lesson, input, &tokens) {
        return action;
    }
    TalkAction::Unknown {
        suggestions: suggestions(lesson),
    }
}

// ------------------------------------------------------------ UI state
/// Talk panel state shared by the phone HUD (viz-web) and the native
/// HUD chrome. Pure state logic (no rendering): open/closed, the typed
/// input, the last grounded answer with its citations, tappable
/// suggestions, and a revision counter the HUD cache key mixes in so
/// unchanged frames rebuild nothing. Input is capped (phone budget);
/// control characters never enter the buffer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TalkState {
    pub open: bool,
    pub input: String,
    /// Display text of the last answer / applied command / unknown.
    pub answer: Option<String>,
    pub citations: Vec<Citation>,
    pub suggestions: Vec<String>,
    /// Step the last answer points at (0-based), for "show me".
    pub answer_step: Option<usize>,
    pub revision: u64,
    /// On-screen keyboard (round 92): canvas has no DOM input, so a
    /// phone tap never summons the system keyboard (Qt WASM / canvas
    /// IME limitation, researched round 92). The native HUD keyboard
    /// is the talk input path on touch devices; chips remain.
    pub kb_open: bool,
    pub kb_fa: bool,
    pub kb_shift: bool,
}

/// On-screen keyboard rows (fa ISIRI / en QWERTY), shift applied by
/// the caller for en capitals and fa digits row stays Persian digits
/// (fold() already unifies them for command parsing).
pub fn osk_rows(fa: bool) -> [&'static str; 4] {
    if fa {
        ["۱۲۳۴۵۶۷۸۹۰", "ضصثقفغعهخحجچ", "شسیبلاتنمکگ", "ظطزرذدپو"]
    } else {
        ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"]
    }
}

pub const TALK_INPUT_MAX_CHARS: usize = 280;

impl TalkState {
    pub fn new(lesson: &Lesson) -> Self {
        Self {
            suggestions: suggestions(lesson),
            kb_fa: lesson.lang.starts_with("fa"),
            ..Default::default()
        }
    }

    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.bump();
    }

    pub fn close(&mut self) {
        if self.open {
            self.open = false;
            self.bump();
        }
    }

    /// Append one typed character; false when capped or a control char.
    pub fn push_char(&mut self, c: char) -> bool {
        if c.is_control() || self.input.chars().count() >= TALK_INPUT_MAX_CHARS {
            return false;
        }
        self.input.push(c);
        self.bump();
        true
    }

    pub fn backspace(&mut self) -> bool {
        let removed = self.input.pop().is_some();
        if removed {
            self.bump();
        }
        removed
    }

    pub fn toggle_kb(&mut self) {
        self.kb_open = !self.kb_open;
        self.bump();
    }

    pub fn kb_toggle_lang(&mut self) {
        self.kb_fa = !self.kb_fa;
        self.kb_shift = false;
        self.bump();
    }

    pub fn kb_toggle_shift(&mut self) {
        self.kb_shift = !self.kb_shift;
        self.bump();
    }

    /// One on-screen key tap: shift uppercases en letters and is
    /// one-shot (clears after a letter), like phone keyboards.
    pub fn kb_key(&mut self, c: char) -> bool {
        let out = if self.kb_shift && c.is_ascii_alphabetic() {
            c.to_ascii_uppercase()
        } else {
            c
        };
        let ok = self.push_char(out);
        if ok && self.kb_shift && c.is_ascii_alphabetic() {
            self.kb_shift = false;
            self.bump();
        }
        ok
    }

    pub fn clear_input(&mut self) {
        if !self.input.is_empty() {
            self.input.clear();
            self.bump();
        }
    }

    /// Record the outcome of one submitted utterance. `applied` is the
    /// human-readable confirmation for control/step commands (the
    /// player builds it after actually applying the change, with the
    /// new value); answers and unknowns describe themselves.
    pub fn record(&mut self, action: &TalkAction, applied: Option<String>, lesson: &Lesson) {
        match action {
            TalkAction::Answer {
                text,
                citations,
                step,
            } => {
                self.answer = Some(text.clone());
                self.citations = citations.clone();
                self.answer_step = *step;
                self.suggestions = suggestions(lesson);
            }
            TalkAction::AdjustControl { .. } | TalkAction::GotoStep { .. } => {
                self.answer = applied;
                self.citations = Vec::new();
                self.answer_step = None;
                self.suggestions = suggestions(lesson);
            }
            TalkAction::Unknown { suggestions: sug } => {
                self.answer = Some(if lesson.lang.starts_with("fa") {
                    "در این درس چیزی برای این پرسش پیدا نشد. یکی از این‌ها را امتحان کن:".into()
                } else {
                    "Nothing in this lesson matches that. Try one of these:".into()
                });
                self.citations = Vec::new();
                self.answer_step = None;
                self.suggestions = sug.clone();
            }
        }
        self.input.clear();
        self.bump();
    }

    /// Citation line for display: `[claim:id · step N] …`.
    pub fn citation_line(&self) -> String {
        self.citations
            .iter()
            .map(|c| match c.step {
                Some(step) => format!("[claim:{} \u{b7} step {}]", c.claim_id, step + 1),
                None => format!("[claim:{}]", c.claim_id),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use viz_core::{Claim, Engine, Evidence, Mode, Step};

    fn lesson() -> Lesson {
        let step = |title: &str, caption: &str, narration: &str, claims: Vec<&str>| Step {
            title: title.into(),
            caption: caption.into(),
            narration: narration.into(),
            focus: vec![],
            accents: vec![],
            sim: Default::default(),
            claims: claims.into_iter().map(String::from).collect(),
            level_captions: Default::default(),
        };
        Lesson {
            slug: "turbofan".into(),
            lang: "en".into(),
            topic: "How a turbofan works".into(),
            about: String::new(),
            engine: Engine::Spatial,
            mode: Mode::Interactive,
            controls: vec![
                Control {
                    id: "bypass".into(),
                    label: "Bypass ratio".into(),
                    min: 1.0,
                    max: 12.0,
                    step: 0.5,
                    default: 8.0,
                    unit: None,
                    stops: vec![],
                },
                Control {
                    id: "capacity".into(),
                    label: "ظرفیت".into(),
                    min: 2.0,
                    max: 8.0,
                    step: 1.0,
                    default: 4.0,
                    unit: None,
                    stops: vec![],
                },
            ],
            variants: vec![],
            steps: vec![
                step(
                    "Two streams",
                    "Air splits around the core.",
                    "The fan pushes most air around the core; the rest burns inside it.",
                    vec!["c-bypass"],
                ),
                step(
                    "Thrust",
                    "Thrust comes from accelerating air backwards.",
                    "A high bypass ratio moves more air slower, which is efficient thrust at airliner speed.",
                    vec!["c-bypass"],
                ),
                step(
                    "حافظه",
                    "ظرفیت حافظه تعداد کلیدها را تعیین می‌کند.",
                    "هرچه ظرفیت بیشتر باشد کلیدهای بیشتری در حافظه می‌مانند.",
                    vec!["c-capacity"],
                ),
                step("Core", "The core burns fuel.", "The compressor and turbine drive the fan.", vec!["c-core"]),
                step("Summary", "Bypass and core together.", "Together they make thrust.", vec!["c-bypass"]),
            ],
            telemetry: vec![],
            challenge: None,
            evidence: Evidence {
                claims: vec![
                    Claim {
                        id: "c-bypass".into(),
                        text: "The bypass ratio compares mass flow around the core with mass flow through it; higher bypass means more thrust from the fan stream.".into(),
                        source_title: "NASA Glenn".into(),
                        source_url: None,
                        excerpt_sha256: None,
                        assumption: None,
                    },
                    Claim {
                        id: "c-capacity".into(),
                        text: "ظرفیت حافظه تعیین می‌کند چند کلید هم‌زمان نگه داشته شود.".into(),
                        source_title: "تعریف حافظه".into(),
                        source_url: None,
                        excerpt_sha256: None,
                        assumption: None,
                    },
                    Claim {
                        id: "c-core".into(),
                        text: "The compressor raises air pressure before combustion.".into(),
                        source_title: "NASA Glenn".into(),
                        source_url: None,
                        excerpt_sha256: None,
                        assumption: None,
                    },
                ],
                refresh_by: None,
                domain: None,
            },
            pedagogy: Default::default(),
            graph: None,
        }
    }

    #[test]
    fn talk_english_control_commands() {
        let l = lesson();
        assert_eq!(
            respond(&l, 0, "increase bypass"),
            TalkAction::AdjustControl {
                id: "bypass".into(),
                change: ControlChange::Delta(0.5)
            }
        );
        assert_eq!(
            respond(&l, 0, "decrease bypass by 2"),
            TalkAction::AdjustControl {
                id: "bypass".into(),
                change: ControlChange::Delta(-2.0)
            }
        );
        assert_eq!(
            respond(&l, 0, "set bypass to 10"),
            TalkAction::AdjustControl {
                id: "bypass".into(),
                change: ControlChange::Value(10.0)
            }
        );
        // Values clamp to the control range.
        assert_eq!(
            respond(&l, 0, "set bypass to 99"),
            TalkAction::AdjustControl {
                id: "bypass".into(),
                change: ControlChange::Value(12.0)
            }
        );
        // Label match, not just id.
        assert_eq!(
            respond(&l, 0, "raise the bypass ratio"),
            TalkAction::AdjustControl {
                id: "bypass".into(),
                change: ControlChange::Delta(0.5)
            }
        );
    }

    #[test]
    fn talk_persian_control_commands() {
        let l = lesson();
        assert_eq!(
            respond(&l, 0, "bypass را زیاد کن"),
            TalkAction::AdjustControl {
                id: "bypass".into(),
                change: ControlChange::Delta(0.5)
            }
        );
        assert_eq!(
            respond(&l, 0, "bypass را کم کن"),
            TalkAction::AdjustControl {
                id: "bypass".into(),
                change: ControlChange::Delta(-0.5)
            }
        );
        // Persian label + Persian digits + amount with تا.
        assert_eq!(
            respond(&l, 0, "ظرفیت را ۲ تا زیاد کن"),
            TalkAction::AdjustControl {
                id: "capacity".into(),
                change: ControlChange::Delta(2.0)
            }
        );
        // Set value with Persian digits.
        assert_eq!(
            respond(&l, 0, "capacity را ۶ کن"),
            TalkAction::AdjustControl {
                id: "capacity".into(),
                change: ControlChange::Value(6.0)
            }
        );
        // Arabic-script variants fold (ي/ك typed on an Arabic keyboard).
        assert_eq!(
            respond(&l, 0, "ظرفيت را زياد كن"),
            TalkAction::AdjustControl {
                id: "capacity".into(),
                change: ControlChange::Delta(1.0)
            }
        );
    }

    #[test]
    fn talk_question_retrieval_cites_claim() {
        let l = lesson();
        match respond(&l, 0, "why does the bypass ratio matter for thrust?") {
            TalkAction::Answer {
                text,
                citations,
                step,
            } => {
                assert!(
                    citations.iter().any(|c| c.claim_id == "c-bypass"),
                    "citations: {citations:?}"
                );
                assert!(text.contains("[claim:c-bypass]"), "{text}");
                assert!(text.contains("Because:"), "{text}");
                assert!(step.is_some());
            }
            other => panic!("expected Answer, got {other:?}"),
        }
        // Persian question retrieves the Persian claim.
        match respond(&l, 0, "ظرفیت حافظه چه اثری دارد؟") {
            TalkAction::Answer {
                text, citations, ..
            } => {
                assert!(
                    citations.iter().any(|c| c.claim_id == "c-capacity"),
                    "{citations:?}"
                );
                assert!(text.contains("دلیل:"), "{text}");
            }
            other => panic!("expected Answer, got {other:?}"),
        }
    }

    #[test]
    fn talk_step_navigation() {
        let l = lesson();
        assert_eq!(
            respond(&l, 0, "go to step 3"),
            TalkAction::GotoStep { step: 2 }
        );
        assert_eq!(
            respond(&l, 1, "next step"),
            TalkAction::GotoStep { step: 2 }
        );
        assert_eq!(
            respond(&l, 1, "مرحلهٔ بعد"),
            TalkAction::GotoStep { step: 2 }
        );
        assert_eq!(
            respond(&l, 0, "برو به مرحله ۲"),
            TalkAction::GotoStep { step: 1 }
        );
        // Clamped at the end; questions about a step are not navigation.
        assert_eq!(
            respond(&l, 4, "next step"),
            TalkAction::GotoStep { step: 4 }
        );
        assert!(matches!(
            respond(&l, 0, "what happens with thrust?"),
            TalkAction::Answer { .. }
        ));
    }

    #[test]
    fn talk_unknown_with_suggestions() {
        let l = lesson();
        match respond(&l, 0, "what is the weather on mars today?") {
            TalkAction::Unknown { suggestions } => {
                assert!(!suggestions.is_empty());
                assert!(
                    suggestions.iter().any(|s| s.contains("bypass")),
                    "{suggestions:?}"
                );
            }
            other => panic!("expected Unknown, got {other:?}"),
        }
        assert!(matches!(respond(&l, 0, "   "), TalkAction::Unknown { .. }));
        // Mentioning a control in a question is not a command.
        assert!(matches!(
            respond(&l, 0, "why is bypass efficient?"),
            TalkAction::Answer { .. }
        ));
    }

    #[test]
    fn talk_state_input_editing_and_caps() {
        let l = lesson();
        let mut st = TalkState::new(&l);
        assert!(!st.open && !st.suggestions.is_empty());
        st.toggle();
        assert!(st.open);
        for c in "increase bypass".chars() {
            assert!(st.push_char(c));
        }
        assert_eq!(st.input, "increase bypass");
        assert!(st.backspace());
        assert_eq!(st.input, "increase bypas");
        assert!(!st.push_char('\n'));
        assert!(!st.push_char('\u{7}'));
        let rev = st.revision;
        st.clear_input();
        assert!(st.input.is_empty() && st.revision > rev);
        // Cap: extra chars are refused, buffer never grows past cap.
        for _ in 0..(TALK_INPUT_MAX_CHARS + 50) {
            st.push_char('x');
        }
        assert_eq!(st.input.chars().count(), TALK_INPUT_MAX_CHARS);
        assert!(!st.push_char('y'));
        st.close();
        assert!(!st.open);
    }

    #[test]
    fn talk_state_records_answer_citations_unknown() {
        let l = lesson();
        let mut st = TalkState::new(&l);
        st.input = "why bypass thrust".into();
        let action = respond(&l, 0, "why does the bypass ratio matter for thrust?");
        st.record(&action, None, &l);
        assert!(st.input.is_empty());
        assert!(st.answer.as_deref().unwrap().contains("[claim:c-bypass]"));
        assert!(st.citation_line().contains("[claim:c-bypass"));
        assert!(st.answer_step.is_some());
        let unknown = respond(&l, 0, "weather on mars");
        st.record(&unknown, None, &l);
        assert!(st.citations.is_empty());
        assert!(!st.suggestions.is_empty());
        assert!(
            st.answer
                .as_deref()
                .unwrap()
                .contains("Nothing in this lesson")
        );
        let cmd = respond(&l, 0, "increase bypass");
        st.record(&cmd, Some("bypass = 8.5".into()), &l);
        assert_eq!(st.answer.as_deref(), Some("bypass = 8.5"));
    }

    #[test]
    fn talk_tokenize_fa_en() {
        assert_eq!(
            tokenize("Bypass را ۲٫۵ کن"),
            vec!["bypass", "را", "2.5", "کن"]
        );
        assert_eq!(
            tokenize("set bypass to 8.5"),
            vec!["set", "bypass", "to", "8.5"]
        );
        assert_eq!(tokenize("می‌شود"), vec!["می", "شود"]);
    }

    #[test]
    fn talk_osk_fa_en_layouts_shift_and_lang() {
        // Layouts cover the command alphabets: fa letters + Persian
        // digits, en letters + digits, no duplicate keys per layout.
        for fa in [true, false] {
            let rows = osk_rows(fa);
            let all: Vec<char> = rows.iter().flat_map(|r| r.chars()).collect();
            let mut sorted = all.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(all.len(), sorted.len(), "duplicate OSK key fa={fa}");
            assert!(all.len() >= 36);
        }
        assert!(osk_rows(true)[1].contains('ض') && osk_rows(true)[0].contains('۵'));
        assert!(osk_rows(false)[1].contains('q') && osk_rows(false)[0].contains('5'));
        let l = lesson();
        let mut st = TalkState::new(&l);
        assert!(!st.kb_open);
        st.toggle_kb();
        assert!(st.kb_open);
        // Type a fa command purely by OSK taps, then parse it.
        st.kb_fa = true;
        for c in "چرا".chars() {
            assert!(st.kb_key(c));
        }
        assert_eq!(st.input, "چرا");
        st.clear_input();
        st.kb_toggle_lang();
        assert!(!st.kb_fa && !st.kb_shift);
        st.kb_toggle_shift();
        assert!(st.kb_key('w'));
        assert_eq!(st.input, "W");
        assert!(!st.kb_shift, "shift is one-shot");
        assert!(st.kb_key('h') && st.kb_key('y'));
        assert_eq!(st.input, "Why");
        assert!(st.backspace());
        assert_eq!(st.input, "Wh");
    }
}
