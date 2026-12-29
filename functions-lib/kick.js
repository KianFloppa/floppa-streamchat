// Shared by the Kick login functions in functions/api/kick/ (kept outside functions/ so Pages makes no route of it) (docs/KICK_LOGIN.md). Kick's official API: OAuth 2.1 with PKCE at id.kick.com;
// the token exchange needs the app secret, which only these functions know (Pages secret KICK_CLIENT_SECRET; the
// client ID is KICK_CLIENT_ID in wrangler.toml). Short-lived hand-over entries go into the KV store IG_LOGIN (the same
// one "Log in with Instagram" uses) under keys starting with "k", for at most 10 minutes.
export const REDIRECT = "https://floppastreamchat.pages.dev/api/kick/callback";
export const SCOPES = "user:read chat:write";
// asked only after "Allow timeouts and bans" in the app, so the normal login never depends on them
export const MOD_SCOPES = SCOPES + " moderation:ban moderation:chat_message:manage";
export const STATE = /^[0-9a-f]{64}$/;

export const json = (v, status = 200) =>
  new Response(JSON.stringify(v), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store", "x-robots-tag": "noindex", "access-control-allow-origin": "https://floppastreamchat.pages.dev" },
  });

export function ready(env) {
  return !!(env.KICK_CLIENT_ID && env.KICK_CLIENT_SECRET && env.IG_LOGIN);
}

export function hex(bytes) {
  return [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
}

export function b64url(bytes) {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** POST https://id.kick.com/oauth/token with the app's ID and secret */
export async function token(env, fields) {
  const r = await fetch("https://id.kick.com/oauth/token", {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded", accept: "application/json" },
    body: new URLSearchParams({ client_id: env.KICK_CLIENT_ID, client_secret: env.KICK_CLIENT_SECRET, ...fields }),
  });
  const text = await r.text();
  let v = {};
  try { v = JSON.parse(text); } catch (_) {}
  if (!r.ok || !v.access_token) throw new Error(v.error_description || v.error || v.message || `Kick answered ${r.status}`);
  return { token: v.access_token, refresh: v.refresh_token || "", expires: Math.floor(Date.now() / 1000) + (v.expires_in || 3600), scope: v.scope || "" };
}
