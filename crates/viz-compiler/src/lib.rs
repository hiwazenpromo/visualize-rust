//! viz-compiler — single offline HTML lesson file (P3).
//!
//! Port of src/compiler/: model + scene + steps + evidence + narration are
//! compiled into ONE HTML file that runs offline. In the Rust port the
//! payload is the WASM player (viz-web) embedded base64, plus the
//! generated wasm-bindgen glue inlined. Honest boundary: that generated
//! glue + this HTML shell are the only non-Rust bytes; there is no
//! hand-written JS/TS/CSS. Builds are reproducible: same inputs, same
//! bytes, sealed with a SHA-256 digest of the WASM payload.

/// Content-Security-Policy for the single-file lesson shell, emitted
/// as a `<meta http-equiv>` immediately after the charset meta (a CSP
/// meta only governs content after it, so it must precede the style
/// and module script). The lesson is fully self-contained, so the
/// policy is default-deny with exactly the allowances the shell
/// needs:
///
/// - `script-src 'unsafe-inline' blob: 'wasm-unsafe-eval'` — the boot
///   script is inline; the wasm-bindgen glue rides deflate-compressed
///   inside the payload and is imported from a same-page blob URL
///   (round 10: inlining it raw cost ~105 KB per lesson), and compiling the
///   embedded WASM needs `wasm-unsafe-eval` (not full `unsafe-eval`:
///   `eval()`/`Function()` stay blocked). Tradeoff: very old Safari
///   without `wasm-unsafe-eval` support may refuse WASM compilation
///   under CSP; the status bar then shows the init error instead of
///   a blank page.
/// - `style-src 'unsafe-inline'` — the shell `<style>` block and the
///   noscript inline style.
/// - `img-src data: blob:` / `media-src data: blob:` — snapshot PNG
///   download (canvas `toBlob` + blob URL) and any embedded
///   data-URI media; no remote images/audio ever.
/// - `connect-src 'none'`, `worker-src 'none'`, `frame-src 'none'`,
///   `object-src 'none'`, `base-uri 'none'`, `form-action 'none'` —
///   the lesson must work offline from disk; fetch/XHR/WebSocket,
///   workers, frames, plugins, `<base>` hijacks and form posts are
///   all blocked, so a tampered lesson cannot phone home.
///
/// Not CSP-governed (unchanged): localStorage progress resume,
/// `navigator.share`/clipboard, vibration, fullscreen, device
/// orientation, SpeechSynthesis, WebGPU/WebGL canvas. A meta CSP
/// cannot express `frame-ancestors`/`report-uri` (ignored in meta);
/// embedding control needs a real HTTP header from the host.
/// `visualize check` verifies this exact policy string is present.
pub const LESSON_CSP: &str = "default-src 'none'; script-src 'unsafe-inline' blob: 'wasm-unsafe-eval'; style-src 'unsafe-inline'; img-src data: blob:; media-src data: blob:; connect-src 'none'; worker-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'";

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            B64[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Base85 alphabet: printable ASCII excluding `"` `<` `\\` and backtick,
/// so encoded payloads are safe inside a JS string and a <script> block
/// (no quote/backslash escapes, no `</script>` sequence possible).
/// 4 bytes -> 5 chars (vs base64 3 -> 4): 6.25% smaller payloads,
/// measured on the turbofan lesson (Milestone 11).
pub const B85: &[u8; 85] =
    b"!#$%&'()*+,-./0123456789:;=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[]^_abcdefghijklmnopqrstuvwxy";

pub fn base85_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(4) * 5);
    for chunk in data.chunks(4) {
        let mut n: u32 = 0;
        for i in 0..4 {
            n = (n << 8) | *chunk.get(i).unwrap_or(&0) as u32;
        }
        let mut digits = [0u8; 5];
        for d in digits.iter_mut().rev() {
            *d = (n % 85) as u8;
            n /= 85;
        }
        for d in &digits[..chunk.len() + 1] {
            out.push(B85[*d as usize] as char);
        }
    }
    out
}

pub fn base85_decode(s: &str) -> Result<Vec<u8>, String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() * 4 / 5 + 4);
    for chunk in bytes.chunks(5) {
        if chunk.len() == 1 {
            return Err("invalid base85 length".into());
        }
        let mut n: u64 = 0;
        for i in 0..5 {
            let v = if i < chunk.len() {
                B85.iter()
                    .position(|&c| c == chunk[i])
                    .ok_or_else(|| format!("invalid base85 byte {}", chunk[i]))?
                    as u64
            } else {
                84
            };
            n = n * 85 + v;
        }
        if n > u32::MAX as u64 {
            return Err("base85 group overflow".into());
        }
        let b = (n as u32).to_be_bytes();
        out.extend_from_slice(&b[..chunk.len() - 1]);
    }
    Ok(out)
}

/// basE91 alphabet: printable ASCII excluding `"` `\` and backtick
/// (91 chars), safe in a JS string; the emitter splits any literal
/// `</script`/`<!--` sequence across string concatenation.
/// 13/14 bits per 2 chars: ~1.6% smaller than base85 (round 88,
/// offsets the GPOS positioning engine in the phone WASM).
pub const B91: &[u8; 91] =
    b"!#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[]^_abcdefghijklmnopqrstuvwxyz{|}~";

