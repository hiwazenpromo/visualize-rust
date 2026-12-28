//! Local learning-state layer (research round 2): FSRS-lite spaced
//! repetition + BKT-lite mastery + per-skill badges + xAPI-shaped local
//! log. Pure Rust, no server; persisted by the shell in localStorage.
//! Streaks/XP/leaderboards deliberately excluded (evidence: extrinsic
//! rewards undermine intrinsic motivation; broken-streak churn).

/// FSRS-lite card: stability (days) + difficulty (1..10).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Card {
    pub stability: f64,
    pub difficulty: f64,
    pub reps: u32,
    pub lapses: u32,
}
impl Default for Card {
    fn default() -> Self {
        Self {
            stability: 1.0,
            difficulty: 5.0,
            reps: 0,
            lapses: 0,
        }
    }
}
impl Card {
    /// Retrievability after `days`: R = (1 + days/(9*S))^-1 (FSRS curve).
    pub fn retrievability(&self, days: f64) -> f64 {
        (1.0 + days.max(0.0) / (9.0 * self.stability.max(0.01))).powf(-1.0)
    }
    /// Interval (days) to reach 90% retrievability.
    pub fn interval_days(&self) -> f64 {
        9.0 * self.stability * (1.0 / 0.9 - 1.0)
    }
    /// Grade 1=again 2=hard 3=good 4=easy. Returns next interval days.
    pub fn review(&mut self, grade: u8, elapsed_days: f64) -> f64 {
        let g = grade.clamp(1, 4) as f64;
        self.reps += 1;
        if grade == 1 {
            self.lapses += 1;
            self.stability = (self.stability * 0.4).max(0.1);
            self.difficulty = (self.difficulty + 1.0).min(10.0);
        } else {
            let r = self.retrievability(elapsed_days);
            let growth = 1.0 + (g - 2.0) * 0.6 + (1.0 - r) * 1.5 - (self.difficulty - 5.0) * 0.05;
            self.stability = (self.stability * growth.max(1.05)).min(3650.0);
            self.difficulty = (self.difficulty + (3.0 - g) * 0.4).clamp(1.0, 10.0);
        }
        self.interval_days()
    }
}

/// BKT-lite mastery probability for one skill.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mastery {
    pub p_known: f64,
}
impl Default for Mastery {
    fn default() -> Self {
        Self { p_known: 0.1 }
    }
}
impl Mastery {
    pub fn observe(&mut self, correct: bool) {
        let (guess, slip, learn) = (0.2, 0.1, 0.15);
        let p = self.p_known.clamp(0.0, 1.0);
        let post = if correct {
            p * (1.0 - slip) / (p * (1.0 - slip) + (1.0 - p) * guess)
        } else {
            p * slip / (p * slip + (1.0 - p) * (1.0 - guess))
        };
        self.p_known = (post + (1.0 - post) * learn).clamp(0.0, 1.0);
    }
    pub fn mastered(&self) -> bool {
        self.p_known >= 0.95
    }
    /// Adaptive difficulty: target ~75% success.
    pub fn next_difficulty(&self) -> u8 {
        if self.p_known < 0.4 {
            1
        } else if self.p_known < 0.75 {
            2
        } else {
            3
        }
    }
}

/// Badge earned when a skill is mastered; named, not points.
pub fn badge_for(skill: &str, m: &Mastery) -> Option<String> {
    m.mastered().then(|| format!("mastered:{skill}"))
}

/// One xAPI-shaped statement (actor-verb-object), local log only.
pub fn xapi_statement(actor: &str, verb: &str, object: &str, success: Option<bool>) -> String {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let result = success
        .map(|s| format!(",\"result\":{{\"success\":{s}}}"))
        .unwrap_or_default();
    format!(
        "{{\"actor\":{{\"name\":\"{}\"}},\"verb\":{{\"id\":\"{}\"}},\"object\":{{\"id\":\"{}\"}}{}}}",
        esc(actor),
        esc(verb),
        esc(object),
        result
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fsrs_interval_grows_and_lapse_shrinks() {
        let mut c = Card::default();
        let i1 = c.review(3, 1.0);
        let i2 = c.review(3, i1);
        assert!(i2 > i1 && i1 > 0.0);
        let before = c.stability;
        c.review(1, i2);
        assert!(c.stability < before && c.lapses == 1);
        assert!((c.retrievability(0.0) - 1.0).abs() < 1e-9);
    }
    #[test]
    fn bkt_mastery_and_badge() {
        let mut m = Mastery::default();
        for _ in 0..12 {
            m.observe(true);
        }
        assert!(m.mastered() && badge_for("pendulum", &m).is_some());
        let mut m2 = Mastery::default();
        m2.observe(false);
        assert!(m2.p_known < 0.5 && m2.next_difficulty() == 1);
    }
    #[test]
    fn xapi_escapes() {
        let s = xapi_statement("a\"b", "completed", "lesson/pendulum", Some(true));
        assert!(s.contains("\\\"") && s.contains("\"success\":true"));
    }
}
