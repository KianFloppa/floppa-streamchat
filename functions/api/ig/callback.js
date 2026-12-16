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

// Tells the waiting app at once that this login failed, so it doesn't wait 10 minutes.
async function fail(env, state, title, text, status) {
  try { await env.IG_LOGIN.put("s:" + state, JSON.stringify({ error: text }), { expirationTtl: 600 }); } catch (_) {}
  return page(title, text, status);
}

export async function onRequestGet({ request, env }) {
  const q = new URL(request.url).searchParams;
  const state = q.get("state") || "";
  if (!STATE.test(state)) return page("Something went wrong", "This page only works from the Log in with Instagram button in Floppa StreamChat.", 400);
  if (!env.IG_APP_ID || !env.IG_APP_SECRET || !env.IG_LOGIN) return page("Not ready yet", "The login is not fully set up on the Floppa StreamChat server yet. Try again later.", 503);
  // a reload of this page after a finished login: the code is used up, the app already has its answer
  if (await env.IG_LOGIN.get("d:" + state)) return page("Already done", "This login already finished. You can close this tab and look in Floppa StreamChat.");
  if (q.get("error")) return fail(env, state, "Login cancelled", "The login was cancelled, nothing was connected. Try again in Floppa StreamChat.");
  const code = (q.get("code") || "").replace(/#_$/, "");
  if (!code) return fail(env, state, "Something went wrong", "Meta sent no login code. Try again in Floppa StreamChat.", 400);
  await env.IG_LOGIN.put("d:" + state, "1", { expirationTtl: 3600 });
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
    let accounts = [];
    // 1) Pages with a linked Instagram account: their Page token doesn't expire
    let pageCount = 0, pageErr = "";
    try {
      const pages = await get("/me/accounts", { fields: "name,access_token,instagram_business_account{id,username}", limit: "100", access_token: user });
      pageCount = (pages.data || []).length;
      accounts = (pages.data || [])
        .filter((p) => p.instagram_business_account && p.access_token)
        .map((p) => ({ token: p.access_token, ig_id: p.instagram_business_account.id, username: p.instagram_business_account.username || "" }));
    } catch (e) { pageErr = String(e.message || e); }
    // 2) Instagram accounts picked in the login itself (Facebook Login for Business keeps them on the login, not on a
    // Page): read with the user token, which carries the account id as "<id>|<token>" so the app knows what to read.
    let granted = [], scopes = [], notes = [];
    const addAccount = async (id, token) => {
      if (accounts.some((a) => a.ig_id === id)) return;
      try {
        const a = await get("/" + id, { fields: "id,username", access_token: user });
        accounts.push({ token: token || id + "|" + user, ig_id: id, username: a.username || "" });
      } catch (e) { notes.push("account " + id + ": " + String(e.message || e)); }
    };
    if (!accounts.length) {
      try {
        const dbg = await get("/debug_token", { input_token: user, access_token: env.IG_APP_ID + "|" + env.IG_APP_SECRET });
        for (const g of (dbg.data && dbg.data.granular_scopes) || []) {
          scopes.push(g.scope + (g.target_ids ? "(" + g.target_ids.length + ")" : "(all)"));
          if (g.scope === "instagram_basic" || g.scope === "instagram_manage_comments") for (const id of g.target_ids || []) if (!granted.includes(id)) granted.push(id);
        }
      } catch (e) { notes.push("token check: " + String(e.message || e)); }
      for (const id of granted) await addAccount(id);
    }
    // 3) "All current and future" in the login lists no ids: look through the business portfolios the person can see
    if (!accounts.length) {
      try {
        const biz = await get("/me/businesses", { fields: "id,name", limit: "25", access_token: user });
        for (const b of biz.data || []) {
          for (const edge of ["owned_instagram_accounts", "instagram_accounts"]) {
            try {
              const l = await get("/" + b.id + "/" + edge, { fields: "id,username", limit: "25", access_token: user });
              for (const a of l.data || []) await addAccount(a.id);
            } catch (e) { notes.push(edge + ": " + String(e.message || e)); }
          }
          try {
            const pg = await get("/" + b.id + "/owned_pages", { fields: "id,name,access_token,instagram_business_account{id,username}", limit: "25", access_token: user });
            for (const p of pg.data || []) {
              pageCount++;
              if (p.instagram_business_account) await addAccount(p.instagram_business_account.id, p.access_token || "");
            }
          } catch (e) { notes.push("owned_pages: " + String(e.message || e)); }
        }
        if (!(biz.data || []).length) notes.push("no business portfolios visible");
      } catch (e) { notes.push("businesses: " + String(e.message || e)); }
    }
    if (!accounts.length) {
      const seen = "Meta showed " + pageCount + " Facebook Page(s) and " + granted.length + " Instagram account(s) for this login. Details: " +
        [pageErr ? "pages: " + pageErr : "", scopes.length ? "permissions: " + scopes.join(", ") : "", notes.join("; ")].filter(Boolean).join(" | ").slice(0, 900);
      return fail(env, state, "No Instagram account found", seen.replace(/[<>&"]/g, ""), 400);
    }
    await env.IG_LOGIN.put("s:" + state, JSON.stringify({ token: accounts[0].token, user_id: accounts[0].ig_id, username: accounts[0].username, accounts }), { expirationTtl: 600 });
    const who = accounts[0].username ? " (@" + accounts[0].username.replace(/[<>&"]/g, "") + ")" : "";
    return page("Connected", "Instagram" + who + " is connected to Floppa StreamChat. You can close this tab.");
  } catch (e) {
    return fail(env, state, "Something went wrong", "Meta did not accept the login (" + String(e.message || e).replace(/[<>&"]/g, "") + "). Try again in Floppa StreamChat.", 502);
  }
}
