// The official Twitch and Kick APIs, nothing else. Twitch: the bot has its own account and writes with the app's token
// (that gives it the Chat Bot badge). Kick: the app itself is the bot, it writes with the streamer's permission.

export class ApiError extends Error { constructor(status, message) { super(message); this.status = status; } }

async function ask(url, init = {}) {
  const r = await fetch(url, { ...init, signal: AbortSignal.timeout(10000) });
  const t = await r.text();
  let v = {};
  try { v = t ? JSON.parse(t) : {}; } catch {}
  if (!r.ok) throw new ApiError(r.status, String(v.message || v.error_description || v.error || `answered ${r.status}`).slice(0, 200));
  return v;
}
const form = (fields) => ({ method: "POST", headers: { "content-type": "application/x-www-form-urlencoded" }, body: new URLSearchParams(fields) });

// ---- Twitch
// what the streamer allows: the bot in the chat, and for !followage, {followers}, {subs}, !setgame, !settitle, !watchtime and hype trains the rest
export const TWITCH_SCOPES = "channel:bot moderator:read:followers moderator:read:chatters channel:read:subscriptions channel:manage:broadcast channel:read:hype_train channel:read:polls";
export const TWITCH_BOT_SCOPES = "user:bot user:read:chat user:write:chat moderator:manage:banned_users moderator:manage:chat_messages";
const HELIX = "https://api.twitch.tv/helix", TID = "https://id.twitch.tv/oauth2";

export async function twitchAppToken(env) {
  const v = await ask(`${TID}/token`, form({ client_id: env.TWITCH_CLIENT_ID, client_secret: env.TWITCH_CLIENT_SECRET, grant_type: "client_credentials" }));
  return { token: v.access_token, until: Date.now() + (v.expires_in - 3600) * 1000 };
}
export function twitchLoginUrl(env, redirect, state, bot) {
  return `${TID}/authorize?${new URLSearchParams({ response_type: "code", client_id: env.TWITCH_CLIENT_ID, redirect_uri: redirect, scope: bot ? TWITCH_BOT_SCOPES : TWITCH_SCOPES, state, ...(bot ? { force_verify: "true" } : {}) })}`;
}
/** Who logged in, and the keys for what only the streamer may ask (the bot's own login keeps none) */
export async function twitchWho(env, code, redirect) {
  const t = await ask(`${TID}/token`, form({ client_id: env.TWITCH_CLIENT_ID, client_secret: env.TWITCH_CLIENT_SECRET, code, grant_type: "authorization_code", redirect_uri: redirect }));
  const v = await ask(`${HELIX}/users`, { headers: { authorization: `Bearer ${t.access_token}`, "client-id": env.TWITCH_CLIENT_ID } });
  const u = v.data?.[0];
  if (!u) throw new ApiError(502, "Twitch did not say who you are");
  return { who: { id: u.id, login: u.login, name: u.display_name || u.login }, creds: { token: t.access_token, refresh: t.refresh_token, until: Date.now() + ((t.expires_in || 3600) - 300) * 1000 } };
}
export async function twitchRefresh(env, refresh) {
  const t = await ask(`${TID}/token`, form({ client_id: env.TWITCH_CLIENT_ID, client_secret: env.TWITCH_CLIENT_SECRET, grant_type: "refresh_token", refresh_token: refresh }));
  return { token: t.access_token, refresh: t.refresh_token, until: Date.now() + ((t.expires_in || 3600) - 300) * 1000 };
}
const helix = (env, token, path, method = "GET", body) =>
  ask(HELIX + path, { method, headers: { authorization: `Bearer ${token}`, "client-id": env.TWITCH_CLIENT_ID, ...(body ? { "content-type": "application/json" } : {}) }, ...(body ? { body: JSON.stringify(body) } : {}) });

