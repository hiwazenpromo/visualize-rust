//! Evidence V2 gates: stricter, fail-closed claim checking.
//!
//! `Lesson::validate` checks shape; this module checks *evidence*:
//!
//! The 28 named gates are registered in [`EVIDENCE_GATES`] and every
//! one is evaluated on every run ([`evaluate_gates`] returns a
//! per-gate pass/warn/fail result with counts, which `visualize
//! check` prints line by line):
//!
//! - claims: present, text/title present and bounded, id format and
//!   uniqueness, duplicate text, encoding sanity;
//! - pinning: pin present and well-formed, excerpt present (strict),
//!   excerpt hash matches the pin, quote length bounded, simulated
//!   numbers declare their assumption, assumptions are substantive,
//!   source URLs are well-formed https, every number in a claim has
//!   a declared origin (pin or simulated assumption);
//! - freshness: refresh date present, valid, not stale, and not
//!   pushed absurdly far out; evidence domain declared;
//! - coverage: every step cites a claim (or marks itself unknown),
//!   every claim is cited, step/callout/challenge references are
//!   backed by claims, claim density and total evidence size stay
//!   inside phone budgets;
//! - contradictions: numeric `key = number` facts agree across claims.
//!
//! Fail-closed: [`check_evidence`] collects *all* violations as named
//! [`EvidenceError`]s and returns `Err` if there is even one. Nothing
//! here reads the clock or the filesystem (viz-core also runs in the
//! phone WASM, where `SystemTime::now` panics): the caller supplies
//! `today` and the excerpt texts (conventionally `.sources/<claim-id>.txt`
//! in the lesson dir; `visualize check` does that wiring).
//!
//! SHA-256 is hand-rolled: viz-core has zero dependencies so the phone
//! WASM stays small, and one hash function does not justify a crate.

use crate::{Claim, Lesson};
use std::collections::BTreeMap;
use std::fmt;

// ------------------------------------------------------------------ SHA-256

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256 of `data` as lowercase hex (FIPS 180-4, no dependencies).
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    // Padding: 0x80, zeros, 64-bit big-endian bit length.
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for block in msg.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(v);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

// ------------------------------------------------------------------ dates

/// A calendar date. Ordered; arithmetic via days-from-civil so freshness
/// checks never depend on a date crate or the system clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl Date {
    /// Strict `YYYY-MM-DD` with real calendar validation (leap years
    /// included). Anything else — slashes, single digits, `2027-02-30`,
    /// trailing junk — is `None`, never a guessed date.
    pub fn parse(s: &str) -> Option<Date> {
        let b = s.as_bytes();
        if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
            return None;
        }
        let num = |from: usize, to: usize| -> Option<i32> {
            let part = &s[from..to];
            if part.bytes().all(|c| c.is_ascii_digit()) {
                part.parse().ok()
            } else {
                None
            }
        };
        let (year, month, day) = (num(0, 4)?, num(5, 7)? as u32, num(8, 10)? as u32);
        if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
            return None;
        }
        Some(Date { year, month, day })
    }

    /// UTC date for a Unix timestamp (seconds). Negative timestamps
    /// (pre-1970) work via Euclidean division.
    pub fn from_unix_seconds(secs: i64) -> Date {
        civil_from_days(secs.div_euclid(86_400))
    }

    pub fn add_days(&self, days: i64) -> Date {
        civil_from_days(days_from_civil(self.year, self.month, self.day) + days)
    }

    /// Signed days from `self` to `other` (positive = other is later).
    pub fn days_until(&self, other: Date) -> i64 {
        days_from_civil(other.year, other.month, other.day)
            - days_from_civil(self.year, self.month, self.day)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Howard Hinnant's days-from-civil (days since 1970-01-01).
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y as i64 - 1 } else { y as i64 };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if m > 2 { m as i64 - 3 } else { m as i64 + 9 };
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> Date {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    Date {
        year: (y + i64::from(month <= 2)) as i32,
        month,
        day,
    }
}

// ------------------------------------------------------------------ errors

