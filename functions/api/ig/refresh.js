// Keeps a "Log in with Instagram" user token alive (docs/INSTAGRAM.md). Facebook user tokens last 60 days and only the
// app secret can renew them, so the app sends its still-valid token here about once a week (POST, JSON {token}) and
// gets a fresh 60-day one back. Nothing is stored.
const json = (v, status = 200) =>
  new Response(JSON.stringify(v), { status, headers: { "content-type": "application/json", "cache-control": "no-store", "x-robots-tag": "noindex" } });

export async function onRequestPost({ request, env }) {
  if (!env.IG_APP_ID || !env.IG_APP_SECRET) return json({ error: "not set up" }, 503);
  let token = "";
  try {
    token = String((await request.json()).token || "");
  } catch (_) {}
  if (!/^EAA[A-Za-z0-9]{20,1000}$/.test(token)) return json({ error: "bad request" }, 400);
  const u = new URL("https://graph.facebook.com/oauth/access_token");
  u.search = new URLSearchParams({ grant_type: "fb_exchange_token", client_id: env.IG_APP_ID, client_secret: env.IG_APP_SECRET, fb_exchange_token: token });
  const j = await (await fetch(u)).json();
  if (!j.access_token) return json({ error: String((j.error && j.error.message) || "refused").slice(0, 200) }, 502);
  return json({ token: j.access_token, expires_in: j.expires_in || 0 });
}