pub fn base91_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() * 16 / 13 + 2);
    let (mut b, mut n) = (0u32, 0u32);
    for &byte in data {
        b |= (byte as u32) << n;
        n += 8;
        if n > 13 {
            let mut v = b & 8191;
            if v > 88 {
                b >>= 13;
                n -= 13;
            } else {
                v = b & 16383;
                b >>= 14;
                n -= 14;
            }
            out.push(B91[(v % 91) as usize] as char);
            out.push(B91[(v / 91) as usize] as char);
        }
    }
    if n > 0 {
        out.push(B91[(b % 91) as usize] as char);
        if n > 7 || b > 90 {
            out.push(B91[(b / 91) as usize] as char);
        }
    }
    out
}

pub fn base91_decode(s: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(s.len() * 13 / 16 + 2);
    let (mut b, mut n, mut v) = (0u32, 0u32, -1i32);
    for c in s.bytes() {
        let d = B91
            .iter()
            .position(|&x| x == c)
            .ok_or_else(|| format!("invalid base91 byte {c}"))? as i32;
        if v < 0 {
            v = d;
        } else {
            v += d * 91;
            b |= (v as u32) << n;
            n += if v & 8191 > 88 { 13 } else { 14 };
            while n >= 8 {
                out.push((b & 0xFF) as u8);
                b >>= 8;
                n -= 8;
            }
            v = -1;
        }
    }
    if v >= 0 {
        out.push(((b | ((v as u32) << n)) & 0xFF) as u8);
    }
    Ok(out)
}

pub fn sha256_hex(data: &[u8]) -> String {
    // viz-core's dependency-free FIPS 180-4 implementation; identical
    // digests to the sha2 crate it replaced (round 12 prune).
    viz_core::evidence::sha256_hex(data)
}

#[derive(Debug, Clone)]
pub struct LessonPackage {
    pub title: String,
    pub slug: String,
    /// Compiled viz-web WASM bytes.
    pub wasm: Vec<u8>,
    /// Generated wasm-bindgen glue (ES module source), inlined verbatim.
    pub glue_js: String,
    /// Lesson manifest JSON embedded for the player + inspectors.
    pub manifest_json: String,
    /// Optional per-lesson script font subset (TTF bytes), embedded
    /// base64; the player rasterizes it into the HUD atlas at startup.
    /// Selected at build time so a lesson carries only its own script.
    pub font_payload: Option<Vec<u8>>,
    /// Optional pre-rendered Opus narration payload (round 76):
    /// viz-player `pack_opus_payload` framing, embedded base85 as
    /// `#viz-voice` and covered by the package seal. `None` keeps
    /// the legacy seal byte-identical for existing lessons.
    pub voice_payload: Option<Vec<u8>>,
}

/// Drop WASM custom sections (name/producers/target_features): pure
/// metadata the browser never needs, ~21 KB raw on the phone player.
/// Non-WASM input passes through unchanged; malformed section tables
/// fail closed to the original bytes.
pub fn strip_wasm_custom_sections(wasm: &[u8]) -> Vec<u8> {
    fn uleb(d: &[u8], mut i: usize) -> Option<(usize, usize)> {
        let (mut r, mut s) = (0usize, 0u32);
        loop {
            let b = *d.get(i)?;
            i += 1;
            r |= ((b & 0x7f) as usize) << s;
            if b & 0x80 == 0 {
                return Some((r, i));
            }
            s += 7;
            if s > 35 {
                return None;
            }
        }
    }
    if wasm.len() < 8 || &wasm[..4] != b"\0asm" {
        return wasm.to_vec();
    }
    let mut out = wasm[..8].to_vec();
    let mut i = 8;
    while i < wasm.len() {
        let start = i;
        let sid = wasm[i];
        i += 1;
        let Some((size, body)) = uleb(wasm, i) else {
            return wasm.to_vec();
        };
        let end = body.saturating_add(size);
        if end > wasm.len() {
            return wasm.to_vec();
        }
        if sid != 0 {
            out.extend_from_slice(&wasm[start..end]);
        }
        i = end;
    }
    out
}

/// Minify generated wasm-bindgen glue (round 92): drop block/JSDoc
/// comments, full-line `//` comments and indentation. Measured on
/// the real glue: 133,581 -> ~105 KB raw, ~600 B after deflate,
/// which pays for the on-screen keyboard inside the phone budget.
/// Fail-closed: lines inside a multi-line template literal pass
/// through verbatim (backtick parity tracked), so string content
/// can never change meaning.
pub fn minify_glue(glue: &str) -> String {
    let mut out = String::with_capacity(glue.len());
    let mut in_block = false;
    let mut in_template = false;
    for line in glue.lines() {
        if in_template {
            out.push_str(line);
            out.push('\n');
            if line.matches('`').count() % 2 == 1 {
                in_template = false;
            }
            continue;
        }
        let mut s = line.trim();
        if in_block {
            match s.find("*/") {
                Some(end) => {
                    in_block = false;
                    s = s[end + 2..].trim();
                }
                None => continue,
            }
        }
        if let Some(rest) = s.strip_prefix("/*") {
            match rest.find("*/") {
                Some(end) => s = rest[end + 2..].trim(),
                None => {
                    in_block = true;
                    continue;
                }
            }
        }
        if s.is_empty() || s.starts_with("//") {
            continue;
        }
        if s.matches('`').count() % 2 == 1 {
            in_template = true;
        }
        out.push_str(s);
        out.push('\n');
    }
    out
}