/// One evidence violation. Every variant names the claim/step/key at
/// fault so a failing gate tells the author exactly what to fix, and
/// maps to exactly one of the 28 named gates in [`EVIDENCE_GATES`].
#[derive(Debug, Clone, PartialEq)]
pub enum EvidenceError {
    /// No claims at all: a lesson with material content and no evidence.
    NoClaims,
    /// Claim text or source title is empty.
    EmptyClaimField { claim: String, field: &'static str },
    /// Claim text over the evidence-panel bound.
    ClaimTextTooLong { claim: String, chars: usize },
    /// Source title over its bound.
    SourceTitleTooLong { claim: String, chars: usize },
    /// Claim id is not a safe `.sources/<id>.txt` file name.
    BadClaimId { claim: String },
    /// Claim has no excerpt pin (`None`) — draft, not release evidence.
    UnpinnedClaim { claim: String },
    /// Pin is neither 64-hex nor the declared `"simulated"` marker.
    BadPinFormat { claim: String, pin: String },
    /// `"simulated"` pin without a non-empty assumption (number origin).
    SimulatedWithoutAssumption { claim: String },
    /// Assumption present but too short to declare an origin.
    AssumptionTooShort { claim: String },
    /// Strict mode: no excerpt text supplied for a hash-pinned claim.
    ExcerptMissing { claim: String },
    /// Supplied excerpt's SHA-256 does not equal the pin.
    ExcerptHashMismatch {
        claim: String,
        pinned: String,
        actual: String,
    },
    /// Supplied excerpt is too short to be a quote.
    ExcerptTooShort { claim: String, chars: usize },
    /// Supplied excerpt is a book, not a quote.
    ExcerptTooLong { claim: String, chars: usize },
    /// Source URL present but not a well-formed https URL.
    BadSourceUrl { claim: String, url: String },
    /// Claim text contains numbers but declares no origin for them
    /// (neither a hash pin nor simulated + assumption).
    NumericWithoutOrigin { claim: String },
    /// Replacement/control characters in claim text, title,
    /// assumption or excerpt (mojibake / corrupted source).
    BadEncoding { claim: String, field: &'static str },
    /// `refresh_by` absent.
    MissingRefreshDate,
    /// `refresh_by` present but not a real `YYYY-MM-DD` date.
    BadRefreshDate { value: String },
    /// `refresh_by` is before today: sources must be re-checked.
    StaleSources { refresh_by: Date, today: Date },
    /// `refresh_by` pushed more than five years out: freshness in
    /// name only.
    RefreshTooFar { refresh_by: Date, today: Date },
    /// `evidence.domain` absent (subject area drives refresh policy).
    MissingDomain,
    /// `evidence.domain` present but malformed.
    BadDomain { value: String },
    /// Claim never referenced by any step (coverage < 100%).
    UnreferencedClaim { claim: String },
    /// Step references a claim id that does not exist.
    UnknownClaimRef { step: usize, claim: String },
    /// Step has no claims and no explicit `unknown:` marker.
    StepWithoutClaim { step: usize },
    /// Step carries callout accents but cites no claim.
    CalloutWithoutClaim { step: usize },
    /// Challenge exists but the lesson has no claims to back it.
    ChallengeWithoutEvidence,
    /// A number in the challenge prompt appears in no claim text.
    ChallengeNumberUnbacked { number: f64 },
    /// Same claim id used with two different texts.
    DuplicateIdConflict { claim: String },
    /// Same claim id repeated verbatim.
    DuplicateId { claim: String },
    /// Same normalized claim text under two different ids.
    DuplicateText { first: String, second: String },
    /// Same `key = number` fact with two different values.
    NumericConflict {
        key: String,
        first_claim: String,
        first_value: f64,
        second_claim: String,
        second_value: f64,
    },
    /// One step cites more claims than the evidence panel can show.
    TooManyClaimsPerStep { step: usize, count: usize },
    /// More claims than the phone evidence budget allows.
    TooManyClaims { count: usize },
    /// Supplied excerpts total more than the evidence size budget.
    ExcerptsTooLarge { bytes: usize },
}

impl EvidenceError {
    /// Stable gate name for CLI/report output (`evidence-v2/<gate>`).
    /// Every name is registered in [`EVIDENCE_GATES`].
    pub fn gate(&self) -> &'static str {
        match self {
            Self::NoClaims => "claims-present",
            Self::EmptyClaimField { field, .. } => {
                if *field == "text" {
                    "claim-text"
                } else {
                    "source-title"
                }
            }
            Self::ClaimTextTooLong { .. } => "claim-text",
            Self::SourceTitleTooLong { .. } => "source-title",
            Self::BadClaimId { .. } => "claim-id-format",
            Self::UnpinnedClaim { .. } => "pin-present",
            Self::BadPinFormat { .. } => "pin-format",
            Self::SimulatedWithoutAssumption { .. } => "simulated-origin",
            Self::AssumptionTooShort { .. } => "assumption-flag",
            Self::ExcerptMissing { .. } => "excerpt-presence",
            Self::ExcerptHashMismatch { .. } => "excerpt-hash",
            Self::ExcerptTooShort { .. } | Self::ExcerptTooLong { .. } => "quote-length",
            Self::BadSourceUrl { .. } => "source-url",
            Self::NumericWithoutOrigin { .. } => "numeric-origin",
            Self::BadEncoding { .. } => "excerpt-encoding",
            Self::MissingRefreshDate | Self::BadRefreshDate { .. } => "refresh-date",
            Self::StaleSources { .. } => "freshness",
            Self::RefreshTooFar { .. } => "refresh-window",
            Self::MissingDomain | Self::BadDomain { .. } => "domain",
            Self::UnreferencedClaim { .. } => "coverage-claims",
            Self::UnknownClaimRef { .. } => "step-claim-refs",
            Self::StepWithoutClaim { .. } => "coverage-steps",
            Self::CalloutWithoutClaim { .. } => "callout-claim-refs",
            Self::ChallengeWithoutEvidence | Self::ChallengeNumberUnbacked { .. } => {
                "challenge-evidence"
            }
            Self::DuplicateIdConflict { .. } | Self::DuplicateId { .. } => "claim-id-uniqueness",
            Self::DuplicateText { .. } => "duplicate-text",
            Self::NumericConflict { .. } => "contradictions",
            Self::TooManyClaimsPerStep { .. } => "claim-density",
            Self::TooManyClaims { .. } | Self::ExcerptsTooLarge { .. } => "evidence-size",
        }
    }
}

impl fmt::Display for EvidenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoClaims => write!(f, "evidence has no claims"),
            Self::EmptyClaimField { claim, field } => {
                write!(f, "claim '{claim}' has empty {field}")
            }
            Self::ClaimTextTooLong { claim, chars } => write!(
                f,
                "claim '{claim}' text is {chars} chars, over the {MAX_CLAIM_TEXT_CHARS}-char bound"
            ),
            Self::SourceTitleTooLong { claim, chars } => write!(
                f,
                "claim '{claim}' source_title is {chars} chars, over the {MAX_SOURCE_TITLE_CHARS}-char bound"
            ),
            Self::BadClaimId { claim } => write!(
                f,
                "claim id {claim:?} is not a safe .sources file name ([A-Za-z0-9_-], 1-64 chars)"
            ),
            Self::UnpinnedClaim { claim } => {
                write!(f, "claim '{claim}' has no excerpt_sha256 pin (draft)")
            }
            Self::BadPinFormat { claim, pin } => write!(
                f,
                "claim '{claim}' pin {pin:?} is neither 64-hex SHA-256 nor \"simulated\""
            ),
            Self::SimulatedWithoutAssumption { claim } => write!(
                f,
                "claim '{claim}' is pinned \"simulated\" but declares no assumption (number origin)"
            ),
            Self::AssumptionTooShort { claim } => write!(
                f,
                "claim '{claim}' assumption is under {MIN_ASSUMPTION_CHARS} chars — declare the origin properly"
            ),
            Self::ExcerptMissing { claim } => write!(
                f,
                "claim '{claim}' is hash-pinned but no excerpt text was supplied (.sources/{claim}.txt)"
            ),
            Self::ExcerptHashMismatch {
                claim,
                pinned,
                actual,
            } => write!(
                f,
                "claim '{claim}' excerpt hashes to {actual}, pin says {pinned} — excerpt or pin changed"
            ),
            Self::ExcerptTooShort { claim, chars } => write!(
                f,
                "claim '{claim}' excerpt is {chars} chars, under the {MIN_QUOTE_CHARS}-char quote minimum"
            ),
            Self::ExcerptTooLong { claim, chars } => write!(
                f,
                "claim '{claim}' excerpt is {chars} chars, over the {MAX_QUOTE_CHARS}-char quote maximum"
            ),
            Self::BadSourceUrl { claim, url } => write!(
                f,
                "claim '{claim}' source_url {url:?} is not a well-formed https URL"
            ),
            Self::NumericWithoutOrigin { claim } => write!(
                f,
                "claim '{claim}' states numbers with no declared origin (pin it or mark simulated + assumption)"
            ),
            Self::BadEncoding { claim, field } => write!(
                f,
                "claim '{claim}' {field} contains replacement/control characters (mojibake)"
            ),
            Self::MissingRefreshDate => write!(f, "evidence.refresh_by is not set"),
            Self::BadRefreshDate { value } => {
                write!(f, "evidence.refresh_by {value:?} is not a YYYY-MM-DD date")
            }
            Self::StaleSources { refresh_by, today } => write!(
                f,
                "sources stale: refresh_by {refresh_by} is before today {today}"
            ),
            Self::RefreshTooFar { refresh_by, today } => write!(
                f,
                "refresh_by {refresh_by} is more than {MAX_REFRESH_DAYS} days after {today} — freshness in name only"
            ),
            Self::MissingDomain => write!(f, "evidence.domain is not set"),
            Self::BadDomain { value } => {
                write!(f, "evidence.domain {value:?} must be 3-64 plain chars")
            }
            Self::UnreferencedClaim { claim } => {
                write!(f, "claim '{claim}' is not referenced by any step")
            }
            Self::UnknownClaimRef { step, claim } => {
                write!(f, "step {} references unknown claim '{claim}'", step + 1)
            }
            Self::StepWithoutClaim { step } => write!(
                f,
                "step {} has no claim and no explicit unknown: marker",
                step + 1
            ),
            Self::CalloutWithoutClaim { step } => write!(
                f,
                "step {} carries callout accents but cites no claim",
                step + 1
            ),
            Self::ChallengeWithoutEvidence => {
                write!(f, "challenge exists but the lesson has no claims")
            }
            Self::ChallengeNumberUnbacked { number } => write!(
                f,
                "challenge prompt number {number} appears in no claim text"
            ),
            Self::DuplicateIdConflict { claim } => {
                write!(f, "claim id '{claim}' used with two different texts")
            }
            Self::DuplicateId { claim } => write!(f, "claim id '{claim}' repeated"),
            Self::DuplicateText { first, second } => write!(
                f,
                "claims '{first}' and '{second}' have identical normalized text"
            ),
            Self::NumericConflict {
                key,
                first_claim,
                first_value,
                second_claim,
                second_value,
            } => write!(
                f,
                "numeric conflict on '{key}': claim '{first_claim}' says {first_value}, claim '{second_claim}' says {second_value}"
            ),
            Self::TooManyClaimsPerStep { step, count } => write!(
                f,
                "step {} cites {count} claims, over the {MAX_CLAIMS_PER_STEP} evidence-panel bound",
                step + 1
            ),
            Self::TooManyClaims { count } => write!(
                f,
                "{count} claims, over the {MAX_CLAIMS} phone evidence budget"
            ),
            Self::ExcerptsTooLarge { bytes } => write!(
                f,
                "supplied excerpts total {bytes} bytes, over the {MAX_EXCERPT_TOTAL_BYTES}-byte budget"
            ),
        }
    }
}
impl std::error::Error for EvidenceError {}

