// "Log in with Instagram" for Floppa StreamChat (docs/INSTAGRAM.md). Instagram sends the browser here after the login
// with a one-time code. This swaps it, with the app secret that only this function knows (env IG_APP_SECRET), for a
// 60-day token and keeps it for 10 minutes under the random `state` the app made. The app then picks it up once
// (pickup.js). Nothing else is stored, and the token never shows in the browser.
const REDIRECT = "https://floppastreamchat.pages.dev/api/ig/callback";
const STATE = /^[0-9a-f]{64}$/;

function page(title, text, status = 200) {
  const html = `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="robots" content="noindex"><title>${title}</title>
<style>body{margin:0;min-height:100vh;display:grid;place-items:center;background:#000;color:#eee;font:16px/1.5 system-ui,sans-serif}
main{max-width:420px;padding:24px;text-align:center}h1{font-size:22px;margin:0 0 8px}p{color:#aaa;margin:0}</style></head>
<body><main><h1>${title}</h1><p>${text}</p></main></body></html>`;
  return new Response(html, {
    status,
    headers: {
      "content-type": "text/html; charset=utf-8",
      "cache-control": "no-store",
      "content-security-policy": "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'",
      "referrer-policy": "no-referrer",
      "x-robots-tag": "noindex",
    },
  });
}

export async function onRequestGet({ request, env }) {
  const q = new URL(request.url).searchParams;
  const state = q.get("state") || "";
  if (!STATE.test(state)) return page("Something went wrong", "This page only works from the Log in with Instagram button in Floppa StreamChat.", 400);
  if (q.get("error")) return page("Login cancelled", "Nothing was connected. You can close this tab and try again in Floppa StreamChat.");
  const code = (q.get("code") || "").replace(/#_$/, "");
  if (!code || !env.IG_APP_ID || !env.IG_APP_SECRET || !env.IG_LOGIN) return page("Something went wrong", "Instagram sent no login code. Try again in Floppa StreamChat.", 400);
  try {
    const form = new URLSearchParams({ client_id: env.IG_APP_ID, client_secret: env.IG_APP_SECRET, grant_type: "authorization_code", redirect_uri: REDIRECT, code });
    const r1 = await fetch("https://api.instagram.com/oauth/access_token", { method: "POST", body: form });
    const j1 = await r1.json();
    const short = j1.access_token || (j1.data && j1.data[0] && j1.data[0].access_token);
    const user = String(j1.user_id || (j1.data && j1.data[0] && j1.data[0].user_id) || "");
    if (!short) throw new Error((j1.error_message || (j1.error && j1.error.message) || "no token").slice(0, 200));
    const u = new URL("https://graph.instagram.com/access_token");
    u.search = new URLSearchParams({ grant_type: "ig_exchange_token", client_secret: env.IG_APP_SECRET, access_token: short });
    const j2 = await (await fetch(u)).json();
    if (!j2.access_token) throw new Error(((j2.error && j2.error.message) || "no long-lived token").slice(0, 200));
    await env.IG_LOGIN.put("s:" + state, JSON.stringify({ token: j2.access_token, user_id: user, expires_in: j2.expires_in || 0 }), { expirationTtl: 600 });
    return page("Connected", "Instagram is connected to Floppa StreamChat. You can close this tab.");
  } catch (e) {
    return page("Something went wrong", "Instagram did not accept the login (" + String(e.message || e).replace(/[<>&"]/g, "") + "). Try again in Floppa StreamChat.", 502);
  }
}
