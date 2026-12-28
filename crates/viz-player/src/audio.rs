#![allow(clippy::doc_lazy_continuation)]
//! audio — embedded recorded-voice playback core (pure Rust, no deps).
//!
//! Recorded narration tracks are generated offline by
//! `visualize voice <lesson-dir>` (viz-cli::voice: deterministic formant
//! TTS, 16 kHz or 8 kHz mono WAV per step + `voice/manifest.json`).
//! This module is the player side of that contract:
//!
//! - [`decode_wav`]: RIFF/WAV decode (PCM16, PCM8, float32; mono or
//!   stereo downmix) into `f32` samples, with hard caps so a hostile or
//!   corrupt embedded payload cannot allocate unbounded memory.
//! - [`VoicePlayer`]: step-synced track selection state machine
//!   (play step / pause / resume / next / stop / tick). It owns no
//!   audio device; it returns [`AudioEffect`]s for the host layer to
//!   execute, which keeps it unit-testable natively and identical on
//!   WASM.
//! - Budget accounting: raw bytes, total duration, and an embedded-size
//!   estimate checked against the per-lesson audio budget inside the
//!   1.5 MB phone file budget. The embedded payload format is G.711
//!   mu-law 8-bit mono ([`mulaw_encode`]/[`mulaw_decode`]) + raw
//!   deflate + base64: PCM16 WAV deflates to only ~0.72x and cannot
//!   fit a full lesson's narration in the budget, while mu-law at
//!   8 kHz deflates to ~0.35x of the 16 kHz WAV size. The WAV tracks
//!   on disk remain the archival/editable form; mu-law is only the
//!   in-file embedding.
//!
//! Honest quality boundary: the recorded tracks are an intelligible
//! robotic formant voice, NOT Kokoro/neural quality. Their value is
//! guaranteed offline coverage (including fa-IR on phones with no
//! Persian device voice). Device `SpeechSynthesis` (viz-web
//! `voice_sync`) remains the quality path where a matching device
//! voice exists; recorded tracks are the fallback that always works.
//!
//! # WebAudio integration (round 76, wired)
//!
//! Pre-rendered Opus tracks travel inside the single file:
//! `visualize build` reads validated `voice/step-N.opus` tracks,
//! [`pack_opus_payload`] frames them, viz-compiler embeds the payload
//! base85 (`#viz-voice`) inside the package seal, and viz-web decodes
//! the current step with the browser's native decoder
//! (`AudioContext.decodeAudioData` via web-sys, no hand-written JS),
//! playing it through a one-shot `AudioBufferSourceNode`. Any decode
//! failure (e.g. a Safari container caveat) falls back to device
//! SpeechSynthesis for that lesson; formant tracks remain the offline
//! archival form. The AudioContext is created/resumed from the
//! playing state that follows the learner's Play tap (autoplay
//! policy). Timbre quality is the owner ear test, never claimed here.

use std::fmt;

/// Hard cap on decoded samples per track (10 min at 48 kHz). Lesson
/// narration is seconds per step; anything near this is corrupt.
pub const MAX_SAMPLES: usize = 48_000 * 600;
/// Hard cap on WAV payload bytes accepted by [`decode_wav`].
pub const MAX_WAV_BYTES: usize = 64 * 1024 * 1024;
/// Default per-lesson embedded-audio budget: 350 KB of the 1.5 MB
/// phone file, leaving the rest for WASM + manifest + font pack.
pub const DEFAULT_AUDIO_BUDGET_BYTES: usize = 350 * 1024;

/// One decoded narration track: mono `f32` samples in [-1, 1].
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub sample_rate: u32,
    pub samples: Vec<f32>,
    /// Source WAV byte length (budget accounting uses source bytes,
    /// not the decoded f32 footprint).
    pub source_bytes: usize,
}

impl Track {
    pub fn duration_ms(&self) -> u32 {
        if self.sample_rate == 0 {
            return 0;
        }
        (self.samples.len() as u64 * 1000 / self.sample_rate as u64) as u32
    }

    pub fn peak(&self) -> f32 {
        self.samples.iter().fold(0.0f32, |m, s| m.max(s.abs()))
    }

