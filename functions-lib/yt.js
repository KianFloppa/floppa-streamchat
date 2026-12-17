// Shared by the "Log in with YouTube" functions in functions/api/yt/ (docs/YOUTUBE_LOGIN.md). Google OAuth 2.0 with
// PKCE for the web client "Floppa StreamChat (YouTube login)" in Kian's Google Cloud project; the token swap needs
// its Client secret, which only these functions know (Pages secret YT_CLIENT_SECRET; the client ID is YT_CLIENT_ID
// in wrangler.toml). Hand-over entries go into the KV store IG_LOGIN under keys starting with "y", for 10 minutes.
export const REDIRECT = "https://floppastreamchat.pages.dev/api/yt/callback";
// sending to live chats needs youtube.force-ssl (Google's scope for liveChatMessages.insert)
export const SCOPES = "https://www.googleapis.com/auth/youtube.force-ssl";
export const STATE = /^[0-9a-f]{64}$/;

export const json = (v, status = 200) =>
  new Response(JSON.stringify(v), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store", "x-robots-tag": "noindex", "access-control-allow-origin": "https://floppastreamchat.pages.dev" },
  });

export function ready(env) {
  return !!(env.YT_CLIENT_ID && env.YT_CLIENT_SECRET && env.IG_LOGIN);
}

export function hex(bytes) {
  return [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
}

export function b64url(bytes) {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** POST https://oauth2.googleapis.com/token with the client's ID and secret */
export async function token(env, fields) {
  const r = await fetch("https://oauth2.googleapis.com/token", {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded", accept: "application/json" },
    body: new URLSearchParams({ client_id: env.YT_CLIENT_ID, client_secret: env.YT_CLIENT_SECRET, ...fields }),
  });
  const text = await r.text();
  let v = {};
  try { v = JSON.parse(text); } catch (_) {}
  if (!r.ok || !v.access_token) throw new Error(v.error_description || v.error || `Google answered ${r.status}`);
  return { token: v.access_token, refresh: v.refresh_token || "", expires: Math.floor(Date.now() / 1000) + (v.expires_in || 3600), scope: v.scope || "" };
}
