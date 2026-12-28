// Visualize-Rust on-phone VM report receiver (round 137).
// Separate worker; live VLESS workers untouched. Write token in page is
// write-only (POST capped report). Read token never leaves this VM.
const CORS = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "POST,GET,OPTIONS",
  "Access-Control-Allow-Headers": "content-type,x-viz-write,x-viz-read",
  "Access-Control-Max-Age": "86400",
};
const json = (o, s = 200) =>
  new Response(JSON.stringify(o), {
    status: s,
    headers: { "content-type": "application/json", ...CORS },
  });

export default {
  async fetch(req, env) {
    const url = new URL(req.url);
    if (req.method === "OPTIONS") return new Response(null, { headers: CORS });
    if (url.pathname === "/health") return json({ ok: true, svc: "viz-vm-receiver" });
    if (url.pathname === "/report" && req.method === "POST") {
      if (req.headers.get("x-viz-write") !== env.WRITE_TOKEN)
        return json({ ok: false, error: "bad write token" }, 403);
      const text = await req.text();
      if (text.length > 16384) return json({ ok: false, error: "too large" }, 413);
      let body;
      try { body = JSON.parse(text); } catch { return json({ ok: false, error: "bad json" }, 400); }
      if (body.kind !== "viz-vm-report" || !Array.isArray(body.results) ||
          body.results.length > 40)
        return json({ ok: false, error: "bad shape" }, 400);
      // rate cap: 60 reports/minute bucket
      const bucket = "rate:" + Math.floor(Date.now() / 60000);
      const n = parseInt((await env.KV.get(bucket)) || "0", 10);
      if (n >= 60) return json({ ok: false, error: "rate" }, 429);
      await env.KV.put(bucket, String(n + 1), { expirationTtl: 180 });
      const id = Date.now().toString(36) + "-" +
        Math.random().toString(36).slice(2, 8);
      const record = JSON.stringify({ id, receivedAt: new Date().toISOString(), body });
      await env.KV.put("latest", record);
      await env.KV.put("report:" + id, record, { expirationTtl: 7 * 86400 });
      return json({ ok: true, id });
    }
    if (url.pathname === "/latest" && req.method === "GET") {
      if (req.headers.get("x-viz-read") !== env.READ_TOKEN)
        return json({ ok: false, error: "bad read token" }, 403);
      const v = await env.KV.get("latest");
      if (!v) return json({ ok: true, latest: null });
      return new Response(v, {
        headers: { "content-type": "application/json", ...CORS },
      });
    }
    return json({ ok: false, error: "not found" }, 404);
  },
};
