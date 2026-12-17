// Step 2 of "Log in with YouTube": Google sends the browser here with a one-time code. This swaps it (with the PKCE
// verifier from start.js and the app secret) for tokens, reads the account's name, and keeps the result 10 minutes for
// the app or the web version to pick up once (pickup.js). The tokens never show in the browser's address bar.
import { REDIRECT, STATE, ready, token } from "../../../functions-lib/yt.js";

function page(title, text, status = 200) {
  const html = `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="robots" content="noindex"><title>${title}</title>
<style>body{margin:0;min-height:100vh;display:grid;place-items:center;background:#000;color:#eee;font:16px/1.5 system-ui,sans-serif}
main{max-width:420px;padding:24px;text-align:center}h1{font-size:22px;margin:0 0 8px}p{color:#aaa;margin:0}</style></head>
<body><main><h1>${title}</h1><p>${text}</p></main></body></html>`;
  return new Response(html, {
    status,
    headers: {
      "content-type": "text/html; charset=utf-8", "cache-control": "no-store", "referrer-policy": "no-referrer", "x-robots-tag": "noindex",
      "content-security-policy": "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'",
    },
  });
}

export async function onRequestGet({ request, env }) {
  const q = new URL(request.url).searchParams;
  const state = q.get("state") || "";
  if (!STATE.test(state)) return page("Something went wrong", "This page only works from the Log in with YouTube button in Floppa StreamChat.", 400);
  if (!ready(env)) return page("Not ready yet", "Log in with YouTube is not fully set up on the Floppa StreamChat server yet.", 503);
  const saved = await env.IG_LOGIN.get("yv:" + state);
  if (!saved) return page("Login expired", "This login is older than 10 minutes or was already used. Start it again in Floppa StreamChat.", 400);
  await env.IG_LOGIN.delete("yv:" + state);
  const { verifier, from } = JSON.parse(saved);
  const done = async (v) => {
    await env.IG_LOGIN.put("ys:" + state, JSON.stringify(v), { expirationTtl: 600 });
    if (from === "web") return Response.redirect("https://floppastreamchat.pages.dev/web/#yt=" + state, 302);
    return v.error ? page("Not connected", v.error, 400) : page("Connected", `YouTube (${v.login}) is connected to Floppa StreamChat. You can close this tab.`);
  };
  if (q.get("error")) return done({ error: "YouTube login was cancelled (" + (q.get("error_description") || q.get("error")).slice(0, 120) + ")" });
  const code = q.get("code") || "";
  if (!code) return done({ error: "Google sent no login code" });
  try {
    const t = await token(env, { grant_type: "authorization_code", code, redirect_uri: REDIRECT, code_verifier: verifier });
    const u = await fetch("https://www.googleapis.com/youtube/v3/channels?part=snippet&mine=true", { headers: { authorization: "Bearer " + t.token, accept: "application/json" } });
    const ud = await u.json().catch(() => ({}));
    const me = (ud.items || [])[0] || {};
    return done({ ...t, login: (me.snippet && me.snippet.title) || "", user_id: me.id || "" });
  } catch (e) {
    return done({ error: "Google didn't accept the login: " + String(e.message || e).slice(0, 160) });
  }
}
