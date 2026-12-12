// Download counter for /FloppaStreamChat.exe (the only page route besides /api/*, see updates/_routes.json).
// A browser download counts as "download", the app's own updater (user agent "FloppaStreamChat/<version>") as
// "app-update". The counter keeps one per device per day (daily one-way hash) and only totals.
// Counting never blocks or changes the file: every installed copy updates itself from this address.
const BOT = /bot|crawl|spider|slurp|preview|fetch|curl|wget|python|monitor|scan/i;

export async function onRequest(context) {
  const { request, env } = context;
  const url = new URL(request.url);
  if (url.pathname === "/FloppaStreamChat.exe" && request.method === "GET" && env.PRESENCE) {
    try {
      const ua = (request.headers.get("user-agent") || "").slice(0, 200);
      const id = ua.startsWith("FloppaStreamChat/") ? "app-update" : BOT.test(ua) ? "" : "download";
      if (id) {
        const stub = env.PRESENCE.get(env.PRESENCE.idFromName("floppastreamchat"));
        context.waitUntil(stub.fetch("https://do/click", { method: "POST", headers: {
          "x-id": id, "x-ip": request.headers.get("cf-connecting-ip") || "", "x-ua": ua } }).catch(() => {}));
      }
    } catch (e) {}
  }
  const res = await context.next();
  if (url.pathname !== "/FloppaStreamChat.exe") return res;
  // same headers as updates/_headers, in case those aren't applied to responses that pass a Function
  const out = new Response(res.body, res);
  out.headers.set("Cache-Control", "no-cache");
  out.headers.set("Content-Type", "application/vnd.microsoft.portable-executable");
  out.headers.set("X-Content-Type-Options", "nosniff");
  return out;
}