/// Gate bounds, named once so errors, docs and tests agree.
pub const MAX_CLAIM_TEXT_CHARS: usize = 1000;
pub const MAX_SOURCE_TITLE_CHARS: usize = 200;
pub const MIN_QUOTE_CHARS: usize = 12;
pub const MAX_QUOTE_CHARS: usize = 65_536;
pub const MIN_ASSUMPTION_CHARS: usize = 8;
pub const MAX_REFRESH_DAYS: i64 = 1826; // five years, leap-inclusive
pub const MAX_CLAIMS_PER_STEP: usize = 6;
pub const MAX_CLAIMS: usize = 64;
pub const MAX_EXCERPT_TOTAL_BYTES: usize = 256 * 1024;

/// One registered evidence gate: stable name + what it checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GateSpec {
    pub name: &'static str,
    pub checks: &'static str,
}

/// The 28 evidence gates, in evaluation/report order. Every gate is
/// evaluated on every [`evaluate_gates`] run — a gate with nothing to
/// check reports what it saw (e.g. "0 source urls") instead of being
/// silently skipped.
pub const EVIDENCE_GATES: &[GateSpec] = &[
    GateSpec {
        name: "claims-present",
        checks: "at least one evidence claim exists",
    },
    GateSpec {
        name: "claim-text",
        checks: "claim text non-empty and within the panel bound",
    },
    GateSpec {
        name: "source-title",
        checks: "source title non-empty and bounded",
    },
    GateSpec {
        name: "claim-id-format",
        checks: "claim ids are safe .sources file names",
    },
    GateSpec {
        name: "claim-id-uniqueness",
        checks: "no claim id is repeated",
    },
    GateSpec {
        name: "duplicate-text",
        checks: "no two claims state the same normalized text",
    },
    GateSpec {
        name: "excerpt-encoding",
        checks: "no replacement/control characters in claim fields or excerpts",
    },
    GateSpec {
        name: "pin-present",
        checks: "every claim carries an excerpt pin or simulated marker",
    },
    GateSpec {
        name: "pin-format",
        checks: "pins are 64-hex SHA-256 or \"simulated\"",
    },
    GateSpec {
        name: "excerpt-presence",
        checks: "hash-pinned claims have supplied excerpt text (strict)",
    },
    GateSpec {
        name: "excerpt-hash",
        checks: "supplied excerpts hash to their pins",
    },
    GateSpec {
        name: "quote-length",
        checks: "excerpts are quotes, not fragments or books",
    },
    GateSpec {
        name: "simulated-origin",
        checks: "simulated claims declare an assumption",
    },
    GateSpec {
        name: "assumption-flag",
        checks: "declared assumptions are substantive",
    },
    GateSpec {
        name: "source-url",
        checks: "source URLs, when present, are well-formed https",
    },
    GateSpec {
        name: "numeric-origin",
        checks: "numbers in claim text have a declared origin",
    },
    GateSpec {
        name: "refresh-date",
        checks: "refresh_by present and a real YYYY-MM-DD date",
    },
    GateSpec {
        name: "freshness",
        checks: "refresh_by is not in the past",
    },
    GateSpec {
        name: "refresh-window",
        checks: "refresh_by is not pushed over five years out",
    },
    GateSpec {
        name: "domain",
        checks: "evidence domain declared and well-formed",
    },
    GateSpec {
        name: "coverage-steps",
        checks: "every step cites a claim or marks itself unknown",
    },
    GateSpec {
        name: "coverage-claims",
        checks: "every claim is cited by at least one step",
    },
    GateSpec {
        name: "step-claim-refs",
        checks: "steps reference only existing claim ids",
    },
    GateSpec {
        name: "callout-claim-refs",
        checks: "steps with callout accents cite a claim",
    },
    GateSpec {
        name: "challenge-evidence",
        checks: "challenge prompt numbers appear in claim text",
    },
    GateSpec {
        name: "claim-density",
        checks: "claims cited per step fit the evidence panel",
    },
    GateSpec {
        name: "evidence-size",
        checks: "claim count and excerpt bytes fit phone budgets",
    },
    GateSpec {
        name: "contradictions",
        checks: "numeric key = number facts agree across claims",
    },
];

/// Per-gate outcome. `Fail` means at least one [`EvidenceError`]
/// belongs to the gate; `Warn` is a non-fatal finding (currently:
/// pinned claims without excerpt files in non-strict mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateStatus {
    Pass,
    Warn,
    Fail,
}

impl GateStatus {
    pub fn name(self) -> &'static str {
        match self {
            GateStatus::Pass => "pass",
            GateStatus::Warn => "warn",
            GateStatus::Fail => "fail",
        }
    }
}

/// One gate's evaluated result, with the counts it saw.
#[derive(Debug, Clone, PartialEq)]
pub struct GateResult {
    pub name: &'static str,
    pub status: GateStatus,
    pub detail: String,
}

/// Full gate evaluation: per-gate results (all 28, registry order),
/// every violation, and the counts report. `errors.is_empty()` is
/// the fail-closed pass condition [`check_evidence`] uses.
#[derive(Debug, Clone, PartialEq)]
pub struct GateReport {
    pub results: Vec<GateResult>,
    pub errors: Vec<EvidenceError>,
    pub report: EvidenceReport,
}

impl GateReport {
    pub fn passed(&self) -> usize {
        self.results
            .iter()
            .filter(|r| r.status == GateStatus::Pass)
            .count()
    }
    pub fn failed(&self) -> usize {
        self.results
            .iter()
            .filter(|r| r.status == GateStatus::Fail)
            .count()
    }
    pub fn warned(&self) -> usize {
        self.results
            .iter()
            .filter(|r| r.status == GateStatus::Warn)
            .count()
    }
}

// ------------------------------------------------------------------ check

/// Caller-supplied evidence context: the date to judge freshness
/// against, and excerpt texts keyed by claim id.
#[derive(Debug, Clone)]
pub struct EvidenceInput {
    pub today: Date,
    /// Excerpt text per claim id (conventionally `.sources/<id>.txt`).
    pub excerpts: BTreeMap<String, String>,
    /// Strict mode: a hash-pinned claim with no supplied excerpt is an
    /// error. Non-strict still verifies every excerpt that *is*
    /// supplied (a present-but-wrong excerpt always fails) but only
    /// counts missing ones in the report — for legacy lessons whose
    /// pins predate excerpt files and cannot be re-derived.
    pub require_excerpts: bool,
}

impl EvidenceInput {
    pub fn strict(today: Date, excerpts: BTreeMap<String, String>) -> Self {
        Self {
            today,
            excerpts,
            require_excerpts: true,
        }
    }
}

/// Counts from a passing (or partially passing) evidence check.
#[derive(Debug, Clone, PartialEq)]
pub struct EvidenceReport {
    pub claims: usize,
    pub hash_pinned: usize,
    pub simulated: usize,
    pub excerpts_verified: usize,
    pub excerpts_missing: usize,
    /// Distinct claims cited by at least one step.
    pub referenced_claims: usize,
    pub steps: usize,
    pub steps_with_claims: usize,
    pub steps_marked_unknown: usize,
    pub refresh_by: Option<Date>,
}

impl EvidenceReport {
    /// Claim-to-step coverage in percent (100.0 = every claim cited).
    pub fn claim_coverage_pct(&self, referenced: usize) -> f64 {
        if self.claims == 0 {
            0.0
        } else {
            referenced as f64 * 100.0 / self.claims as f64
        }
    }
}