    pub fn rms(&self) -> f32 {
        if self.samples.is_empty() {
            return 0.0;
        }
        let sum: f64 = self.samples.iter().map(|s| (*s as f64).powi(2)).sum();
        (sum / self.samples.len() as f64).sqrt() as f32
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioError {
    TooLarge {
        bytes: usize,
        cap: usize,
    },
    NotRiff,
    Truncated(&'static str),
    MissingChunk(&'static str),
    UnsupportedFormat {
        format: u16,
        bits: u16,
        channels: u16,
    },
    BadSampleRate(u32),
    TooManySamples {
        samples: usize,
        cap: usize,
    },
    NoTrack {
        step: usize,
    },
    InvalidOpus(&'static str),
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AudioError::TooLarge { bytes, cap } => {
                write!(f, "wav payload {bytes} bytes over {cap}-byte cap")
            }
            AudioError::NotRiff => write!(f, "not a RIFF/WAVE file"),
            AudioError::Truncated(what) => write!(f, "truncated wav: {what}"),
            AudioError::MissingChunk(name) => write!(f, "wav missing '{name}' chunk"),
            AudioError::UnsupportedFormat {
                format,
                bits,
                channels,
            } => write!(
                f,
                "unsupported wav format {format}, {bits} bits, {channels} channels \
                 (want PCM16/PCM8/float32, mono or stereo)"
            ),
            AudioError::BadSampleRate(rate) => write!(f, "bad wav sample rate {rate}"),
            AudioError::TooManySamples { samples, cap } => {
                write!(f, "wav decodes to {samples} samples, over {cap} cap")
            }
            AudioError::NoTrack { step } => write!(f, "no recorded track for step {step}"),
            AudioError::InvalidOpus(what) => write!(f, "invalid Ogg Opus track: {what}"),
        }
    }
}

impl std::error::Error for AudioError {}

fn u16le(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}
fn u32le(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

/// Decode a RIFF/WAVE byte string into a mono [`Track`].
///
/// Accepts PCM16 (the `visualize voice` output), PCM8 and IEEE
/// float32, mono or stereo (downmixed). Unknown chunks (`LIST`,
/// `fact`, `bext`, ...) are skipped honoring RIFF word alignment.
/// Never panics on hostile input; every length is checked before use.
pub fn decode_wav(bytes: &[u8]) -> Result<Track, AudioError> {
    if bytes.len() > MAX_WAV_BYTES {
        return Err(AudioError::TooLarge {
            bytes: bytes.len(),
            cap: MAX_WAV_BYTES,
        });
    }
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(AudioError::NotRiff);
    }
    let mut fmt: Option<(u16, u16, u32, u16)> = None; // format, channels, rate, bits
    let mut data: Option<&[u8]> = None;
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32le(&bytes[pos + 4..pos + 8]) as usize;
        let start = pos + 8;
        let end = start
            .checked_add(size)
            .filter(|e| *e <= bytes.len())
            .ok_or(AudioError::Truncated("chunk overruns file"))?;
        match id {
            b"fmt " => {
                if size < 16 {
                    return Err(AudioError::Truncated("fmt chunk under 16 bytes"));
                }
                let c = &bytes[start..end];
                fmt = Some((
                    u16le(&c[0..2]),
                    u16le(&c[2..4]),
                    u32le(&c[4..8]),
                    u16le(&c[14..16]),
                ));
            }
            b"data" => data = Some(&bytes[start..end]),
            _ => {}
        }
        // RIFF chunks are word-aligned: odd sizes carry one pad byte.
        pos = end + (size & 1);
    }
    let (format, channels, sample_rate, bits) = fmt.ok_or(AudioError::MissingChunk("fmt "))?;
    let data = data.ok_or(AudioError::MissingChunk("data"))?;
    if !(4_000..=192_000).contains(&sample_rate) {
        return Err(AudioError::BadSampleRate(sample_rate));
    }
    if channels == 0 || channels > 2 {
        return Err(AudioError::UnsupportedFormat {
            format,
            bits,
            channels,
        });
    }
    let bytes_per_sample = match (format, bits) {
        (1, 16) => 2usize,
        (1, 8) => 1,
        (3, 32) => 4,
        _ => {
            return Err(AudioError::UnsupportedFormat {
                format,
                bits,
                channels,
            });
        }
    };
    let frame = bytes_per_sample * channels as usize;
    let frames = data.len() / frame;
    if frames > MAX_SAMPLES {
        return Err(AudioError::TooManySamples {
            samples: frames,
            cap: MAX_SAMPLES,
        });
    }
    let mut samples = Vec::with_capacity(frames);
    for i in 0..frames {
        let mut acc = 0.0f32;
        for ch in 0..channels as usize {
            let off = i * frame + ch * bytes_per_sample;
            let v = match (format, bits) {
                (1, 16) => i16::from_le_bytes([data[off], data[off + 1]]) as f32 / 32768.0,
                (1, 8) => (data[off] as f32 - 128.0) / 128.0,
                _ => f32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
                    .clamp(-1.0, 1.0),
            };
            acc += v;
        }
        samples.push(acc / channels as f32);
    }
    Ok(Track {
        sample_rate,
        samples,
        source_bytes: bytes.len(),
    })
}

/// Estimate the raw-deflate size of `data` without a compression
/// dependency: greedy LZ77 (32 KiB window, hash chains) tokenization,
/// then symbol-frequency entropy for literals / match lengths /
/// distances, plus a 5% safety factor and stream overhead. This is
/// the number the audio budget is enforced against; it tracks real
/// deflate (miniz level 10, as viz-compiler embeds the WASM) closely
/// enough for a budget gate, and errs on the large side.
pub fn deflate_estimate_bytes(data: &[u8]) -> usize {
    if data.is_empty() {
        return 2; // empty stored/fixed block
    }
    const WINDOW: usize = 32_768;
    const MAX_MATCH: usize = 258;
    const HASH_BITS: u32 = 15;
    const HASH_SIZE: usize = 1 << HASH_BITS;
    let hash3 = |i: usize| -> usize {
        let v = (data[i] as u32) << 16 | (data[i + 1] as u32) << 8 | data[i + 2] as u32;
        ((v.wrapping_mul(0x9E37_79B1)) >> (32 - HASH_BITS)) as usize & (HASH_SIZE - 1)
    };
    let mut head = vec![usize::MAX; HASH_SIZE];
    let mut prev = vec![usize::MAX; data.len()];
    let mut lit_freq = [0u64; 256];
    let mut len_freq = [0u64; 29]; // deflate length-code buckets (approx)
    let mut dist_freq = [0u64; 30];
    let mut extra_bits: u64 = 0;
    let mut tokens: u64 = 0;

    let len_bucket = |len: usize| -> (usize, u32) {
        // (bucket, extra bits) per RFC 1951 length codes 257..285.
        const BASE: [usize; 29] = [
            3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99,
            115, 131, 163, 195, 227, 258,
        ];
        const EXTRA: [u32; 29] = [
            0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
        ];
        let mut b = 0;
        while b + 1 < 29 && BASE[b + 1] <= len {
            b += 1;
        }
        (b, EXTRA[b])
    };
    let dist_bucket = |dist: usize| -> (usize, u32) {
        const BASE: [usize; 30] = [
            1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025,
            1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
        ];
        const EXTRA: [u32; 30] = [
            0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12,
            12, 13, 13,
        ];
        let mut b = 0;
        while b + 1 < 30 && BASE[b + 1] <= dist {
            b += 1;
        }
        (b, EXTRA[b])
    };

    let mut i = 0usize;
    while i < data.len() {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        if i + 2 < data.len() {
            let h = hash3(i);
            let mut cand = head[h];
            let mut tries = 0;
            while cand != usize::MAX && i - cand <= WINDOW && tries < 32 {
                let max_len = MAX_MATCH.min(data.len() - i);
                let mut len = 0;
                while len < max_len && data[cand + len] == data[i + len] {
                    len += 1;
                }
                if len > best_len {
                    best_len = len;
                    best_dist = i - cand;
                    if len >= MAX_MATCH {
                        break;
                    }
                }
                cand = prev[cand];
                tries += 1;
            }
        }
        if best_len >= 3 {
            let (lb, le) = len_bucket(best_len);
            let (db, de) = dist_bucket(best_dist);
            len_freq[lb] += 1;
            dist_freq[db] += 1;
            extra_bits += (le + de) as u64;
            // Index every position the match covers (bounded work:
            // matches are long exactly when the data is repetitive).
            let end = i + best_len;
            while i < end {
                if i + 2 < data.len() {
                    let h = hash3(i);
                    prev[i] = head[h];
                    head[h] = i;
                }
                i += 1;
            }
        } else {
            lit_freq[data[i] as usize] += 1;
            if i + 2 < data.len() {
                let h = hash3(i);
                prev[i] = head[h];
                head[h] = i;
            }
            i += 1;
        }
        tokens += 1;
    }

    // Entropy of the literal/length alphabet (shared Huffman tree in
    // real deflate) + distance alphabet, at least 1 bit per symbol.
    let entropy_bits = |freqs: &[u64], total: u64| -> f64 {
        if total == 0 {
            return 0.0;
        }
        freqs
            .iter()
            .filter(|f| **f > 0)
            .map(|f| {
                let p = *f as f64 / total as f64;
                (*f as f64) * (-p.log2()).max(1.0)
            })
            .sum()
    };
    let lit_total: u64 = lit_freq.iter().sum();
    let len_total: u64 = len_freq.iter().sum();
    let dist_total: u64 = dist_freq.iter().sum();
    let mut ll_freq = [0u64; 286];
    ll_freq[..256].copy_from_slice(&lit_freq);
    ll_freq[256] = 1; // end-of-block
    ll_freq[257..286].copy_from_slice(&len_freq);
    let bits = entropy_bits(&ll_freq, lit_total + len_total + 1)
        + entropy_bits(&dist_freq, dist_total)
        + extra_bits as f64
        + tokens as f64 * 0.05; // block/header slack
    let bytes = (bits / 8.0).ceil() as usize;
    // Safety factor: real Huffman tables are not pure entropy, and a
    // budget gate must not pass on an optimistic estimate.
    (bytes as f64 * 1.05).ceil() as usize + 18
}

/// Embedded size of a payload after raw deflate + base64, the exact
/// form viz-compiler uses inside the single-file HTML.
pub fn embedded_estimate_bytes(data: &[u8]) -> usize {
    let deflated = deflate_estimate_bytes(data);
    deflated.div_ceil(3) * 4
}

/// G.711 mu-law encode: f32 samples -> 8-bit companded bytes.
/// This is the embedded payload format (see module docs): half the
/// bytes of PCM16 before deflate, and silence/periodic formant audio
/// deflates far better than PCM16's near-random low byte.
pub fn mulaw_encode(samples: &[f32]) -> Vec<u8> {
    const BIAS: i32 = 0x84;
    const CLIP: i32 = 32635;
    samples
        .iter()
        .map(|s| {
            let v = (s.clamp(-1.0, 1.0) * 32767.0) as i32;
            let sign = if v < 0 { 0x80 } else { 0 };
            let mag = v.abs().min(CLIP) + BIAS;
            let mut exp = 7;
            let mut mask = 0x4000;
            while exp > 0 && mag & mask == 0 {
                exp -= 1;
                mask >>= 1;
            }
            let mantissa = (mag >> (exp + 3)) & 0x0F;
            !(sign | (exp << 4) | mantissa) as u8
        })
        .collect()
}

/// G.711 mu-law decode back to a mono [`Track`] at `sample_rate`.
pub fn mulaw_decode(bytes: &[u8], sample_rate: u32) -> Track {
    let samples = bytes
        .iter()
        .map(|b| {
            let u = !b;
            let sign = if u & 0x80 != 0 { -1.0 } else { 1.0 };
            let exp = ((u >> 4) & 0x07) as i32;
            let mantissa = (u & 0x0F) as i32;
            let mag = (((mantissa << 3) + 0x84) << exp) - 0x84;
            sign * mag as f32 / 32768.0
        })
        .collect();
    Track {
        sample_rate,
        samples,
        source_bytes: bytes.len(),
    }
}

/// Embedded size estimate for mu-law payload bytes: deflate + base64,
/// the exact form embedded in the single-file HTML.
pub fn mulaw_embedded_estimate_bytes(mulaw: &[u8]) -> usize {
    embedded_estimate_bytes(mulaw)
}

/// Hard cap on one pre-rendered Ogg Opus narration track. Round-74
/// measurement: median lesson total 53,871 B, max 156,071 B at
/// 24 kbps; 2 MiB per step is generous and still fail-closed.
pub const MAX_OPUS_BYTES: usize = 2 * 1024 * 1024;

/// Validated Ogg Opus (RFC 7845) narration-track facts. This is a
/// container validator, not a decoder: the browser's native Opus
/// decoder (`decodeAudioData`, Chrome/Android) does playback, while
/// this native-Rust check proves identity, duration, bitrate and
/// integrity (Ogg page CRCs) before bytes enter a lesson.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpusInfo {
    pub channels: u8,
    pub pre_skip: u16,
    pub input_sample_rate: u32,
    pub duration_ms: u32,
    pub pages: usize,
    pub audio_packets: usize,
    pub bytes: usize,
    pub bitrate_bps: u32,
}

fn ogg_crc32(data: &[u8]) -> u32 {
    // Ogg CRC: polynomial 0x04c11db7, init 0, no reflection/xorout.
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

/// Validate one Ogg Opus track and measure it. Mono/stereo mapping
/// family 0 only (narration; also the family Safari's WebM/Ogg
/// decode path accepts). Duration is `(last granule - pre-skip) /
/// 48000` per RFC 7845. Never panics on hostile input.
pub fn inspect_ogg_opus(bytes: &[u8]) -> Result<OpusInfo, AudioError> {
    if bytes.len() > MAX_OPUS_BYTES {
        return Err(AudioError::TooLarge {
            bytes: bytes.len(),
            cap: MAX_OPUS_BYTES,
        });
    }
    let bad = AudioError::InvalidOpus;
    let mut pos = 0usize;
    let mut serial: Option<u32> = None;
    let mut expect_seq = 0u32;
    let mut pages = 0usize;
    let mut packet: Vec<u8> = Vec::new();
    let mut packets: Vec<Vec<u8>> = Vec::new();
    let mut last_granule: i64 = -1;
    let mut saw_eos = false;
    while pos < bytes.len() {
        if bytes.len() - pos < 27 || &bytes[pos..pos + 4] != b"OggS" {
            return Err(bad("missing OggS page capture pattern"));
        }
        if bytes[pos + 4] != 0 {
            return Err(bad("Ogg page version is not 0"));
        }
        let header_type = bytes[pos + 5];
        let granule = i64::from_le_bytes(bytes[pos + 6..pos + 14].try_into().unwrap());
        let page_serial = u32le(&bytes[pos + 14..pos + 18]);
        let seq = u32le(&bytes[pos + 18..pos + 22]);
        let stored_crc = u32le(&bytes[pos + 22..pos + 26]);
        let nseg = bytes[pos + 26] as usize;
        let seg_start = pos + 27;
        let data_start = seg_start + nseg;
        if data_start > bytes.len() {
            return Err(bad("truncated segment table"));
        }
        let data_len: usize = bytes[seg_start..data_start]
            .iter()
            .map(|v| *v as usize)
            .sum();
        let page_end = data_start
            .checked_add(data_len)
            .filter(|e| *e <= bytes.len())
            .ok_or(bad("page data overruns file"))?;
        let mut crc_input = bytes[pos..page_end].to_vec();
        crc_input[22..26].fill(0);
        if ogg_crc32(&crc_input) != stored_crc {
            return Err(bad("Ogg page CRC mismatch"));
        }
        match serial {
            None => {
                if header_type & 0x02 == 0 {
                    return Err(bad("first page lacks BOS flag"));
                }
                serial = Some(page_serial);
            }
            Some(s) if s != page_serial => return Err(bad("multiple logical streams")),
            _ => {}
        }
        if seq != expect_seq {
            return Err(bad("page sequence gap"));
        }
        expect_seq += 1;
        pages += 1;
        if granule >= 0 {
            last_granule = granule;
        }
        if header_type & 0x04 != 0 {
            saw_eos = true;
            if page_end != bytes.len() {
                return Err(bad("bytes after EOS page"));
            }
        }
        let mut off = data_start;
        for &seg in &bytes[seg_start..data_start] {
            packet.extend_from_slice(&bytes[off..off + seg as usize]);
            off += seg as usize;
            if seg < 255 {
                packets.push(std::mem::take(&mut packet));
            }
        }
        pos = page_end;
    }
    if !saw_eos {
        return Err(bad("missing EOS page"));
    }
    if packets.len() < 3 {
        return Err(bad("need OpusHead, OpusTags and audio packets"));
    }
    let head = &packets[0];
    if head.len() < 19 || &head[0..8] != b"OpusHead" {
        return Err(bad("first packet is not OpusHead"));
    }
    if head[8] >> 4 != 0 {
        return Err(bad("OpusHead major version is not 0"));
    }
    let channels = head[9];
    if channels == 0 || channels > 2 {
        return Err(bad("narration Opus must be mono or stereo"));
    }
    let pre_skip = u16le(&head[10..12]);
    let input_sample_rate = u32le(&head[12..16]);
    if head[18] != 0 {
        return Err(bad("mapping family must be 0 for narration"));
    }
    if packets[1].len() < 8 || &packets[1][0..8] != b"OpusTags" {
        return Err(bad("second packet is not OpusTags"));
    }
    if last_granule <= pre_skip as i64 {
        return Err(bad("granule position does not exceed pre-skip"));
    }
    let samples = (last_granule - pre_skip as i64) as u64;
    let duration_ms = (samples * 1000 / 48_000) as u32;
    if duration_ms == 0 || duration_ms > 600_000 {
        return Err(bad("duration outside narration bounds"));
    }
    Ok(OpusInfo {
        channels,
        pre_skip,
        input_sample_rate,
        duration_ms,
        pages,
        audio_packets: packets.len() - 2,
        bytes: bytes.len(),
        bitrate_bps: (bytes.len() as u64 * 8 * 1000 / duration_ms as u64) as u32,
    })
}

/// Embedded size of pre-rendered Opus bytes in the single-file HTML:
/// already compressed, so no deflate gain is claimed — base85 only
/// (5 chars per 4 bytes), the compiler's payload encoding.
pub fn opus_embedded_estimate_bytes(opus_bytes: usize) -> usize {
    opus_bytes.div_ceil(4) * 5
}

/// Max pre-rendered Opus tracks in one lesson payload (steps are
/// 5-7 by contract; 64 is generous and fail-closed).
pub const MAX_OPUS_TRACKS: usize = 64;

/// Frame validated per-step Opus tracks into the single embedded
/// voice payload: magic `VOP1`, u16 LE track count, then per track
/// u32 LE length + Ogg Opus bytes. Every track is re-validated with
/// [`inspect_ogg_opus`] so corrupt bytes can never enter a lesson.
pub fn pack_opus_payload(tracks: &[Vec<u8>]) -> Result<Vec<u8>, AudioError> {
    if tracks.is_empty() || tracks.len() > MAX_OPUS_TRACKS {
        return Err(AudioError::InvalidOpus("track count outside bounds"));
    }
    let mut out = Vec::with_capacity(6 + tracks.iter().map(|t| 4 + t.len()).sum::<usize>());
    out.extend_from_slice(b"VOP1");
    out.extend_from_slice(&(tracks.len() as u16).to_le_bytes());
    for t in tracks {
        inspect_ogg_opus(t)?;
        out.extend_from_slice(&(t.len() as u32).to_le_bytes());
        out.extend_from_slice(t);
    }
    Ok(out)
}

/// Inverse of [`pack_opus_payload`]: exact-length framing with
/// caps, trailing bytes rejected (fail-closed). Tracks are NOT
/// re-validated here: pack/build already validated them and the
/// compiler seal covers the payload; keeping the Ogg validator
/// out of the phone WASM saves lesson bytes (round 76 measured).
/// A corrupt track simply fails browser decode and the player
/// falls back to device voice.
pub fn unpack_opus_payload(payload: &[u8]) -> Result<Vec<Vec<u8>>, AudioError> {
    let bad = AudioError::InvalidOpus;
    if payload.len() < 6 || &payload[..4] != b"VOP1" {
        return Err(bad("voice payload magic missing"));
    }
    let count = u16::from_le_bytes(payload[4..6].try_into().unwrap()) as usize;
    if count == 0 || count > MAX_OPUS_TRACKS {
        return Err(bad("voice payload track count outside bounds"));
    }
    let mut pos = 6usize;
    let mut tracks = Vec::with_capacity(count);
    for _ in 0..count {
        if payload.len() - pos < 4 {
            return Err(bad("voice payload truncated length"));
        }
        let len = u32le(&payload[pos..pos + 4]) as usize;
        pos += 4;
        if len == 0 || len > MAX_OPUS_BYTES || payload.len() - pos < len {
            return Err(bad("voice payload track length outside bounds"));
        }
        tracks.push(payload[pos..pos + len].to_vec());
        pos += len;
    }
    if pos != payload.len() {
        return Err(bad("voice payload trailing bytes"));
    }
    Ok(tracks)
}

/// Budget verdict for a set of tracks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetReport {
    pub tracks: usize,
    pub total_source_bytes: usize,
    pub total_duration_ms: u32,
    pub embedded_estimate_bytes: usize,
    pub budget_bytes: usize,
    pub within_budget: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayState {
    Idle,
    Playing { step: usize, pos_ms: u32 },
    Paused { step: usize, pos_ms: u32 },
    Finished,
}

/// Side effect the host (WebAudio layer) must execute. The state
/// machine itself touches no device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioEffect {
    /// Start (or restart) the recorded track for this 0-based step.
    StartTrack { step: usize },
    /// Stop whatever is sounding (pause/stop/step change).
    StopTrack,
    /// Final track ended; narration is done.
    Finished,
}

/// Step-synced recorded-voice player.
///
/// `tracks[i]` is the narration for lesson step `i` (`None` = no
/// recording for that step; autoplay skips it, explicit play errors).
/// With `autoplay` on, [`VoicePlayer::tick`] advancing past a track
/// end moves to the next recorded step and returns its `StartTrack`
/// effect, so the host can sync the visible step to the voice instead
/// of a fixed clock. Muted playback still advances the clock (sync is
/// preserved) but emits no `StartTrack` effects.
#[derive(Debug, Clone)]
pub struct VoicePlayer {
    tracks: Vec<Option<Track>>,
    state: PlayState,
    pub autoplay: bool,
    pub muted: bool,
}

impl VoicePlayer {
    pub fn new(tracks: Vec<Option<Track>>) -> Self {
        VoicePlayer {
            tracks,
            state: PlayState::Idle,
            autoplay: true,
            muted: false,
        }
    }