impl LessonPackage {
    /// WASM as embedded: custom sections stripped.
    fn effective_wasm(&self) -> Vec<u8> {
        strip_wasm_custom_sections(&self.wasm)
    }

    /// Glue as embedded (and sealed): minified generated glue.
    fn effective_glue(&self) -> String {
        minify_glue(&self.glue_js)
    }

    pub fn digest(&self) -> String {
        sha256_hex(&self.effective_wasm())
    }

    /// Whole-package seal: SHA-256 over every input that ends up in the
    /// file (title, slug, manifest, transformed glue, WASM, font
    /// payload), length-prefixed with domain separators. Tampering with
    /// any part — not just the WASM — breaks the seal; `verify_single_html`
    /// recomputes it from the emitted HTML alone (audit residual M1).
    pub fn package_digest(&self) -> String {
        let manifest = escape_json_for_html(&self.manifest_json);
        let glue = self.effective_glue();
        package_digest_parts(
            &self.title,
            &self.slug,
            // Seal the manifest exactly as embedded (HTML-escaped form):
            // the serializer already emits \\u003c-style escapes, so
            // reversing them at verify time corrupted seals for lessons
            // whose text contains <, > or & (found round 3: quantum,
            // recursion lessons failed their own package-digest gate).
            &manifest,
            &glue,
            &self.effective_wasm(),
            self.font_payload.as_deref(),
            self.voice_payload.as_deref(),
        )
    }