/// Normalize claim text for duplicate detection: lowercase, Persian
/// digit/letter variants folded, punctuation dropped, whitespace
/// collapsed. Two texts that differ only in these are the same claim.
pub fn normalize_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for c in s.chars() {
        let c = match c {
            'ي' => 'ی',
            'ك' => 'ک',
            '۰'..='۹' => char::from_u32('0' as u32 + c as u32 - '۰' as u32).unwrap_or(c),
            '٠'..='٩' => char::from_u32('0' as u32 + c as u32 - '٠' as u32).unwrap_or(c),
            _ => c,
        };
        if c.is_alphanumeric() {
            for lc in c.to_lowercase() {
                out.push(lc);
            }
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    out.trim_end().to_string()
}

/// Extract `key = number` / `key: number` facts from claim text.
/// Keys start with a letter/underscore (so `1:1` ratios and `12:30`
/// times are not facts); values may be signed decimals with an optional
/// `%`. Persian digits are folded first.
pub fn numeric_facts(text: &str) -> Vec<(String, f64)> {
    let folded: String = text
        .chars()
        .map(|c| match c {
            '۰'..='۹' => char::from_u32('0' as u32 + c as u32 - '۰' as u32).unwrap_or(c),
            '٠'..='٩' => char::from_u32('0' as u32 + c as u32 - '٠' as u32).unwrap_or(c),
            _ => c,
        })
        .collect();
    let chars: Vec<char> = folded.chars().collect();
    let mut facts = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_alphabetic() || chars[i] == '_' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '-')
            {
                i += 1;
            }
            let key: String = chars[start..i].iter().collect::<String>().to_lowercase();
            let mut j = i;
            while j < chars.len() && chars[j] == ' ' {
                j += 1;
            }
            if j < chars.len() && (chars[j] == '=' || chars[j] == ':') {
                // `https://` and `a::b` are not facts.
                if chars.get(j + 1) == Some(&'/') || chars.get(j + 1) == Some(&':') {
                    continue;
                }
                let mut k = j + 1;
                while k < chars.len() && chars[k] == ' ' {
                    k += 1;
                }
                let num_start = k;
                if k < chars.len() && (chars[k] == '-' || chars[k] == '+') {
                    k += 1;
                }
                let mut seen_digit = false;
                let mut seen_dot = false;
                while k < chars.len()
                    && (chars[k].is_ascii_digit() || (chars[k] == '.' && !seen_dot))
                {
                    seen_digit |= chars[k].is_ascii_digit();
                    seen_dot |= chars[k] == '.';
                    k += 1;
                }
                if seen_digit {
                    let raw: String = chars[num_start..k].iter().collect();
                    if let Ok(v) = raw.parse::<f64>() {
                        if v.is_finite() {
                            facts.push((key, v));
                        }
                    }
                    i = k;
                    continue;
                }
            }
        } else {
            i += 1;
        }
    }
    facts
}

fn is_hex_pin(pin: &str) -> bool {
    pin.len() == 64 && pin.bytes().all(|b| b.is_ascii_hexdigit())
}

fn step_marked_unknown(step: &crate::Step) -> bool {
    let hay = format!("{} {}", step.caption, step.narration).to_lowercase();
    hay.contains("unknown:") || hay.contains("نامشخص:")
}

/// Claim ids double as `.sources/<id>.txt` file names: one safe path
/// component, never a traversal.
fn claim_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && !id.starts_with('-')
}

/// Well-formed https URL: scheme, dotted host of plain labels,
/// optional port/path/query, no whitespace or control characters.
/// (No network check — offline by design; form only.)
fn source_url_ok(url: &str) -> bool {
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = match host_port.rsplit_once(':') {
        Some((h, port)) => {
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return false;
            }
            h
        }
        None => host_port,
    };
    host.len() >= 4
        && host.contains('.')
        && !host.starts_with(['.', '-'])
        && !host.ends_with(['.', '-'])
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// Mojibake check: replacement char or control chars (tab/newline/
/// carriage return in excerpts are legitimate).
fn encoding_bad(s: &str) -> bool {
    s.chars()
        .any(|c| c == '\u{fffd}' || (c.is_control() && !matches!(c, '\n' | '\t' | '\r')))
}

/// Every number stated in a text (Persian/Arabic digits folded),
/// e.g. "at 1:1 and 90% throttle, 65%" -> [1, 1, 90, 65]. Used by
/// the numeric-origin and challenge-evidence gates.
pub fn claim_numbers(text: &str) -> Vec<f64> {
    let folded: String = text
        .chars()
        .map(|c| match c {
            '۰'..='۹' => char::from_u32('0' as u32 + c as u32 - '۰' as u32).unwrap_or(c),
            '٠'..='٩' => char::from_u32('0' as u32 + c as u32 - '٠' as u32).unwrap_or(c),
            _ => c,
        })
        .collect();
    let chars: Vec<char> = folded.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            let mut seen_dot = false;
            while i < chars.len() && (chars[i].is_ascii_digit() || (chars[i] == '.' && !seen_dot)) {
                seen_dot |= chars[i] == '.';
                i += 1;
            }
            let raw: String = chars[start..i].iter().collect();
            if let Ok(v) = raw.trim_end_matches('.').parse::<f64>() {
                if v.is_finite() {
                    out.push(v);
                }
            }
        } else {
            i += 1;
        }
    }
    out
}