    pub fn state(&self) -> PlayState {
        self.state
    }

    pub fn track(&self, step: usize) -> Option<&Track> {
        self.tracks.get(step).and_then(|t| t.as_ref())
    }

    pub fn track_count(&self) -> usize {
        self.tracks.iter().filter(|t| t.is_some()).count()
    }

    pub fn current_step(&self) -> Option<usize> {
        match self.state {
            PlayState::Playing { step, .. } | PlayState::Paused { step, .. } => Some(step),
            _ => None,
        }
    }

    pub fn is_playing(&self) -> bool {
        matches!(self.state, PlayState::Playing { .. })
    }

    fn start_effect(&self, step: usize) -> Option<AudioEffect> {
        if self.muted {
            None
        } else {
            Some(AudioEffect::StartTrack { step })
        }
    }

    /// Play the track for `step` from the start (step change / replay).
    pub fn play_step(&mut self, step: usize) -> Result<Option<AudioEffect>, AudioError> {
        if self.track(step).is_none() {
            return Err(AudioError::NoTrack { step });
        }
        self.state = PlayState::Playing { step, pos_ms: 0 };
        Ok(self.start_effect(step))
    }

    pub fn pause(&mut self) -> Option<AudioEffect> {
        match self.state {
            PlayState::Playing { step, pos_ms } => {
                self.state = PlayState::Paused { step, pos_ms };
                Some(AudioEffect::StopTrack)
            }
            _ => None,
        }
    }