export async function twitchSubscribe(env, token, channel, bot, callback, secret) {
  const chat = { broadcaster_user_id: channel, user_id: bot }, self = { broadcaster_user_id: channel };
  const wanted = [["channel.chat.message", "1", chat], ["channel.chat.notification", "1", chat], ["stream.online", "1", self], ["stream.offline", "1", self], ["channel.update", "2", self]];
  // these need the newer permissions, and hype trains and polls an affiliate: the bot works without them
  const extra = [["channel.follow", "2", { broadcaster_user_id: channel, moderator_user_id: channel }], ["channel.hype_train.begin", "2", self], ["channel.hype_train.end", "2", self], ["channel.poll.begin", "1", self], ["channel.poll.end", "1", self]];
  const ids = [];
  try {
    for (const [type, version, condition] of wanted) {
      const v = await helix(env, token, "/eventsub/subscriptions", "POST", { type, version, condition, transport: { method: "webhook", callback, secret } });
      ids.push(v.data[0].id);
    }
  } catch (e) {
    await twitchUnsubscribe(env, token, ids);
    throw e;
  }
  for (const [type, version, condition] of extra) {
    await helix(env, token, "/eventsub/subscriptions", "POST", { type, version, condition, transport: { method: "webhook", callback, secret } }).then((v) => ids.push(v.data[0].id), (e) => console.log(type, e.message));
  }
  return ids;
}
export async function twitchUnsubscribe(env, token, ids) {
  for (const id of ids) await helix(env, token, `/eventsub/subscriptions?id=${encodeURIComponent(id)}`, "DELETE").catch(() => {});
}
export async function twitchStream(env, token, id) {
  const [s, c] = await Promise.all([helix(env, token, `/streams?user_id=${id}`), helix(env, token, `/channels?broadcaster_id=${id}`)]);
  return { live: !!s.data?.[0], since: Date.parse(s.data?.[0]?.started_at) || 0, title: c.data?.[0]?.title || "", game: c.data?.[0]?.game_name || "" };
}
export async function twitchSay(env, token, channel, bot, message) {
  const d = (await helix(env, token, "/chat/messages", "POST", { broadcaster_id: channel, sender_id: bot, message })).data?.[0];
  if (d && !d.is_sent) throw new ApiError(422, d.drop_reason?.message || "Twitch did not take the message");
}
export async function twitchRemove(env, token, channel, bot, message, user, seconds) {
  const q = `broadcaster_id=${channel}&moderator_id=${bot}`;
  await helix(env, token, `/moderation/chat?${q}&message_id=${encodeURIComponent(message)}`, "DELETE");
  if (seconds > 0) await helix(env, token, `/moderation/bans?${q}`, "POST", { data: { user_id: user, duration: seconds, reason: "FloppaBot chat filter" } });
}

export const twitchFollowers = async (env, token, channel) => (await helix(env, token, `/channels/followers?broadcaster_id=${channel}&first=1`)).total;
export const twitchFollowedAt = async (env, token, channel, user) => Date.parse((await helix(env, token, `/channels/followers?broadcaster_id=${channel}&user_id=${user}`)).data?.[0]?.followed_at) || 0;
export const twitchSubs = async (env, token, channel) => (await helix(env, token, `/subscriptions?broadcaster_id=${channel}&first=1`)).total;
export const twitchCreatedAt = async (env, token, user) => Date.parse((await helix(env, token, `/users?id=${user}`)).data?.[0]?.created_at) || 0;
export const twitchTitle = (env, token, channel, title) => helix(env, token, `/channels?broadcaster_id=${channel}`, "PATCH", { title });
/** Answers the game's real name, or "" when there is none like it */
export async function twitchGame(env, token, channel, name) {
  const exact = (await helix(env, token, `/games?name=${encodeURIComponent(name)}`)).data?.[0];
  const g = exact || (await helix(env, token, `/search/categories?query=${encodeURIComponent(name)}&first=1`)).data?.[0];
  if (!g) return "";
  await helix(env, token, `/channels?broadcaster_id=${channel}`, "PATCH", { game_id: g.id });
  return g.name;
}
/** Who is in the chat (user IDs), at most 5,000 */
export async function twitchChatters(env, token, channel) {
  const ids = [];
  for (let after = "", i = 0; i < 5; i++) {
    const v = await helix(env, token, `/chat/chatters?broadcaster_id=${channel}&moderator_id=${channel}&first=1000${after ? `&after=${after}` : ""}`);
    ids.push(...(v.data || []).map((u) => u.user_id));
    if (!(after = v.pagination?.cursor)) break;
  }
  return ids;
}

// ---- YouTube: its official API. Google gives an app 10,000 points a day: reading once costs 5, writing 20, looking for the stream 1
const YT = "https://www.googleapis.com/youtube/v3", GID = "https://oauth2.googleapis.com/token";
export const COST = { read: 5, write: 20, find: 1 };
export const youtubeLoginUrl = (env, redirect, state, challenge, bot) =>
  `https://accounts.google.com/o/oauth2/v2/auth?${new URLSearchParams({ response_type: "code", client_id: env.YT_CLIENT_ID, redirect_uri: redirect, scope: `https://www.googleapis.com/auth/youtube.${bot ? "force-ssl" : "readonly"}`, access_type: "offline", prompt: "consent select_account", state, code_challenge: challenge, code_challenge_method: "S256" })}`;
