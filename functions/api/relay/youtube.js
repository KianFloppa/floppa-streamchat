// YouTube live chat for the web app: YouTube doesn't let other websites read its chat, so this reads it the way
// the desktop app does (src/youtube.rs: the chat popout's own endpoints) and passes the raw chat actions on.
//   GET  ?find=@handle | UC... channel id | video id  -> {video, title} (video null when not live)
//   GET  ?open=VIDEOID                                 -> {key, cv, cont, actions}
//   POST {key, cv, cont}                               -> {actions, cont, wait}
import { UA, json, crossSite } from "./_common.js";

const HEADERS = { "user-agent": UA, cookie: "SOCS=CAI; CONSENT=YES+1", "accept-language": "en-US,en;q=0.9" };
const VIDEO = /^[A-Za-z0-9_-]{11}$/;

function after(html, marker) {
  const i = html.indexOf(marker);
  if (i < 0) return null;
  const rest = html.slice(i + marker.length);
  const end = rest.indexOf('"');
  return end < 0 ? null : rest.slice(0, end);
}

// the JSON object assigned right after a marker in the page (balanced braces, strings respected)
function jsonAfter(html, marker) {
  let i = html.indexOf(marker);
  if (i < 0) return null;
  i = html.indexOf("{", i + marker.length);
  if (i < 0) return null;
  let depth = 0, inStr = false, esc = false;
  for (let j = i; j < html.length; j++) {
    const c = html[j];
    if (inStr) {
      if (esc) esc = false;
      else if (c === "\\") esc = true;
      else if (c === '"') inStr = false;
    } else if (c === '"') inStr = true;
    else if (c === "{") depth++;
    else if (c === "}" && --depth === 0) {
      try { return JSON.parse(html.slice(i, j + 1)); } catch { return null; }
    }
  }
  return null;
}

function liveUrl(target) {
  const t = target.trim();
  if (VIDEO.test(t)) return { video: t };
  if (/^UC[A-Za-z0-9_-]{22}$/.test(t)) return { url: `https://www.youtube.com/channel/${t}/live` };
  const handle = t.replace(/^@/, "");
  if (/^[A-Za-z0-9._-]{3,30}$/.test(handle)) return { url: `https://www.youtube.com/@${handle}/live` };
  return null;
}

async function page(url) {
  const r = await fetch(url, { headers: HEADERS, redirect: "follow" });
  if (!r.ok) throw new Error(`YouTube answered ${r.status}`);
  const html = await r.text();
  if (html.includes("consent.youtube.com") && !html.includes("ytInitialData")) throw new Error("YouTube asked for consent");
  if (/unusual traffic|captcha/i.test(html) && !html.includes("ytInitialData")) throw new Error("YouTube showed a bot check");
  return html;
}

function continuation(conts) {
  for (const c of conts || []) {
    const d = c.invalidationContinuationData || c.timedContinuationData || c.reloadContinuationData;
    if (d && d.continuation) return { cont: d.continuation, wait: d.timeoutMs || 3000 };
  }
  return null;
}

export async function onRequestGet({ request }) {
  if (crossSite(request)) return json({ error: "not allowed" }, 403);
  const q = new URL(request.url).searchParams;
  try {
    if (q.has("find")) {
      const t = liveUrl(q.get("find") || "");
      if (!t) return json({ error: "not a YouTube channel or video" }, 400);
      if (t.video) return json({ video: t.video, title: "" });
      const html = await page(t.url);
      const p = jsonAfter(html, "ytInitialPlayerResponse = ");
      const d = p && p.videoDetails;
      if (d && d.videoId && (d.isLive || d.isUpcoming || d.isLiveContent)) return json({ video: d.videoId, title: d.title || "" }, 200, 30);
      // YouTube often answers the player part with "confirm you're not a bot", but the page data still names the video
      // a /live page shows: currentVideoEndpoint. It is only there when the channel is live (or has an upcoming stream).
      const data = jsonAfter(html, 'var ytInitialData = ') || jsonAfter(html, 'window["ytInitialData"] = ');
      const cur = data && data.currentVideoEndpoint && data.currentVideoEndpoint.watchEndpoint;
      if (cur && VIDEO.test(cur.videoId || "")) {
        const runs = (((((data.contents || {}).twoColumnWatchNextResults || {}).results || {}).results || {}).contents || [])
          .map((c) => c.videoPrimaryInfoRenderer).filter(Boolean)[0];
        const title = runs && runs.title && (runs.title.runs || []).map((r) => r.text).join("");
        return json({ video: cur.videoId, title: title || "" }, 200, 30);
      }
      const canon = after(html, '<link rel="canonical" href="https://www.youtube.com/watch?v=');
      if (canon && VIDEO.test(canon)) return json({ video: canon, title: "" }, 200, 30);
      return json({ video: null }, 200, 30);
    }
    if (q.has("open")) {
      const v = q.get("open") || "";
      if (!VIDEO.test(v)) return json({ error: "not a video id" }, 400);
      const html = await page(`https://www.youtube.com/live_chat?is_popout=1&v=${v}`);
      const data = jsonAfter(html, 'window["ytInitialData"] = ') || jsonAfter(html, "var ytInitialData = ");
      const r = data && data.contents && data.contents.liveChatRenderer;
      if (!r) return json({ error: "Live chat is turned off or not available" }, 404);
      const c = continuation(r.continuations);
      return json({
        key: after(html, '"INNERTUBE_API_KEY":"'),
        cv: after(html, '"INNERTUBE_CLIENT_VERSION":"') || "2.20241210.01.00",
        cont: c && c.cont, wait: c ? c.wait : 3000,
        actions: r.actions || [],
      });
    }
    return json({ error: "find or open" }, 400);
  } catch (e) {
    return json({ error: String(e.message || e) }, 502);
  }
}

export async function onRequestPost({ request }) {
  if (crossSite(request)) return json({ error: "not allowed" }, 403);
  let b;
  try { b = await request.json(); } catch { return json({ error: "bad body" }, 400); }
  const key = typeof b.key === "string" && /^[A-Za-z0-9_-]{20,60}$/.test(b.key) ? b.key : null;
  const cv = typeof b.cv === "string" && /^[0-9.]{5,30}$/.test(b.cv) ? b.cv : "2.20241210.01.00";
  const cont = typeof b.cont === "string" && /^[A-Za-z0-9_%=-]{10,2000}$/.test(b.cont) ? b.cont : null;
  if (!cont) return json({ error: "no continuation" }, 400);
  const url = `https://www.youtube.com/youtubei/v1/live_chat/get_live_chat?${key ? "key=" + key + "&" : ""}prettyPrint=false`;
  try {
    const r = await fetch(url, {
      method: "POST",
      headers: { ...HEADERS, "content-type": "application/json" },
      body: JSON.stringify({ context: { client: { clientName: "WEB", clientVersion: cv, hl: "en" } }, continuation: cont }),
    });
    if (!r.ok) return json({ error: `YouTube answered ${r.status}` }, 502);
    const v = await r.json();
    const lc = v.continuationContents && v.continuationContents.liveChatContinuation;
    if (!lc) return json({ actions: [], cont: null, ended: true });
    const c = continuation(lc.continuations);
    return json({ actions: lc.actions || [], cont: c && c.cont, wait: c ? c.wait : 3000 });
  } catch (e) {
    return json({ error: String(e.message || e) }, 502);
  }
}