    /// Emit the standalone HTML. No external references: the file must
    /// open from disk with the network off, like the original.
    pub fn to_single_html(&self) -> String {
        let digest = self.digest();
        let package_digest = self.package_digest();
        // Round 81: font + voice payloads ride inside the one deflate
        // stream (below) instead of separate base85 tags: Opus/TTF bytes
        // are incompressible, so base85 taxed them 25% for nothing.
        let font_tag = String::new();
        let voice_tag = String::new();
        // One deflate payload (round 10 glue+WASM; round 81 layout v2
        // adds font+voice): "VIZ2" magic, then u32 LE lengths of glue,
        // WASM, font (0 = none), voice (0 = none), then the four parts.
        // Browsers decompress natively (DecompressionStream), the shell
        // hands font/voice to the player as window.__vizFont/__vizVoice
        // and imports the glue from a blob URL.
        let glue0 = self.effective_glue();
        let wasm = self.effective_wasm();
        let font = self.font_payload.as_deref().unwrap_or(&[]);
        let voice = self.voice_payload.as_deref().unwrap_or(&[]);
        let mut payload =
            Vec::with_capacity(20 + glue0.len() + wasm.len() + font.len() + voice.len());
        payload.extend_from_slice(b"VIZ2");
        for part_len in [glue0.len(), wasm.len(), font.len(), voice.len()] {
            payload.extend_from_slice(&(part_len as u32).to_le_bytes());
        }
        payload.extend_from_slice(glue0.as_bytes());
        payload.extend_from_slice(&wasm);
        payload.extend_from_slice(font);
        payload.extend_from_slice(voice);
        let gz = miniz_oxide::deflate::compress_to_vec(&payload, 10);
        // Split any </script / <!-- across JS string concatenation so
        // the HTML parser can never terminate the script early.
        let wasm_b64 = base91_encode(&gz)
            .replace("</script", "<\"+\"/script")
            .replace("<!--", "<\"+\"!--");
        // wasm-bindgen web glue exports `__wbg_init as default`; inlined
        // into a shell there is no importer, so bind it to `init` here.
        // (Calling bare `init` was the blank-page bug: "init is not defined".)
        // Audit: if a wasm-bindgen upgrade changes the export spelling,
        // the transform silently no-ops and the lesson is blank. Fail
        // loudly at pack time instead (check's init-transform gate is the
        // second line of defence).
        assert!(
            self.glue_js.contains("__wbg_init"),
            "glue_js does not look like wasm-bindgen web output (no __wbg_init)"
        );
        // The glue imports the wasm via init(bytes); feed it decoded bytes
        // so no fetch of a sibling .wasm file is ever attempted.
        format!(
            "<!DOCTYPE html>\n<html lang=\"{lang}\" dir=\"{dir}\">\n<head>\n<meta charset=\"utf-8\">\n\
             <meta http-equiv=\"Content-Security-Policy\" content=\"{csp}\">\n\
             <meta name=\"theme-color\" content=\"#111317\">\n\
             <meta name=\"description\" content=\"{title} — interactive 3D lesson (offline)\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
             <title>{title}</title>\n\
             <meta name=\"viz-slug\" content=\"{slug}\">\n\
             <meta name=\"viz-wasm-sha256\" content=\"{digest}\">\n\
             <meta name=\"viz-package-sha256\" content=\"{package_digest}\">\n\
             <style>html,body{{margin:0;height:100%;background:#f6f5f0}}\
             #viz{{display:block;width:100%;height:100%;touch-action:none}}\
             #viz-status{{position:fixed;top:86px;inset-inline-start:12px;max-width:68%;padding:10px 14px;\
             background:#111317;color:#f6f5f0;border-radius:10px;\
             font:14px/1.6 system-ui,sans-serif;direction:rtl;text-align:right}}\
             .viz-tools{{position:fixed;top:86px;inset-inline-end:10px;display:flex;flex-direction:column;gap:8px;z-index:5}}\
             @media (max-width:560px){{#viz-status{{top:122px}}.viz-tools{{top:122px}}}}\
             .viz-tools button{{min-width:44px;min-height:44px;border:0;border-radius:12px;\
             background:rgba(17,19,23,.82);color:#f6f5f0;font:18px system-ui;cursor:pointer}}\
             .viz-tools button:focus-visible{{outline:3px solid #e67321;outline-offset:2px}}\
             #viz-summary{{display:none}}\
             @media print{{#viz,.viz-tools,#viz-status{{display:none}}\
             #viz-summary{{display:block;font:16px/1.7 system-ui,sans-serif;color:#111}}}}\
             @media (prefers-reduced-motion:reduce){{*{{animation:none!important;transition:none!important}}}}\
             </style>\n</head>\n<body>\n\
             <canvas id=\"viz\" width=\"1280\" height=\"800\" role=\"img\" \
             aria-label=\"{title} — interactive 3D lesson. Drag to orbit, pinch or scroll to zoom, arrow keys orbit, plus and minus zoom.\"></canvas>\n\
             <div class=\"viz-tools\">\
             <button id=\"viz-fs\" type=\"button\" aria-label=\"Fullscreen\" title=\"Fullscreen (F)\">⛶</button>\
             <button id=\"viz-share\" type=\"button\" aria-label=\"Share lesson link\" title=\"Share\">↗</button>\
             <button id=\"viz-snap\" type=\"button\" aria-label=\"Save PNG snapshot\" title=\"Snapshot (S)\">▣</button>\
             <button id=\"viz-gyro\" type=\"button\" aria-label=\"Tilt to orbit\" title=\"Tilt orbit\">◎</button></div>\n\
             <div id=\"viz-status\" role=\"status\" aria-live=\"polite\">در حال بارگذاری… / Loading…</div>\n\
             <noscript><p style=\"font:16px system-ui;padding:20px\">This interactive lesson needs JavaScript + WebGPU/WebGL2. / این درس تعاملی به جاوااسکریپت و WebGPU نیاز دارد.</p></noscript>\n\
             <section id=\"viz-summary\"><h1>{title}</h1>{summary}</section>\n\
             <script id=\"viz-manifest\" type=\"application/json\">{manifest}</script>\n\
             {font_tag}{voice_tag}\
             <script type=\"module\">\
             const b64=\"{wasm_b64}\";\n\
             const gz=(()=>{{const A=\"!#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[]^_abcdefghijklmnopqrstuvwxyz{{|}}~\";\
             const o=[];let b=0,n=0,v=-1;for(const ch of b64){{const d=A.indexOf(ch);\
             if(v<0)v=d;else{{v+=d*91;b|=v<<n;n+=(v&8191)>88?13:14;\
             while(n>=8){{o.push(b&255);b>>=8;n-=8;}}v=-1;}}}}\
             if(v>=0)o.push((b|(v<<n))&255);return Uint8Array.from(o);}})();\n\
             const $=i=>document.getElementById(i);\
             $('viz-fs').onclick=()=>{{\
             if(document.fullscreenElement)document.exitFullscreen();\
             else document.documentElement.requestFullscreen&&document.documentElement.requestFullscreen();}};\n\
             const buzz=()=>{{try{{navigator.vibrate&&navigator.vibrate(12);}}catch(e){{}}}};\
             $('viz-snap').onclick=()=>{{buzz();\
             requestAnimationFrame(()=>{{const c=$('viz');\
             if(c.toBlob)c.toBlob(b=>{{if(!b)return;const a=document.createElement('a');\
             a.href=URL.createObjectURL(b);a.download=document.title+'.png';a.click();\
             setTimeout(()=>URL.revokeObjectURL(a.href),4000);}},'image/png');}});}};\
             let gyroOn=false,gyroLast=0;\
             $('viz-gyro').onclick=async()=>{{buzz();\
             try{{if(window.DeviceOrientationEvent&&DeviceOrientationEvent.requestPermission)\
             await DeviceOrientationEvent.requestPermission();}}catch(e){{}}\
             gyroOn=!gyroOn;}};\
             addEventListener('deviceorientation',e=>{{if(!gyroOn)return;\
             const now=performance.now();if(now-gyroLast<120)return;gyroLast=now;\
             const k=(e.gamma||0)>18?'ArrowRight':(e.gamma||0)<-18?'ArrowLeft':\
             (e.beta||0)>55?'ArrowDown':(e.beta||0)<15?'ArrowUp':null;\
             if(k)dispatchEvent(new KeyboardEvent('keydown',{{key:k}}));}});\
             addEventListener('gamepadconnected',()=>{{const st=$('viz-status');\
             if(st)st.textContent='Gamepad connected — arrows/steps mapped.';}});\
             $('viz-share').onclick=async()=>{{buzz();const u=location.href;\
             try{{if(navigator.share)await navigator.share({{title:document.title,url:u}});\
             else await navigator.clipboard.writeText(u);}}catch(e){{}}}};\n\
             try{{const ds=new DecompressionStream('deflate-raw');\
             const wr=ds.writable.getWriter();wr.write(gz);wr.close();\
             const rd=ds.readable.getReader();const chunks=[];let total=0;\
             for(;;){{const r=await rd.read();if(r.done)break;chunks.push(r.value);total+=r.value.length;}}\
             const bytes=new Uint8Array(total);let off=0;\
             for(const c of chunks){{bytes.set(c,off);off+=c.length;}}\
             const dv=new DataView(bytes.buffer);\
             const gl=dv.getUint32(4,true),wl=dv.getUint32(8,true),\
             fl=dv.getUint32(12,true),vl=dv.getUint32(16,true);\
             const glueText=new TextDecoder().decode(bytes.subarray(20,20+gl));\
             if(fl)window.__vizFont=bytes.subarray(20+gl+wl,20+gl+wl+fl);\
             if(vl)window.__vizVoice=bytes.subarray(20+gl+wl+fl,20+gl+wl+fl+vl);\
             const glueUrl=URL.createObjectURL(new Blob([glueText],{{type:'text/javascript'}}));\
             const glueMod=await import(glueUrl);\
             await glueMod.default({{module_or_path:bytes.subarray(20+gl,20+gl+wl)}});}}\
             catch(e){{$('viz-status').textContent=\
             'خطا / Error: '+(e&&e.message?e.message:e);}}\n</script>\n</body>\n</html>\n",
            csp = LESSON_CSP,
            title = escape_html(&self.title),
            lang = manifest_lang(&self.manifest_json),
            dir = if manifest_is_rtl(&self.manifest_json) {
                "rtl"
            } else {
                "ltr"
            },
            summary = manifest_summary_html(&self.manifest_json),
            slug = escape_html(&self.slug),
            manifest = escape_json_for_html(&self.manifest_json),
        )
    }
}