/// Evaluate all 28 evidence gates over a lesson. Every gate runs and
/// reports what it saw; violations are collected as named
/// [`EvidenceError`]s (fail-closed: any error fails the check).
pub fn evaluate_gates(lesson: &Lesson, input: &EvidenceInput) -> GateReport {
    let claims = &lesson.evidence.claims;
    let mut errors: Vec<EvidenceError> = Vec::new();
    let mut report = EvidenceReport {
        claims: claims.len(),
        hash_pinned: 0,
        simulated: 0,
        excerpts_verified: 0,
        excerpts_missing: 0,
        referenced_claims: 0,
        steps: lesson.steps.len(),
        steps_with_claims: 0,
        steps_marked_unknown: 0,
        refresh_by: None,
    };
    let mut detail: BTreeMap<&'static str, String> = BTreeMap::new();

    // --- claims-present / claim-text / source-title / claim-id-format
    if claims.is_empty() {
        errors.push(EvidenceError::NoClaims);
    }
    detail.insert("claims-present", format!("{} claim(s)", claims.len()));
    let mut longest_text = 0usize;
    let mut longest_title = 0usize;
    for claim in claims {
        longest_text = longest_text.max(claim.text.chars().count());
        longest_title = longest_title.max(claim.source_title.chars().count());
        if claim.text.trim().is_empty() {
            errors.push(EvidenceError::EmptyClaimField {
                claim: claim.id.clone(),
                field: "text",
            });
        } else if claim.text.chars().count() > MAX_CLAIM_TEXT_CHARS {
            errors.push(EvidenceError::ClaimTextTooLong {
                claim: claim.id.clone(),
                chars: claim.text.chars().count(),
            });
        }
        if claim.source_title.trim().is_empty() {
            errors.push(EvidenceError::EmptyClaimField {
                claim: claim.id.clone(),
                field: "source_title",
            });
        } else if claim.source_title.chars().count() > MAX_SOURCE_TITLE_CHARS {
            errors.push(EvidenceError::SourceTitleTooLong {
                claim: claim.id.clone(),
                chars: claim.source_title.chars().count(),
            });
        }
        if !claim_id_ok(&claim.id) {
            errors.push(EvidenceError::BadClaimId {
                claim: claim.id.clone(),
            });
        }
        for (field, value) in [
            ("text", claim.text.as_str()),
            ("source_title", claim.source_title.as_str()),
            ("assumption", claim.assumption.as_deref().unwrap_or("")),
        ] {
            if encoding_bad(value) {
                errors.push(EvidenceError::BadEncoding {
                    claim: claim.id.clone(),
                    field,
                });
            }
        }
        if let Some(excerpt) = input.excerpts.get(&claim.id) {
            if encoding_bad(excerpt) {
                errors.push(EvidenceError::BadEncoding {
                    claim: claim.id.clone(),
                    field: "excerpt",
                });
            }
        }
    }
    detail.insert(
        "claim-text",
        format!("longest claim text {longest_text}/{MAX_CLAIM_TEXT_CHARS} chars"),
    );
    detail.insert(
        "source-title",
        format!("longest source title {longest_title}/{MAX_SOURCE_TITLE_CHARS} chars"),
    );
    detail.insert(
        "claim-id-format",
        format!(
            "{} claim id(s) checked as .sources file names",
            claims.len()
        ),
    );
    detail.insert(
        "excerpt-encoding",
        format!(
            "{} claim field set(s) + {} excerpt(s) scanned for mojibake",
            claims.len(),
            input.excerpts.len()
        ),
    );

    // --- pinning family
    let mut urls = 0usize;
    let mut numeric_claims = 0usize;
    let mut assumptions = 0usize;
    let mut quote_chars: Vec<usize> = Vec::new();
    for claim in claims {
        if let Some(url) = &claim.source_url {
            urls += 1;
            if !source_url_ok(url) {
                errors.push(EvidenceError::BadSourceUrl {
                    claim: claim.id.clone(),
                    url: url.clone(),
                });
            }
        }
        if let Some(assumption) = &claim.assumption {
            assumptions += 1;
            if assumption.trim().chars().count() < MIN_ASSUMPTION_CHARS {
                errors.push(EvidenceError::AssumptionTooShort {
                    claim: claim.id.clone(),
                });
            }
        }
        let has_origin = match &claim.excerpt_sha256 {
            None => {
                errors.push(EvidenceError::UnpinnedClaim {
                    claim: claim.id.clone(),
                });
                false
            }
            Some(pin) if pin == "simulated" => {
                report.simulated += 1;
                let declared = claim
                    .assumption
                    .as_deref()
                    .is_some_and(|a| !a.trim().is_empty());
                if !declared {
                    errors.push(EvidenceError::SimulatedWithoutAssumption {
                        claim: claim.id.clone(),
                    });
                }
                declared
            }
            Some(pin) if is_hex_pin(pin) => {
                report.hash_pinned += 1;
                match input.excerpts.get(&claim.id) {
                    Some(excerpt) => {
                        let chars = excerpt.chars().count();
                        quote_chars.push(chars);
                        if chars < MIN_QUOTE_CHARS {
                            errors.push(EvidenceError::ExcerptTooShort {
                                claim: claim.id.clone(),
                                chars,
                            });
                        } else if chars > MAX_QUOTE_CHARS {
                            errors.push(EvidenceError::ExcerptTooLong {
                                claim: claim.id.clone(),
                                chars,
                            });
                        }
                        let actual = sha256_hex(excerpt.as_bytes());
                        if actual.eq_ignore_ascii_case(pin) {
                            report.excerpts_verified += 1;
                        } else {
                            errors.push(EvidenceError::ExcerptHashMismatch {
                                claim: claim.id.clone(),
                                pinned: pin.to_lowercase(),
                                actual,
                            });
                        }
                    }
                    None => {
                        report.excerpts_missing += 1;
                        if input.require_excerpts {
                            errors.push(EvidenceError::ExcerptMissing {
                                claim: claim.id.clone(),
                            });
                        }
                    }
                }
                true
            }
            Some(pin) => {
                errors.push(EvidenceError::BadPinFormat {
                    claim: claim.id.clone(),
                    pin: pin.clone(),
                });
                false
            }
        };
        if !claim_numbers(&claim.text).is_empty() {
            numeric_claims += 1;
            if !has_origin {
                errors.push(EvidenceError::NumericWithoutOrigin {
                    claim: claim.id.clone(),
                });
            }
        }
    }
    detail.insert(
        "pin-present",
        format!(
            "{} hash-pinned, {} simulated, {} claim(s) total",
            report.hash_pinned,
            report.simulated,
            claims.len()
        ),
    );
    detail.insert(
        "pin-format",
        format!("{} pin(s) checked (64-hex or simulated)", claims.len()),
    );
    detail.insert(
        "excerpt-presence",
        format!(
            "{} excerpt(s) supplied, {} pinned claim(s) without excerpt{}",
            input.excerpts.len(),
            report.excerpts_missing,
            if input.require_excerpts {
                " (strict)"
            } else {
                " (non-strict)"
            }
        ),
    );
    detail.insert(
        "excerpt-hash",
        format!(
            "{} excerpt(s) hash-verified against pins",
            report.excerpts_verified
        ),
    );
    detail.insert(
        "quote-length",
        match (quote_chars.iter().min(), quote_chars.iter().max()) {
            (Some(lo), Some(hi)) => format!(
                "{} quote(s), {lo}-{hi} chars (bound {MIN_QUOTE_CHARS}-{MAX_QUOTE_CHARS})",
                quote_chars.len()
            ),
            _ => "0 quotes supplied".into(),
        },
    );
    detail.insert(
        "simulated-origin",
        format!("{} simulated claim(s)", report.simulated),
    );
    detail.insert(
        "assumption-flag",
        format!("{assumptions} assumption(s) declared"),
    );
    detail.insert(
        "source-url",
        format!("{urls} source url(s) checked as https"),
    );
    detail.insert(
        "numeric-origin",
        format!("{numeric_claims} claim(s) state numbers"),
    );

    // --- freshness family + domain
    match &lesson.evidence.refresh_by {
        None => errors.push(EvidenceError::MissingRefreshDate),
        Some(raw) => match Date::parse(raw) {
            None => errors.push(EvidenceError::BadRefreshDate { value: raw.clone() }),
            Some(date) => {
                report.refresh_by = Some(date);
                if date < input.today {
                    errors.push(EvidenceError::StaleSources {
                        refresh_by: date,
                        today: input.today,
                    });
                }
                if input.today.days_until(date) > MAX_REFRESH_DAYS {
                    errors.push(EvidenceError::RefreshTooFar {
                        refresh_by: date,
                        today: input.today,
                    });
                }
            }
        },
    }
    let refresh_detail = match report.refresh_by {
        Some(d) => format!(
            "refresh_by {d} ({} days from {})",
            input.today.days_until(d),
            input.today
        ),
        None => format!("refresh_by {:?}", lesson.evidence.refresh_by),
    };
    detail.insert("refresh-date", refresh_detail.clone());
    detail.insert("freshness", refresh_detail.clone());
    detail.insert(
        "refresh-window",
        format!("{refresh_detail}, bound {MAX_REFRESH_DAYS} days"),
    );
    match &lesson.evidence.domain {
        None => errors.push(EvidenceError::MissingDomain),
        Some(domain) => {
            let trimmed = domain.trim();
            if !(3..=64).contains(&trimmed.chars().count())
                || trimmed.chars().any(|c| c.is_control())
            {
                errors.push(EvidenceError::BadDomain {
                    value: domain.clone(),
                });
            }
        }
    }
    detail.insert("domain", format!("domain {:?}", lesson.evidence.domain));

    // --- coverage family
    let known: std::collections::BTreeSet<&str> = claims.iter().map(|c| c.id.as_str()).collect();
    let mut referenced: std::collections::BTreeSet<&str> = Default::default();
    let mut max_per_step = 0usize;
    let mut callout_steps = 0usize;
    for (i, step) in lesson.steps.iter().enumerate() {
        max_per_step = max_per_step.max(step.claims.len());
        if step.claims.len() > MAX_CLAIMS_PER_STEP {
            errors.push(EvidenceError::TooManyClaimsPerStep {
                step: i,
                count: step.claims.len(),
            });
        }
        if !step.accents.is_empty() {
            callout_steps += 1;
            if step.claims.is_empty() {
                errors.push(EvidenceError::CalloutWithoutClaim { step: i });
            }
        }
        let mut has_known = false;
        for id in &step.claims {
            if known.contains(id.as_str()) {
                referenced.insert(id.as_str());
                has_known = true;
            } else {
                errors.push(EvidenceError::UnknownClaimRef {
                    step: i,
                    claim: id.clone(),
                });
            }
        }
        if has_known {
            report.steps_with_claims += 1;
        } else if step_marked_unknown(step) {
            report.steps_marked_unknown += 1;
        } else {
            errors.push(EvidenceError::StepWithoutClaim { step: i });
        }
    }
    report.referenced_claims = referenced.len();
    for claim in claims {
        if !referenced.contains(claim.id.as_str()) {
            errors.push(EvidenceError::UnreferencedClaim {
                claim: claim.id.clone(),
            });
        }
    }
    detail.insert(
        "coverage-steps",
        format!(
            "{}/{} steps cite claims, {} marked unknown",
            report.steps_with_claims, report.steps, report.steps_marked_unknown
        ),
    );
    detail.insert(
        "coverage-claims",
        format!(
            "{}/{} claims cited by steps ({:.0}%)",
            report.referenced_claims,
            claims.len(),
            report.claim_coverage_pct(report.referenced_claims)
        ),
    );
    detail.insert(
        "step-claim-refs",
        format!(
            "{} step claim reference(s) resolved",
            lesson.steps.iter().map(|s| s.claims.len()).sum::<usize>()
        ),
    );
    detail.insert(
        "callout-claim-refs",
        format!("{callout_steps} step(s) carry callout accents"),
    );
    detail.insert(
        "claim-density",
        format!("max {max_per_step}/{MAX_CLAIMS_PER_STEP} claims cited by one step"),
    );

    // --- challenge-evidence
    match &lesson.challenge {
        None => {
            detail.insert("challenge-evidence", "no challenge in lesson".into());
        }
        Some(challenge) => {
            if claims.is_empty() {
                errors.push(EvidenceError::ChallengeWithoutEvidence);
            }
            let backed: Vec<f64> = claims.iter().flat_map(|c| claim_numbers(&c.text)).collect();
            let prompt_numbers = claim_numbers(&challenge.prompt);
            for n in &prompt_numbers {
                if !backed.iter().any(|b| (b - n).abs() < 1e-9) {
                    errors.push(EvidenceError::ChallengeNumberUnbacked { number: *n });
                }
            }
            detail.insert(
                "challenge-evidence",
                format!(
                    "{} challenge prompt number(s) checked against {} claim number(s)",
                    prompt_numbers.len(),
                    backed.len()
                ),
            );
        }
    }

    // --- duplicates / contradictions / size
    for (i, a) in claims.iter().enumerate() {
        for b in &claims[i + 1..] {
            if a.id == b.id {
                if normalize_text(&a.text) == normalize_text(&b.text) {
                    errors.push(EvidenceError::DuplicateId {
                        claim: a.id.clone(),
                    });
                } else {
                    errors.push(EvidenceError::DuplicateIdConflict {
                        claim: a.id.clone(),
                    });
                }
            } else if !a.text.trim().is_empty()
                && normalize_text(&a.text) == normalize_text(&b.text)
            {
                errors.push(EvidenceError::DuplicateText {
                    first: a.id.clone(),
                    second: b.id.clone(),
                });
            }
        }
    }
    detail.insert(
        "claim-id-uniqueness",
        format!("{} claim id(s), {} unique", claims.len(), known.len()),
    );
    detail.insert(
        "duplicate-text",
        format!("{} claim text(s) compared pairwise", claims.len()),
    );
    let mut facts: BTreeMap<String, (String, f64)> = BTreeMap::new();
    let mut fact_count = 0usize;
    for claim in claims {
        for (key, value) in numeric_facts(&claim.text) {
            fact_count += 1;
            match facts.get(&key) {
                None => {
                    facts.insert(key, (claim.id.clone(), value));
                }
                Some((first_claim, first_value)) => {
                    if (first_value - value).abs() > 1e-9 {
                        errors.push(EvidenceError::NumericConflict {
                            key: key.clone(),
                            first_claim: first_claim.clone(),
                            first_value: *first_value,
                            second_claim: claim.id.clone(),
                            second_value: value,
                        });
                    }
                }
            }
        }
    }
    detail.insert(
        "contradictions",
        format!("{fact_count} numeric fact(s) over {} key(s)", facts.len()),
    );
    if claims.len() > MAX_CLAIMS {
        errors.push(EvidenceError::TooManyClaims {
            count: claims.len(),
        });
    }
    let excerpt_bytes: usize = input.excerpts.values().map(|e| e.len()).sum();
    if excerpt_bytes > MAX_EXCERPT_TOTAL_BYTES {
        errors.push(EvidenceError::ExcerptsTooLarge {
            bytes: excerpt_bytes,
        });
    }
    detail.insert(
        "evidence-size",
        format!(
            "{}/{} claims, {excerpt_bytes}/{MAX_EXCERPT_TOTAL_BYTES} excerpt bytes",
            claims.len(),
            MAX_CLAIMS
        ),
    );

    // --- assemble per-gate results in registry order
    let results = EVIDENCE_GATES
        .iter()
        .map(|spec| {
            let gate_errors: Vec<&EvidenceError> =
                errors.iter().filter(|e| e.gate() == spec.name).collect();
            let status = if !gate_errors.is_empty() {
                GateStatus::Fail
            } else if spec.name == "excerpt-presence"
                && !input.require_excerpts
                && report.excerpts_missing > 0
            {
                GateStatus::Warn
            } else {
                GateStatus::Pass
            };
            let base = detail
                .get(spec.name)
                .cloned()
                .unwrap_or_else(|| spec.checks.to_string());
            let detail = if gate_errors.is_empty() {
                base
            } else {
                format!(
                    "{base}; {}",
                    gate_errors
                        .iter()
                        .map(|e| e.to_string())
                        .collect::<Vec<_>>()
                        .join("; ")
                )
            };
            GateResult {
                name: spec.name,
                status,
                detail,
            }
        })
        .collect();
    GateReport {
        results,
        errors,
        report,
    }
}

