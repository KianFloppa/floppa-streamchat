// /api/downloads: totals of the download counter (see _middleware.js), past 30 days and all time.
// Read-only; only the two fixed counter ids leave the counter.
export async function onRequestGet({ env }) {
  const zero = { d30: 0, all: 0 };
  let out = { download: zero, update: zero };
  try {
    if (env.PRESENCE) {
      const stub = env.PRESENCE.get(env.PRESENCE.idFromName("floppastreamchat"));
      const t = await (await stub.fetch("https://do/clicks")).json();
      const pick = id => ({ d30: +(t.d30 && t.d30[id]) || 0, all: +(t.all && t.all[id]) || 0 });
      out = { download: pick("download"), update: pick("app-update") };
    }
  } catch (e) {}
  return Response.json(out, { headers: { "cache-control": "public, max-age=60" } });
}