    /// Resume a paused track. The host restarts the buffer source at
    /// `pos_ms` (WebAudio sources are one-shot; offset is host-side).
    pub fn resume(&mut self) -> Option<AudioEffect> {
        match self.state {
            PlayState::Paused { step, pos_ms } => {
                self.state = PlayState::Playing { step, pos_ms };
                self.start_effect(step)
            }
            _ => None,
        }
    }

    pub fn stop(&mut self) -> Option<AudioEffect> {
        let was_active = self.current_step().is_some();
        self.state = PlayState::Idle;
        was_active.then_some(AudioEffect::StopTrack)
    }

    fn next_recorded(&self, after: usize) -> Option<usize> {
        ((after + 1)..self.tracks.len()).find(|i| self.tracks[*i].is_some())
    }

    fn prev_recorded(&self, before: usize) -> Option<usize> {
        (0..before).rev().find(|i| self.tracks[*i].is_some())
    }

    /// Advance to the next recorded step and play it; `Finished` when
    /// there is none. From Idle, plays the first recorded step.
    pub fn next_track(&mut self) -> Option<AudioEffect> {
        let from = self.current_step();
        let target = match from {
            Some(step) => self.next_recorded(step),
            None => (0..self.tracks.len()).find(|i| self.tracks[*i].is_some()),
        };
        match target {
            Some(step) => {
                self.state = PlayState::Playing { step, pos_ms: 0 };
                self.start_effect(step).or(Some(AudioEffect::StopTrack))
            }
            None => {
                self.state = PlayState::Finished;
                Some(AudioEffect::Finished)
            }
        }
    }

