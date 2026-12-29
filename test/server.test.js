// The whole server in Cloudflare's own runtime (miniflare), with a pretend Twitch and Kick
import test, { before, after } from "node:test";
import assert from "node:assert/strict";
import { createHmac, generateKeyPairSync, createSign, randomUUID } from "node:crypto";
import { Miniflare, Response, convertV4MiniflareOptions } from "miniflare";
import { buildSync } from "esbuild";

const SITE = "https://floppabot.pages.dev", calls = [];
const { publicKey, privateKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
let mf, hookSecret, subs = 0, badTwitchDelete = false, refreshes = 0;
const reply = (v, status = 200) => new Response(v === null ? null : JSON.stringify(v), { status });

async function outside(r) {
  const u = new URL(r.url), body = await r.text(), at = `${r.method} ${u.host}${u.pathname}`;
  calls.push({ at, q: u.search, body, auth: r.headers.get("authorization") });
  const f = new URLSearchParams(body);
  switch (at) {
    case "POST id.twitch.tv/oauth2/token": return reply({ access_token: f.get("grant_type") === "client_credentials" ? "app" : `user-${f.get("code")}`, expires_in: 5000000 });
    case "GET api.twitch.tv/helix/users": { const n = r.headers.get("authorization").slice(12); return reply({ data: [{ id: { bot: "99", kian: "1", other: "2", third: "3" }[n], login: n === "bot" ? "floppabot" : n, display_name: n }] }); }
    case "POST api.twitch.tv/helix/eventsub/subscriptions": hookSecret = JSON.parse(body).transport.secret; return reply({ data: [{ id: `s${++subs}` }] }, 202);
    case "GET api.twitch.tv/helix/streams": return reply({ data: [{ started_at: new Date(Date.now() - 300000).toISOString() }] });
    case "GET api.twitch.tv/helix/channels/followers": return reply({ total: 321, data: u.searchParams.get("user_id") ? [{ followed_at: new Date(Date.now() - 400 * 86400000).toISOString() }] : [] });
    case "GET api.twitch.tv/helix/games": return reply({ data: u.searchParams.get("name") === "THE FINALS" ? [{ id: "9", name: "THE FINALS" }] : [] });
    case "GET api.twitch.tv/helix/search/categories": return reply({ data: [] });
    case "POST oauth2.googleapis.com/token": return reply({ access_token: `g-${f.get("code")}`, refresh_token: "gr", expires_in: 3600 });
    case "GET www.googleapis.com/youtube/v3/channels": return reply({ items: [{ id: r.headers.get("authorization").endsWith("bot") ? "UCbot" : "UCkian", snippet: { title: "Kian", customUrl: "@kianfloppa" } }] });
    case "GET www.googleapis.com/youtube/v3/liveBroadcasts": return reply({ items: ytLive ? [{ snippet: { liveChatId: "chat1", title: "YT stream", actualStartTime: new Date().toISOString() } }] : [] });
    case "GET www.googleapis.com/youtube/v3/liveChat/messages": { const items = yt; yt = []; return reply({ items, nextPageToken: "p", pollingIntervalMillis: 100 }); }
    case "GET api.twitch.tv/helix/channels": return reply({ data: [{ title: "Fun", game_name: "Chess" }] });
    case "POST api.twitch.tv/helix/chat/messages": return reply({ data: [{ is_sent: true }] });
    case "DELETE api.twitch.tv/helix/moderation/chat": return badTwitchDelete ? reply({ message: "not a mod" }, 403) : reply(null, 204);
    case "POST id.kick.com/oauth/token": if (f.get("grant_type") === "refresh_token") refreshes++; return reply({ access_token: `kt${refreshes}`, refresh_token: `kr${refreshes}`, expires_in: 301 });
    case "GET api.kick.com/public/v1/users": return reply({ data: [{ user_id: 555, name: "KianKick" }] });
    case "GET api.kick.com/public/v1/channels": return reply({ data: [{ stream_title: "K", stream: { is_live: true, start_time: new Date().toISOString() }, category: { name: "Slots" } }] });
    case "POST api.kick.com/public/v1/events/subscriptions": return reply({ data: JSON.parse(body).events.map((e) => ({ name: e.name, subscription_id: `k-${e.name}` })) });
    case "GET api.kick.com/public/v1/public-key": return reply({ data: { public_key: publicKey.export({ type: "spki", format: "pem" }) } });
    default: return reply(u.host.endsWith("twitch.tv") || u.host.endsWith("kick.com") ? {} : { error: at }, 200);
  }
}
let yt = [], ytLive = true;
const jar = {};
async function web(path, o = {}, who = "a") {
  jar[who] ??= {};
  const r = await mf.dispatchFetch(SITE + path, { redirect: "manual", ...o, headers: { cookie: Object.entries(jar[who]).map(([k, v]) => `${k}=${v}`).join("; "), origin: SITE, ...o.headers } });
  for (const c of r.headers.getSetCookie()) { const [k, v] = c.split(";")[0].split("="); if (v) jar[who][k] = v; else delete jar[who][k]; }
  return r;
}
async function login(platform, code, start = `/api/login/${platform}`, who = "a") {
  const r = await web(start, {}, who), to = new URL(r.headers.get("location"));
  return (await web(`/api/callback/${platform}?code=${code}&state=${to.searchParams.get("state")}`, {}, who)).headers.get("location");
}
async function twitch(type, event, { sig, space = "twitch:1", kind = "notification", id = randomUUID(), at = new Date().toISOString() } = {}) {
  const body = JSON.stringify({ challenge: "abc", subscription: { type, condition: { broadcaster_user_id: "1" } }, event: { broadcaster_user_id: "1", ...event } });
  return mf.dispatchFetch(`https://floppabot-api.x/hook/twitch?c=${space}`, { method: "POST", body, headers: { "twitch-eventsub-message-id": id, "twitch-eventsub-message-timestamp": at, "twitch-eventsub-message-type": kind, "twitch-eventsub-message-signature": sig || "sha256=" + createHmac("sha256", hookSecret).update(id + at + body).digest("hex") } });
}
const chat = (text, badges = [], o = {}, more) => twitch("channel.chat.message", { chatter_user_id: "7", chatter_user_name: "Ann", message_id: "m1", message: { text }, badges: badges.map((set_id) => ({ set_id })), ...o }, more);
async function kick(type, event, key = privateKey) {
  const id = randomUUID(), at = new Date().toISOString(), body = JSON.stringify({ broadcaster: { user_id: 555 }, ...event });
  return mf.dispatchFetch("https://floppabot-api.x/hook/kick", { method: "POST", body, headers: { "kick-event-message-id": id, "kick-event-message-timestamp": at, "kick-event-type": type, "kick-event-signature": createSign("RSA-SHA256").update(`${id}.${at}.${body}`).sign(key, "base64") } });
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const said = (host = "twitch") => calls.filter((c) => c.at === (host === "twitch" ? "POST api.twitch.tv/helix/chat/messages" : "POST api.kick.com/public/v1/chat")).map((c) => JSON.parse(c.body)[host === "twitch" ? "message" : "content"]);
const me = async (who) => (await web("/api/me", {}, who)).json();

async function start(minute) {
  let script = buildSync({ entryPoints: ["server/index.js"], bundle: true, write: false, format: "esm", external: ["cloudflare:workers"] }).outputFiles[0].text;
  if (minute) { const short = script.replace(/MINUTE = (60000|6e4)/, `MINUTE = ${minute}`); assert.notEqual(short, script); script = short; }
  mf = new Miniflare(convertV4MiniflareOptions({ workers: [{
    name: "bot", modules: [{ type: "ESModule", path: "index.js", contents: script }], compatibilityDate: "2026-10-01", outboundService: outside,
    durableObjects: { CHANNEL: { className: "Channel", useSQLite: true }, MAIN: { className: "Main", useSQLite: true } },
    bindings: { SITE, HOOK: "https://floppabot-api.x", BOT_LOGIN: "floppabot", TWITCH_CLIENT_ID: "tid", TWITCH_CLIENT_SECRET: "ts", KICK_CLIENT_ID: "kid", KICK_CLIENT_SECRET: "ks", MOST_CHATS: "3", LINES_A_DAY: "250", LINES_A_DAY_ALL: "100000", YT_CLIENT_ID: "y", YT_CLIENT_SECRET: "y", YT_BOT_ID: "UCbot", YT_POINTS: "9500" },
  }] }));
}
before(() => start());
after(() => mf.dispose());

test("logging in, joining, answering", async () => {
  assert.equal((await web("/api/me")).status, 401);
  assert.equal(await login("twitch", "kian"), `${SITE}/dashboard/`);
  let v = await me();
  assert.deepEqual([v.chats.twitch.name, v.chats.twitch.on, v.bot], ["kian", false, ""]);
  assert.match((await (await web("/api/join/twitch", { method: "POST" })).json()).error, /not set up yet/);
  assert.match(decodeURIComponent(await login("twitch", "other", "/api/setup", "b")), /Only the account floppabot/);
  assert.equal(await login("twitch", "bot", "/api/setup", "b"), `${SITE}/dashboard/#bot`);
  v = await (await web("/api/join/twitch", { method: "POST" })).json();
  assert.deepEqual([v.chats.twitch.on, v.chats.twitch.live, subs], [true, true, 10]);
  const c = JSON.parse(calls.find((x) => x.at.includes("eventsub")).body);
  assert.deepEqual([c.condition, c.transport.callback], [{ broadcaster_user_id: "1", user_id: "99" }, "https://floppabot-api.x/hook/twitch?c=twitch%3A1"]);
  assert.equal((await chat("!uptime")).status, 204);
  await sleep(3000);
  assert.deepEqual(said().slice(-1), ["Live for 5 min"]);
});
test("forged, old and foreign calls do nothing", async () => {
  const n = said().length;
  assert.equal((await chat("!title", [], {}, { sig: "sha256=00" })).status, 403);
  assert.equal((await chat("!title", [], {}, { at: new Date(Date.now() - 700000).toISOString() })).status, 403);
  await chat("!title", [], { chatter_user_id: "99" });
  await chat("!title", [], { source_broadcaster_user_id: "42" });
  await chat("!title", [], { broadcaster_user_id: "3" });
  assert.equal(await (await twitch("x", {}, { kind: "webhook_callback_verification" })).text(), "abc");
  assert.equal((await web("/api/me", { method: "PUT", body: "{}", headers: { origin: "https://evil.example" } })).status, 403);
  jar.c = { fb: jar.a.fb.replace("twitch:1", "twitch:2") };
  assert.equal((await web("/api/me", {}, "c")).status, 401);
  await sleep(1600);
  assert.equal(said().length, n);
  // the same event twice: one answer
  await chat("!title", [], {}, { id: "same" }); await chat("!title", [], {}, { id: "same" });
  await sleep(2000);
  assert.deepEqual(said().slice(n), ["Fun"]);
});
test("settings, commands from the chat, filter", async () => {
  const v = await me();
  const r = await web("/api/me", { method: "PUT", body: JSON.stringify({ ...v.settings, noLinks: true, timeout: 60, commands: [{ name: "hi", text: "Hello {user}" }] }) });
  assert.equal(r.status, 200);
  assert.equal((await web("/api/me", { method: "PUT", body: JSON.stringify(v.settings) })).status, 409, "an old page must not overwrite");
  await chat("!addcom !dc discord.gg/x", ["moderator"]);
  await sleep(1500);
  assert.deepEqual((await me()).settings.commands.map((c) => c.name), ["hi", "dc"]);
  await chat("buy at spam.shop/x");
  await sleep(2500);
  assert.ok(calls.some((c) => c.at === "DELETE api.twitch.tv/helix/moderation/chat" && c.q.includes("moderator_id=99") && c.auth === "Bearer app"));
  assert.equal(JSON.parse(calls.find((c) => c.at === "POST api.twitch.tv/helix/moderation/bans").body).data.duration, 60);
  badTwitchDelete = true;
  await chat("buy at spam.shop/x"); await sleep(500);
  assert.match((await me()).chats.twitch.problem, /\/mod floppabot/);
});
test("Kick next to Twitch shares the settings", async () => {
  await login("kick", "x", "/api/login/kick?add");
  let v = await (await web("/api/join/kick", { method: "POST" })).json();
  assert.deepEqual([v.chats.kick.on, v.chats.twitch.on], [true, true]);
  assert.equal(JSON.stringify(v).includes("kt0"), false, "never a token in the browser");
  await sleep(1600);
  assert.equal((await kick("chat.message.sent", { message_id: "k", sender: { user_id: 8, username: "Bob" }, content: "!hi" })).status, 200);
  await sleep(1600);
  assert.equal(said("kick").at(-1), "Hello Bob");
  assert.ok(refreshes > 0, "an old Kick token is renewed");
  assert.equal((await kick("chat.message.sent", {}, generateKeyPairSync("rsa", { modulusLength: 2048 }).privateKey)).status, 403);
  await kick("channel.subscription.gifts", { gifter: { username: "Zoe" }, giftees: [{}] });
  await sleep(1600);
  assert.equal(said("kick").at(-1), "Thank you for the gifted subs, Zoe!");
  // logging in with Kick alone leads to the same page
  await login("kick", "x", "/api/login/kick", "d");
  assert.deepEqual(Object.keys((await me("d")).chats), ["twitch", "kick"]);
});
test("followage, game, texts, combos, going live", async () => {
  const v = await me();
  await web("/api/me", { method: "PUT", body: JSON.stringify({ ...v.settings, noLinks: false, combo: 3, hype: true, followText: "Hi {user}", liveText: "{user} is live: {title}", commands: [{ name: "followers", text: "We have {followers}" }] }) });
  const ask = async (f, ms = 1600) => { const n = said().length; await f(); await sleep(ms); return said().slice(n); };
  assert.deepEqual(await ask(() => chat("!followage")), ["@Ann: you follow since 1 year 1 month"]);
  assert.deepEqual(await ask(() => chat("!followers")), ["We have 321"]);
  assert.deepEqual(await ask(() => chat("!setgame THE FINALS")), [], "not for viewers");
  assert.deepEqual(await ask(() => chat("!setgame THE FINALS", ["moderator"])), ["The game is now: THE FINALS"]);
  assert.deepEqual(JSON.parse(calls.find((c) => c.at === "PATCH api.twitch.tv/helix/channels").body), { game_id: "9" });
  assert.equal(calls.find((c) => c.at === "PATCH api.twitch.tv/helix/channels").auth, "Bearer user-kian", "with the streamer's own permission");
  assert.deepEqual(await ask(() => twitch("channel.follow", { user_name: "Zoe" })), ["Hi Zoe"]);
  assert.deepEqual(await ask(async () => { for (const t of ["KEKW", "KEKW KEKW", "KEKW", "nice"]) await chat(t); }), ["3x KEKW combo"]);
  assert.deepEqual(await ask(() => chat("Cheer100", [], { cheer: { bits: 100 } })), ["Thank you for the 100 bits, Ann!"]);
  assert.deepEqual(await ask(() => twitch("channel.chat.notification", { notice_type: "resub", chatter_user_name: "Bo", resub: { cumulative_months: 7 } })), ["Thank you for 7 months, Bo!"]);
  assert.match((await ask(() => twitch("channel.hype_train.begin", { level: 1, progress: 50, goal: 200 })))[0], /Level 1, 25%/);
  await twitch("stream.offline", {});
  await twitch("channel.update", { title: "New one", category_name: "Chess" });
  assert.deepEqual(await ask(() => twitch("stream.online", { started_at: new Date().toISOString() })), ["kian is live: New one"]);
  badTwitchDelete = false;
  await chat("!vanish"); await sleep(400);
  assert.equal(JSON.parse(calls.filter((c) => c.at === "POST api.twitch.tv/helix/moderation/bans").at(-1).body).data.duration, 1);
});
test("YouTube", async () => {
  await login("youtube", "me", "/api/login/youtube?add");
  assert.match((await (await web("/api/join/youtube", { method: "POST" })).json()).error, /not set up yet/);
  assert.match(decodeURIComponent(await login("youtube", "me", "/api/setup/youtube", "b")), /not the bot: Kian \(UCkian\)/);
  assert.equal(await login("youtube", "bot", "/api/setup/youtube", "b"), `${SITE}/dashboard/#bot`);
  assert.equal((await (await web("/api/join/youtube", { method: "POST" })).json()).error, undefined);
  await sleep(6500); // finds the stream, then reads the chat for the first time (old lines are not answered)
  const written = () => calls.filter((c) => c.at === "POST www.googleapis.com/youtube/v3/liveChat/messages").map((c) => [JSON.parse(c.body).snippet.textMessageDetails.messageText, c.auth]);
  assert.deepEqual(written().at(-1), ["Kian is live: YT stream", "Bearer g-bot"]);
  const n = written().length;
  yt = [{ id: "1", snippet: { type: "textMessageEvent", textMessageDetails: { messageText: "!title" } }, authorDetails: { channelId: "UCx", displayName: "@Tom" } }, { id: "2", snippet: { type: "textMessageEvent", displayMessage: "!game" }, authorDetails: { channelId: "UCbot", displayName: "bot" } }, { id: "3", snippet: { type: "superChatEvent", superChatDetails: { amountDisplayString: "5,00 EUR" } }, authorDetails: { channelId: "UCy", displayName: "@Eva" } }];
  await sleep(14000);
  assert.deepEqual(written().slice(n).map((w) => w[0]), ["YT stream", "Thank you for the 5,00 EUR, Eva!"]);
  assert.equal(JSON.stringify(await me()).includes("g-"), false);
  await web("/api/leave/youtube", { method: "POST" });
});
test("full, too much, gone", async () => {
  await login("kick", "x", "/api/login/kick?add");
  await login("twitch", "third", "/api/login/twitch", "f");
  await web("/api/join/twitch", { method: "POST" }, "f");
  await login("twitch", "other", "/api/login/twitch", "e");
  assert.match((await (await web("/api/join/twitch", { method: "POST" }, "e")).json()).error, /full/);
  for (let i = 0; i < 250; i++) await chat(`line ${i}`);
  await sleep(500);
  const v = await me();
  assert.ok(v.chats.twitch.paused > Date.now() && !v.chats.kick.paused, "one chat rests until midnight");
  assert.equal((await web("/api/me", { method: "DELETE" })).status, 200);
  assert.equal((await web("/api/me", {}, "d")).status, 401);
  assert.ok((await (await web("/api/join/twitch", { method: "POST" }, "e")).json()).chats.twitch.on, "a place is free again");
});
test("repeating messages, polls, raids", async () => {
  await mf.dispose(); for (const k in jar) delete jar[k];
  await start(300); // a "minute" of 0.3 seconds, so 5 minutes are 1.5 seconds
  await login("twitch", "bot", "/api/setup", "b");
  await login("twitch", "kian");
  await web("/api/join/twitch", { method: "POST" });
  await login("kick", "x", "/api/login/kick?add");
  await web("/api/join/kick", { method: "POST" });
  const v = await me();
  await web("/api/me", { method: "PUT", body: JSON.stringify({ ...v.settings, hype: true, polls: true, repeats: [{ text: "Every five", minutes: 5 }, { text: "Only Kick", minutes: 5, where: "kick" }] }) });
  const count = (t, host) => said(host).filter((x) => x === t).length, from = [count("Every five"), count("Only Kick", "kick")];
  await twitch("stream.offline", {});
  await twitch("stream.online", { started_at: new Date().toISOString() });
  for (let i = 0; i < 12; i++) { await chat(`hello ${i}`); await kick("chat.message.sent", { sender: { user_id: 8, username: "Bo" }, message_id: `k${i}`, content: `hey ${i}` }); await sleep(700); }
  const now = [count("Every five"), count("Only Kick", "kick")];
  assert.ok(now[0] - from[0] >= 2, `Twitch got it ${now[0] - from[0]} times`);
  assert.ok(now[1] - from[1] >= 1, `Kick got its own ${now[1] - from[1]} times`);
  assert.equal(count("Only Kick"), 0, "not on Twitch");
  await sleep(3500); const quiet = count("Every five"); await sleep(3500);
  assert.equal(count("Every five"), quiet, "silent chat: it doesn't talk to itself");
  await twitch("stream.offline", {}); await chat("bye"); const off = count("Every five"); await sleep(3000);
  assert.ok(count("Every five") - off <= 0, "nothing while offline");
  const n = said().length;
  await twitch("channel.chat.notification", { notice_type: "raid", chatter_user_name: "Zed", raid: { user_name: "Zed", viewer_count: 12 } });
  await sleep(1600);
  assert.match(said().slice(n).join(), /raid, Zed/);
  const m = said().length;
  await twitch("channel.poll.begin", { title: "Map?", choices: [{ title: "Monaco" }, { title: "Seoul" }] });
  await sleep(1600);
  assert.match(said().slice(m).join(), /Map\?/);
});
