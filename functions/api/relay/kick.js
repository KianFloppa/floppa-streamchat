// Kick chat for the web app: kick.com's channel API and chat login refuse other websites, so this asks them the way
// the desktop app does (src/kick.rs) and returns what the browser needs to open the chat socket.
//   GET ?channel=slug -> {channel_id, chatroom_id, user_id, live, viewers, title, sub_badges, token, socket}
import { UA, json, crossSite } from "./_common.js";

async function kickJson(url, init = {}) {
  const r = await fetch(url, { ...init, headers: { "user-agent": UA, accept: "application/json", ...(init.headers || {}) } });
  const text = await r.text();
  if (!r.ok) throw new Error(`Kick answered ${r.status}${/just a moment|cf-chl|challenge/i.test(text) ? " (bot check)" : ""}`);
  try { return JSON.parse(text); } catch { throw new Error("Kick answered with a page instead of data (bot check?)"); }
}

function post(path, body) {
  return kickJson(`https://web.kick.com/api${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", origin: "https://kick.com", referer: "https://kick.com/" },
    body: JSON.stringify(body),
  });
}

export async function onRequestGet({ request }) {
  if (crossSite(request)) return json({ error: "not allowed" }, 403);
  const slug = (new URL(request.url).searchParams.get("channel") || "").toLowerCase().replace(/[^a-z0-9_-]/g, "").slice(0, 40);
  if (!slug) return json({ error: "no channel" }, 400);
  try {
    const v = await kickJson(`https://kick.com/api/v2/channels/${slug}`);
    const ls = v.livestream;
    const out = {
      channel_id: v.id, chatroom_id: v.chatroom && v.chatroom.id, user_id: v.user_id,
      live: !!(ls && ls.is_live !== false), viewers: (ls && ls.viewer_count) || 0, title: (ls && ls.session_title) || "",
      sub_badges: (v.subscriber_badges || []).map((b) => ({ months: b.months, src: b.badge_image && b.badge_image.src })).filter((b) => b.src),
    };
    if (!out.channel_id || !out.chatroom_id) return json({ error: "channel not found" }, 404);
    const clientId = crypto.randomUUID().replace(/-/g, "");
    try {
      const t = await post("/v1/realtime/auth/connection", { client_id: clientId });
      out.token = (t.data && t.data.token) || "";
      const c = await post(`/v1/realtime/channels/${out.channel_id}/chat/connection`,
        { client: { id: clientId, type: "web" }, capabilities: { accepted_providers: [{ provider: "centrifugo" }] } });
      out.socket = JSON.stringify(c).match(/wss:\/\/[A-Za-z0-9.\-\/]+/)?.[0] || "wss://realtime.us-east-1.platform.kick.com/connection/websocket";
    } catch (e) {
      out.token_error = String(e.message || e);
    }
    return json(out);
  } catch (e) {
    return json({ error: String(e.message || e) }, 502);
  }
}