/// Run all evidence gates over a lesson. Fail-closed: any violation
/// is an `Err` with every violation named; `Ok` carries the report.
/// Use [`evaluate_gates`] when per-gate results are needed.
pub fn check_evidence(
    lesson: &Lesson,
    input: &EvidenceInput,
) -> Result<EvidenceReport, Vec<EvidenceError>> {
    let gates = evaluate_gates(lesson, input);
    if gates.errors.is_empty() {
        Ok(gates.report)
    } else {
        Err(gates.errors)
    }
}

/// Convenience: pin for an excerpt text (what authors store in
/// `excerpt_sha256` when saving `.sources/<claim-id>.txt`).
pub fn pin_for_excerpt(excerpt: &str) -> String {
    sha256_hex(excerpt.as_bytes())
}

impl Claim {
    /// True when this claim declares a simulated number origin
    /// (`"simulated"` pin + assumption) instead of a sourced excerpt.
    pub fn is_simulated(&self) -> bool {
        self.excerpt_sha256.as_deref() == Some("simulated")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Control, Engine, Evidence, Mode, Step};

    fn claim(id: &str, text: &str, excerpt: Option<&str>) -> Claim {
        Claim {
            id: id.into(),
            text: text.into(),
            source_title: "Primary source".into(),
            source_url: None,
            excerpt_sha256: excerpt.map(pin_for_excerpt),
            assumption: None,
        }
    }