    /// Go back to the previous recorded step and play it; stays put
    /// (restarting the current track) at the first recorded step.
    pub fn prev(&mut self) -> Option<AudioEffect> {
        let Some(step) = self.current_step() else {
            return self.next_track();
        };
        let target = self.prev_recorded(step).unwrap_or(step);
        self.state = PlayState::Playing {
            step: target,
            pos_ms: 0,
        };
        self.start_effect(target)
    }

    /// Advance the playback clock. Returns an effect when a track
    /// ends: next track's `StartTrack` (autoplay), `Finished` at the
    /// end, or `StopTrack` when autoplay is off (state -> Paused at
    /// the track end so `next()` continues from there). A single tick
    /// may cross several short tracks; only the final effect is
    /// returned, which is all the host needs to sound the right step.
    pub fn tick(&mut self, dt_ms: u32) -> Option<AudioEffect> {
        let PlayState::Playing {
            mut step,
            mut pos_ms,
        } = self.state
        else {
            return None;
        };
        pos_ms = pos_ms.saturating_add(dt_ms);
        loop {
            let Some(track) = self.track(step) else {
                self.state = PlayState::Finished;
                return Some(AudioEffect::Finished);
            };
            let dur = track.duration_ms().max(1);
            if pos_ms < dur {
                self.state = PlayState::Playing { step, pos_ms };
                return None;
            }
            pos_ms -= dur;
            if !self.autoplay {
                self.state = PlayState::Paused { step, pos_ms: dur };
                return Some(AudioEffect::StopTrack);
            }
            match self.next_recorded(step) {
                Some(next) => step = next,
                None => {
                    self.state = PlayState::Finished;
                    return Some(AudioEffect::Finished);
                }
            }
            if pos_ms == 0 {
                self.state = PlayState::Playing { step, pos_ms: 0 };
                return self.start_effect(step);
            }
            // pos_ms > 0: keep consuming; if this track also ends the
            // loop continues, otherwise the branch above returns the
            // state — but the host still needs StartTrack for `step`.
            let next_dur = self
                .track(step)
                .map(|t| t.duration_ms().max(1))
                .unwrap_or(1);
            if pos_ms < next_dur {
                self.state = PlayState::Playing { step, pos_ms };
                return self.start_effect(step);
            }
        }
    }

