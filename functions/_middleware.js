// Download counter for /FloppaStreamChat.exe and the Linux file (the only page routes besides /api/*, see updates/_routes.json).
// A browser download counts as "download", the app's own updater (user agent "FloppaStreamChat/<version>") as
// "app-update". The counter keeps one per device per day (daily one-way hash) and only totals.
// Counting never blocks or changes the file: every installed copy updates itself from this address.
const BOT = /bot|crawl|spider|slurp|preview|fetch|curl|wget|python|monitor|scan/i;

export async function onRequest(context) {
  const { request, env } = context;
  const url = new URL(request.url);
  const isApp = url.pathname === "/FloppaStreamChat.exe" || url.pathname === "/FloppaStreamChat-linux-x86_64" || url.pathname === "/FloppaStreamChat.apk";
  if (isApp && request.method === "GET" && env.PRESENCE) {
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
  if (!isApp) return res;
  // same headers as updates/_headers, in case those aren't applied to responses that pass a Function
  const out = new Response(res.body, res);
  out.headers.set("Cache-Control", "no-cache");
  if (url.pathname.endsWith(".exe")) {
    out.headers.set("Content-Type", "application/vnd.microsoft.portable-executable");
  } else if (url.pathname.endsWith(".apk")) {
    out.headers.set("Content-Type", "application/vnd.android.package-archive");
  } else {
    out.headers.set("Content-Type", "application/octet-stream");
    out.headers.set("Content-Disposition", 'attachment; filename="FloppaStreamChat-linux-x86_64"');
  }
  out.headers.set("X-Content-Type-Options", "nosniff");
  return out;
}