    fn fixture() -> (Lesson, BTreeMap<String, String>) {
        let excerpts: BTreeMap<String, String> = [
            (
                "c1".to_string(),
                "bypass ratio compares the two streams".to_string(),
            ),
            (
                "c2".to_string(),
                "capacity = 4 entries in the teaching trace".to_string(),
            ),
        ]
        .into();
        let step = |i: usize, claims: Vec<&str>| Step {
            title: format!("Step {}", i + 1),
            caption: "caption".into(),
            narration: "narration".into(),
            focus: vec![],
            accents: vec![],
            sim: Default::default(),
            claims: claims.into_iter().map(String::from).collect(),
            level_captions: Default::default(),
        };
        let lesson = Lesson {
            slug: "demo".into(),
            lang: "en".into(),
            topic: "demo".into(),
            about: String::new(),
            engine: Engine::Diagram,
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
            steps: vec![
                step(0, vec!["c1"]),
                step(1, vec!["c2"]),
                step(2, vec!["c1", "c2"]),
                step(3, vec!["c1"]),
                step(4, vec!["c2"]),
            ],
            telemetry: vec![],
            challenge: None,
            evidence: Evidence {
                claims: vec![
                    claim(
                        "c1",
                        "Bypass ratio compares the streams.",
                        Some(&excerpts["c1"]),
                    ),
                    claim(
                        "c2",
                        "The teaching trace uses capacity = 4.",
                        Some(&excerpts["c2"]),
                    ),
                ],
                refresh_by: Some("2027-06-01".into()),
                domain: Some("turbofan".into()),
            },
            pedagogy: Default::default(),
            graph: None,
        };
        (lesson, excerpts)
    }