    pub fn total_duration_ms(&self) -> u32 {
        self.tracks.iter().flatten().map(|t| t.duration_ms()).sum()
    }

    pub fn total_source_bytes(&self) -> usize {
        self.tracks.iter().flatten().map(|t| t.source_bytes).sum()
    }

    /// Budget verdict. `embedded` is estimated from the concatenated
    /// source WAV bytes the caller would embed; pass the exact payload
    /// via [`VoicePlayer::budget_report_for_payload`] when available.
    pub fn budget_report(&self, budget_bytes: usize) -> BudgetReport {
        // Without the source bytes, estimate from PCM16 size: the
        // recorded tracks are periodic formant audio, which deflates
        // far below raw size, so this uses the estimator on a
        // re-encoded PCM16 stream would be wasteful; callers with the
        // payload should prefer budget_report_for_payload. Here we
        // report raw source bytes as the (pessimistic) estimate.
        BudgetReport {
            tracks: self.track_count(),
            total_source_bytes: self.total_source_bytes(),
            total_duration_ms: self.total_duration_ms(),
            embedded_estimate_bytes: self.total_source_bytes().div_ceil(3) * 4,
            budget_bytes,
            within_budget: self.total_source_bytes().div_ceil(3) * 4 <= budget_bytes,
        }
    }

