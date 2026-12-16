// "Log in with Instagram" for Floppa StreamChat (docs/INSTAGRAM.md). Meta's login (Facebook Login for Business,
// configuration "StreamChat comments": instagram_basic, instagram_manage_comments, pages_show_list,
// pages_read_engagement) sends the browser here with a one-time code. This swaps it, with the app secret that only this
// function knows (env IG_APP_SECRET), for a user token, makes that long-lived, and looks up the Facebook Page that
// carries the Instagram professional account. The Page token made from a long-lived user token does not expire, so
// the app keeps working without new logins. It is kept for 10 minutes under the random `state` the app made, and the
// app picks it up once (pickup.js). Nothing else is stored, and the token never shows in the browser.
const REDIRECT = "https://floppastreamchat.pages.dev/api/ig/callback";
const GRAPH = "https://graph.facebook.com";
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
  if (!env.IG_APP_ID || !env.IG_APP_SECRET || !env.IG_LOGIN) return page("Not ready yet", "The login is not fully set up on the Floppa StreamChat server yet. Try again later.", 503);
  if (!code) return page("Something went wrong", "Meta sent no login code. Try again in Floppa StreamChat.", 400);
  try {
    const get = async (path, params) => {
      const u = new URL(GRAPH + path);
      u.search = new URLSearchParams(params);
      const j = await (await fetch(u)).json();
      if (j.error) throw new Error(String(j.error.message || "error").slice(0, 200));
      return j;
    };
    const j1 = await get("/oauth/access_token", { client_id: env.IG_APP_ID, client_secret: env.IG_APP_SECRET, redirect_uri: REDIRECT, code });
    let user = j1.access_token;
    if (!user) throw new Error("no token");
    // long-lived user token (60 days); Page tokens made from it never expire
    try {
      const j2 = await get("/oauth/access_token", { grant_type: "fb_exchange_token", client_id: env.IG_APP_ID, client_secret: env.IG_APP_SECRET, fb_exchange_token: user });
      if (j2.access_token) user = j2.access_token;
    } catch (_) {}
    const pages = await get("/me/accounts", { fields: "name,access_token,instagram_business_account{id,username}", limit: "100", access_token: user });
    const found = (pages.data || []).filter((p) => p.instagram_business_account && p.access_token);
    if (!found.length) {
      return page("No Instagram account found", "Your Instagram account has to be a professional (creator or business) account linked to a Facebook Page, and that Page has to be ticked in the login. Then try again in Floppa StreamChat.", 400);
    }
    const accounts = found.map((p) => ({ token: p.access_token, ig_id: p.instagram_business_account.id, username: p.instagram_business_account.username || "", page: p.name || "" }));
    await env.IG_LOGIN.put("s:" + state, JSON.stringify({ token: accounts[0].token, user_id: accounts[0].ig_id, username: accounts[0].username, accounts }), { expirationTtl: 600 });
    const who = accounts[0].username ? " (@" + accounts[0].username.replace(/[<>&"]/g, "") + ")" : "";
    return page("Connected", "Instagram" + who + " is connected to Floppa StreamChat. You can close this tab.");
  } catch (e) {
    return page("Something went wrong", "Meta did not accept the login (" + String(e.message || e).replace(/[<>&"]/g, "") + "). Try again in Floppa StreamChat.", 502);
  }
}
