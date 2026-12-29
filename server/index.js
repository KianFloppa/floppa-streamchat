// FloppaBot's server. /hook/... is called by Twitch and Kick (signed), /api/... by the website (through its Pages Function).
import * as P from "./platforms.js";
export { Channel, Main } from "./channel.js";

const enc = new TextEncoder();
const json = (v, status = 200, headers = {}) => new Response(JSON.stringify(v), { status, headers: { "content-type": "application/json", "cache-control": "no-store", "x-robots-tag": "noindex", ...headers } });
const hex = (b) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, "0")).join("");
const b64url = (b) => btoa(String.fromCharCode(...new Uint8Array(b))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
const random = () => hex(crypto.getRandomValues(new Uint8Array(32)));
const main = (env) => env.MAIN.get(env.MAIN.idFromName("main"));
const channel = (env, id) => env.CHANNEL.get(env.CHANNEL.idFromName(id));

async function sign(key, text) {
  const k = await crypto.subtle.importKey("raw", enc.encode(key), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return hex(await crypto.subtle.sign("HMAC", k, enc.encode(text)));
}
function same(a, b) {
  const x = enc.encode(a), y = enc.encode(b);
  let d = x.length ^ y.length;
  for (let i = 0; i < x.length; i++) d |= x[i] ^ (y[i] ?? 0);
  return d === 0;
}
let keys; // they never change
const theKeys = async (env) => (keys ??= await main(env).keys());

// ---- who is it
const cookie = (r, n) => (r.headers.get("cookie") || "").split(/;\s*/).find((c) => c.startsWith(`${n}=`))?.slice(n.length + 1) || "";
const setCookie = (n, v, age) => `${n}=${v}; Path=/; Max-Age=${age}; HttpOnly; Secure; SameSite=Lax`;
const DAYS30 = 30 * 86400;
async function session(env, r) {
  const [space, until, mac] = cookie(r, "fb").split("~");
  if (!mac || !(Number(until) > Date.now()) || !same(mac, await sign((await theKeys(env)).session, `${space}~${until}`))) return "";
  return space;
}
async function newSession(env, space) {
  const t = `${space}~${Date.now() + DAYS30 * 1000}`;
  return setCookie("fb", `${t}~${await sign((await theKeys(env)).session, t)}`, DAYS30);
}

// ---- login
const redirectOf = (env, p) => `${env.SITE}/api/callback/${p}`;
const go = (to, ...cookies) => { const h = new Headers({ location: to, "cache-control": "no-store" }); cookies.forEach((c) => h.append("set-cookie", c)); return new Response(null, { status: 302, headers: h }); };
const back = (env, text) => go(`${env.SITE}/dashboard/#problem=${encodeURIComponent(text)}`, setCookie("fbs", "", 0));

const PLATFORMS = { twitch: ["Twitch", "TWITCH"], kick: ["Kick", "KICK"], youtube: ["YouTube", "YT"] };
async function start(env, platform, kind) {
  const [name, key] = PLATFORMS[platform];
  if (!env[`${key}_CLIENT_ID`] || !env[`${key}_CLIENT_SECRET`]) return back(env, `${name} is not set up yet.`);
  const state = random(), verifier = random();
  const keep = setCookie("fbs", [kind, state, verifier].join("."), 600);
  if (platform === "twitch") return go(P.twitchLoginUrl(env, redirectOf(env, platform), state, kind === "bot"), keep);
  const challenge = b64url(await crypto.subtle.digest("SHA-256", enc.encode(verifier)));
  return go(platform === "youtube" ? P.youtubeLoginUrl(env, redirectOf(env, platform), state, challenge, kind === "bot") : P.kickLoginUrl(env, redirectOf(env, platform), state, challenge), keep);
}
async function callback(env, r, platform, q) {
  const [kind, state, verifier] = cookie(r, "fbs").split(".");
  if (!state || !same(state, q.get("state") || "")) return back(env, "That login was too old. Please try again.");
  if (!q.get("code")) return back(env, "The login was cancelled.");
  let who, creds;
  try {
    if (platform === "twitch") ({ who, creds } = await P.twitchWho(env, q.get("code"), redirectOf(env, platform)));
    else if (platform === "youtube") { creds = await P.youtubeSwap(env, q.get("code"), verifier, redirectOf(env, platform)); who = await P.youtubeWho(creds.token); }
    else { creds = await P.kickSwap(env, q.get("code"), verifier, redirectOf(env, platform)); who = await P.kickWho(creds.token); }
  } catch (e) { return back(env, `The login didn't work: ${e.message}`); }

  if (kind === "bot" && platform === "youtube") {
    if (who.id !== env.YT_BOT_ID) return back(env, `This YouTube channel is not the bot: ${who.name} (${who.id})`);
    await main(env).setGoogle(who, creds);
    return go(`${env.SITE}/dashboard/#bot`, setCookie("fbs", "", 0));
  }
  if (kind === "bot") {
    if (platform !== "twitch" || who.login !== env.BOT_LOGIN.toLowerCase()) return back(env, `Only the account ${env.BOT_LOGIN} can be the bot. You are logged in on Twitch as ${who.login}.`);
    await main(env).setBot(who);
    return go(`${env.SITE}/dashboard/#bot`, setCookie("fbs", "", 0));
  }
  const id = `${platform}:${who.id}`, mine = kind === "add" ? await session(env, r) : "";
  let space = (await channel(env, id).whose()) || id;
  if (mine && mine !== space) {
    const others = (await channel(env, space).chatIds()).filter((c) => c !== id);
    if (space !== id || others.length) return back(env, "That account is already used together with another one. Log in with it and remove it there first.");
    const old = channel(env, id), settings = (await old.view()).settings;
    await old.wipe();
    await old.linkTo(mine);
    await channel(env, mine).takeOver(settings);
    space = mine;
  }
  const home = channel(env, space), before = (await home.chatIds()).find((c) => c.startsWith(`${platform}:`));
  if (before && before !== id) { await home.remove(platform); if (before !== space) await channel(env, before).linkTo(""); }
  await home.put(platform, who, creds);
  return go(`${env.SITE}/dashboard/`, await newSession(env, space), setCookie("fbs", "", 0));
}

async function api(env, r, url) {
  const path = url.pathname.slice(5), [a, b] = path.split("/"), known = Object.hasOwn(PLATFORMS, b || "");
  if (r.method === "GET") {
    if (a === "login" && known) return start(env, b, url.searchParams.has("add") ? "add" : "login");
    if (a === "callback" && known) return callback(env, r, b, url.searchParams);
    if (path === "setup") return start(env, "twitch", "bot");
    if (path === "setup/youtube") return start(env, "youtube", "bot");
    if (path === "me") {
      const s = await session(env, r);
      const v = s && (await channel(env, s).view());
      return v && Object.keys(v.chats).length ? json({ ...v, bot: await main(env).botName(), login: env.BOT_LOGIN }) : json({ error: "login" }, 401);
    }
    return json({ error: "not found" }, 404);
  }
  // only our own site may change something
  if (r.headers.get("origin") !== env.SITE) return json({ error: "wrong origin" }, 403);
  if (r.method === "POST" && path === "logout") return json({ ok: true }, 200, { "set-cookie": setCookie("fb", "", 0) });
  const s = await session(env, r);
  if (!s) return json({ error: "login" }, 401);
  const home = channel(env, s);
  if (r.method === "PUT" && path === "me") {
    const t = await r.text();
    if (t.length > 100000) return json({ error: "too much" }, 413);
    let v;
    try { v = JSON.parse(t); } catch { return json({ error: "not readable" }, 400); }
    const answer = await home.change(v);
    return json(answer, answer.conflict ? 409 : 200);
  }
  if (r.method === "POST" && a === "join" && known) { const v = await home.join(b, s); return json(v, v.error ? 400 : 200); }
  if (r.method === "POST" && a === "leave" && known) return json(await home.leave(b));
  if (r.method === "DELETE" && path === "me") {
    const ids = await home.chatIds();
    await home.wipe();
    for (const id of ids) if (id !== s) await channel(env, id).linkTo("");
    return json({ ok: true }, 200, { "set-cookie": setCookie("fb", "", 0) });
  }
  return json({ error: "not found" }, 404);
}

// ---- Twitch and Kick call
const fresh = (t) => Math.abs(Date.now() - Date.parse(t)) < 600000;
const RANKS = { broadcaster: 2, moderator: 2, lead_moderator: 2, vip: 1 };

/** Twitch's event in our words, or null when it's nothing for us */
export function fromTwitch(type, e, id, bot) {
  const base = { platform: "twitch", channel: e.broadcaster_user_id, id };
  if (type === "channel.chat.message") {
    // the bot's own lines, and lines from other channels in a shared chat
    if (e.chatter_user_id === bot || (e.source_broadcaster_user_id && e.source_broadcaster_user_id !== e.broadcaster_user_id)) return null;
    if (e.cheer?.bits) return { ...base, kind: "thanks", what: "cheer", user: e.chatter_user_name, amount: `${e.cheer.bits} bits` };
    return { ...base, kind: "line", line: { platform: "twitch", id: e.message_id, user: e.chatter_user_name || e.chatter_user_login, uid: e.chatter_user_id, text: e.message?.text || "", emotes: (e.message?.fragments || []).filter((f) => f.type === "emote").map((f) => f.text), rank: Math.max(0, ...(e.badges || []).map((b) => RANKS[b.set_id] || 0)) } };
  }
  if (type === "channel.chat.notification") {
    const what = { sub: "sub", resub: "resub", prime_paid_upgrade: "sub", gift_paid_upgrade: "sub", community_sub_gift: "gift", sub_gift: "gift", raid: "raid" }[e.notice_type];
    // ten gifted subs come as one community_sub_gift and ten sub_gift
    if (!what || (e.notice_type === "sub_gift" && e.sub_gift?.community_gift_id)) return null;
    const user = what === "raid" ? e.raid?.user_name : e.chatter_is_anonymous ? "" : e.chatter_user_name;
    return user ? { ...base, kind: "thanks", what, user, months: e.resub?.cumulative_months, amount: e.raid?.viewer_count ?? e.community_sub_gift?.total ?? 1 } : null;
  }
  if (type === "channel.follow") return { ...base, kind: "thanks", what: "follow", user: e.user_name };
  if (type === "channel.hype_train.begin") return { ...base, kind: "news", what: "hype", text: `A hype train has begun! Level ${e.level}, ${e.goal ? Math.floor((100 * e.progress) / e.goal) : 0}% to the next one` };
  if (type === "channel.hype_train.end") return { ...base, kind: "news", what: "hype", text: `The hype train has ended at level ${e.level}. Thank you all!` };
  if (type === "channel.poll.begin") return { ...base, kind: "news", what: "polls", text: `Poll: ${e.title} ${(e.choices || []).map((c) => c.title).join(" / ")}` };
  if (type === "channel.poll.end" && e.status === "completed") {
    const best = [...(e.choices || [])].sort((a, b) => (b.votes || 0) - (a.votes || 0))[0];
    return best ? { ...base, kind: "news", what: "polls", text: `Poll over: ${best.title} won with ${best.votes || 0} votes` } : null;
  }
  if (type === "stream.online") return { ...base, kind: "stream", stream: { live: true, since: Date.parse(e.started_at) || Date.now() } };
  if (type === "stream.offline") return { ...base, kind: "stream", stream: { live: false } };
  if (type === "channel.update") return { ...base, kind: "stream", stream: { title: e.title || "", game: e.category_name || "" } };
  return null;
}
export function fromKick(type, e, id) {
  const base = { platform: "kick", channel: String(e.broadcaster?.user_id ?? ""), id };
  if (type === "chat.message.sent") {
    const s = e.sender || {}, owner = String(s.user_id) === base.channel;
    const rank = owner ? 2 : Math.max(0, ...(s.identity?.badges || []).map((b) => RANKS[b.type] || 0));
    return { ...base, kind: "line", line: { platform: "kick", id: e.message_id, user: s.username || "", uid: String(s.user_id ?? ""), text: String(e.content || "").replace(/\[emote:\d+:([^\]]*)\]/g, " "), rank } };
  }
  if (type === "channel.followed") return { ...base, kind: "thanks", what: "follow", user: e.follower?.username || "" };
  if (type === "kicks.gifted") return { ...base, kind: "thanks", what: "cheer", user: e.sender?.username || "", amount: `${e.gift?.amount || ""} KICKs`.trim() };
  if (type === "channel.subscription.new") return { ...base, kind: "thanks", what: "sub", user: e.subscriber?.username || "" };
  if (type === "channel.subscription.renewal") return { ...base, kind: "thanks", what: "resub", user: e.subscriber?.username || "", months: e.duration };
  if (type === "channel.subscription.gifts") return e.gifter?.username ? { ...base, kind: "thanks", what: "gift", user: e.gifter.username, amount: e.giftees?.length || 1 } : null;
  if (type === "livestream.status.updated") return { ...base, kind: "stream", stream: { live: !!e.is_live, since: Date.parse(e.started_at) || Date.now(), ...(e.title ? { title: e.title } : {}) } };
  if (type === "livestream.metadata.updated") return { ...base, kind: "stream", stream: { title: e.metadata?.title || "", game: e.metadata?.category?.name || e.metadata?.Category?.name || "" } };
  return null;
}

let botId = { id: "", until: 0 };
async function twitchHook(env, ctx, r, url) {
  const h = (n) => r.headers.get(`twitch-eventsub-message-${n}`) || "", body = await r.text();
  if (!fresh(h("timestamp")) || !same(h("signature"), `sha256=${await sign((await theKeys(env)).hook, h("id") + h("timestamp") + body)}`)) return new Response("no", { status: 403 });
  const v = JSON.parse(body);
  if (h("type") === "webhook_callback_verification") return new Response(v.challenge, { headers: { "content-type": "text/plain" } });
  const space = url.searchParams.get("c") || "";
  if (!space) return new Response(null, { status: 204 });
  if (h("type") === "revocation") { ctx.waitUntil(channel(env, space).lost("twitch", v.subscription?.condition?.broadcaster_user_id)); return new Response(null, { status: 204 }); }
  if (Date.now() > botId.until) botId = { id: (await main(env).twitch()).bot?.id || "", until: Date.now() + 600000 };
  const e = fromTwitch(v.subscription.type, v.event, h("id"), botId.id);
  if (e) ctx.waitUntil(channel(env, space).take(e));
  return new Response(null, { status: 204 });
}

let kickKey = { key: null, until: 0 };
const owners = new Map(); // Kick chat -> its owner, a minute long
async function kickHook(env, ctx, r) {
  const h = (n) => r.headers.get(`kick-event-${n}`) || "", body = await r.text(), signed = `${h("message-id")}.${h("message-timestamp")}.${body}`;
  if (!fresh(h("message-timestamp"))) return new Response("no", { status: 403 });
  if (Date.now() > kickKey.until) {
    const pem = (await P.kickPublicKey()).replace(/-----[^-]+-----|\s/g, "");
    kickKey = { key: await crypto.subtle.importKey("spki", Uint8Array.from(atob(pem), (c) => c.charCodeAt(0)), { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" }, false, ["verify"]), until: Date.now() + 3600000 };
  }
  let ok = false;
  try { ok = await crypto.subtle.verify("RSASSA-PKCS1-v1_5", kickKey.key, Uint8Array.from(atob(h("signature")), (c) => c.charCodeAt(0)), enc.encode(signed)); } catch {}
  if (!ok) return new Response("no", { status: 403 });
  const e = fromKick(h("type"), JSON.parse(body), h("message-id"));
  if (e?.channel) ctx.waitUntil((async () => {
    const id = `kick:${e.channel}`;
    let o = owners.get(id);
    if (!o || Date.now() > o.until) {
      if (owners.size > 1000) owners.clear();
      owners.set(id, (o = { space: (await channel(env, id).whose()) || id, until: Date.now() + 60000 }));
    }
    await channel(env, o.space).take(e);
  })());
  return new Response("ok");
}

export default {
  async fetch(r, env, ctx) {
    const url = new URL(r.url);
    try {
      if (r.method === "POST" && url.pathname === "/hook/twitch") return await twitchHook(env, ctx, r, url);
      if (r.method === "POST" && url.pathname === "/hook/kick") return await kickHook(env, ctx, r);
      if (url.pathname.startsWith("/api/")) return await api(env, r, url);
    } catch (e) {
      console.error(url.pathname, e.stack || e);
      return json({ error: "Something went wrong here. Please try again." }, 500);
    }
    return new Response("FloppaBot", { status: 404 });
  },
};
