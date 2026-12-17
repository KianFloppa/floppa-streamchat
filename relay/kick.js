// Floppa StreamChat Web: Kick chat relay (Worker "floppastreamchat-kick", docs/WEB.md). MIT license.
//
// Kick's chat socket refuses browsers on other websites (it checks the Origin), so the web app can't read Kick chat
// itself. This worker holds one connection to Kick per channel (a Durable Object per channel, the way the desktop
// app connects: src/kick.rs) and passes every chat event on to all web app tabs that watch that channel.
//
//   wss://floppastreamchat-kick.<account>.workers.dev/kick?channel=<slug>
//   -> {"info": {live, viewers, title, user_id, sub_badges: [{months, src}]}} at once and every 2 minutes
//   -> {"ev": "ChatMessageEvent" | "MessageDeletedEvent" | ..., "data": {...}} as Kick sends them
//   -> {"status": "text"} while (re)connecting
//
// The desktop app uses it too when Kick's website answers its own requests with 403 (src/kick.rs run_relay).
// Only the web app's own pages may connect (Origin floppastreamchat.pages.dev or its previews). It only ever calls
// fixed Kick addresses and sends nothing about the viewers to Kick. Nothing is stored; the object sleeps when the
// last viewer leaves.

const UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const DEFAULT_WS = "wss://realtime.us-east-1.platform.kick.com/connection/websocket";

function allowedOrigin(o) {
  return /^https:\/\/([a-z0-9-]+\.)?floppastreamchat\.pages\.dev$/.test(o || "");
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname !== "/kick") return new Response("Floppa StreamChat Kick relay", { status: 404 });
    if (request.headers.get("upgrade") !== "websocket") return new Response("WebSocket only", { status: 426 });
    if (!allowedOrigin(request.headers.get("origin"))) return new Response("not allowed", { status: 403 });
    const slug = (url.searchParams.get("channel") || "").toLowerCase().replace(/[^a-z0-9_-]/g, "").slice(0, 40);
    if (!slug) return new Response("no channel", { status: 400 });
    const stub = env.ROOMS.get(env.ROOMS.idFromName(slug));
    return stub.fetch(`https://room/kick?channel=${slug}`, { headers: { upgrade: "websocket" } });
  },
};

async function kickJson(url, init = {}) {
  const r = await fetch(url, { ...init, headers: { "user-agent": UA, accept: "application/json", ...(init.headers || {}) } });
  const text = await r.text();
  if (!r.ok) throw new Error(`Kick answered ${r.status}${/just a moment|cf-chl|challenge/i.test(text) ? " (bot check)" : ""}`);
  return JSON.parse(text);
}