    pub fn budget_report_for_payload(&self, payload: &[u8], budget_bytes: usize) -> BudgetReport {
        let embedded = embedded_estimate_bytes(payload);
        BudgetReport {
            tracks: self.track_count(),
            total_source_bytes: self.total_source_bytes(),
            total_duration_ms: self.total_duration_ms(),
            embedded_estimate_bytes: embedded,
            budget_bytes,
            within_budget: embedded <= budget_bytes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Independent minimal WAV writer for tests (not shared with the
    /// encoder under test in viz-cli).
    fn wav_pcm16(rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
        let data_len = samples.len() * 2;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
        out.extend_from_slice(&(channels * 2).to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data_len as u32).to_le_bytes());
        for s in samples {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out
    }

    fn track(rate: u32, ms: u32) -> Track {
        let n = (rate as u64 * ms as u64 / 1000) as usize;
        Track {
            sample_rate: rate,
            samples: vec![0.25; n],
            source_bytes: 44 + n * 2,
        }
    }

    #[test]
    fn wav_roundtrip_pcm16_mono() {
        let samples: Vec<i16> = (0..1600)
            .map(|i| ((i * 37) % 20000 - 10000) as i16)
            .collect();
        let bytes = wav_pcm16(16_000, 1, &samples);
        let t = decode_wav(&bytes).expect("decode");
        assert_eq!(t.sample_rate, 16_000);
        assert_eq!(t.samples.len(), samples.len());
        assert_eq!(t.duration_ms(), 100);
        for (got, want) in t.samples.iter().zip(&samples) {
            assert!((got - *want as f32 / 32768.0).abs() < 1e-6);
        }
        assert_eq!(t.source_bytes, bytes.len());
    }

    #[test]
    fn wav_stereo_downmix_and_unknown_chunks() {
        // Interleaved L/R with a LIST chunk (odd size, padded) before data.
        let mut bytes = wav_pcm16(8_000, 2, &[16384, -16384, 8192, 8192]);
        // Splice a LIST chunk in front of "data" (offset 36).
        let list: &[u8] = b"LIST\x05\x00\x00\x00hello\x00";
        let tail = bytes.split_off(36);
        bytes.extend_from_slice(list);
        bytes.extend_from_slice(&tail);
        let t = decode_wav(&bytes).expect("decode stereo + LIST");
        assert_eq!(t.samples.len(), 2);
        assert!(t.samples[0].abs() < 1e-6, "L+R cancel: {}", t.samples[0]);
        assert!((t.samples[1] - 0.25).abs() < 1e-6);
    }

    #[test]
    fn wav_rejects_garbage_without_panic() {
        assert_eq!(decode_wav(b""), Err(AudioError::NotRiff));
        assert_eq!(
            decode_wav(b"NOPE not a wav file at all"),
            Err(AudioError::NotRiff)
        );
        let mut bad = wav_pcm16(16_000, 1, &[0; 100]);
        bad.truncate(30);
        assert!(decode_wav(&bad).is_err());
        // Data chunk claims more than the file holds.
        let mut liar = wav_pcm16(16_000, 1, &[0; 10]);
        let n = liar.len();
        liar[n - 24..n - 20].copy_from_slice(&1_000_000u32.to_le_bytes());
        assert!(matches!(decode_wav(&liar), Err(AudioError::Truncated(_))));
        // Unsupported: 24-bit PCM.
        let mut wide = wav_pcm16(16_000, 1, &[0; 10]);
        wide[34..36].copy_from_slice(&24u16.to_le_bytes());
        assert!(matches!(
            decode_wav(&wide),
            Err(AudioError::UnsupportedFormat { .. })
        ));
    }

    #[test]
    fn deflate_estimate_tracks_reality() {
        // Silence / constant: tiny.
        assert!(deflate_estimate_bytes(&vec![0u8; 100_000]) < 2_000);
        // Periodic PCM-like signal: compresses well below raw.
        let periodic: Vec<u8> = (0..64_000)
            .map(|i| {
                ((i % 145) as f32 / 145.0 * std::f32::consts::TAU)
                    .sin()
                    .mul_add(9000.0, 0.0) as i16
            })
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let est = deflate_estimate_bytes(&periodic);
        assert!(
            est < periodic.len() / 3,
            "est {est} vs raw {}",
            periodic.len()
        );
        // Deterministic pseudo-random: estimate stays near raw size.
        let mut seed = 0x1234_5678u32;
        let random: Vec<u8> = (0..50_000)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                (seed >> 24) as u8
            })
            .collect();
        let est = deflate_estimate_bytes(&random);
        assert!(
            est > random.len() * 9 / 10,
            "est {est} vs raw {}",
            random.len()
        );
        assert!(
            est < random.len() * 13 / 10,
            "est {est} vs raw {}",
            random.len()
        );
        assert_eq!(embedded_estimate_bytes(&[]), 4); // 2 deflate bytes -> 4 base64 chars
    }

    #[test]
    fn state_machine_transitions() {
        let mut p = VoicePlayer::new(vec![
            Some(track(16_000, 1000)),
            None,
            Some(track(16_000, 500)),
        ]);
        assert_eq!(p.state(), PlayState::Idle);
        assert_eq!(p.play_step(1), Err(AudioError::NoTrack { step: 1 }));
        assert_eq!(
            p.play_step(0).unwrap(),
            Some(AudioEffect::StartTrack { step: 0 })
        );
        assert!(p.is_playing());
        // Tick inside the track: no effect, position advances.
        assert_eq!(p.tick(400), None);
        assert_eq!(
            p.state(),
            PlayState::Playing {
                step: 0,
                pos_ms: 400
            }
        );
        // Pause freezes the clock.
        assert_eq!(p.pause(), Some(AudioEffect::StopTrack));
        assert_eq!(p.tick(400), None);
        assert_eq!(
            p.state(),
            PlayState::Paused {
                step: 0,
                pos_ms: 400
            }
        );
        // Resume, then tick past the end: autoplay skips the missing
        // step 1 and starts step 2 with the overshoot consumed.
        assert_eq!(p.resume(), Some(AudioEffect::StartTrack { step: 0 }));
        assert_eq!(p.tick(700), Some(AudioEffect::StartTrack { step: 2 }));
        assert_eq!(
            p.state(),
            PlayState::Playing {
                step: 2,
                pos_ms: 100
            }
        );
        // Tick past the final track: Finished.
        assert_eq!(p.tick(1000), Some(AudioEffect::Finished));
        assert_eq!(p.state(), PlayState::Finished);
        // next() from Finished restarts at the first recorded step.
        assert_eq!(p.next_track(), Some(AudioEffect::StartTrack { step: 0 }));
        // next() skips missing, then finishes.
        assert_eq!(p.next_track(), Some(AudioEffect::StartTrack { step: 2 }));
        assert_eq!(p.next_track(), Some(AudioEffect::Finished));
        // prev() from step 2 goes to step 0; prev again restarts step 0.
        assert_eq!(
            p.play_step(2).unwrap(),
            Some(AudioEffect::StartTrack { step: 2 })
        );
        assert_eq!(p.prev(), Some(AudioEffect::StartTrack { step: 0 }));
        assert_eq!(p.prev(), Some(AudioEffect::StartTrack { step: 0 }));
        // stop() returns to Idle once.
        assert_eq!(p.stop(), Some(AudioEffect::StopTrack));
        assert_eq!(p.stop(), None);
        assert_eq!(p.state(), PlayState::Idle);
    }

    #[test]
    fn autoplay_off_and_muted() {
        let mut p = VoicePlayer::new(vec![Some(track(8_000, 300)), Some(track(8_000, 300))]);
        p.autoplay = false;
        p.play_step(0).unwrap();
        assert_eq!(p.tick(500), Some(AudioEffect::StopTrack));
        assert_eq!(
            p.state(),
            PlayState::Paused {
                step: 0,
                pos_ms: 300
            }
        );
        assert_eq!(p.next_track(), Some(AudioEffect::StartTrack { step: 1 }));

        // Muted: clock and state advance, no StartTrack effects.
        p.muted = true;
        assert_eq!(p.play_step(0).unwrap(), None);
        p.autoplay = true;
        assert_eq!(p.tick(300), None);
        assert_eq!(p.state(), PlayState::Playing { step: 1, pos_ms: 0 });
        assert_eq!(p.tick(300), Some(AudioEffect::Finished));
    }

    #[test]
    fn mulaw_roundtrip_bounded_error() {
        let samples: Vec<f32> = (0..8000)
            .map(|i| (i as f32 / 8000.0 * std::f32::consts::TAU * 3.0).sin() * 0.8)
            .collect();
        let encoded = mulaw_encode(&samples);
        assert_eq!(encoded.len(), samples.len());
        let track = mulaw_decode(&encoded, 8_000);
        assert_eq!(track.sample_rate, 8_000);
        assert_eq!(track.duration_ms(), 1000);
        let max_err = track
            .samples
            .iter()
            .zip(&samples)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(max_err < 0.02, "mulaw max err {max_err}");
        // Silence encodes to the mu-law zero code and decodes to ~0.
        let silence = mulaw_encode(&[0.0; 16]);
        assert!(silence.iter().all(|b| *b == 0xFF));
        assert!(mulaw_decode(&silence, 8_000).peak() < 0.001);
        // Embedded estimate of silence is tiny vs raw.
        assert!(mulaw_embedded_estimate_bytes(&vec![0xFF; 40_000]) < 2_000);
    }

    #[test]
    fn budget_accounting() {
        let p = VoicePlayer::new(vec![Some(track(16_000, 2000)), Some(track(16_000, 1000))]);
        assert_eq!(p.track_count(), 2);
        assert_eq!(p.total_duration_ms(), 3000);
        assert_eq!(p.total_source_bytes(), (44 + 64_000) + (44 + 32_000));
        let payload = vec![0u8; 96_088];
        let report = p.budget_report_for_payload(&payload, DEFAULT_AUDIO_BUDGET_BYTES);
        assert!(report.within_budget, "{report:?}");
        assert!(report.embedded_estimate_bytes < 10_000);
        let tight = p.budget_report_for_payload(&payload, 100);
        assert!(!tight.within_budget);
        // Pessimistic no-payload report uses raw bytes + base64.
        let raw = p.budget_report(DEFAULT_AUDIO_BUDGET_BYTES);
        assert_eq!(raw.embedded_estimate_bytes, 96_088usize.div_ceil(3) * 4);
    }
    fn ogg_page(seq: u32, header_type: u8, granule: i64, packet: &[u8]) -> Vec<u8> {
        let mut segs = Vec::new();
        let mut rest = packet.len();
        while rest >= 255 {
            segs.push(255u8);
            rest -= 255;
        }
        segs.push(rest as u8);
        let mut page = Vec::new();
        page.extend_from_slice(b"OggS");
        page.push(0);
        page.push(header_type);
        page.extend_from_slice(&granule.to_le_bytes());
        page.extend_from_slice(&7u32.to_le_bytes());
        page.extend_from_slice(&seq.to_le_bytes());
        page.extend_from_slice(&0u32.to_le_bytes());
        page.push(segs.len() as u8);
        page.extend_from_slice(&segs);
        page.extend_from_slice(packet);
        let crc = ogg_crc32(&page);
        page[22..26].copy_from_slice(&crc.to_le_bytes());
        page
    }

    fn opus_track() -> Vec<u8> {
        let mut head = b"OpusHead".to_vec();
        head.push(1); // version
        head.push(1); // mono
        head.extend_from_slice(&312u16.to_le_bytes()); // pre-skip
        head.extend_from_slice(&48_000u32.to_le_bytes());
        head.extend_from_slice(&0i16.to_le_bytes());
        head.push(0); // mapping family
        let mut out = ogg_page(0, 0x02, 0, &head);
        out.extend(ogg_page(1, 0, 0, b"OpusTags\x04\0\0\0test\0\0\0\0"));
        // 2.0 s of audio: granule = pre-skip + 96000.
        out.extend(ogg_page(
            2,
            0x04,
            312 + 96_000,
            &[0xF8, 0xFF, 0xFE, 1, 2, 3],
        ));
        out
    }

    #[test]
    fn ogg_opus_inspect_measures_duration_and_rejects_corruption() {
        let bytes = opus_track();
        let info = inspect_ogg_opus(&bytes).expect("valid opus");
        assert_eq!(info.channels, 1);
        assert_eq!(info.pre_skip, 312);
        assert_eq!(info.duration_ms, 2000);
        assert_eq!(info.audio_packets, 1);
        assert_eq!(info.bytes, bytes.len());
        assert!(info.bitrate_bps > 0);
        // Round-74 median lesson at 24 kbps fits embedded base85.
        assert_eq!(opus_embedded_estimate_bytes(53_871), 67_340);
        assert!(opus_embedded_estimate_bytes(156_071) < 246_181);
        // Corrupt one audio byte: page CRC must catch it.
        let mut bad = bytes.clone();
        let n = bad.len();
        bad[n - 1] ^= 0xFF;
        assert!(matches!(
            inspect_ogg_opus(&bad),
            Err(AudioError::InvalidOpus(_))
        ));
        assert!(inspect_ogg_opus(b"not ogg at all").is_err());
        assert!(inspect_ogg_opus(&bytes[..bytes.len() - 3]).is_err());
    }
    #[test]
    fn opus_payload_pack_unpack_roundtrip_and_rejects_tamper() {
        let tracks = vec![opus_track(), opus_track()];
        let payload = pack_opus_payload(&tracks).expect("pack");
        assert_eq!(unpack_opus_payload(&payload).unwrap(), tracks);
        assert!(pack_opus_payload(&[]).is_err());
        assert!(pack_opus_payload(&[b"junk".to_vec()]).is_err());
        let mut bad = payload.clone();
        bad.push(0);
        assert!(unpack_opus_payload(&bad).is_err());
        assert!(unpack_opus_payload(&payload[..payload.len() - 1]).is_err());
        let mut bad2 = payload;
        bad2[0] = b'X';
        assert!(unpack_opus_payload(&bad2).is_err());
    }
}