fn manifest_lang(manifest: &str) -> String {
    extract_between(manifest, "\"lang\":\"", "\"")
        .filter(|l| {
            !l.is_empty()
                && l.len() <= 12
                && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
        .unwrap_or("en")
        .to_string()
}

fn manifest_is_rtl(manifest: &str) -> bool {
    let lang = manifest_lang(manifest);
    let primary = lang.split('-').next().unwrap_or("");
    matches!(primary, "fa" | "ar" | "ur" | "ps" | "he")
}

/// Print/summary view: step titles + captions pulled from the manifest
/// (escaped), so Ctrl+P yields a readable handout without the canvas.
fn manifest_summary_html(manifest: &str) -> String {
    let mut out = String::new();
    let mut rest = manifest;
    while let Some(t) = extract_between(rest, "\"title\":\"", "\"") {
        let after = rest.find("\"title\":\"").unwrap() + 9 + t.len();
        let caption = extract_between(&rest[after..], "\"caption\":\"", "\"").unwrap_or("");
        out.push_str(&format!(
            "<h2>{}</h2><p>{}</p>",
            escape_html(&json_unescape(t)),
            escape_html(&json_unescape(caption))
        ));
        rest = &rest[after..];
        if out.len() > 64 * 1024 {
            break;
        }
    }
    out
}

fn json_unescape(s: &str) -> String {
    s.replace("\\u003c", "<")
        .replace("\\u003e", ">")
        .replace("\\u0026", "&")
        .replace("\\n", " ")
        .replace("\\\"", "\"")
        .replace("\\\\", "\\")
}

fn package_digest_parts(
    title: &str,
    slug: &str,
    manifest_json: &str,
    glue: &str,
    wasm: &[u8],
    font: Option<&[u8]>,
    voice: Option<&[u8]>,
) -> String {
    // No voice payload: legacy v3 seal, byte-identical, so every
    // existing lesson keeps verifying (zero regression). With a
    // voice payload the domain bumps to v4 and the payload is a
    // sealed part like any other.
    let mut buf = if voice.is_some() {
        b"visualize-rust-package-v4".to_vec()
    } else {
        b"visualize-rust-package-v3".to_vec()
    };
    let mut parts: Vec<&[u8]> = vec![
        LESSON_CSP.as_bytes(),
        title.as_bytes(),
        slug.as_bytes(),
        manifest_json.as_bytes(),
        glue.as_bytes(),
        wasm,
        font.unwrap_or(&[]),
    ];
    if let Some(v) = voice {
        parts.push(v);
    }
    for part in parts {
        buf.extend_from_slice(&(part.len() as u64).to_le_bytes());
        buf.extend_from_slice(part);
    }
    sha256_hex(&buf)
}

pub fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    let mut vals = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut nbits = 0;
    for c in s.bytes() {
        if c == b'=' || c.is_ascii_whitespace() {
            continue;
        }
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(format!("invalid base64 byte {c}")),
        } as u32;
        acc = (acc << 6) | v;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            vals.push((acc >> nbits) as u8);
        }
    }
    Ok(vals)
}

fn extract_between<'a>(html: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let a = html.find(start)? + start.len();
    let b = html[a..].find(end)? + a;
    Some(&html[a..b])
}