    fn today() -> Date {
        Date::parse("2026-12-27").unwrap()
    }

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // NIST 56-byte vector (padding crosses into a second block).
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // Persian UTF-8 bytes hash stably (excerpt files are UTF-8).
        assert_eq!(sha256_hex("ظرفیت".as_bytes()).len(), 64);
    }

    #[test]
    fn date_parse_and_arithmetic() {
        assert_eq!(Date::parse("2027-02-29"), None, "2027 is not a leap year");
        assert!(Date::parse("2028-02-29").is_some());
        assert_eq!(Date::parse("2027-2-9"), None);
        assert_eq!(Date::parse("2027/02/09"), None);
        assert_eq!(Date::parse("2027-13-01"), None);
        assert_eq!(Date::from_unix_seconds(0).to_string(), "1970-01-01");
        assert_eq!(Date::from_unix_seconds(-86_400).to_string(), "1969-12-31");
        // 2026-12-27T00:00:00Z
        assert_eq!(
            Date::from_unix_seconds(1_798_329_600).to_string(),
            "2026-12-27"
        );
        assert_eq!(today().add_days(90).to_string(), "2027-03-27");
        assert_eq!(today().days_until(Date::parse("2027-01-27").unwrap()), 31);
    }

    #[test]
    fn evidence_all_gates_pass() {
        let (lesson, excerpts) = fixture();
        let report = check_evidence(&lesson, &EvidenceInput::strict(today(), excerpts))
            .expect("clean lesson passes");
        assert_eq!(report.claims, 2);
        assert_eq!(report.excerpts_verified, 2);
        assert_eq!(report.steps_with_claims, 5);
        assert_eq!(report.claim_coverage_pct(2), 100.0);
    }

    #[test]
    fn evidence_hash_pinning_fails_closed() {
        let (mut lesson, excerpts) = fixture();
        // Tampered excerpt text no longer matches the pin.
        let mut bad = excerpts.clone();
        bad.insert("c1".into(), "rewritten excerpt".into());
        let errs = check_evidence(&lesson, &EvidenceInput::strict(today(), bad)).unwrap_err();
        assert!(
            matches!(errs[0], EvidenceError::ExcerptHashMismatch { .. }),
            "{errs:?}"
        );
        assert_eq!(errs[0].gate(), "excerpt-hash");
        // Strict mode: missing excerpt file is an error.
        let errs =
            check_evidence(&lesson, &EvidenceInput::strict(today(), BTreeMap::new())).unwrap_err();
        assert_eq!(
            errs.iter()
                .filter(|e| matches!(e, EvidenceError::ExcerptMissing { .. }))
                .count(),
            2
        );
        // Non-strict: missing counted, not fatal; present-but-wrong still fatal.
        let lax = EvidenceInput {
            today: today(),
            excerpts: BTreeMap::new(),
            require_excerpts: false,
        };
        let report = check_evidence(&lesson, &lax).expect("lax passes without excerpt files");
        assert_eq!(report.excerpts_missing, 2);
        // Unpinned and malformed pins.
        lesson.evidence.claims[0].excerpt_sha256 = None;
        lesson.evidence.claims[1].excerpt_sha256 = Some("not-a-hash".into());
        let errs = check_evidence(&lesson, &EvidenceInput::strict(today(), excerpts)).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| matches!(e, EvidenceError::UnpinnedClaim { .. }))
        );
        assert!(
            errs.iter()
                .any(|e| matches!(e, EvidenceError::BadPinFormat { .. }))
        );
    }

    #[test]
    fn evidence_simulated_needs_assumption() {
        let (mut lesson, excerpts) = fixture();
        lesson.evidence.claims[0].excerpt_sha256 = Some("simulated".into());
        let errs =
            check_evidence(&lesson, &EvidenceInput::strict(today(), excerpts.clone())).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| matches!(e, EvidenceError::SimulatedWithoutAssumption { .. }))
        );
        lesson.evidence.claims[0].assumption = Some("teaching curve, illustrative".into());
        let report = check_evidence(&lesson, &EvidenceInput::strict(today(), excerpts))
            .expect("declared simulated origin passes");
        assert_eq!(report.simulated, 1);
    }

    #[test]
    fn evidence_freshness_gate() {
        let (mut lesson, excerpts) = fixture();
        lesson.evidence.refresh_by = Some("2026-12-26".into()); // yesterday
        let errs =
            check_evidence(&lesson, &EvidenceInput::strict(today(), excerpts.clone())).unwrap_err();
        assert!(
            matches!(errs[0], EvidenceError::StaleSources { .. }),
            "{errs:?}"
        );
        assert_eq!(errs[0].gate(), "freshness");
        lesson.evidence.refresh_by = Some("next spring".into());
        let errs =
            check_evidence(&lesson, &EvidenceInput::strict(today(), excerpts.clone())).unwrap_err();
        assert!(matches!(errs[0], EvidenceError::BadRefreshDate { .. }));
        lesson.evidence.refresh_by = None;
        let errs = check_evidence(&lesson, &EvidenceInput::strict(today(), excerpts)).unwrap_err();
        assert!(matches!(errs[0], EvidenceError::MissingRefreshDate));
        // Refresh-by today is still fresh (not past).
        let (mut lesson, excerpts) = fixture();
        lesson.evidence.refresh_by = Some("2026-12-27".into());
        assert!(check_evidence(&lesson, &EvidenceInput::strict(today(), excerpts)).is_ok());
    }

    #[test]
    fn evidence_coverage_gate() {
        let (mut lesson, excerpts) = fixture();
        // Unreferenced claim + step without claim + unknown reference.
        lesson
            .evidence
            .claims
            .push(claim("c3", "Orphan claim.", Some("orphan excerpt")));
        let mut ex = excerpts.clone();
        ex.insert("c3".into(), "orphan excerpt".into());
        lesson.steps[0].claims = vec![];
        lesson.steps[1].claims = vec!["ghost".into()];
        let errs = check_evidence(&lesson, &EvidenceInput::strict(today(), ex)).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| matches!(e, EvidenceError::UnreferencedClaim { claim } if claim == "c3")),
            "{errs:?}"
        );
        assert!(
            errs.iter()
                .any(|e| matches!(e, EvidenceError::StepWithoutClaim { step: 0 }))
        );
        assert!(
            errs.iter()
                .any(|e| matches!(e, EvidenceError::UnknownClaimRef { step: 1, .. }))
        );
        assert!(
            errs.iter()
                .all(|e| e.gate().starts_with("coverage") || e.gate() == "step-claim-refs")
        );
        // Explicit unknown marker satisfies a step with no claim.
        let (mut lesson, excerpts) = fixture();
        lesson.steps[0].claims = vec![];
        lesson.steps[0].caption = "unknown: no primary source for this beat yet".into();
        lesson.steps[2].claims = vec!["c1".into(), "c2".into()]; // keep c1 referenced
        let report = check_evidence(&lesson, &EvidenceInput::strict(today(), excerpts))
            .expect("explicit unknown passes");
        assert_eq!(report.steps_marked_unknown, 1);
    }

    #[test]
    fn evidence_duplicate_and_contradiction_gate() {
        let (mut lesson, excerpts) = fixture();
        // Same id, different text.
        let mut dup = lesson.evidence.claims[0].clone();
        dup.text = "A different statement entirely.".into();
        lesson.evidence.claims.push(dup);
        let errs =
            check_evidence(&lesson, &EvidenceInput::strict(today(), excerpts.clone())).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| matches!(e, EvidenceError::DuplicateIdConflict { .. })),
            "{errs:?}"
        );
        // Same normalized text, different id (case/punctuation folded).
        let (mut lesson, excerpts) = fixture();
        let mut copy = lesson.evidence.claims[0].clone();
        copy.id = "c9".into();
        copy.text = "bypass ratio compares the streams".into();
        lesson.evidence.claims.push(copy);
        lesson.steps[0].claims.push("c9".into());
        let mut ex = excerpts.clone();
        ex.insert("c9".into(), excerpts["c1"].clone());
        let errs = check_evidence(&lesson, &EvidenceInput::strict(today(), ex)).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| matches!(e, EvidenceError::DuplicateText { .. })),
            "{errs:?}"
        );
        // Numeric conflict on the same key; agreeing values pass.
        let (mut lesson, excerpts) = fixture();
        lesson.evidence.claims[0].text = "The trace uses capacity = 8 here.".into();
        let errs = check_evidence(&lesson, &EvidenceInput::strict(today(), excerpts)).unwrap_err();
        assert!(
            errs.iter().any(
                |e| matches!(e, EvidenceError::NumericConflict { key, .. } if key == "capacity")
            ),
            "{errs:?}"
        );
    }

    #[test]
    fn numeric_facts_extraction() {
        assert_eq!(
            numeric_facts("capacity = 4, hitRate: 70%"),
            vec![("capacity".into(), 4.0), ("hitrate".into(), 70.0)]
        );
        assert_eq!(
            numeric_facts("ظرفیت capacity = ۴"),
            vec![("capacity".into(), 4.0)]
        );
        assert!(numeric_facts("ratio 1:1 at 12:30, see https://example.com").is_empty());
        assert_eq!(numeric_facts("delta = -2.5"), vec![("delta".into(), -2.5)]);
    }

    #[test]
    fn twenty_eight_named_gates_all_evaluated() {
        assert_eq!(EVIDENCE_GATES.len(), 28);
        let names: std::collections::BTreeSet<&str> =
            EVIDENCE_GATES.iter().map(|g| g.name).collect();
        assert_eq!(names.len(), 28, "gate names unique");
        let (lesson, excerpts) = fixture();
        let gates = evaluate_gates(&lesson, &EvidenceInput::strict(today(), excerpts));
        assert_eq!(gates.results.len(), 28);
        assert_eq!(gates.passed(), 28, "{:?}", gates.results);
        assert!(gates.errors.is_empty());
        // Registry order is report order; every detail carries counts.
        for (spec, result) in EVIDENCE_GATES.iter().zip(&gates.results) {
            assert_eq!(spec.name, result.name);
            assert!(!result.detail.is_empty(), "{}", spec.name);
        }
        // Non-strict missing excerpts: warn, not fail, no error.
        let (lesson, _) = fixture();
        let lax = EvidenceInput {
            today: today(),
            excerpts: BTreeMap::new(),
            require_excerpts: false,
        };
        let gates = evaluate_gates(&lesson, &lax);
        assert!(gates.errors.is_empty());
        assert_eq!(gates.warned(), 1);
        assert_eq!(
            gates
                .results
                .iter()
                .find(|r| r.name == "excerpt-presence")
                .unwrap()
                .status,
            GateStatus::Warn
        );
    }

    #[test]
    fn new_gates_each_fail_closed() {
        // One mutation per new gate; each must produce that gate's error.
        type Mutate = Box<dyn Fn(&mut Lesson, &mut BTreeMap<String, String>)>;
        let cases: Vec<(&str, Mutate)> = vec![
            ("domain", Box::new(|l, _| l.evidence.domain = None)),
            (
                "domain",
                Box::new(|l, _| l.evidence.domain = Some("x".into())),
            ),
            (
                "refresh-window",
                Box::new(|l, _| l.evidence.refresh_by = Some("2040-01-01".into())),
            ),
            (
                "source-url",
                Box::new(|l, _| {
                    l.evidence.claims[0].source_url = Some("http://example.com/x".into())
                }),
            ),
            (
                "claim-id-format",
                Box::new(|l, _| l.evidence.claims[0].id = "../evil".into()),
            ),
            (
                "assumption-flag",
                Box::new(|l, _| l.evidence.claims[0].assumption = Some("dunno".into())),
            ),
            (
                "numeric-origin",
                Box::new(|l, _| {
                    l.evidence.claims[0].excerpt_sha256 = None;
                    l.evidence.claims[0].text = "The fan makes 80% of thrust.".into();
                }),
            ),
            (
                "quote-length",
                Box::new(|l, ex| {
                    ex.insert("c1".into(), "short".into());
                    l.evidence.claims[0].excerpt_sha256 = Some(pin_for_excerpt("short"));
                }),
            ),
            (
                "callout-claim-refs",
                Box::new(|l, _| {
                    l.steps[0].accents = vec!["fan".into()];
                    l.steps[0].claims = vec![];
                    l.steps[0].caption = "unknown: pending".into();
                }),
            ),
            (
                "challenge-evidence",
                Box::new(|l, _| {
                    l.challenge = Some(crate::Challenge {
                        prompt: "Reach 99% today".into(),
                        output_key: "value".into(),
                        target_min: 99.0,
                        target_max: 100.0,
                    });
                }),
            ),
            (
                "claim-density",
                Box::new(|l, _| {
                    l.steps[0].claims = vec!["c1".into(); MAX_CLAIMS_PER_STEP + 1];
                }),
            ),
            (
                "excerpt-encoding",
                Box::new(|l, _| {
                    l.evidence.claims[0].text = "broken \u{fffd} text".into();
                }),
            ),
            (
                "claim-text",
                Box::new(|l, _| {
                    l.evidence.claims[0].text = "x".repeat(MAX_CLAIM_TEXT_CHARS + 1);
                }),
            ),
        ];
        for (gate, mutate) in cases {
            let (mut lesson, mut excerpts) = fixture();
            mutate(&mut lesson, &mut excerpts);
            let gates = evaluate_gates(&lesson, &EvidenceInput::strict(today(), excerpts));
            assert!(
                gates.errors.iter().any(|e| e.gate() == gate),
                "gate {gate} did not fire: {:?}",
                gates.errors
            );
            assert_eq!(
                gates
                    .results
                    .iter()
                    .find(|r| r.name == gate)
                    .unwrap()
                    .status,
                GateStatus::Fail,
                "gate {gate} status"
            );
        }
        // Challenge numbers backed by claim text pass.
        let (mut lesson, excerpts) = fixture();
        lesson.challenge = Some(crate::Challenge {
            prompt: "Use capacity 4 entries".into(),
            output_key: "value".into(),
            target_min: 4.0,
            target_max: 4.0,
        });
        assert!(check_evidence(&lesson, &EvidenceInput::strict(today(), excerpts)).is_ok());
        assert_eq!(claim_numbers("at 1:1 and ۹۰%"), vec![1.0, 1.0, 90.0]);
    }
}