async function youtubeToken(env, fields) {
  const v = await ask(GID, form({ client_id: env.YT_CLIENT_ID, client_secret: env.YT_CLIENT_SECRET, ...fields }));
  return { token: v.access_token, refresh: v.refresh_token || fields.refresh_token, until: Date.now() + ((v.expires_in || 3600) - 300) * 1000 };
}
export const youtubeSwap = (env, code, verifier, redirect) => youtubeToken(env, { grant_type: "authorization_code", code, code_verifier: verifier, redirect_uri: redirect });
export const youtubeRefresh = (env, refresh) => youtubeToken(env, { grant_type: "refresh_token", refresh_token: refresh });
async function yt(token, path, body) {
  try { return await ask(YT + path, { method: body ? "POST" : "GET", headers: { authorization: `Bearer ${token}`, ...(body ? { "content-type": "application/json" } : {}) }, ...(body ? { body: JSON.stringify(body) } : {}) }); }
  catch (e) { throw new ApiError(e.status || 502, e.message.replace(/<[^>]*>/g, "")); }
}
export async function youtubeWho(token) {
  const c = (await yt(token, "/channels?part=snippet&mine=true")).items?.[0];
  if (!c) throw new ApiError(404, "This Google account has no YouTube channel");
  return { id: c.id, login: (c.snippet.customUrl || c.id).replace(/^@/, "").toLowerCase(), name: c.snippet.title };
}
/** The live stream that runs right now, or null */
export async function youtubeLive(token) {
  const b = (await yt(token, "/liveBroadcasts?part=snippet&broadcastStatus=active&broadcastType=all")).items?.find((x) => x.snippet?.liveChatId);
  return b ? { chat: b.snippet.liveChatId, title: b.snippet.title || "", since: Date.parse(b.snippet.actualStartTime) || Date.now() } : null;
}
export async function youtubeRead(token, chat, page) {
  const v = await yt(token, `/liveChat/messages?part=snippet,authorDetails&maxResults=500&liveChatId=${encodeURIComponent(chat)}${page ? `&pageToken=${encodeURIComponent(page)}` : ""}`);
  return { items: v.items || [], page: v.nextPageToken || "", wait: v.pollingIntervalMillis || 5000, over: !!v.offlineAt };
}
export const youtubeSay = (token, chat, text) => yt(token, "/liveChat/messages?part=snippet", { snippet: { liveChatId: chat, type: "textMessageEvent", textMessageDetails: { messageText: text } } });

// ---- Kick
export const KICK_SCOPES = "user:read channel:read chat:write events:subscribe moderation:ban moderation:chat_message:manage";
const KICK = "https://api.kick.com/public/v1", KID = "https://id.kick.com/oauth";

export const kickLoginUrl = (env, redirect, state, challenge) =>
  `${KID}/authorize?${new URLSearchParams({ response_type: "code", client_id: env.KICK_CLIENT_ID, redirect_uri: redirect, scope: KICK_SCOPES, state, code_challenge: challenge, code_challenge_method: "S256" })}`;
async function kickToken(env, fields) {
  const v = await ask(`${KID}/token`, form({ client_id: env.KICK_CLIENT_ID, client_secret: env.KICK_CLIENT_SECRET, ...fields }));
  return { token: v.access_token, refresh: v.refresh_token, until: Date.now() + ((v.expires_in || 3600) - 300) * 1000 };
}
export const kickSwap = (env, code, verifier, redirect) => kickToken(env, { grant_type: "authorization_code", code, code_verifier: verifier, redirect_uri: redirect });
export const kickRefresh = (env, refresh) => kickToken(env, { grant_type: "refresh_token", refresh_token: refresh });
const kick = (token, path, method = "GET", body) =>
  ask(KICK + path, { method, headers: { authorization: `Bearer ${token}`, accept: "application/json", ...(body ? { "content-type": "application/json" } : {}) }, ...(body ? { body: JSON.stringify(body) } : {}) });

export async function kickWho(token) {
  const u = (await kick(token, "/users")).data?.[0];
  if (!u?.user_id) throw new ApiError(502, "Kick did not say who you are");
  return { id: String(u.user_id), login: String(u.name).toLowerCase(), name: String(u.name) };
}
const KICK_EVENTS = ["chat.message.sent", "channel.followed", "kicks.gifted", "channel.subscription.new", "channel.subscription.renewal", "channel.subscription.gifts", "livestream.status.updated", "livestream.metadata.updated"];
export async function kickSubscribe(token) {
  const v = await kick(token, "/events/subscriptions", "POST", { method: "webhook", events: KICK_EVENTS.map((name) => ({ name, version: 1 })) });
  const ids = (v.data || []).filter((d) => d.subscription_id).map((d) => d.subscription_id);
  const bad = (v.data || []).find((d) => d.error && d.name === "chat.message.sent");
  if (bad || !ids.length) { await kickUnsubscribe(token, ids); throw new ApiError(502, bad?.error || "Kick did not let the bot read the chat"); }
  return ids;
}
export async function kickUnsubscribe(token, ids) {
  if (ids.length) await kick(token, `/events/subscriptions?${ids.map((i) => `id=${encodeURIComponent(i)}`).join("&")}`, "DELETE").catch(() => {});
}
export async function kickStream(token, id) {
  const c = (await kick(token, `/channels?broadcaster_user_id=${id}`)).data?.[0] || {};
  return { live: !!c.stream?.is_live, since: Date.parse(c.stream?.start_time) || 0, title: c.stream_title || "", game: c.category?.name || "" };
}
export const kickSay = (token, content) => kick(token, "/chat", "POST", { type: "bot", content });
export async function kickRemove(token, channel, message, user, seconds) {
  await kick(token, `/chat/${encodeURIComponent(message)}`, "DELETE");
  // Kick counts in minutes
  if (seconds > 0) await kick(token, "/moderation/bans", "POST", { broadcaster_user_id: Number(channel), user_id: Number(user), duration: Math.min(10080, Math.ceil(seconds / 60)), reason: "FloppaBot chat filter" });
}
export const kickPublicKey = async () => (await ask(`${KICK}/public-key`)).data.public_key;
