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
export const TWITCH_BOT_SCOPES = "user:bot user:read:chat user:write:chat moderator:manage:banned_users moderator:manage:chat_messages";
const HELIX = "https://api.twitch.tv/helix", TID = "https://id.twitch.tv/oauth2";

export async function twitchAppToken(env) {
  const v = await ask(`${TID}/token`, form({ client_id: env.TWITCH_CLIENT_ID, client_secret: env.TWITCH_CLIENT_SECRET, grant_type: "client_credentials" }));
  return { token: v.access_token, until: Date.now() + (v.expires_in - 3600) * 1000 };
}
export function twitchLoginUrl(env, redirect, state, bot) {
  return `${TID}/authorize?${new URLSearchParams({ response_type: "code", client_id: env.TWITCH_CLIENT_ID, redirect_uri: redirect, scope: bot ? TWITCH_BOT_SCOPES : "channel:bot", state, ...(bot ? { force_verify: "true" } : {}) })}`;
}
/** Who logged in. The user's token is used for this one question and then forgotten */
export async function twitchWho(env, code, redirect) {
  const t = await ask(`${TID}/token`, form({ client_id: env.TWITCH_CLIENT_ID, client_secret: env.TWITCH_CLIENT_SECRET, code, grant_type: "authorization_code", redirect_uri: redirect }));
  const v = await ask(`${HELIX}/users`, { headers: { authorization: `Bearer ${t.access_token}`, "client-id": env.TWITCH_CLIENT_ID } });
  const u = v.data?.[0];
  if (!u) throw new ApiError(502, "Twitch did not say who you are");
  return { id: u.id, login: u.login, name: u.display_name || u.login };
}
const helix = (env, token, path, method = "GET", body) =>
  ask(HELIX + path, { method, headers: { authorization: `Bearer ${token}`, "client-id": env.TWITCH_CLIENT_ID, ...(body ? { "content-type": "application/json" } : {}) }, ...(body ? { body: JSON.stringify(body) } : {}) });

export async function twitchSubscribe(env, token, channel, bot, callback, secret, onlyChat = false) {
  const chat = { broadcaster_user_id: channel, user_id: bot }, self = { broadcaster_user_id: channel };
  const wanted = [["channel.chat.message", "1", chat], ["channel.chat.notification", "1", chat], ...(onlyChat ? [] : [["stream.online", "1", self], ["stream.offline", "1", self], ["channel.update", "2", self]])];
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
const KICK_EVENTS = ["chat.message.sent", "channel.subscription.new", "channel.subscription.renewal", "channel.subscription.gifts", "livestream.status.updated", "livestream.metadata.updated"];
export async function kickSubscribe(token, onlyChat = false) {
  const names = onlyChat ? KICK_EVENTS.slice(0, 1) : KICK_EVENTS;
  const v = await kick(token, "/events/subscriptions", "POST", { method: "webhook", events: names.map((name) => ({ name, version: 1 })) });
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
