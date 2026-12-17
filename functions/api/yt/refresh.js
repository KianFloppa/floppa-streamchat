// Google tokens last an hour; the app and the web version get a new one here with the refresh token (the swap
// needs the app secret). POST {refresh} -> {token, refresh, expires, scope}
import { json, ready, token } from "../../../functions-lib/yt.js";

export async function onRequestPost({ request, env }) {
  if (!ready(env)) return json({ error: "not set up" }, 503);
  let body = {};
  try { body = await request.json(); } catch (_) {}
  const refresh = String(body.refresh || "");
  if (!refresh || refresh.length > 4096) return json({ error: "no refresh token" }, 400);
  try {
    const t = await token(env, { grant_type: "refresh_token", refresh_token: refresh });
    // Google keeps the refresh token the same and usually doesn't send it again
    return json({ ...t, refresh: t.refresh || refresh });
  } catch (e) {
    return json({ error: String(e.message || e).slice(0, 200) }, 401);
  }
}
