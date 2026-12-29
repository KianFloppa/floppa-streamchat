// The real website and server on this computer with a pretend Twitch and Kick: node tools/try.mjs, then http://localhost:8799
import http from "node:http"; import fs from "node:fs"; import path from "node:path";
import { Miniflare, Response, convertV4MiniflareOptions } from "miniflare"; import { buildSync } from "esbuild";
const SITE = "http://localhost:8799", script = buildSync({ entryPoints: ["server/index.js"], bundle: true, write: false, format: "esm", external: ["cloudflare:workers"] }).outputFiles[0].text;
let n = 0;
const reply = (v) => new Response(JSON.stringify(v));
const mf = new Miniflare(convertV4MiniflareOptions({ workers: [{ name: "bot", modules: [{ type: "ESModule", path: "index.js", contents: script }], compatibilityDate: "2026-10-01",
  outboundService: async (r) => { const u = new URL(r.url), b = await r.text();
    if (u.pathname.endsWith("/token")) return reply({ access_token: new URLSearchParams(b).get("code") || "app", refresh_token: "r", expires_in: 9000 });
    if (u.pathname === "/helix/users") return reply({ data: [r.headers.get("authorization") === "Bearer bot" ? { id: "99", login: "floppabot", display_name: "FloppaBot" } : { id: "1", login: "kianfloppa", display_name: "KianFloppa" }] });
    if (u.pathname === "/public/v1/users") return reply({ data: [{ user_id: 5, name: "KianFloppa" }] });
    if (u.pathname === "/youtube/v3/channels") return reply({ items: [{ id: "UCk", snippet: { title: "KianFloppa" } }] });
    if (u.pathname.endsWith("subscriptions")) return reply({ data: u.host.includes("kick") ? [{ name: "chat.message.sent", subscription_id: "k" }] : [{ id: `s${++n}` }] });
    return reply({ data: [{ is_sent: true }] }); },
  durableObjects: { CHANNEL: { className: "Channel", useSQLite: true }, MAIN: { className: "Main", useSQLite: true } },
  bindings: { SITE, HOOK: "https://x", BOT_LOGIN: "floppabot", TWITCH_CLIENT_ID: "t", TWITCH_CLIENT_SECRET: "t", KICK_CLIENT_ID: "k", KICK_CLIENT_SECRET: "k", YT_CLIENT_ID: "y", YT_CLIENT_SECRET: "y", YT_BOT_ID: "UCbot", YT_POINTS: "9500", MOST_CHATS: "9", LINES_A_DAY: "9999", LINES_A_DAY_ALL: "9999" } }] }));
const TYPES = { ".html": "text/html", ".css": "text/css", ".js": "text/javascript", ".svg": "image/svg+xml", ".woff2": "font/woff2" };
const CSP = /Content-Security-Policy: (.*); upgrade/.exec(fs.readFileSync("site/_headers", "utf8"))[1];
http.createServer(async (q, a) => {
  if (q.url.startsWith("/api/")) {
    const body = []; for await (const c of q) body.push(c);
    const r = await mf.dispatchFetch(SITE + q.url, { method: q.method, headers: q.headers, redirect: "manual", ...(body.length ? { body: Buffer.concat(body) } : {}) });
    a.writeHead(r.status, { "content-type": r.headers.get("content-type") || "text/plain", ...(r.headers.get("location") ? { location: r.headers.get("location") } : {}), "set-cookie": r.headers.getSetCookie() });
    return a.end(await r.text());
  }
  let f = path.join("site", path.normalize(q.url.split("?")[0])); if (f.endsWith("/")) f += "index.html";
  if (!fs.existsSync(f)) { a.writeHead(404); return a.end(); }
  a.writeHead(200, { "content-type": TYPES[path.extname(f)] || "text/plain", "content-security-policy": CSP }); a.end(fs.readFileSync(f));
}).listen(8799, () => console.log("ready"));