function post(path, body) {
  return kickJson(`https://web.kick.com/api${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", origin: "https://kick.com", referer: "https://kick.com/" },
    body: JSON.stringify(body),
  });
}

async function channelInfo(slug) {
  const v = await kickJson(`https://kick.com/api/v2/channels/${slug}`);
  const ls = v.livestream;
  return {
    channel_id: v.id,
    chatroom_id: v.chatroom && v.chatroom.id,
    user_id: v.user_id,
    live: !!(ls && ls.is_live !== false),
    viewers: (ls && ls.viewer_count) || 0,
    title: (ls && ls.session_title) || "",
    sub_badges: (v.subscriber_badges || []).map((b) => ({ months: b.months, src: b.badge_image && b.badge_image.src })).filter((b) => b.src),
  };
}

export class KickRoom {
  constructor(state, env) {
    this.state = state;
    this.clients = new Set();
    this.kick = null;
    this.info = null;
    this.slug = "";
    this.running = false;
    this.timer = 0;
    this.backoff = 2000;
  }

  async fetch(request) {
    this.slug = new URL(request.url).searchParams.get("channel") || this.slug;
    const [client, server] = Object.values(new WebSocketPair());
    server.accept();
    this.clients.add(server);
    const gone = () => {
      this.clients.delete(server);
      if (!this.clients.size) this.stop();
    };
    server.addEventListener("close", gone);
    server.addEventListener("error", gone);
    if (this.info) server.send(JSON.stringify({ info: this.public() }));
    if (!this.running) this.start();
    return new Response(null, { status: 101, webSocket: client });
  }

  public() {
    const i = this.info || {};
    return { live: i.live, viewers: i.viewers, title: i.title, user_id: i.user_id, sub_badges: i.sub_badges || [] };
  }

  send(obj) {
    const t = JSON.stringify(obj);
    for (const c of this.clients) {
      try { c.send(t); } catch { this.clients.delete(c); }
    }
  }

  stop() {
    this.running = false;
    clearInterval(this.timer);
    this.timer = 0;
    if (this.kick) { try { this.kick.close(1000, "no viewers"); } catch {} }
    this.kick = null;
  }

  async start() {
    this.running = true;
    while (this.running && this.clients.size) {
      try {
        this.send({ status: "Connecting to Kick..." });
        this.info = await channelInfo(this.slug);
        if (!this.info.channel_id || !this.info.chatroom_id) { this.send({ status: "Kick channel not found" }); this.stop(); return; }
        this.send({ info: this.public() });
        const clientId = crypto.randomUUID().replace(/-/g, "");
        const t = await post("/v1/realtime/auth/connection", { client_id: clientId });
        const token = (t.data && t.data.token) || "";
        const c = await post(`/v1/realtime/channels/${this.info.channel_id}/chat/connection`,
          { client: { id: clientId, type: "web" }, capabilities: { accepted_providers: [{ provider: "centrifugo" }] } });
        const wss = JSON.stringify(c).match(/wss:\/\/[A-Za-z0-9.\-\/]+/)?.[0] || DEFAULT_WS;
        await this.connect(wss, token);
        this.backoff = 2000;
        return; // connect() calls start() again when Kick closes the socket (tokens last about 45 minutes)
      } catch (e) {
        this.send({ status: `Could not reach Kick (${String(e.message || e).slice(0, 80)}). Retrying.` });
        await new Promise((r) => setTimeout(r, this.backoff));
        this.backoff = Math.min(this.backoff * 2, 60000);
      }
    }
  }

  async connect(wss, token) {
    const r = await fetch(wss.replace(/^wss:/, "https:"), {
      headers: { upgrade: "websocket", origin: "https://kick.com", "user-agent": UA },
    });
    const ws = r.webSocket;
    if (!ws) throw new Error(`socket refused (${r.status})`);
    ws.accept();
    this.kick = ws;
    ws.send(JSON.stringify({ connect: { token, name: "js" }, id: 1 }));
    ws.send(JSON.stringify({ subscribe: { channel: `chatrooms.${this.info.chatroom_id}.v2` }, id: 2 }));
    this.send({ status: "Connected" });
    ws.addEventListener("message", (m) => {
      const text = typeof m.data === "string" ? m.data : "";
      for (const line of text.split("\n")) {
        const l = line.trim();
        if (!l) continue;
        if (l === "{}") { try { ws.send("{}"); } catch {} continue; } // the server's ping
        let v;
        try { v = JSON.parse(l); } catch { continue; }
        const d = v.push && v.push.pub && v.push.pub.data;
        if (!d || !d.event) continue;
        let data = d.data;
        if (typeof data === "string") { try { data = JSON.parse(data); } catch { data = null; } }
        if (data) this.send({ ev: String(d.event).split("\\").pop(), data });
      }
    });
    const closed = () => {
      if (this.kick !== ws) return;
      this.kick = null;
      if (this.running && this.clients.size) {
        this.send({ status: "Reconnecting..." });
        setTimeout(() => { if (this.running) { this.running = false; this.start(); } }, 1000);
      }
    };
    ws.addEventListener("close", closed);
    ws.addEventListener("error", closed);
    // live state and viewers every 2 minutes
    clearInterval(this.timer);
    this.timer = setInterval(async () => {
      try {
        const i = await channelInfo(this.slug);
        this.info = { ...this.info, live: i.live, viewers: i.viewers, title: i.title };
        this.send({ info: this.public() });
      } catch {}
    }, 120000);
  }
}
