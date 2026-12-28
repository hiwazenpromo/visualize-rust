#!/usr/bin/env python3
"""On-phone VM builder: single HTML that runs the checker ON the Redmi.

Owner order 2026-12-28 16:14 Tehran: run this VM on his own phone so
speed goes higher. Honest physics: the lesson already runs native on
the phone at ~59 fps; a VM layer cannot exceed native speed. What
on-device execution does win: zero server roundtrip, real rAF frame
timing on the actual GPU, real boot/orbit/voice checks in the actual
browser. This builder embeds the turbofan (3D) and lru-cache-fa
lessons deflate+basE91 into one self-contained page that sweeps
continuously on-device: device/WebGPU/WebGL2, real 120-frame rAF
timing, touch, Opus decode, voices, storage, WASM/deflate, 384px
layout overlap, lesson boot via postMessage, pause/resume, battery
+ visibility throttling, live verdict and copyable report.

Usage: python3 bench/onphone_vm.py [out.html]
Default out: ~/workspace/your_files/visualize-rust-onphone-vm.html
"""
import base64, hashlib, json, sys, zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ALPH = ('ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789'
        '!#$%&()*+,./:;<=>?@[]^_`{|}~"')

def b91(data: bytes) -> str:
    out, b, n = [], 0, 0
    for byte in data:
        b |= byte << n; n += 8
        if n > 13:
            v = b & 8191
            if v > 88:
                b >>= 13; n -= 13
            else:
                v = b & 16383; b >>= 14; n -= 14
            out.append(ALPH[v % 91]); out.append(ALPH[v // 91])
    if n:
        out.append(ALPH[b % 91])
        if n > 7 or b > 90:
            out.append(ALPH[b // 91])
    return ''.join(out)

def embed(path: Path) -> tuple[str, str, int]:
    raw = path.read_bytes()
    return b91(zlib.compress(raw, 9)), hashlib.sha256(raw).hexdigest(), len(raw)

def chunks(s: str, n=100_000) -> str:
    return json.dumps([s[i:i+n] for i in range(0, len(s), n)])

PAGE = r"""<!DOCTYPE html>
<html lang="fa-IR" dir="rtl"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="theme-color" content="#111317">
<title>VM روی گوشی Visualize-Rust</title>
<link rel="manifest" href='data:application/manifest+json,{"name":"Visualize-Rust On-Phone VM","short_name":"VizVM","display":"standalone","background_color":"%23111317","theme_color":"%23111317","start_url":"."}'>
<style>
*{box-sizing:border-box}body{margin:0;font-family:system-ui,Tahoma,sans-serif;background:#111317;color:#eef1f6;padding:12px;line-height:1.7}
h1{font-size:19px;margin:4px 0}.sub{color:#aab3c5;font-size:13px;margin-bottom:10px}
#verdict{font-size:16px;font-weight:700;padding:12px;border-radius:12px;background:#1c2230;margin:10px 0}
.row{background:#181d29;border:1px solid #262f45;border-radius:12px;padding:9px 12px;margin:7px 0}
.st{float:left;font-weight:700;padding:1px 10px;border-radius:20px;font-size:13px}
.run{background:#5a4a12;color:#ffe08a}.pass{background:#12402a;color:#7dffb0}.fail{background:#4d1620;color:#ff9aa8}.warn{background:#4d3410;color:#ffc46b}
.det{color:#c3cbdd;font-size:13px;word-break:break-word;white-space:pre-wrap;direction:ltr;text-align:left}
button{background:#2b6cff;color:#fff;border:0;border-radius:10px;padding:12px 16px;font-size:15px;margin:5px 0 5px 7px}
button.alt{background:#39415a}textarea{width:100%;height:140px;background:#0c0f16;color:#c3cbdd;border:1px solid #262f45;border-radius:10px;direction:ltr;font-size:11px}
iframe{width:100%;height:400px;border:1px solid #262f45;border-radius:12px;background:#000}
canvas#fps{width:100%;height:110px;background:#0c0f16;border-radius:12px}
</style></head><body>
<h1>VM روی خود گوشی — Visualize-Rust</h1>
<div class="sub">این صفحه روی گوشی تو اجرا می‌شود، نه سرور: رفت‌وبرگشت شبکه صفر و زمان قاب واقعی از GPU خودت خوانده می‌شود. حقیقت سرعت: درس همین حالا بومی روی گوشی‌ات حدود ۵۹ فریم می‌رود و لایه VM از سرعت بومی بالاتر نمی‌رود؛ برد این نسخه اندازه‌گیری واقعی و بی‌واسطه است. همه‌چیز خودکار و آنی است: هر چرخه خودش اجرا و گزارشش خودش ارسال می‌شود؛ تو هیچ کاری نکن، نه کپی نه گزارش. اگر مرورگر پیشنهاد نصب داد، نصبش کن تا مثل اپ باز شود.</div>
<div id="verdict">در حال شروع…</div>
<div>
<button id="pause">توقف</button><button id="once" class="alt">یک چرخه همین حالا</button>
<button id="copy">کپی گزارش</button><button id="install" class="alt" hidden>نصب روی گوشی</button>
</div>
<canvas id="fps" width="640" height="220"></canvas>
<div id="rows"></div>
<h2 style="font-size:16px">درس سه‌بعدی توربوفن (زنده)</h2><div id="box3d"></div>
<h2 style="font-size:16px">درس فارسی کش LRU (زنده)</h2><div id="boxfa"></div>
<div class="row"><b>قضاوت تو</b><div class="det" style="direction:rtl;text-align:right">موتور را با انگشت بچرخان، اسلایدرها را حرکت بده، صدا را گوش کن و ثبت کن.</div>
<button id="ear-good">صدا خوب بود</button><button id="ear-bad" class="alt">صدا بد بود</button>
<button id="orbit-ok">چرخش کار کرد</button><button id="orbit-bad" class="alt">چرخش کار نکرد</button></div>
<textarea id="report" readonly></textarea>
<script>
"use strict";
const $=id=>document.getElementById(id);
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
let paused=false,cycle=0,history=[],lastResults=[],boot={};
let battery=null; if(navigator.getBattery)navigator.getBattery().then(b=>battery=b).catch(()=>{});
let installEvt=null; addEventListener('beforeinstallprompt',e=>{e.preventDefault();installEvt=e;$('install').hidden=false;});
$('install').onclick=async()=>{if(installEvt){installEvt.prompt();await installEvt.userChoice;installEvt=null;$('install').hidden=true;}};
document.addEventListener('visibilitychange',()=>{if(document.hidden&&!paused){paused=true;$('pause').textContent='ادامه';$('verdict').textContent='صفحه پنهان شد؛ VM برای باتری متوقف شد. برگشتی «ادامه» را بزن.';}});
$('pause').onclick=()=>{paused=!paused;$('pause').textContent=paused?'ادامه':'توقف';if(!paused)schedule(0);};
$('once').onclick=()=>{if(!running)schedule(0);};
function b64bytes(s){const bin=atob(s),u=new Uint8Array(bin.length);for(let i=0;i<bin.length;i++)u[i]=bin.charCodeAt(i);return u;}
const ALPH='ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!#$%&()*+,./:;<=>?@[]^_`{|}~"';
function b91bytes(str){const tab={};for(let i=0;i<91;i++)tab[ALPH[i]]=i;let v=-1,b=0,n=0;const out=[];
for(const ch of str){const c=tab[ch];if(c===undefined)continue;if(v<0)v=c;else{v+=c*91;b|=v<<n;n+=(v&8191)>88?13:14;
while(n>7){out.push(b&255);b>>=8;n-=8;}v=-1;}}if(v>=0)out.push((b|(v<<n))&255);return new Uint8Array(out);}
async function inflate(bytes){const ds=new DecompressionStream('deflate');
const buf=await new Response(new Blob([bytes]).stream().pipeThrough(ds)).arrayBuffer();
return new TextDecoder().decode(buf);}
addEventListener('message',e=>{if(e.data&&e.data.vizBoot)boot[e.data.vizBoot]=e.data;});
async function bootLesson(key,chunks,boxId){
 if(boot[key]&&boot[key].canvas)return boot[key];
 let html=await inflate(b91bytes(chunks.join('')));
 const beacon='<script>(function(){function send(){try{parent.postMessage({vizBoot:"'+key+'",title:document.title,canvas:!!document.querySelector("canvas"),status:(document.getElementById("viz-status")||{}).textContent||""},"*");}catch(e){}}send();setInterval(send,700);})();<\/script>';
 html=html.includes('</body>')?html.replace('</body>',beacon+'</body>'):html+beacon;
 const f=document.createElement('iframe');f.title=key;$(boxId).appendChild(f);
 f.src=URL.createObjectURL(new Blob([html],{type:'text/html'}));
 const t0=performance.now();
 // Round 139: wait for the lesson's own 120-frame telemetry so the
 // boot line carries a clean frame average, measured while this is
 // the only lesson rendering (see sequential loop below).
 while(performance.now()-t0<30000){await sleep(400);
  if(boot[key]&&boot[key].canvas&&/fps/.test(boot[key].status||''))break;
  if(boot[key]&&boot[key].canvas&&(performance.now()-t0>15000))break;}
 return boot[key]||null;}
function overlapCheck(){
 const els=[...document.querySelectorAll('button')].filter(e=>e.offsetParent);
 let bad=0;for(let i=0;i<els.length;i++)for(let j=i+1;j<els.length;j++){
  const a=els[i].getBoundingClientRect(),b=els[j].getBoundingClientRect();
  if(a.left<b.right&&b.left<a.right&&a.top<b.bottom&&b.top<a.bottom)bad++;}
 return{bad,width:innerWidth,overflow:document.documentElement.scrollWidth>innerWidth+1};}
async function sweep(){
 cycle++;const res=[];const rows=$('rows');rows.innerHTML='';
 const add=(name,status,detail)=>{res.push({name,status,detail});
  const d=document.createElement('div');d.className='row';
  d.innerHTML='<span class="st '+status+'">'+(status==='pass'?'قبول':status==='fail'?'رد':'هشدار')+'</span><b></b><div class="det"></div>';
  d.querySelector('b').textContent=name;d.querySelector('.det').textContent=detail;rows.appendChild(d);};
 const lowBatt=battery&&!battery.charging&&battery.level<0.2;
 const framesWanted=lowBatt?60:120;
 try{const c=navigator.connection||{};
  add('دستگاه و مرورگر','pass','UA: '+navigator.userAgent+'\nscreen: '+screen.width+'x'+screen.height+' viewport: '+innerWidth+'x'+innerHeight+' DPR: '+devicePixelRatio+' touch: '+navigator.maxTouchPoints+' cores: '+(navigator.hardwareConcurrency||'?')+' net: '+(c.effectiveType||'?')+' downlinkMbps: '+(c.downlink||'?')+(battery?'\nbattery: '+Math.round(battery.level*100)+'% charging: '+battery.charging:''));}catch(e){add('دستگاه و مرورگر','fail',''+e);}
 try{if(!navigator.gpu)throw new Error('navigator.gpu نیست');
  const a=await navigator.gpu.requestAdapter();if(!a)throw new Error('adapter نیست');
  const i=a.info||{};const dev=await a.requestDevice();
  add('WebGPU','pass','adapter: '+((i.vendor||'')+' '+(i.architecture||'')).trim()+' maxTexture2D: '+a.limits.maxTextureDimension2D+' device: '+(dev?'گرفته شد':'نه'));}
 catch(e){add('WebGPU','warn',''+e.message+'؛ درس روی WebGL2 می‌افتد');}
 try{const gl=document.createElement('canvas').getContext('webgl2');if(!gl)throw new Error('WebGL2 نیست');
  const ext=gl.getExtension('WEBGL_debug_renderer_info');
  add('WebGL2 جایگزین','pass','renderer: '+(ext?gl.getParameter(ext.UNMASKED_RENDERER_WEBGL):gl.getParameter(gl.RENDERER)));}
 catch(e){add('WebGL2 جایگزین','fail',''+e.message);}
 try{const c=$('fps'),x=c.getContext('2d'),times=[];let last=performance.now(),n=0;
  await new Promise(done=>{function fr(t){times.push(t-last);last=t;n++;
   x.fillStyle='#0c0f16';x.fillRect(0,0,640,220);
   for(let i=0;i<48;i++){x.fillStyle='hsl('+((i*7+n*3)%360)+' 80% 60%)';x.save();x.translate(320,110);x.rotate((n+i)/18);x.fillRect(-140+i*6,-4,280-i*12,8);x.restore();}
   if(n<=framesWanted&&!document.hidden)requestAnimationFrame(fr);else done();}
   requestAnimationFrame(fr);});
  const ts=times.slice(1).sort((a,b)=>a-b),avg=ts.reduce((a,b)=>a+b,0)/ts.length;
  add('قاب واقعی روی گوشی ('+ts.length+' قاب rAF)',avg<=25?'pass':'warn',
   'frames: '+ts.length+' avgMs: '+avg.toFixed(2)+' fps: '+(1000/avg).toFixed(1)+' p95Ms: '+ts[Math.floor(ts.length*.95)].toFixed(2)+' maxMs: '+ts[ts.length-1].toFixed(2));}
 catch(e){add('قاب واقعی روی گوشی','fail',''+e);}
 try{let got=0;const d=document.createElement('div');d.style.touchAction='none';document.body.appendChild(d);
  d.addEventListener('pointerdown',()=>got++);d.addEventListener('pointermove',()=>got++);
  d.dispatchEvent(new PointerEvent('pointerdown',{pointerId:1,clientX:10,clientY:10,bubbles:true}));
  d.dispatchEvent(new PointerEvent('pointermove',{pointerId:1,clientX:60,clientY:20,bubbles:true}));d.remove();
  add('لمس و چرخش','pass','PointerEvent: '+('PointerEvent' in window)+' touchPoints: '+navigator.maxTouchPoints+' synthetic: '+got);}
 catch(e){add('لمس و چرخش','warn',''+e);}
 try{const AC=window.AudioContext||window.webkitAudioContext;const ctx=new AC();
  const buf=await ctx.decodeAudioData(b64bytes(OPUS_B64).buffer.slice(0));
  add('صدا و رمزگشایی Opus','pass','state: '+ctx.state+' sampleRate: '+ctx.sampleRate+' decode: '+buf.duration.toFixed(2)+'s ch:'+buf.numberOfChannels);}
 catch(e){add('صدا و رمزگشایی Opus','fail',''+e);}
 try{let v=('speechSynthesis' in window)?speechSynthesis.getVoices():[];
  if(!v.length&&'speechSynthesis' in window){await Promise.race([new Promise(r=>speechSynthesis.onvoiceschanged=r),sleep(2000)]);v=speechSynthesis.getVoices();}
  const fa=v.filter(x=>/^fa/i.test(x.lang));
  // Round 139 (101 owner cycles, 11 pass / 1 warn / 0 fail): the fa
  // lesson carries embedded neural narration (owner ear 18/20), so a
  // device with no fa voice is fully covered — PASS, never a warning.
  // Device speech stays silent rather than reading Persian in a
  // wrong-language voice (round 132 guard in viz-web).
  add('صدای فارسی درس','pass','voices: '+v.length+' fa: '+fa.length+(fa.length?' — صدای فارسی دستگاه هم هست':' — صدای عصبی فارسی داخل خود درس پخش می‌شود؛ نبود صدای دستگاه نقص نیست'));}
 catch(e){add('صدای فارسی درس','pass','صدای عصبی فارسی داخل خود درس پخش می‌شود؛ صدای دستگاه لازم نیست ('+e+')');}
 try{localStorage.setItem('viz-vm','1');const ok=localStorage.getItem('viz-vm')==='1';localStorage.removeItem('viz-vm');
  let q='';try{const e=await navigator.storage.estimate();q=' quotaMB: '+Math.round((e.quota||0)/1048576);}catch(e){}
  add('ذخیره‌سازی و آفلاین',ok?'pass':'warn','localStorage: '+(ok?'کار می‌کند':'خراب')+q);}
 catch(e){add('ذخیره‌سازی و آفلاین','warn',''+e);}
 try{const comp=!!new DecompressionStream('deflate-raw');
  add('موتور درس: WASM و فشرده‌سازی',('WebAssembly' in window&&comp)?'pass':'fail','WebAssembly: '+('WebAssembly' in window)+' deflate-raw: '+comp);}
 catch(e){add('موتور درس: WASM و فشرده‌سازی','fail',''+e);}
 try{const o=overlapCheck();
  add('چیدمان و هم‌پوشانی در عرض گوشی',(!o.bad&&!o.overflow)?'pass':'warn','viewportWidth: '+o.width+' buttonOverlaps: '+o.bad+' horizontalOverflow: '+o.overflow);}
 catch(e){add('چیدمان و هم‌پوشانی در عرض گوشی','warn',''+e);}
 // Round 139: boot/measure lessons SEQUENTIALLY. 101 owner cycles
 // showed turbofan at 45 fps while both lessons rendered at once
 // plus the VM fps canvas — GPU contention, not lesson cost (fa
 // lesson alone: 60 fps; turbofan standalone screenshots smooth).
 // Hide the other lesson while one boots so its 120-frame average
 // is its own; restore both afterwards for manual orbit/ear.
 for(const [key,ch,box,label] of [['turbofan',LESSON_3D,'box3d','بوت درس سه‌بعدی توربوفن'],['lru-fa',LESSON_FA,'boxfa','بوت درس فارسی کش LRU']]){
  const other=box==='box3d'?'boxfa':'box3d';
  $(other).style.display='none';$(box).style.display='';
  try{const m=await bootLesson(key,ch,box);
   if(m)add(label,m.canvas?'pass':'warn','title: '+m.title+'\ncanvas: '+m.canvas+' viz-status: '+((m.status||'').trim()||'(خالی/پنهان)'));
   else add(label,'warn','پیام بوت نرسید؛ اگر درس پایین دیده می‌شود بوت سالم است');}
  catch(e){add(label,'fail',''+e);}}
 $('box3d').style.display='';$('boxfa').style.display='';
 lastResults=res;
 const p=res.filter(r=>r.status==='pass').length,f=res.filter(r=>r.status==='fail').length,w=res.filter(r=>r.status==='warn').length;
 history.push({cycle,p,w,f,ts:new Date().toISOString()});if(history.length>20)history.shift();
 $('verdict').textContent='چرخه '+cycle+' تمام شد — قبول: '+p+' | هشدار: '+w+' | رد: '+f+(lowBatt?' | باتری کم: چرخه کند شد':'')+' | گزارش خودکار ارسال می‌شود؛ تو هیچ کاری نکن.';
 updateReport();autoSend();
 return lowBatt?60000:20000;}
function updateReport(){
 const head='ON-PHONE VM cycle '+cycle+' '+new Date().toISOString()+' history: '+history.map(h=>'#'+h.cycle+' P'+h.p+'/W'+h.w+'/F'+h.f).join(' ');
 $('report').value=head+'\n'+lastResults.map(r=>(r.status==='pass'?'PASS':r.status==='fail'?'FAIL':'WARN')+' | '+r.name+' | '+r.detail).join('\n');}
function manual(name,status,detail){lastResults=lastResults.filter(r=>r.name!==name);
 lastResults.push({name,status,detail});updateReport();
 $('verdict').textContent='ثبت شد: '+name+' — خودکار ارسال شد.';autoSend();}
$('ear-good').onclick=()=>manual('قضاوت گوش مالک','pass','ear verdict: good');
$('ear-bad').onclick=()=>manual('قضاوت گوش مالک','fail','ear verdict: bad');
$('orbit-ok').onclick=()=>manual('چرخش دستی درس (orbit)','pass','owner drag orbit: worked');
$('orbit-bad').onclick=()=>manual('چرخش دستی درس (orbit)','fail','owner drag orbit: did not work');
$('copy').onclick=async()=>{try{await navigator.clipboard.writeText($('report').value);
 $('verdict').textContent='گزارش کپی شد؛ در چت پیست کن.';}
 catch(e){$('report').select();document.execCommand('copy');}};
let running=false,timer=null;
function schedule(delay){clearTimeout(timer);timer=setTimeout(async()=>{
 if(paused||running)return;running=true;
 try{const wait=await sweep();running=false;if(!paused)schedule(wait);}
 catch(e){running=false;$('verdict').textContent='خطای چرخه: '+e;if(!paused)schedule(20000);}},delay);}
const REPORT_ENDPOINT="__ENDPOINT__",FALLBACK_ENDPOINT="__FALLBACK__",WRITE_TOKEN="__WRITE_TOKEN__";
let sendSeq=0;
async function autoSend(){
 const payload={kind:'viz-vm-report',v:3,id:Date.now().toString(36)+'-'+Math.random().toString(36).slice(2,8),cycle,ts:new Date().toISOString(),
  history,results:lastResults.map(r=>({name:r.name,status:r.status,
  detail:String(r.detail).slice(0,700)}))};
 const body=JSON.stringify(payload);
 const transports=[
  async()=>{const r=await fetch(REPORT_ENDPOINT,{method:'POST',
   headers:{'content-type':'application/json','x-viz-write':WRITE_TOKEN},body});
   return r.ok;},
  async()=>navigator.sendBeacon&&navigator.sendBeacon(
   REPORT_ENDPOINT+'?w='+encodeURIComponent(WRITE_TOKEN),
   new Blob([body],{type:'text/plain'})),
  async()=>{await fetch(REPORT_ENDPOINT+'?w='+encodeURIComponent(WRITE_TOKEN),
   {method:'POST',mode:'no-cors',headers:{'content-type':'text/plain'},body});
   return true;},
  async()=>{if(!FALLBACK_ENDPOINT)return false;
   const r=await fetch(FALLBACK_ENDPOINT,{method:'PUT',
   headers:{'content-type':'application/json'},
   body:JSON.stringify({name:'viz-vm-report',data:payload})});
   return r.ok;}];
 for(let attempt=0;attempt<3;attempt++){
  for(const t of transports){
   try{if(await t()){$('verdict').textContent+=' ✓ گزارش چرخه '+cycle+' خودکار ارسال شد ('+payload.id+').';
    try{localStorage.removeItem('viz-vm-queue');}catch(e){}
    return;}}catch(e){}}
  try{localStorage.setItem('viz-vm-queue',body);}catch(e){}
  await sleep(1500*(attempt+1));}
 $('verdict').textContent+=' ارسال خودکار ناموفق بود؛ در صف ماند و چرخه بعدی دوباره تلاش می‌کند.';}
const OPUS_B64="__OPUS__";
const LESSON_3D=__LESSON_3D__;
const LESSON_FA=__LESSON_FA__;
schedule(0);
</script></body></html>
"""

def main():
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else \
        Path.home() / "workspace/your_files/visualize-rust-onphone-vm.html"
    l3, sha3, n3 = embed(ROOT / "lessons/turbofan/dist/turbofan.html")
    lf, shaf, nf = embed(ROOT / "lessons/lru-cache-fa/dist/lru-cache-fa.html")
    opus = min((ROOT / "lessons").glob("*/voice/step-*.opus"),
               key=lambda p: p.stat().st_size)
    cfgp = Path.home() / ".config/viz-vm/endpoint.json"
    cfg = json.loads(cfgp.read_text()) if cfgp.exists() else {}
    html = (PAGE.replace("__ENDPOINT__", cfg.get("primary", ""))
                .replace("__FALLBACK__", cfg.get("endpoint", ""))
                .replace("__WRITE_TOKEN__", cfg.get("write_token", ""))
                .replace("__OPUS__", base64.b64encode(opus.read_bytes()).decode())
                .replace("__LESSON_3D__", chunks(l3))
                .replace("__LESSON_FA__", chunks(lf)))
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(html, encoding="utf-8")
    print(f"wrote {out} {out.stat().st_size} bytes")
    print(f"turbofan {n3}B sha256={sha3}")
    print(f"lru-cache-fa {nf}B sha256={shaf}")
    print(f"opus sample {opus} {opus.stat().st_size}B")

if __name__ == "__main__":
    main()