fn unescape_html(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Recompute the whole-package seal from an emitted HTML file alone and
/// compare with the embedded `viz-package-sha256`. Any tampering with
/// title, slug, manifest, glue, WASM payload or font payload fails.
pub fn verify_single_html(html: &str) -> Result<String, String> {
    let embedded = extract_between(html, "name=\"viz-package-sha256\" content=\"", "\"")
        .ok_or("missing viz-package-sha256 seal")?;
    let title =
        unescape_html(extract_between(html, "<title>", "</title>").ok_or("missing <title>")?);
    // Round 90: the shell repeats the title in meta description,
    // canvas aria-label and summary <h1>; those copies must match the
    // sealed <title> exactly (scenario harness found meta tamper
    // undetected). Fail-closed on mismatch or missing copy.
    let esc = escape_html(&title);
    for needle in [
        format!("name=\"description\" content=\"{esc} — interactive 3D lesson (offline)\""),
        format!("aria-label=\"{esc} — interactive 3D lesson. Drag to orbit"),
        format!("<h1>{esc}</h1>"),
    ] {
        if !html.contains(&needle) {
            return Err("package seal mismatch: title copy tampered or missing".into());
        }
    }
    let slug = unescape_html(
        extract_between(html, "name=\"viz-slug\" content=\"", "\"").ok_or("missing viz-slug")?,
    );
    let manifest_esc = extract_between(
        html,
        "id=\"viz-manifest\" type=\"application/json\">",
        "</script>",
    )
    .ok_or("missing viz-manifest")?;
    // The seal covers the manifest exactly as embedded (escaped form).
    let manifest = manifest_esc;
    let b64 = extract_between(html, "const b64=\"", "\";").ok_or("missing wasm payload")?;
    // Emitter splits </script / <!-- as <"+"... : undoing the split
    // must restore the '<', not delete it (round 89 scenario bug:
    // clean file failed verify whenever the payload contained one).
    let b64_clean = b64.replace("<\"+\"", "<");
    let gz = base91_decode(&b64_clean)
        .ok()
        .filter(|g| miniz_oxide::inflate::decompress_to_vec(g).is_ok())
        .map(Ok)
        .unwrap_or_else(|| base85_decode(b64))?;
    let inflated = miniz_oxide::inflate::decompress_to_vec(&gz)
        .map_err(|e| format!("wasm payload does not inflate: {e:?}"))?;
    // Round-10 payload: u32 glue length + glue + WASM in one deflate
    // stream. Legacy payload: WASM only, glue inlined in the module
    // script. Both verify; new files always emit the combined form.
    // Round-81 payload v2: "VIZ2" + u32 lengths glue/WASM/font/voice.
    let mut v2_font: Option<Vec<u8>> = None;
    let mut v2_voice: Option<Vec<u8>> = None;
    let (glue_owned, wasm): (String, Vec<u8>) = if inflated.len() > 20 && &inflated[..4] == b"VIZ2"
    {
        let lens: Vec<usize> = (0..4)
            .map(|i| {
                u32::from_le_bytes(inflated[4 + i * 4..8 + i * 4].try_into().unwrap()) as usize
            })
            .collect();
        if 20 + lens.iter().sum::<usize>() != inflated.len() {
            return Err("payload v2 lengths out of range".into());
        }
        let (gl, wl, fl, vl) = (lens[0], lens[1], lens[2], lens[3]);
        let glue = String::from_utf8(inflated[20..20 + gl].to_vec())
            .map_err(|_| "payload glue is not UTF-8".to_string())?;
        if fl > 0 {
            v2_font = Some(inflated[20 + gl + wl..20 + gl + wl + fl].to_vec());
        }
        if vl > 0 {
            v2_voice = Some(inflated[20 + gl + wl + fl..20 + gl + wl + fl + vl].to_vec());
        }
        (glue, inflated[20 + gl..20 + gl + wl].to_vec())
    } else if inflated.len() > 4 && &inflated[..4] != b"\0asm" {
        let gl = u32::from_le_bytes(inflated[..4].try_into().unwrap()) as usize;
        if 4 + gl > inflated.len() {
            return Err("payload glue length out of range".into());
        }
        let glue = String::from_utf8(inflated[4..4 + gl].to_vec())
            .map_err(|_| "payload glue is not UTF-8".to_string())?;
        (glue, inflated[4 + gl..].to_vec())
    } else {
        let glue = extract_between(html, "<script type=\"module\">\n", "\nconst b64=\"")
            .ok_or("missing module glue")?
            .to_string();
        (glue, inflated)
    };
    let glue = glue_owned.as_str();
    let font = if v2_font.is_some() {
        v2_font
    } else {
        match extract_between(
            html,
            "id=\"viz-font\" type=\"application/octet-stream\" data-enc=\"b85\">",
            "</script>",
        ) {
            Some(f) => Some(base85_decode(f.trim())?),
            None => None,
        }
    };
    let voice = if v2_voice.is_some() {
        v2_voice
    } else {
        match extract_between(
            html,
            "id=\"viz-voice\" type=\"application/octet-stream\" data-enc=\"b85\">",
            "</script>",
        ) {
            Some(f) => Some(base85_decode(f.trim())?),
            None => None,
        }
    };
    let computed = package_digest_parts(
        &title,
        &slug,
        manifest,
        glue,
        &wasm,
        font.as_deref(),
        voice.as_deref(),
    );
    if computed == embedded {
        Ok(computed)
    } else {
        Err(format!(
            "package seal mismatch: embedded {embedded}, computed {computed} (file tampered or corrupt)"
        ))
    }
}

/// The Content-Security-Policy declared by a built lesson HTML file,
/// if any (`visualize check` compares it against [`LESSON_CSP`]).
pub fn csp_of(html: &str) -> Option<&str> {
    extract_between(
        html,
        "<meta http-equiv=\"Content-Security-Policy\" content=\"",
        "\"",
    )
}

/// Embed JSON inside <script type="application/json"> safely: escaping
/// <, >, & as \uXXXX is valid inside JSON strings and makes every
/// spelling of </script> (any case, with spaces) impossible, unlike a
/// case-sensitive string replace (audit H1). U+2028/29 escaped too.
fn escape_json_for_html(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        match c {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c => out.push(c),
        }
    }
    out
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg() -> LessonPackage {
        LessonPackage {
            title: "How a jet engine <works>".into(),
            slug: "turbofan".into(),
            wasm: b"\0asm\x01\0\0\0fake-wasm-payload".to_vec(),
            glue_js: "async function __wbg_init(){}\nexport { initSync, __wbg_init as default };"
                .into(),
            manifest_json: "{\"slug\":\"turbofan\"}".into(),
            font_payload: None,
            voice_payload: None,
        }
    }

    #[test]
    fn base64_known_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn base91_roundtrip_and_smaller() {
        for len in 0..128usize {
            let data: Vec<u8> = (0..len).map(|i| (i * 131 + len * 7) as u8).collect();
            let enc = base91_encode(&data);
            assert!(!enc.contains(['"', '\\', '`']));
            assert_eq!(base91_decode(&enc).unwrap(), data, "len {len}");
        }
        let data = vec![9u8; 100_000];
        assert!(base91_encode(&data).len() < base85_encode(&data).len());
    }

    #[test]
    fn base85_roundtrip_and_safety() {
        for len in 0..64usize {
            let data: Vec<u8> = (0..len).map(|i| (i * 37 + len * 11) as u8).collect();
            let enc = base85_encode(&data);
            assert!(!enc.contains(['"', '<', '\\', '`']));
            assert_eq!(base85_decode(&enc).unwrap(), data);
        }
        assert!(base85_decode("!").is_err());
        // 6.25% smaller than base64 on payload-sized input.
        let data = vec![7u8; 3000];
        assert!(base85_encode(&data).len() < base64_encode(&data).len());
    }

    #[test]
    fn verify_restores_split_script_sequence_in_payload() {
        // Round 89: basE91 payload containing </script or <!-- is
        // split across JS concatenation (<"+"...); verify must
        // restore the '<' or the clean file fails its own seal
        // (scenario seed 1089 tamper-clean-fails, i=42862).
        let p = pkg();
        let html = p.to_single_html();
        assert!(verify_single_html(&html).is_ok());
        // Simulate the emitter split at the first payload '<':
        // JS string value is unchanged, verify must still pass.
        let b64_start = html.find("const b64=\"").unwrap() + 11;
        let rel = html[b64_start..]
            .find('<')
            .expect("payload contains a '<' to split");
        let at = b64_start + rel;
        let split = format!("{}<\"+\"{}", &html[..at], &html[at + 1..]);
        assert!(
            verify_single_html(&split).is_ok(),
            "split-payload clean file must verify"
        );
    }

    #[test]
    fn audit_manifest_script_injection_escaped() {
        let mut p = pkg();
        p.manifest_json = "{\"topic\":\"</SCRIPT><script>alert(1)</script>\"}".into();
        let html = p.to_single_html();
        assert_eq!(html.to_lowercase().matches("</script").count(), 2);
        assert!(html.contains("\\u003c/SCRIPT\\u003e"));
    }

    #[test]
    fn package_seal_covers_manifest_glue_and_font() {
        let mut p = pkg();
        p.font_payload = Some(vec![1, 2, 3, 4, 5]);
        let html = p.to_single_html();
        assert_eq!(verify_single_html(&html).unwrap(), p.package_digest());
        // Tamper each sealed part in turn: every one must fail.
        for tampered in [
            html.replacen("turbofan", "turbofax", 1),
            html.replacen("const b64=\"", "const b64=\"A", 1),
            // font rides in payload v2: corrupting payload breaks seal
            html.replacen("const b64=\"", "const b64=\"zzzz", 1),
            html.replacen("<title>How a jet engine", "<title>How a jet enginf", 1),
            // Round 90: title copies outside <title> are seal-checked.
            html.replacen(
                "content=\"How a jet engine",
                "content=\"How a jet enginf",
                1,
            ),
            html.replacen("<h1>How a jet engine", "<h1>How a jet enginf", 1),
            html.replacen(
                "aria-label=\"How a jet engine",
                "aria-label=\"How a jet enginf",
                1,
            ),
        ] {
            assert!(verify_single_html(&tampered).is_err(), "tamper undetected");
        }
        // No-font package also verifies.
        let q = pkg();
        assert!(verify_single_html(&q.to_single_html()).is_ok());
        // Round 76: voice payload embeds, seals, tamper fails;
        // removing it breaks the v4 seal too.
        let mut v = pkg();
        v.voice_payload = Some(vec![9, 8, 7, 6, 5, 4]);
        let vhtml = v.to_single_html();
        // Round 81: voice rides inside the deflate payload v2.
        assert!(vhtml.contains("__vizVoice"));
        assert_eq!(verify_single_html(&vhtml).unwrap(), v.package_digest());
        let tampered = vhtml.replacen("const b64=\"", "const b64=\"A", 1);
        assert!(verify_single_html(&tampered).is_err());
        // Regression (round 3): serializer-escaped <, >, & in manifest
        // text must not break the seal (quantum/recursion lessons).
        let mut r = pkg();
        r.manifest_json = "{\"slug\":\"x\",\"text\":\"a \\u003e b & c < d\"}".into();
        assert!(verify_single_html(&r.to_single_html()).is_ok());
    }

    #[test]
    fn strip_custom_sections_and_combined_payload_shrink() {
        // Minimal WASM: header + custom section + type section.
        let mut wasm = b"\0asm\x01\0\0\0".to_vec();
        wasm.extend_from_slice(&[0, 8, 4]);
        wasm.extend_from_slice(b"name");
        wasm.extend_from_slice(&[1, 2, 3]);
        wasm.extend_from_slice(&[1, 4, 1, 0x60, 0, 0]);
        let stripped = strip_wasm_custom_sections(&wasm);
        assert_eq!(stripped.len(), wasm.len() - 10);
        assert_eq!(strip_wasm_custom_sections(b"not wasm"), b"not wasm");
        // Repetitive glue must not ride raw: combined payload HTML is
        // far smaller than glue + wasm inlined separately.
        let mut p = pkg();
        p.glue_js = format!(
            "async function __wbg_init(){{}}\n{}",
            "// glue line\n".repeat(4000)
        );
        let html = p.to_single_html();
        assert!(html.len() < p.glue_js.len() / 2, "{}", html.len());
        assert!(verify_single_html(&html).is_ok());
    }

    #[test]
    fn lesson_shell_carries_strict_csp() {
        let p = pkg();
        let html = p.to_single_html();
        assert_eq!(csp_of(&html), Some(LESSON_CSP));
        // CSP meta precedes the style block and module script it governs.
        let csp_at = html.find("Content-Security-Policy").unwrap();
        assert!(csp_at < html.find("<style>").unwrap());
        assert!(csp_at < html.find("<script type=\"module\">").unwrap());
        assert!(html.find("<meta charset").unwrap() < csp_at);
        // Default-deny with only the shell's allowances; no remote
        // origins, no bare unsafe-eval (wasm-unsafe-eval is distinct).
        for directive in [
            "default-src 'none'",
            "script-src 'unsafe-inline' blob: 'wasm-unsafe-eval'",
            "style-src 'unsafe-inline'",
            "img-src data: blob:",
            "connect-src 'none'",
            "worker-src 'none'",
            "frame-src 'none'",
            "object-src 'none'",
            "base-uri 'none'",
            "form-action 'none'",
        ] {
            assert!(LESSON_CSP.contains(directive), "{directive}");
        }
        for token in LESSON_CSP.split([' ', ';']) {
            assert_ne!(token, "'unsafe-eval'");
            assert!(!token.starts_with("http"), "{token}");
            assert_ne!(token, "*");
        }
        // Removing/weakening the policy is detectable by check.
        let stripped = html.replace(LESSON_CSP, "default-src *");
        assert_ne!(csp_of(&stripped), Some(LESSON_CSP));
        assert_eq!(csp_of("<html></html>"), None);
    }

    #[test]
    fn single_html_is_offline_and_sealed() {
        let p = pkg();
        let html = p.to_single_html();
        assert!(html.contains("<canvas id=\"viz\""));
        assert!(html.contains(&p.digest()));
        assert!(html.contains("await import(glueUrl)"));
        assert!(
            !html.contains("async function __wbg_init"),
            "glue must ride compressed, not inline"
        );
        assert!(html.contains("jet engine &lt;works&gt;"));
        // No external references of any kind.
        for bad in [
            "http://",
            "https://",
            "src=\"http",
            "href=\"http",
            "@import",
        ] {
            assert!(!html.contains(bad), "external ref {bad}");
        }
        // Reproducible: same package, same bytes.
        assert_eq!(html, p.to_single_html());
        // Digest is tamper-evident.
        let mut q = pkg();
        q.wasm.push(0);
        assert_ne!(p.digest(), q.digest());
    }

    #[test]
    fn minify_glue_drops_comments_and_indent_keeps_code_and_templates() {
        let glue = "/* @ts-self-types=\"./x.d.ts\" */\n\n/**\n * @returns {void}\n */\nexport function start() {\n    wasm.start();\n}\n// Cast intrinsic for `Closure`.\nconst s = `line1\n   indented template ${1}`;\nconst t = \"// not a comment\";\n";
        let m = minify_glue(glue);
        assert!(m.contains("export function start() {"));
        assert!(m.contains("wasm.start();"));
        assert!(!m.contains("@ts-self-types") && !m.contains("@returns"));
        assert!(!m.contains("Cast intrinsic"));
        // Template literal content is byte-preserved, incl. indent.
        assert!(m.contains("   indented template ${1}`;"));
        assert!(m.contains("const t = \"// not a comment\";"));
        assert!(m.len() < glue.len());
    }
}

#[cfg(test)]
mod sha256_vector_tests {
    #[test]
    fn sha256_matches_fips_vectors() {
        assert_eq!(
            super::sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            super::sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }
}
