/* Floppa StreamChat Web: the app in the browser. MIT license.
 *
 * Twitch: chat over Twitch's own WebSocket (anonymous, or logged in to send), BTTV / FFZ / 7TV emotes, badges from
 * ivr.fi (no login needed), the last messages from recent-messages.robotty.de. Login: Twitch's implicit grant; the
 * token comes back in the address (#access_token) and is kept in this browser only.
 * YouTube: through the site's own relay (/api/relay/youtube), because YouTube doesn't let other websites read chat.
 * Kick: through the Kick relay (relay/kick.js, a Cloudflare worker), because Kick's chat refuses other websites.
 * Sending to Kick: "Log in with Kick" (functions/api/kick/, Kick's OAuth with PKCE; the token swap needs the app
 * secret, so it goes through the site's own functions), then straight to api.kick.com.
 * TikTok: Euler Stream with the user's own key.
 * Everything from chat goes into the page with textContent; images only from https addresses.
 */
(function () {
  "use strict";

  var CLIENT_ID = "mlrc7ldr84h49lmanwnjdutqdeb5zr";
  // reading and sending, your emotes (emote picker), and the mod tools of the user cards (delete, timeout, ban)
  var SCOPES = "chat:read chat:edit user:read:emotes moderator:manage:chat_messages moderator:manage:banned_users";
  var STORE = "fsc-web-v1";
  var MAX_LINES = 600;

  // ------------------------------------------------------------------ saved state

  var state = load();
  function load() {
    var d = null;
    try { d = JSON.parse(localStorage.getItem(STORE) || "null"); } catch (e) { d = null; }
    d = d || {};
    return {
      tabs: Array.isArray(d.tabs) && d.tabs.length ? d.tabs : [{ title: "", splits: [] }],
      selected: d.selected | 0,
      account: d.account || null,
      kick: d.kick || null,
      yt: d.yt || null,
      set: Object.assign({ font: 14, ts: true, badges: true, tags: true, icons: true, euler: "", highlights: "", sound: false }, d.set || {}),
    };
  }
  function save() {
    try { localStorage.setItem(STORE, JSON.stringify(state)); } catch (e) { /* private mode: not saved */ }
  }
  state.selected = Math.min(Math.max(state.selected, 0), state.tabs.length - 1);

  var $ = function (id) { return document.getElementById(id); };
  function el(tag, cls, text) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }
  function safeImg(url) { return typeof url === "string" && /^https:\/\//.test(url); }
  function getJson(url, opts) {
    return fetch(url, opts).then(function (r) { return r.ok ? r.json() : null; }).catch(function () { return null; });
  }

  // ------------------------------------------------------------------ Twitch login (implicit grant)

  function login() {
    var st = Math.random().toString(36).slice(2) + Date.now().toString(36);
    sessionStorage.setItem("fsc-state", st);
    location.href = "https://id.twitch.tv/oauth2/authorize?response_type=token&client_id=" + CLIENT_ID +
      "&redirect_uri=" + encodeURIComponent(location.origin + "/web/") + "&scope=" + encodeURIComponent(SCOPES) +
      "&state=" + st + "&force_verify=true";
  }
  function logout() {
    var tok = state.account && state.account.token;
    state.account = null;
    save();
    if (tok) fetch("https://id.twitch.tv/oauth2/revoke", { method: "POST", body: new URLSearchParams({ client_id: CLIENT_ID, token: tok }) }).catch(function () {});
    twitch.reconnect();
    renderAccount();
    renderAll();
  }
  function finishLogin() {
    if (location.hash.indexOf("access_token=") < 0) return Promise.resolve();
    var h = new URLSearchParams(location.hash.slice(1));
    var tok = h.get("access_token"), st = h.get("state");
    history.replaceState(null, "", location.pathname + location.search);
    if (!tok || !st || st !== sessionStorage.getItem("fsc-state")) return Promise.resolve();
    sessionStorage.removeItem("fsc-state");
    return getJson("https://id.twitch.tv/oauth2/validate", { headers: { Authorization: "OAuth " + tok } }).then(function (v) {
      if (v && v.login && v.user_id) {
        state.account = { token: tok, login: v.login, id: v.user_id };
        save();
      }
    });
  }
  function checkToken() {
    if (!state.account) return;
    getJson("https://id.twitch.tv/oauth2/validate", { headers: { Authorization: "OAuth " + state.account.token } }).then(function (v) {
      if (!v || !v.login) {
        state.account = null;
        save();
        twitch.reconnect();
        renderAccount();
        renderAll();
        toast("Twitch ended the login. Log in again in Settings to send messages.");
      }
    });
  }

  // ------------------------------------------------------------------ Kick login and sending

  var KICK_API = "/api/kick/";
  var kickIds = {}; // slug -> Kick user id (from the relay's channel info), needed to send
  function kickLogin() {
    getJson(KICK_API + "start?from=web").then(function (v) {
      if (v && v.state && typeof v.url === "string" && v.url.indexOf("https://id.kick.com/") === 0) {
        sessionStorage.setItem("fsc-kick-state", v.state);
        location.href = v.url;
      } else toast("Log in with Kick is not set up yet. Try again later.");
    });
  }
  function kickLogout() {
    state.kick = null;
    save(); renderAccount(); renderAll();
  }
  function finishKickLogin() {
    var m = /^#kick=([0-9a-f]{64})$/.exec(location.hash);
    if (!m) return Promise.resolve();
    history.replaceState(null, "", location.pathname + location.search);
    if (m[1] !== sessionStorage.getItem("fsc-kick-state")) return Promise.resolve();
    sessionStorage.removeItem("fsc-kick-state");
    return getJson(KICK_API + "pickup?state=" + m[1]).then(function (v) {
      if (v && v.token) {
        state.kick = { token: v.token, refresh: v.refresh || "", expires: v.expires || 0, login: v.login || "" };
        save();
      } else if (v && v.error) toast(v.error);
    });
  }
  function kickRefresh() {
    if (!state.kick || !state.kick.refresh) return Promise.reject(new Error("Log in with Kick again (Settings)"));
    return fetch(KICK_API + "refresh", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ refresh: state.kick.refresh }) })
      .then(function (r) { return r.json().then(function (v) { return { ok: r.ok, v: v }; }); })
      .then(function (x) {
        if (!x.ok || !x.v.token) {
          state.kick = null; save(); renderAll();
          throw new Error("Kick ended the login. Log in with Kick again in Settings.");
        }
        state.kick = { token: x.v.token, refresh: x.v.refresh || "", expires: x.v.expires || 0, login: state.kick.login };
        save();
      });
  }
  function kickSend(slug, text) {
    var fresh = state.kick.expires && state.kick.expires < Date.now() / 1000 + 60 ? kickRefresh() : Promise.resolve();
    var id;
    // the relay's channel info has the broadcaster's id; before it arrives, Kick's own API is asked (with the login)
    function lookup() {
      if (kickIds[slug]) { id = kickIds[slug]; return; }
      return fetch("https://api.kick.com/public/v1/channels?slug=" + encodeURIComponent(slug), { headers: { authorization: "Bearer " + state.kick.token, accept: "application/json" } })
        .then(function (r) { return r.ok ? r.json() : {}; })
        .then(function (v) {
          id = v && v.data && v.data[0] && v.data[0].broadcaster_user_id;
          if (!id) throw new Error("Kick channel " + slug + " not found");
          kickIds[slug] = id;
        });
    }
    function post(retry) {
      return fetch("https://api.kick.com/public/v1/chat", {
        method: "POST",
        headers: { authorization: "Bearer " + state.kick.token, "content-type": "application/json", accept: "application/json" },
        body: JSON.stringify({ type: "user", content: text, broadcaster_user_id: id }),
      }).then(function (r) {
        if (r.ok) return;
        if (r.status === 401 && retry) return kickRefresh().then(function () { return post(false); });
        if (r.status === 429) throw new Error("Kick: too many messages, wait a moment");
        return r.json().catch(function () { return {}; }).then(function (v) { throw new Error("Kick did not take the message" + (v && v.message ? " (" + String(v.message).slice(0, 120) + ")" : "")); });
      });
    }
    return fresh.then(lookup).then(function () { return post(true); });
  }

  // ------------------------------------------------------------------ YouTube login and sending

  var YT_API = "/api/yt/";
  var ytVideos = {}; // YouTube source name -> live video the reader is on
  var ytChats = {}; // video -> live chat id
  function ytLogin() {
    getJson(YT_API + "start?from=web").then(function (v) {
      if (v && v.state && typeof v.url === "string" && v.url.indexOf("https://accounts.google.com/") === 0) {
        sessionStorage.setItem("fsc-yt-state", v.state);
        location.href = v.url;
      } else toast("Log in with YouTube is not set up yet. Try again later.");
    });
  }
  function ytLogout() {
    state.yt = null;
    save(); renderAccount(); renderAll();
  }
  function finishYtLogin() {
    var m = /^#yt=([0-9a-f]{64})$/.exec(location.hash);
    if (!m) return Promise.resolve();
    history.replaceState(null, "", location.pathname + location.search);
    if (m[1] !== sessionStorage.getItem("fsc-yt-state")) return Promise.resolve();
    sessionStorage.removeItem("fsc-yt-state");
    return getJson(YT_API + "pickup?state=" + m[1]).then(function (v) {
      if (v && v.token) {
        state.yt = { token: v.token, refresh: v.refresh || "", expires: v.expires || 0, login: v.login || "" };
        save();
      } else if (v && v.error) toast(v.error);
    });
  }
  function ytRefresh() {
    if (!state.yt || !state.yt.refresh) return Promise.reject(new Error("Log in with YouTube again (Settings)"));
    return fetch(YT_API + "refresh", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ refresh: state.yt.refresh }) })
      .then(function (r) { return r.json().then(function (v) { return { ok: r.ok, v: v }; }); })
      .then(function (x) {
        if (!x.ok || !x.v.token) {
          state.yt = null; save(); renderAll();
          throw new Error("YouTube ended the login. Log in with YouTube again in Settings.");
        }
        state.yt = { token: x.v.token, refresh: x.v.refresh || state.yt.refresh, expires: x.v.expires || 0, login: state.yt.login };
        save();
      });
  }
  function gErr(v) { return v && v.error && v.error.message ? " (" + String(v.error.message).slice(0, 140) + ")" : ""; }
  function ytSend(name, text) {
    var video = ytVideos[name];
    if (!video) return Promise.reject(new Error("This YouTube channel isn't live right now"));
    var fresh = state.yt.expires && state.yt.expires < Date.now() / 1000 + 60 ? ytRefresh() : Promise.resolve();
    function chatId(retry) {
      if (ytChats[video]) return Promise.resolve(ytChats[video]);
      return fetch("https://www.googleapis.com/youtube/v3/videos?part=liveStreamingDetails&id=" + encodeURIComponent(video), { headers: { authorization: "Bearer " + state.yt.token } })
        .then(function (r) {
          if (r.status === 401 && retry) return ytRefresh().then(function () { return chatId(false); });
          return r.json().then(function (v) {
            var id = v && v.items && v.items[0] && v.items[0].liveStreamingDetails && v.items[0].liveStreamingDetails.activeLiveChatId;
            if (!id) throw new Error("This YouTube stream has no live chat right now" + gErr(v));
            ytChats[video] = id;
            return id;
          });
        });
    }
    function post(id, retry) {
      return fetch("https://www.googleapis.com/youtube/v3/liveChat/messages?part=snippet", {
        method: "POST",
        headers: { authorization: "Bearer " + state.yt.token, "content-type": "application/json" },
        body: JSON.stringify({ snippet: { liveChatId: id, type: "textMessageEvent", textMessageDetails: { messageText: text } } }),
      }).then(function (r) {
        if (r.ok) return;
        if (r.status === 401 && retry) return ytRefresh().then(function () { return post(id, false); });
        return r.json().catch(function () { return {}; }).then(function (v) { throw new Error("YouTube did not take the message" + gErr(v)); });
      });
    }
    return fresh.then(function () { return chatId(true); }).then(function (id) { return post(id, true); });
  }

  // ------------------------------------------------------------------ message model and listeners

  // A message: {id, key ("tw:name"), p ("tw"|"yt"|"tt"), name, user, uid, color, badges:[{u}|{l,c}], parts:[{t}|{e,n,z}|{l}],
  // me, sys, notice, mention, first, time}
  var listeners = {}; // source key -> [fn(msg | {del} | {clear} | {clearUser} | {status})]
  var lastStatus = {}; // source key -> last {status, live}, shown when a split opens later
  function emit(key, ev) {
    if (ev.status != null) lastStatus[key] = ev;
    (listeners[key] || []).forEach(function (fn) { fn(ev); });
  }
  function listen(key, fn) { (listeners[key] = listeners[key] || []).push(fn); return function () { listeners[key] = (listeners[key] || []).filter(function (f) { return f !== fn; }); }; }

  function defaultColor(name) {
    var c = ["#ff0000", "#0000ff", "#008000", "#b22222", "#ff7f50", "#9acd32", "#ff4500", "#2e8b57", "#daa520", "#d2691e", "#5f9ea0", "#1e90ff", "#ff69b4", "#8a2be2", "#00ff7f"];
    var h = 0;
    for (var i = 0; i < name.length; i++) h = (h * 31 + name.charCodeAt(i)) >>> 0;
    return c[h % c.length];
  }
  // names readable on the dark background (the app's "readable colors")
  function readable(hex) {
    var m = /^#?([0-9a-f]{6})$/i.exec(hex || "");
    if (!m) return "#b0b0b0";
    var n = parseInt(m[1], 16), r = n >> 16, g = (n >> 8) & 255, b = n & 255;
    var l = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
    if (l >= 0.42) return "#" + m[1];
    var k = (0.42 - l) / 0.42 * 0.75 + 0.15;
    r = Math.round(r + (255 - r) * k); g = Math.round(g + (255 - g) * k); b = Math.round(b + (255 - b) * k);
    return "rgb(" + r + "," + g + "," + b + ")";
  }

  // ------------------------------------------------------------------ Twitch

  var twitch = (function () {
    var ws = null, joined = {}, wanted = {}, rooms = {}, emotes = { global: {} }, badges = { global: {} };
    var own = {}; // channel -> {color, badges, name} from USERSTATE (our own messages are not echoed by Twitch)
    var backoff = 1000, mentionFor = "", mentionRe = null;
    var seen = {}; // channel -> {ids: Set, order: []}: the recent-messages history after a reconnect repeats lines
    function fresh(ch, id) {
      if (!id) return true;
      var s = seen[ch] = seen[ch] || { ids: new Set(), order: [] };
      if (s.ids.has(id)) return false;
      s.ids.add(id); s.order.push(id);
      if (s.order.length > 1500) s.ids.delete(s.order.shift());
      return true;
    }

    function addEmote(map, name, url, zw) { if (name && safeImg(url)) map[name] = { u: url, z: !!zw }; }
    function seven(map, list) {
      (list || []).forEach(function (e) {
        var h = e.data && e.data.host;
        if (h && h.url) addEmote(map, e.name, "https:" + h.url + "/1x.webp", (e.flags || 0) & 1);
      });
    }
    function loadBadges(map, list) {
      (list || []).forEach(function (s) {
        (s.versions || []).forEach(function (v) {
          var u = v.image_url_2x || v.image_url_1x;
          if (safeImg(u)) map[s.set_id + "/" + v.id] = { u: u, title: v.title || s.set_id };
        });
      });
    }
    getJson("https://api.ivr.fi/v2/twitch/badges/global").then(function (d) { loadBadges(badges.global, d); fillBadges(); });
    getJson("https://api.betterttv.net/3/cached/emotes/global").then(function (d) {
      (d || []).forEach(function (e) { addEmote(emotes.global, e.code, "https://cdn.betterttv.net/emote/" + e.id + "/1x"); });
    });
    getJson("https://api.frankerfacez.com/v1/set/global").then(function (d) {
      if (!d || !d.sets) return;
      (d.default_sets || []).forEach(function (id) {
        ((d.sets[id] || {}).emoticons || []).forEach(function (e) { addEmote(emotes.global, e.name, "https://cdn.frankerfacez.com/emote/" + e.id + "/1"); });
      });
    });
    getJson("https://7tv.io/v3/emote-sets/global").then(function (d) { seven(emotes.global, d && d.emotes); });

    function loadChannel(ch, id) {
      var map = emotes[ch] = emotes[ch] || {};
      badges[ch] = badges[ch] || {};
      getJson("https://api.ivr.fi/v2/twitch/badges/channel?login=" + encodeURIComponent(ch)).then(function (d) { loadBadges(badges[ch], d); fillBadges(); });
      getJson("https://api.betterttv.net/3/cached/users/twitch/" + id).then(function (d) {
        if (!d) return;
        (d.channelEmotes || []).concat(d.sharedEmotes || []).forEach(function (e) { addEmote(map, e.code, "https://cdn.betterttv.net/emote/" + e.id + "/1x"); });
      });
      getJson("https://api.frankerfacez.com/v1/room/id/" + id).then(function (d) {
        if (!d || !d.sets) return;
        Object.keys(d.sets).forEach(function (k) {
          (d.sets[k].emoticons || []).forEach(function (e) { addEmote(map, e.name, "https://cdn.frankerfacez.com/emote/" + e.id + "/1"); });
        });
      });
      getJson("https://7tv.io/v3/users/twitch/" + id).then(function (d) { seven(map, d && d.emote_set && d.emote_set.emotes); });
    }
    function history(ch) {
      getJson("https://recent-messages.robotty.de/api/v2/recent-messages/" + encodeURIComponent(ch) + "?limit=100").then(function (d) {
        (d && d.messages || []).forEach(function (line) { handleLine(line, true); });
      });
    }

    function findEmote(ch, w) { return (emotes[ch] && emotes[ch][w]) || emotes.global[w]; }
    function badgeFor(ch, key) {
      return (badges[ch] && badges[ch][key]) || badges.global[key] || null;
    }
    function badgeList(ch, tag) {
      var out = [];
      (tag || "").split(",").forEach(function (b) {
        if (!b) return;
        var f = badgeFor(ch, b);
        if (f) out.push({ u: f.u, title: f.title });
        else out.push({ key: b, ch: ch }); // looked up again when drawn (badges load a moment after joining)
      });
      return out;
    }
    function words(ch, text, out) {
      text.split(" ").forEach(function (w) {
        if (!w) return;
        var e = findEmote(ch, w);
        if (e) out.push({ e: e.u, n: w, z: e.z });
        else if (/^https?:\/\/\S+$/i.test(w)) out.push({ l: w });
        else out.push({ t: w });
      });
    }
    function tags(raw) {
      var o = {};
      raw.split(";").forEach(function (kv) {
        var i = kv.indexOf("=");
        o[kv.slice(0, i)] = kv.slice(i + 1).replace(/\\s/g, " ").replace(/\\:/g, ";").replace(/\\\\/g, "\\");
      });
      return o;
    }
    function build(ch, t, text, nick) {
      var me = false;
      var m = /^\u0001ACTION (.*)\u0001$/.exec(text);
      if (m) { text = m[1]; me = true; }
      var cps = Array.from(text), parts = [], spans = [];
      (t.emotes || "").split("/").forEach(function (e) {
        if (!e) return;
        var id = e.split(":")[0];
        (e.split(":")[1] || "").split(",").forEach(function (r) {
          var a = r.split("-");
          spans.push([+a[0], +a[1], id]);
        });
      });
      spans.sort(function (a, b) { return a[0] - b[0]; });
      var at = 0;
      spans.forEach(function (s) {
        if (s[0] < at || !/^[\w-]+$/.test(s[2])) return;
        words(ch, cps.slice(at, s[0]).join(""), parts);
        parts.push({ e: "https://static-cdn.jtvnw.net/emoticons/v2/" + s[2] + "/default/dark/2.0", n: cps.slice(s[0], s[1] + 1).join("") });
        at = s[1] + 1;
      });
      words(ch, cps.slice(at).join(""), parts);
      var name = t["display-name"] || nick || "";
      var mine = state.account && state.account.login;
      if (mine && mentionFor !== mine) { mentionFor = mine; mentionRe = new RegExp("(^|\\W)@?" + mine + "(\\W|$)", "i"); }
      var mention = !!mine && name.toLowerCase() !== mine && mentionRe.test(text);
      return {
        id: t.id || "", key: "tw:" + ch, p: "tw", uid: t["user-id"] || "", user: (t.login || nick || name).toLowerCase(), name: name,
        color: t.color || defaultColor(name), badges: badgeList(ch, t.badges), parts: parts, me: me, mention: mention,
        first: t["first-msg"] === "1", time: t["tmi-sent-ts"] ? +t["tmi-sent-ts"] : Date.now(),
      };
    }

    function handleLine(line, fromHistory) {
      if (!line) return;
      if (line.indexOf("PING") === 0) { if (ws && !fromHistory) ws.send("PONG :tmi.twitch.tv"); return; }
      var t = {}, rest = line;
      if (rest.charAt(0) === "@") { var sp = rest.indexOf(" "); t = tags(rest.slice(1, sp)); rest = rest.slice(sp + 1); }
      var prefix = "";
      if (rest.charAt(0) === ":") { var sp2 = rest.indexOf(" "); prefix = rest.slice(1, sp2); rest = rest.slice(sp2 + 1); }
      var nick = prefix.split("!")[0];
      var ci = rest.indexOf(" :");
      var head = ci >= 0 ? rest.slice(0, ci) : rest;
      var trailing = ci >= 0 ? rest.slice(ci + 2) : "";
      var hp = head.split(" ");
      // a one-word message may come without ":" ("PRIVMSG #chan !hint"): the last parameter is the text
      if (ci < 0 && hp.length > 2) { trailing = hp.slice(2).join(" "); hp = hp.slice(0, 2); }
      var cmd = hp[0];
      var ch = (hp[1] || "").replace(/^#/, "");
      if (cmd === "ROOMSTATE" && t["room-id"]) {
        if (rooms[ch] !== t["room-id"]) { rooms[ch] = t["room-id"]; loadChannel(ch, t["room-id"]); }
        if (!fromHistory) emit("tw:" + ch, { status: "Connected", live: true });
      } else if ((cmd === "PRIVMSG" || cmd === "USERNOTICE") && !fresh(ch, t.id)) {
        return;
      } else if (cmd === "PRIVMSG") {
        emit("tw:" + ch, build(ch, t, trailing, nick));
      } else if (cmd === "USERNOTICE") {
        var n = build(ch, t, trailing, nick);
        n.sys = t["system-msg"] || "";
        n.notice = true;
        if (!trailing) n.name = "";
        emit("tw:" + ch, n);
      } else if (cmd === "CLEARMSG") {
        emit("tw:" + ch, { del: t["target-msg-id"] });
      } else if (cmd === "CLEARCHAT") {
        emit("tw:" + ch, t["target-user-id"] ? { clearUser: t["target-user-id"] } : { clear: true });
      } else if (cmd === "USERSTATE") {
        own[ch] = { color: t.color, badges: t.badges || "", name: t["display-name"] || "" };
      } else if (cmd === "NOTICE") {
        emit("tw:" + ch, { key: "tw:" + ch, p: "tw", sys: trailing, parts: [], badges: [], name: "", time: Date.now(), id: "" });
      } else if (cmd === "001") {
        backoff = 1000;
        Object.keys(wanted).forEach(join);
      }
    }

    function join(ch) {
      if (ws && ws.readyState === 1 && !joined[ch]) {
        ws.send("JOIN #" + ch);
        joined[ch] = true;
        history(ch);
      }
    }
    function connect() {
      joined = {};
      ws = new WebSocket("wss://irc-ws.chat.twitch.tv:443");
      var me = ws;
      ws.onopen = function () {
        me.send("CAP REQ :twitch.tv/tags twitch.tv/commands");
        if (state.account) {
          me.send("PASS oauth:" + state.account.token);
          me.send("NICK " + state.account.login);
        } else {
          me.send("PASS SCHMOOPIIE");
          me.send("NICK justinfan" + Math.floor(10000 + Math.random() * 80000));
        }
      };
      ws.onmessage = function (ev) { String(ev.data).split("\r\n").forEach(function (l) { handleLine(l, false); }); };
      ws.onclose = function () {
        if (ws !== me) return;
        Object.keys(wanted).forEach(function (ch) { emit("tw:" + ch, { status: "Reconnecting..." }); });
        setTimeout(connect, backoff);
        backoff = Math.min(backoff * 2, 30000);
      };
    }

    return {
      want: function (list) {
        var next = {};
        list.forEach(function (c) { next[c] = true; });
        Object.keys(wanted).forEach(function (c) {
          if (!next[c] && ws && ws.readyState === 1 && joined[c]) { ws.send("PART #" + c); delete joined[c]; }
        });
        wanted = next;
        if (!ws && list.length) connect();
        list.forEach(join);
      },
      reconnect: function () { if (ws) { var old = ws; ws = null; old.onclose = null; old.close(); } if (Object.keys(wanted).length) connect(); },
      canSend: function () { return !!(state.account && ws && ws.readyState === 1); },
      send: function (ch, text) {
        if (!this.canSend()) return false;
        text = text.replace(/[\r\n]+/g, " ").slice(0, 500);
        ws.send("PRIVMSG #" + ch + " :" + text);
        if (text.charAt(0) !== "/" && text.charAt(0) !== ".") {
          var o = own[ch] || {};
          var t = { "display-name": o.name || state.account.login, color: o.color, badges: o.badges, "user-id": state.account.id };
          emit("tw:" + ch, build(ch, t, text, state.account.login));
        }
        return true;
      },
      badgeFor: badgeFor,
      roomId: function (ch) { return rooms[ch] || ""; },
      isMod: function (ch) {
        var b = (own[ch] && own[ch].badges) || "";
        return /(^|,)(moderator|broadcaster)\//.test(b);
      },
      emotesOf: function (ch) { return { channel: emotes[ch] || {}, global: emotes.global }; },
    };
  })();

  // ------------------------------------------------------------------ YouTube (through the site's relay)

  var youtube = {};
  function youtubeWatch(target) {
    if (youtube[target]) return;
    var key = "yt:" + target, alive = { on: true, stop: function () { alive.on = false; } };
    youtube[target] = alive;
    function status(s) { emit(key, { status: s }); }
    function text(runs) {
      return (runs || []).map(function (r) { return r.text || (r.emoji && (r.emoji.shortcuts || [""])[0]) || ""; }).join("");
    }
    function parts(runs) {
      var out = [];
      (runs || []).forEach(function (r) {
        if (r.text) r.text.split(" ").forEach(function (w) { if (w) out.push(/^https?:\/\/\S+$/i.test(w) ? { l: w } : { t: w }); });
        else if (r.emoji) {
          var th = r.emoji.image && r.emoji.image.thumbnails;
          var u = th && th.length ? th[th.length - 1].url : "";
          if (safeImg(u)) out.push({ e: u, n: (r.emoji.shortcuts || [""])[0] || "emoji" });
          else out.push({ t: (r.emoji.shortcuts || [""])[0] || "" });
        }
      });
      return out;
    }
    function actions(list) {
      (list || []).forEach(function (a) {
        if (a.replayChatItemAction) { actions(a.replayChatItemAction.actions); return; }
        var add = a.addChatItemAction && a.addChatItemAction.item;
        if (add) {
          var r = add.liveChatTextMessageRenderer || add.liveChatPaidMessageRenderer || add.liveChatMembershipItemRenderer;
          if (!r) return;
          var name = text(r.authorName && r.authorName.runs) || (r.authorName && r.authorName.simpleText) || "";
          var b = [];
          (r.authorBadges || []).forEach(function (x) {
            var br = x.liveChatAuthorBadgeRenderer || {};
            var th = br.customThumbnail && br.customThumbnail.thumbnails;
            if (th && th.length && safeImg(th[th.length - 1].url)) b.push({ u: th[th.length - 1].url, title: br.tooltip || "" });
            else if (br.icon && br.icon.iconType === "OWNER") b.push({ l: "OWNER", c: "#cc0000" });
            else if (br.icon && br.icon.iconType === "MODERATOR") b.push({ l: "MOD", c: "#5e84f1" });
          });
          var msg = {
            id: r.id || "", key: key, p: "yt", uid: r.authorExternalChannelId || "", user: name.toLowerCase(), name: name.replace(/^@/, ""),
            color: defaultColor(name), badges: b, parts: parts(r.message && r.message.runs), time: +(r.timestampUsec || 0) / 1000 || Date.now(),
          };
          if (add.liveChatPaidMessageRenderer) { msg.sys = (r.purchaseAmountText && r.purchaseAmountText.simpleText || "") + " Super Chat"; msg.notice = true; }
          if (add.liveChatMembershipItemRenderer) { msg.sys = text(r.headerSubtext && r.headerSubtext.runs) || "New member"; msg.notice = true; }
          emit(key, msg);
          return;
        }
        var del = a.markChatItemAsDeletedAction;
        if (del && del.targetItemId) emit(key, { del: del.targetItemId });
      });
    }
    function sleep(ms) { return new Promise(function (res) { setTimeout(res, ms); }); }
    async function run() {
      while (alive.on) {
        status("Looking for a live stream...");
        var f = await getJson("/api/relay/youtube?find=" + encodeURIComponent(target));
        if (!alive.on) return;
        if (!f || f.error || !f.video) { status(f && f.error ? "YouTube: " + f.error : "Offline. Checking again every minute."); await sleep(60000); continue; }
        ytVideos[target] = f.video;
        var o = await getJson("/api/relay/youtube?open=" + encodeURIComponent(f.video));
        if (!o || o.error || !o.cont) { status(o && o.error ? "YouTube: " + o.error : "Live chat not available"); await sleep(60000); continue; }
        emit(key, { status: "Live" + (f.title ? ": " + f.title : ""), live: true });
        actions(o.actions);
        var cur = { key: o.key, cv: o.cv, cont: o.cont }, wait = o.wait || 3000;
        while (alive.on && cur.cont) {
          await sleep(Math.min(Math.max(wait, 1500), 10000));
          var p = await getJson("/api/relay/youtube", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(cur) });
          if (!p || p.error) { await sleep(5000); continue; }
          actions(p.actions);
          if (p.ended || !p.cont) break;
          cur.cont = p.cont;
          wait = p.wait || 3000;
        }
        status("Stream ended. Checking again every minute.");
        await sleep(60000);
      }
    }
    run();
  }

  // ------------------------------------------------------------------ TikTok via Euler Stream (own key)

  var tiktok = {};
  function tiktokWatch(user) {
    if (tiktok[user]) return;
    var key = "tt:" + user;
    var live = { on: true, ws: null, stop: function () { live.on = false; if (live.ws) live.ws.close(); } };
    tiktok[user] = live;
    function first(img) { var l = img && img.urlList; return l && l.length && safeImg(l[0]) ? l[0] : ""; }
    function connect() {
      if (!live.on) return;
      if (!state.set.euler) { emit(key, { status: "Needs your Euler Stream key (Settings)" }); setTimeout(connect, 10000); return; }
      var ws = live.ws = new WebSocket("wss://ws.eulerstream.com?uniqueId=" + encodeURIComponent(user) + "&apiKey=" + encodeURIComponent(state.set.euler));
      ws.onopen = function () { emit(key, { status: "Connected", live: true }); };
      ws.onmessage = function (ev) {
        var d;
        try { d = JSON.parse(ev.data); } catch (e) { return; }
        (d.messages || []).forEach(function (m) {
          var x = m.data || {}, u = x.user || {};
          var name = u.nickname || u.displayId || "";
          var base = { key: key, p: "tt", uid: String(u.id || ""), user: (u.displayId || "").toLowerCase(), name: name, color: defaultColor(name), badges: [], parts: [], time: Date.now(), id: "" };
          var type = (m.type || "").replace(/^Webcast/, "");
          if (type === "ChatMessage") {
            base.id = String((x.common || {}).msgId || "");
            String(x.content || "").split(" ").forEach(function (w) { if (w) base.parts.push({ t: w }); });
            (x.emotes || []).forEach(function (e) { var url = first(e.emote && e.emote.image); if (url) base.parts.push({ e: url, n: "emote" }); });
            emit(key, base);
          } else if (type === "GiftMessage") {
            var g = x.gift || {};
            if (g.type === 1 && !x.repeatEnd) return;
            var n = parseInt(x.repeatCount, 10) || 1;
            base.sys = name + " sent " + (g.name || "a gift") + (n > 1 ? " x" + n : "");
            base.notice = true; base.name = "";
            emit(key, base);
          } else if (type === "ImDeleteMessage") {
            (x.deleteMsgIds || []).forEach(function (id) { emit(key, { del: String(id) }); });
          }
        });
      };
      ws.onclose = function (ev) {
        if (!live.on) return;
        if (ev.code === 4401) { emit(key, { status: "Euler Stream refused the key (Settings)" }); setTimeout(connect, 30000); return; }
        emit(key, { status: ev.code === 4404 ? "Offline. Checking again every minute." : "Reconnecting..." });
        setTimeout(connect, ev.code === 4404 ? 60000 : 10000);
      };
    }
    connect();
  }

  // ------------------------------------------------------------------ Kick (through the Kick relay)

  var KICK_RELAY = "wss://floppastreamchat-kick.eggers-kian.workers.dev/kick?channel=";
  var KICK_BADGES = {
    broadcaster: ["HOST", "#d93a3a"], moderator: ["MOD", "#2f9e44"], vip: ["VIP", "#c23cb4"], og: ["OG", "#3a7bd5"],
    founder: ["FOUNDER", "#b07d1a"], subscriber: ["SUB", "#2e8b57"], sub_gifter: ["GIFT", "#6a4cc9"], verified: ["VERIFIED", "#555"], staff: ["STAFF", "#303030"],
  };
  var kick = {};
  function kickWatch(slug) {
    if (kick[slug]) return;
    var key = "kk:" + slug, emotes = {}, subBadges = [];
    var live = { on: true, ws: null, stop: function () { live.on = false; if (live.ws) live.ws.close(); } };
    kick[slug] = live;
    function badges(identity) {
      var out = [];
      ((identity && identity.badges) || []).forEach(function (b) {
        if (b.type === "subscriber") {
          var months = b.count || 1, best = null;
          subBadges.forEach(function (s) { if (s.months <= months && (!best || s.months > best.months)) best = s; });
          if (best && safeImg(best.src)) { out.push({ u: best.src, title: "Subscriber (" + months + " months)" }); return; }
        }
        var k = KICK_BADGES[b.type];
        if (k) out.push({ l: k[0], c: k[1], title: b.text || b.type });
      });
      return out;
    }
    function content(text) {
      var parts = [], re = /\[emote:(\d+):([^\]]*)\]/g, at = 0, m;
      function words(s) {
        s.split(" ").forEach(function (w) {
          if (!w) return;
          var e = emotes[w];
          if (e) parts.push({ e: e.u, n: w, z: e.z });
          else if (/^https?:\/\/\S+$/i.test(w)) parts.push({ l: w });
          else parts.push({ t: w });
        });
      }
      while ((m = re.exec(text))) {
        words(text.slice(at, m.index));
        parts.push({ e: "https://files.kick.com/emoticons/" + m[1] + "/fullsize", n: m[2] || "emote" });
        at = m.index + m[0].length;
      }
      words(text.slice(at));
      return parts;
    }
    function base(extra) {
      return Object.assign({ key: key, p: "kk", id: "", uid: "", user: "", name: "", color: "#53fc18", badges: [], parts: [], time: Date.now() }, extra);
    }
    function onEvent(ev, d) {
      if (ev === "ChatMessageEvent") {
        if (d.type === "celebration") return;
        var s = d.sender || {}, id = s.identity || {};
        var name = s.username || "";
        emit(key, base({
          id: String(d.id || ""), uid: String(s.id || ""), user: (s.slug || name).toLowerCase(), name: name,
          color: id.color || defaultColor(name), badges: badges(id), parts: content(String(d.content || "")),
          time: d.created_at ? Date.parse(d.created_at) || Date.now() : Date.now(),
        }));
      } else if (ev === "MessageDeletedEvent") {
        if (d.message && d.message.id) emit(key, { del: String(d.message.id) });
      } else if (ev === "UserBannedEvent") {
        var u = d.user || {};
        if (u.id) emit(key, { clearUser: String(u.id) });
        var perm = d.permanent || !d.expires_at;
        emit(key, base({ sys: (u.username || "A user") + (perm ? " has been banned." : " has been timed out.") }));
      } else if (ev === "ChatroomClearEvent") {
        emit(key, { clear: true });
      } else if (ev === "SubscriptionEvent") {
        emit(key, base({ sys: (d.username || "Someone") + " subscribed (" + (d.months || 1) + " months)", notice: true }));
      } else if (ev === "GiftedSubscriptionsEvent") {
        var n = (d.gifted_usernames || []).length || 1;
        emit(key, base({ sys: (d.gifter_username || "Someone") + " gifted " + n + " subscription" + (n === 1 ? "" : "s"), notice: true }));
      } else if (ev === "StreamHostEvent") {
        emit(key, base({ sys: (d.host_username || "Someone") + " is hosting with " + (d.number_viewers || 0) + " viewers", notice: true }));
      }
    }
    var backoff = 2000, loaded = 0;
    function connect() {
      if (!live.on) return;
      var ws = live.ws = new WebSocket(KICK_RELAY + encodeURIComponent(slug));
      ws.onmessage = function (e) {
        var v;
        try { v = JSON.parse(e.data); } catch (x) { return; }
        if (v.status) emit(key, { status: v.status === "Connected" ? "Connected" : v.status, live: v.status === "Connected" });
        if (v.info) {
          subBadges = v.info.sub_badges || [];
          var i = v.info;
          if (i.user_id) kickIds[slug] = i.user_id;
          emit(key, { status: i.live ? "Live: " + i.viewers + " viewers. " + (i.title || "") : "Offline (chat still works)", live: true });
          if (i.user_id && loaded !== i.user_id) {
            loaded = i.user_id;
            getJson("https://7tv.io/v3/users/kick/" + i.user_id).then(function (d) {
              ((d && d.emote_set && d.emote_set.emotes) || []).forEach(function (x) {
                var h = x.data && x.data.host;
                if (h && h.url && x.name) emotes[x.name] = { u: "https:" + h.url + "/1x.webp", z: !!((x.flags || 0) & 1) };
              });
            });
          }
        }
        if (v.ev && v.data) { backoff = 2000; onEvent(v.ev, v.data); }
      };
      ws.onclose = function () {
        if (!live.on) return;
        emit(key, { status: "Reconnecting..." });
        setTimeout(connect, backoff);
        backoff = Math.min(backoff * 2, 60000);
      };
    }
    connect();
  }

  // ------------------------------------------------------------------ drawing

  // badges that weren't loaded yet when their message was drawn
  function fillBadges() {
    document.querySelectorAll(".badge-wait").forEach(function (w) {
      var f = twitch.badgeFor(w.dataset.bch, w.dataset.bkey);
      if (!f || !safeImg(f.u)) return;
      var img = el("img", "badge");
      img.src = f.u; img.alt = ""; img.title = f.title || ""; img.loading = "lazy"; img.decoding = "async";
      w.replaceWith(img);
    });
  }

  var TAG = { tw: ["TW", "#9146ff", "#fff"], yt: ["YT", "#e51a1a", "#fff"], tt: ["TT", "#25f4ee", "#101010"], kk: ["KK", "#53fc18", "#101010"] };
  // the platforms' icons (the same as the app's, Platform::icon_url); the text tag while one loads or with icons off
  var ICON = {
    tw: "https://www.google.com/s2/favicons?domain=twitch.tv&sz=64", yt: "https://www.google.com/s2/favicons?domain=youtube.com&sz=64",
    tt: "https://www.google.com/s2/favicons?domain=tiktok.com&sz=64", kk: "https://www.google.com/s2/favicons?domain=kick.com&sz=64",
  };
  function platformMark(p) {
    var t = TAG[p];
    var tag = el("span", "tag", t[0]);
    tag.style.background = t[1];
    tag.style.color = t[2];
    if (!state.set.icons) return tag;
    var img = el("img", "picon");
    img.src = ICON[p]; img.alt = t[0]; img.title = t[0]; img.decoding = "async";
    img.addEventListener("error", function () { img.replaceWith(tag); });
    return img;
  }
  function pad(n) { return (n < 10 ? "0" : "") + n; }

  var rowMsg = new WeakMap(); // row -> message, for the usercard
  function drawMessage(m, multi) {
    var row = el("div", "msg");
    rowMsg.set(row, m);
    if (m.notice) row.classList.add("notice");
    if (m.mention || highlighted(m)) row.classList.add("mention");
    if (m.first) row.classList.add("first");
    if (!m.name && !m.parts.length) row.classList.add("sys");
    row.dataset.id = m.id || "";
    row.dataset.uid = m.uid || "";
    if (m.sys) row.appendChild(el("span", "sysline", m.sys));
    if (state.set.ts) {
      var d = new Date(m.time || Date.now());
      row.appendChild(el("span", "ts", pad(d.getHours()) + ":" + pad(d.getMinutes())));
    }
    if (multi && state.set.tags && TAG[m.p]) row.appendChild(platformMark(m.p));
    if (state.set.badges) {
      (m.badges || []).forEach(function (b) {
        if (b.key) {
          var f = twitch.badgeFor(b.ch, b.key);
          if (!f) { var w = el("span", "badge-wait"); w.hidden = true; w.dataset.bkey = b.key; w.dataset.bch = b.ch; row.appendChild(w); return; }
          b = f;
        }
        if (b.u && safeImg(b.u)) {
          var img = el("img", "badge");
          img.src = b.u; img.alt = ""; img.title = b.title || ""; img.loading = "lazy"; img.decoding = "async";
          row.appendChild(img);
        } else if (b.l) {
          var lb = el("span", "blabel", b.l);
          lb.style.background = b.c || "#555";
          row.appendChild(lb);
        }
      });
    }
    if (m.name) {
      var nm = el("span", "name", m.name + (m.me ? " " : ": "));
      nm.tabIndex = 0;
      nm.title = "Open the user card";
      nm.style.color = readable(m.color);
      row.appendChild(nm);
    }
    var body = el("span", "body");
    if (m.me) body.style.color = readable(m.color);
    m.parts.forEach(function (p, i) {
      if (i) body.appendChild(document.createTextNode(" "));
      if (p.e && safeImg(p.e)) {
        var im = el("img", "emote" + (p.z ? " zw" : ""));
        im.src = p.e; im.alt = p.n || ""; im.title = p.n || ""; im.loading = "lazy"; im.decoding = "async";
        body.appendChild(im);
      } else if (p.l) {
        var a = el("a", "", p.l);
        a.href = p.l; a.target = "_blank"; a.rel = "noopener noreferrer nofollow";
        body.appendChild(a);
      } else body.appendChild(document.createTextNode(p.t || p.n || ""));
    });
    row.appendChild(body);
    return row;
  }

  // ------------------------------------------------------------------ usercard (click a name, like the app)

  function closeCard() { var c = $("usercard"); if (c) c.remove(); }
  function fmtDate(iso) {
    var d = new Date(iso);
    return isNaN(d) ? "" : d.toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
  }
  function openCard(m, x, y, form) {
    closeMenu(); closeCard();
    var c = el("div", "usercard");
    c.id = "usercard";
    c.setAttribute("role", "dialog");
    c.setAttribute("aria-label", m.name);
    var head = el("div", "uc-head");
    var av = el("img", "uc-avatar");
    av.alt = ""; av.hidden = true;
    head.appendChild(av);
    var who = el("div", "uc-who");
    var nm = el("div", "uc-name", m.name);
    nm.style.color = readable(m.color);
    who.appendChild(nm);
    if (m.user && m.user !== m.name.toLowerCase()) who.appendChild(el("div", "uc-sub", m.user));
    var info = el("div", "uc-info");
    who.appendChild(info);
    head.appendChild(who);
    var x0 = el("button", "uc-close", "Close");
    x0.type = "button";
    x0.addEventListener("click", closeCard);
    head.appendChild(x0);
    c.appendChild(head);
    var bio = el("div", "uc-bio"); bio.hidden = true;
    c.appendChild(bio);
    // buttons
    var row = el("div", "uc-actions");
    function btn(text, fn) { var b = el("button", "btn small", text); b.type = "button"; b.addEventListener("click", fn); row.appendChild(b); }
    var url = m.p === "tw" ? "https://www.twitch.tv/" + encodeURIComponent(m.user)
      : m.p === "yt" && /^UC[\w-]{20,}$/.test(m.uid) ? "https://www.youtube.com/channel/" + m.uid
      : m.p === "kk" && m.user ? "https://kick.com/" + encodeURIComponent(m.user)
      : m.p === "tt" && m.user ? "https://www.tiktok.com/@" + encodeURIComponent(m.user) : "";
    if (url) btn("Open channel", function () { window.open(url, "_blank", "noopener,noreferrer"); });
    btn("Copy name", function () {
      (navigator.clipboard ? navigator.clipboard.writeText(m.name) : Promise.reject()).then(function () { toast("Copied " + m.name); }, function () { toast("Could not copy"); });
    });
    var input = form && !form.hidden && form.querySelector("input");
    if (input && m.p === "tw") btn("Mention", function () {
      input.value = (input.value ? input.value.replace(/\s*$/, " ") : "") + "@" + m.name + " ";
      closeCard(); input.focus();
    });
    c.appendChild(row);
    // mod tools: Twitch, logged in, and you moderate this channel (the app's usercard has the same)
    var ch = (m.key || "").slice(3);
    if (m.p === "tw" && state.account && twitch.isMod(ch) && m.uid && m.uid !== state.account.id) {
      var room = twitch.roomId(ch), me = state.account.id, who2 = m.name || m.user;
      c.appendChild(el("div", "uc-label", "Moderation"));
      var mod = el("div", "uc-actions");
      var mb = function (text, fn) { var b = el("button", "btn small mod", text); b.type = "button"; b.addEventListener("click", fn); mod.appendChild(b); };
      if (m.id) mb("Delete message", function () {
        helix("DELETE", "/moderation/chat?broadcaster_id=" + room + "&moderator_id=" + me + "&message_id=" + encodeURIComponent(m.id)).then(function (r) { modResult(r, "Message deleted"); });
      });
      [[60, "1 min"], [600, "10 min"], [3600, "1 hour"]].forEach(function (t) {
        mb("Timeout " + t[1], function () {
          helix("POST", "/moderation/bans?broadcaster_id=" + room + "&moderator_id=" + me, { data: { user_id: m.uid, duration: t[0] } }).then(function (r) { modResult(r, who2 + " timed out for " + t[1]); });
        });
      });
      mb("Ban", function () {
        helix("POST", "/moderation/bans?broadcaster_id=" + room + "&moderator_id=" + me, { data: { user_id: m.uid } }).then(function (r) { modResult(r, who2 + " banned"); });
      });
      mb("Unban", function () {
        helix("DELETE", "/moderation/bans?broadcaster_id=" + room + "&moderator_id=" + me + "&user_id=" + m.uid).then(function (r) { modResult(r, who2 + " unbanned"); });
      });
      c.appendChild(mod);
    }
    // this user's last messages in this chat
    var mine = (buffers[m.key] || []).filter(function (o) { return o.name && (m.uid ? o.uid === m.uid : o.user === m.user); });
    c.appendChild(el("div", "uc-label", mine.length ? "Messages here (" + mine.length + ")" : "No messages here yet"));
    var list = el("div", "uc-msgs");
    mine.slice(-30).forEach(function (o) { var r = drawMessage(o, false); if (o.deleted) r.classList.add("deleted"); list.appendChild(r); });
    c.appendChild(list);
    document.body.appendChild(c);
    // place it next to the click, inside the window
    var w = c.offsetWidth, h = c.offsetHeight;
    c.style.left = Math.max(8, Math.min(x + 8, innerWidth - w - 8)) + "px";
    c.style.top = Math.max(8, Math.min(y + 8, innerHeight - h - 8)) + "px";
    list.scrollTop = list.scrollHeight;
    x0.focus();
    // Twitch profile from ivr.fi (public data, no login needed)
    if (m.p === "tw" && /^[a-z0-9_]{1,25}$/.test(m.user)) {
      getJson("https://api.ivr.fi/v2/twitch/user?login=" + m.user).then(function (d) {
        var u = d && d[0];
        if (!u || !$("usercard") || $("usercard") !== c) return;
        if (safeImg(u.logo)) { av.src = u.logo; av.hidden = false; }
        var lines = [];
        if (u.createdAt) lines.push("Account made " + fmtDate(u.createdAt));
        if (u.followers != null) lines.push(Number(u.followers).toLocaleString() + " followers");
        if (u.banned) lines.push("Banned on Twitch");
        info.textContent = lines.join("  |  ");
        if (u.bio) { bio.textContent = u.bio; bio.hidden = false; }
      });
      var chan = m.key.slice(3);
      if (/^[a-z0-9_]{1,25}$/.test(chan) && chan !== m.user) {
        getJson("https://api.ivr.fi/v2/twitch/subage/" + m.user + "/" + chan).then(function (d) {
          if (!d || $("usercard") !== c) return;
          var extra = [];
          if (d.followedAt) extra.push("Following since " + fmtDate(d.followedAt));
          else if (d.followedAt === null) extra.push("Not following");
          var cm = d.cumulative && d.cumulative.months;
          if (d.meta && d.meta.tier) extra.push("Subscribed (Tier " + String(d.meta.tier).charAt(0) + ")" + (cm ? ", " + cm + " months" : ""));
          else if (cm) extra.push("Was subscribed " + cm + " months");
          if (extra.length) { var e2 = el("div", "uc-info", extra.join("  |  ")); who.appendChild(e2); }
        });
      }
    }
  }
  document.addEventListener("keydown", function (e) { if (e.key === "Escape") closeCard(); });
  document.addEventListener("pointerdown", function (e) { var c = $("usercard"); if (c && !c.contains(e.target) && !(e.target.closest && e.target.closest(".name"))) closeCard(); }, true);

  // ------------------------------------------------------------------ splits and tabs

  var mounted = []; // live split views of the selected tab: {cleanup}
  function sourcesOf(tab) {
    var all = [];
    tab.splits.forEach(function (s) { (s.sources || []).forEach(function (x) { all.push(x); }); });
    return all;
  }
  function syncConnections() {
    var tw = {}, yt = {}, tt = {}, kk = {};
    state.tabs.forEach(function (t) {
      sourcesOf(t).forEach(function (s) {
        bufferFor(s.p + ":" + s.name); // keeps the history and the unread marks of tabs that aren't open
        if (s.p === "tw") tw[s.name] = true;
        else if (s.p === "yt") { yt[s.name] = true; youtubeWatch(s.name); }
        else if (s.p === "tt") { tt[s.name] = true; tiktokWatch(s.name); }
        else if (s.p === "kk") { kk[s.name] = true; kickWatch(s.name); }
      });
    });
    Object.keys(youtube).forEach(function (n) { if (!yt[n]) { youtube[n].stop(); delete youtube[n]; delete lastStatus["yt:" + n]; } });
    Object.keys(tiktok).forEach(function (n) { if (!tt[n]) { tiktok[n].stop(); delete tiktok[n]; delete lastStatus["tt:" + n]; } });
    Object.keys(kick).forEach(function (n) { if (!kk[n]) { kick[n].stop(); delete kick[n]; delete lastStatus["kk:" + n]; } });
    twitch.want(Object.keys(tw));
  }
  function label(s) { return s.p === "tw" ? s.name : s.p === "yt" ? "YT " + s.name : s.p === "kk" ? "KK " + s.name : "TT @" + s.name; }

  // every message of every source is kept per source (so switching tabs shows the history)
  var buffers = {};
  function bufferFor(key) {
    if (!buffers[key]) {
      buffers[key] = [];
      listen(key, function (ev) {
        var b = buffers[key];
        if (ev.status != null) return;
        if (ev.del) { b.forEach(function (m) { if (m.id === ev.del) m.deleted = true; }); return; }
        if (ev.clearUser) { b.forEach(function (m) { if (m.uid === ev.clearUser) m.deleted = true; }); return; }
        if (ev.clear) return;
        b.push(ev);
        if (b.length > MAX_LINES) b.splice(0, b.length - MAX_LINES);
        maybePing(ev);
        if (state.tabs.length > 1) markTabs(key, ev);
      });
    }
    return buffers[key];
  }
  // Settings, Highlights: own words (comma separated) are marked like mentions
  var hlCache = { src: null, re: null };
  function highlighted(m) {
    var src = state.set.highlights || "";
    if (src !== hlCache.src) {
      hlCache.src = src;
      var words = src.split(",").map(function (w) { return w.trim().replace(/[.*+?^${}()|[\]\\]/g, "\\$&"); }).filter(Boolean);
      hlCache.re = words.length ? new RegExp("(^|\\W)(" + words.join("|") + ")(\\W|$)", "i") : null;
    }
    if (!hlCache.re || !m.parts) return false;
    var text = m.parts.map(function (p) { return p.t || p.n || ""; }).join(" ");
    return hlCache.re.test(text);
  }
  // the mention sound (Settings), at most once every 2 seconds, never for old messages from the history
  var lastPing = 0, ping = null;
  function maybePing(m) {
    if (!state.set.sound || !(m.mention || highlighted(m))) return;
    if (Date.now() - (m.time || 0) > 15000 || Date.now() - lastPing < 2000) return;
    lastPing = Date.now();
    ping = ping || new Audio("ping.ogg");
    ping.volume = 0.6;
    ping.currentTime = 0;
    ping.play().catch(function () {});
  }

  function markTabs(key, m) {
    var changed = false;
    state.tabs.forEach(function (t, i) {
      if (i === state.selected) return;
      if (sourcesOf(t).some(function (s) { return s.p + ":" + s.name === key; })) {
        if (!t._unread) { t._unread = true; changed = true; }
        if (m.mention && !t._mention) { t._mention = true; changed = true; }
      }
    });
    if (changed) renderTabs();
  }

  function mountSplit(tab, split, index) {
    var node = $("split-tpl").content.firstElementChild.cloneNode(true);
    var msgs = node.querySelector(".msgs"), more = node.querySelector(".more"), form = node.querySelector(".input");
    var title = node.querySelector(".split-title"), stat = node.querySelector(".split-status");
    var srcs = split.sources || [];
    var multi = srcs.length > 1;
    title.textContent = srcs.length ? srcs.map(label).join(", ") : "Empty split";
    var stuck = true;
    function atBottom() { return msgs.scrollHeight - msgs.scrollTop - msgs.clientHeight < 40; }
    msgs.addEventListener("scroll", function () { stuck = atBottom(); more.hidden = stuck; });
    more.addEventListener("click", function () { msgs.scrollTop = msgs.scrollHeight; stuck = true; more.hidden = true; });
    msgs.addEventListener("click", function (e) {
      var nm = e.target.closest && e.target.closest(".name");
      if (!nm) return;
      var m = rowMsg.get(nm.parentNode);
      if (m && m.name) openCard(m, e.clientX, e.clientY, form);
    });
    // Enter on a focused name opens the card too (names are focusable)
    msgs.addEventListener("keydown", function (e) {
      if (e.key !== "Enter" || !e.target.classList || !e.target.classList.contains("name")) return;
      var m = rowMsg.get(e.target.parentNode), r = e.target.getBoundingClientRect();
      if (m && m.name) openCard(m, r.left, r.bottom, form);
    });
    function push(m, into) {
      var row = drawMessage(m, multi);
      if (m.deleted) row.classList.add("deleted");
      (into || msgs).appendChild(row);
    }
    function trim() { while (msgs.childElementCount > MAX_LINES) msgs.removeChild(msgs.firstElementChild); }
    var queue = [], frame = 0, gone = false;
    function flush() {
      frame = 0;
      if (gone || !queue.length) return;
      var follow = stuck || atBottom();
      var frag = document.createDocumentFragment();
      queue.splice(0).slice(-MAX_LINES).forEach(function (m) { push(m, frag); });
      msgs.appendChild(frag);
      trim();
      if (follow) { msgs.scrollTop = msgs.scrollHeight; stuck = true; } else more.hidden = false;
    }
    // history of all sources, merged by time
    var hist = [];
    srcs.forEach(function (s) { hist = hist.concat(bufferFor(s.p + ":" + s.name)); });
    hist.sort(function (a, b) { return (a.time || 0) - (b.time || 0); });
    var hfrag = document.createDocumentFragment();
    hist.slice(-200).forEach(function (m) { push(m, hfrag); });
    msgs.appendChild(hfrag);
    if (!srcs.length) {
      var empty = el("div", "empty");
      empty.appendChild(el("p", "", "Add a Twitch, YouTube, Kick or TikTok chat to this split."));
      var b = el("button", "btn", "Add channels");
      b.type = "button";
      b.addEventListener("click", function () { openAdd(index); });
      empty.appendChild(b);
      msgs.appendChild(empty);
    }
    function showStatus() {
      var parts = [], live = false;
      srcs.forEach(function (s) {
        var st = lastStatus[s.p + ":" + s.name];
        if (st) { parts.push((multi ? label(s) + ": " : "") + st.status); live = live || !!st.live; }
      });
      stat.textContent = parts.join("  |  ");
      stat.classList.toggle("live", live);
    }
    showStatus();
    var offs = srcs.map(function (s) {
      var key = s.p + ":" + s.name;
      return listen(key, function (ev) {
        if (ev.status != null) { showStatus(); return; }
        if (ev.del) { msgs.querySelectorAll(".msg").forEach(function (r) { if (r.dataset.id === ev.del) r.classList.add("deleted"); }); return; }
        if (ev.clearUser) { msgs.querySelectorAll(".msg").forEach(function (r) { if (r.dataset.uid === ev.clearUser) r.classList.add("deleted"); }); return; }
        if (ev.clear) { flush(); msgs.appendChild(el("div", "msg sys", "Chat was cleared by a moderator")); return; }
        queue.push(ev);
        if (!frame) frame = requestAnimationFrame(flush);
      });
    });
    // sending: every chat of this split on a platform you're logged in to. With more than one, the "Send to"
    // button in front of the message box picks one of them or all at once (Alt+S switches).
    var targets = [];
    function firstOf(p) { var x = srcs.filter(function (s) { return s.p === p; })[0]; return x && x.name; }
    if (state.account && firstOf("tw")) targets.push({ p: "tw", name: firstOf("tw"), label: "Twitch" });
    if (state.kick && firstOf("kk")) targets.push({ p: "kk", name: firstOf("kk"), label: "Kick" });
    if (state.yt && firstOf("yt")) targets.push({ p: "yt", name: firstOf("yt"), label: "YouTube" });
    if (targets.length) {
      form.hidden = false;
      var input = form.querySelector("input"), emoteBtn = form.querySelector(".emote-btn"), to = form.querySelector(".send-to");
      var choice = split.sendTo || "";
      if (choice !== "all" && !targets.some(function (t) { return t.p === choice; })) choice = targets[0].p;
      if (choice === "all" && targets.length < 2) choice = targets[0].p;
      var current = function () { return choice === "all" ? targets : targets.filter(function (t) { return t.p === choice; }); };
      var menu = null;
      var closeMenu = function () { if (menu) { menu.remove(); menu = null; } };
      var showTarget = function () {
        var cur = current();
        input.placeholder = cur.length > 1 ? "Send a message to " + cur.map(function (t) { return t.label; }).join(", ")
          : cur[0].p === "kk" ? "Send a message to " + cur[0].name + " on Kick"
          : cur[0].p === "yt" ? "Send a message to the YouTube live chat"
          : "Send a message to #" + cur[0].name;
        emoteBtn.hidden = !cur.some(function (t) { return t.p === "tw"; });
        to.hidden = targets.length < 2;
        to.textContent = "";
        cur.forEach(function (t) { to.appendChild(platformMark(t.p)); });
        to.appendChild(el("span", "send-to-label", cur.length > 1 ? "All" : cur[0].label));
        to.title = "Where this message goes. Click to choose (Alt+S switches).";
      };
      var pick = function (c) { choice = c; split.sendTo = c; save(); closeMenu(); showTarget(); input.focus(); };
      showTarget();
      to.addEventListener("click", function (e) {
        e.stopPropagation();
        if (menu) { closeMenu(); return; }
        menu = el("div", "send-menu");
        menu.appendChild(el("div", "send-menu-head", "Send messages to"));
        targets.concat([{ p: "all", label: "All chats at once" }]).forEach(function (t) {
          var b = el("button", "send-menu-item" + (choice === t.p ? " on" : ""));
          b.type = "button";
          if (t.p !== "all") b.appendChild(platformMark(t.p));
          b.appendChild(el("span", "", t.p === "all" ? t.label : t.label + " (" + t.name + ")"));
          b.addEventListener("click", function () { pick(t.p); });
          menu.appendChild(b);
        });
        form.appendChild(menu);
        document.addEventListener("click", closeMenu, { once: true });
      });
      input.addEventListener("keydown", function (e) {
        if (e.altKey && (e.key === "s" || e.key === "S") && targets.length > 1) {
          e.preventDefault();
          var order = targets.map(function (t) { return t.p; }).concat(["all"]);
          pick(order[(order.indexOf(choice) + 1) % order.length]);
        }
      });
      emoteBtn.addEventListener("click", function () { var tw = firstOf("tw"); if (tw) openPicker(tw, input); });
      form.addEventListener("submit", function (e) {
        e.preventDefault();
        var v = input.value.trim();
        if (!v) return;
        var cur = current();
        // Twitch commands (/ban, /timeout, ...) only go to Twitch
        if (cur.length > 1 && v.charAt(0) === "/") cur = cur.filter(function (t) { return t.p === "tw"; });
        input.value = "";
        cur.forEach(function (t) {
          if (t.p === "tw") { if (!twitch.send(t.name, v)) toast("Not connected to Twitch yet"); }
          else if (t.p === "kk") kickSend(t.name, v).catch(function (err) { toast(err.message); });
          else ytSend(t.name, v).catch(function (err) { toast(err.message); });
        });
      });
    }
    node.querySelector(".split-add").addEventListener("click", function () { openAdd(index); });
    node.querySelector(".split-close").addEventListener("click", function () {
      tab.splits.splice(index, 1);
      save(); syncConnections(); renderAll();
    });
    $("splits").appendChild(node);
    requestAnimationFrame(function () { msgs.scrollTop = msgs.scrollHeight; });
    return function () { gone = true; if (frame) cancelAnimationFrame(frame); offs.forEach(function (f) { f(); }); };
  }

  function renderTabs() {
    var bar = $("tabs");
    bar.textContent = "";
    state.tabs.forEach(function (t, i) {
      var b = el("button", "tab", tabTitle(t));
      b.title = tabTitle(t);
      b.type = "button";
      b.setAttribute("aria-selected", i === state.selected ? "true" : "false");
      if (t._unread) b.classList.add("unread");
      if (t._mention) b.classList.add("mention");
      b.addEventListener("click", function () { state.selected = i; t._unread = t._mention = false; save(); renderAll(); });
      b.addEventListener("auxclick", function (e) { if (e.button === 1) closeTab(i); });
      b.addEventListener("contextmenu", function (e) {
        e.preventDefault();
        openMenu(e.clientX, e.clientY, [
          ["Rename tab", function () { renameTab(i, b); }],
          ["Close tab", function () { closeTab(i); }],
        ]);
      });
      bar.appendChild(b);
    });
  }
  // the app's small right-click menu (no browser prompt boxes)
  function closeMenu() { var m = $("ctx-menu"); if (m) m.remove(); }
  function openMenu(x, y, items) {
    closeMenu();
    var m = el("div", "ctx-menu");
    m.id = "ctx-menu";
    m.setAttribute("role", "menu");
    items.forEach(function (it) {
      var b = el("button", "", it[0]);
      b.type = "button";
      b.setAttribute("role", "menuitem");
      b.addEventListener("click", function () { closeMenu(); it[1](); });
      m.appendChild(b);
    });
    document.body.appendChild(m);
    var r = m.getBoundingClientRect();
    m.style.left = Math.max(4, Math.min(x, innerWidth - r.width - 4)) + "px";
    m.style.top = Math.max(4, Math.min(y, innerHeight - r.height - 4)) + "px";
    m.firstChild.focus();
  }
  document.addEventListener("pointerdown", function (e) { var m = $("ctx-menu"); if (m && !m.contains(e.target)) closeMenu(); }, true);
  document.addEventListener("keydown", function (e) { if (e.key === "Escape") closeMenu(); });
  window.addEventListener("blur", closeMenu);
  window.addEventListener("resize", closeMenu);

  // renaming happens on the tab itself: Enter or clicking away keeps it, Escape cancels, empty means the channel names
  function renameTab(i, b) {
    var t = state.tabs[i];
    var input = el("input", "tab-edit");
    input.type = "text";
    input.maxLength = 40;
    input.value = t.title || "";
    input.placeholder = tabTitle({ title: "", splits: t.splits });
    input.setAttribute("aria-label", "Tab name");
    b.replaceWith(input);
    input.focus();
    input.select();
    var done = false;
    function finish(keep) {
      if (done) return;
      done = true;
      if (keep) { t.title = input.value.trim().slice(0, 40); save(); }
      renderTabs();
    }
    input.addEventListener("keydown", function (e) {
      if (e.key === "Enter") finish(true);
      else if (e.key === "Escape") finish(false);
      e.stopPropagation();
    });
    input.addEventListener("blur", function () { finish(true); });
  }
  function tabTitle(t) {
    if (t.title) return t.title;
    var names = sourcesOf(t).map(label);
    return names.length ? names.join(", ") : "New tab";
  }
  function closeTab(i) {
    if (state.tabs.length === 1) { state.tabs[0] = { title: "", splits: [] }; }
    else { state.tabs.splice(i, 1); state.selected = Math.min(state.selected, state.tabs.length - 1); }
    save(); syncConnections(); renderAll();
  }
  function renderAll() {
    mounted.forEach(function (f) { f(); });
    mounted = [];
    $("splits").textContent = "";
    var tab = state.tabs[state.selected];
    if (!tab.splits.length) tab.splits.push({ sources: [] });
    tab.splits.forEach(function (s, i) { mounted.push(mountSplit(tab, s, i)); });
    renderTabs();
  }

  // ------------------------------------------------------------------ mod tools (Twitch Helix, from the usercard)

  function helix(method, path, body) {
    if (!state.account) return Promise.resolve({ ok: false, status: 401 });
    return fetch("https://api.twitch.tv/helix" + path, {
      method: method,
      headers: Object.assign({ Authorization: "Bearer " + state.account.token, "Client-Id": CLIENT_ID }, body ? { "Content-Type": "application/json" } : {}),
      body: body ? JSON.stringify(body) : undefined,
    }).then(function (r) { return r; }).catch(function () { return { ok: false, status: 0 }; });
  }
  function modResult(r, done) {
    if (r.ok) { toast(done); return; }
    if (r.status === 401 || r.status === 403) toast("Twitch said no: log out and in again (Settings) so the login has the mod permissions, and check that you are a moderator here.");
    else toast("Twitch didn't take it (" + (r.status || "no answer") + ")");
  }
  // ------------------------------------------------------------------ emote picker

  var userEmotes = null; // your Twitch emotes (subs, follower emotes), loaded once with the login
  function loadUserEmotes() {
    if (userEmotes || !state.account) return Promise.resolve(userEmotes || []);
    userEmotes = [];
    var after = "", pages = 0;
    function page() {
      return helix("GET", "/chat/emotes/user?user_id=" + state.account.id + (after ? "&after=" + encodeURIComponent(after) : "")).then(function (r) {
        return r.ok ? r.json() : null;
      }).then(function (d) {
        if (!d) return userEmotes;
        (d.data || []).forEach(function (e) {
          if (e.name && /^[\w-]+$/.test(e.id)) userEmotes.push({ n: e.name, u: "https://static-cdn.jtvnw.net/emoticons/v2/" + e.id + "/default/dark/1.0" });
        });
        after = d.pagination && d.pagination.cursor;
        pages++;
        return after && pages < 20 ? page() : userEmotes;
      });
    }
    return page();
  }
  function openPicker(ch, input) {
    var d = $("picker-dialog"), body = $("picker-body"), search = $("picker-search");
    search.value = "";
    var all = twitch.emotesOf(ch);
    function group(title, list) {
      if (!list.length) return;
      body.appendChild(el("h3", "", title + " (" + list.length + ")"));
      var grid = el("div", "picker-grid");
      list.slice(0, 600).forEach(function (e) {
        var b = el("button", "pick");
        b.type = "button";
        b.title = e.n;
        var im = el("img", "");
        im.src = e.u; im.alt = e.n; im.loading = "lazy"; im.decoding = "async";
        b.appendChild(im);
        b.addEventListener("click", function () {
          input.value = (input.value && !/\s$/.test(input.value) ? input.value + " " : input.value) + e.n + " ";
          d.close();
          input.focus();
        });
        grid.appendChild(b);
      });
      body.appendChild(grid);
    }
    function asList(map) { return Object.keys(map).sort().map(function (n) { return { n: n, u: map[n].u }; }); }
    function draw() {
      var q = search.value.trim().toLowerCase();
      var f = function (l) { return q ? l.filter(function (e) { return e.n.toLowerCase().indexOf(q) >= 0; }) : l; };
      body.textContent = "";
      group("Yours on Twitch", f(userEmotes || []));
      group("#" + ch + " (BTTV, FFZ, 7TV)", f(asList(all.channel)));
      group("Everywhere (BTTV, FFZ, 7TV)", f(asList(all.global)));
      if (!body.childElementCount) body.appendChild(el("p", "note", "No emotes found."));
    }
    search.oninput = draw;
    draw();
    loadUserEmotes().then(draw);
    d.showModal();
    search.focus();
  }

  // ------------------------------------------------------------------ dialogs

  var addTarget = 0;
  function openAdd(splitIndex) {
    addTarget = splitIndex;
    var f = $("add-form");
    var cur = (state.tabs[state.selected].splits[splitIndex] || { sources: [] }).sources || [];
    f.twitch.value = cur.filter(function (s) { return s.p === "tw"; }).map(function (s) { return s.name; }).join(", ");
    f.youtube.value = cur.filter(function (s) { return s.p === "yt"; }).map(function (s) { return s.name; }).join(", ");
    f.tiktok.value = cur.filter(function (s) { return s.p === "tt"; }).map(function (s) { return "@" + s.name; }).join(", ");
    f.kick.value = cur.filter(function (s) { return s.p === "kk"; }).map(function (s) { return s.name; }).join(", ");
    $("add-dialog").showModal();
  }
  $("add-dialog").addEventListener("close", function () {
    if ($("add-dialog").returnValue !== "ok") return;
    var f = $("add-form"), list = [];
    function split(v) { return v.split(/[,\s]+/).map(function (x) { return x.trim(); }).filter(Boolean); }
    split(f.twitch.value).forEach(function (n) {
      n = n.replace(/^https?:\/\/(www\.)?twitch\.tv\//i, "").replace(/^#/, "").toLowerCase().replace(/[^a-z0-9_]/g, "").slice(0, 25);
      if (n) list.push({ p: "tw", name: n });
    });
    split(f.youtube.value).forEach(function (n) {
      var v = /(?:v=|youtu\.be\/|\/live\/)([A-Za-z0-9_-]{11})/.exec(n);
      var h = /youtube\.com\/(@[A-Za-z0-9._-]+|channel\/UC[A-Za-z0-9_-]{22})/.exec(n);
      n = v ? v[1] : h ? h[1].replace("channel/", "") : n;
      if (/^@?[A-Za-z0-9._-]{3,30}$/.test(n) || /^UC[A-Za-z0-9_-]{22}$/.test(n)) list.push({ p: "yt", name: /^(UC|@)/.test(n) || n.length === 11 ? n : "@" + n });
    });
    split(f.kick.value).forEach(function (n) {
      n = n.replace(/^https?:\/\/(www\.)?kick\.com\//i, "").replace(/\/.*$/, "").toLowerCase().replace(/[^a-z0-9_-]/g, "").slice(0, 40);
      if (n) list.push({ p: "kk", name: n });
    });
    split(f.tiktok.value).forEach(function (n) {
      n = n.replace(/^https?:\/\/(www\.)?tiktok\.com\/@?/i, "").replace(/^@/, "").replace(/\/.*$/, "").toLowerCase().replace(/[^a-z0-9_.]/g, "").slice(0, 30);
      if (n) list.push({ p: "tt", name: n });
    });
    var tab = state.tabs[state.selected];
    if (!tab.splits[addTarget]) tab.splits[addTarget] = { sources: [] };
    tab.splits[addTarget].sources = list;
    save(); syncConnections(); renderAll();
  });
  $("new-tab").addEventListener("click", function () {
    state.tabs.push({ title: "", splits: [{ sources: [] }] });
    state.selected = state.tabs.length - 1;
    save(); renderAll(); openAdd(0);
  });

  function renderAccount() {
    var box = $("account-box");
    box.textContent = "";
    var row = el("div", "account");
    if (state.account) {
      row.appendChild(el("span", "", "Logged in as " + state.account.login));
      var out = el("button", "btn ghost small", "Log out");
      out.type = "button";
      out.addEventListener("click", logout);
      row.appendChild(out);
    } else {
      row.appendChild(el("span", "", "Reading chat works without logging in. Log in to send messages."));
      var inb = el("button", "btn twitch", "Log in with Twitch");
      inb.type = "button";
      inb.addEventListener("click", login);
      row.appendChild(inb);
    }
    box.appendChild(row);
    var kbox = $("kick-box");
    kbox.textContent = "";
    var krow = el("div", "account");
    if (state.kick) {
      krow.appendChild(el("span", "", "Logged in as " + (state.kick.login || "your Kick account")));
      var kout = el("button", "btn ghost small", "Log out");
      kout.type = "button";
      kout.addEventListener("click", kickLogout);
      krow.appendChild(kout);
    } else {
      krow.appendChild(el("span", "", "Reading Kick chat works without logging in. Log in to send messages."));
      var kin = el("button", "btn kick", "Log in with Kick");
      kin.type = "button";
      kin.addEventListener("click", kickLogin);
      krow.appendChild(kin);
    }
    kbox.appendChild(krow);
    var ybox = $("yt-box");
    ybox.textContent = "";
    var yrow = el("div", "account");
    if (state.yt) {
      yrow.appendChild(el("span", "", "Logged in as " + (state.yt.login || "your YouTube channel")));
      var yout = el("button", "btn ghost small", "Log out");
      yout.type = "button";
      yout.addEventListener("click", ytLogout);
      yrow.appendChild(yout);
    } else {
      yrow.appendChild(el("span", "", "Reading YouTube chat works without logging in. Log in to send messages."));
      var yin = el("button", "btn yt", "Log in with YouTube");
      yin.type = "button";
      yin.addEventListener("click", ytLogin);
      yrow.appendChild(yin);
    }
    ybox.appendChild(yrow);
  }
  function openSettings() {
    renderAccount();
    $("set-font").value = state.set.font;
    $("set-font-val").textContent = state.set.font + " px";
    $("set-ts").checked = state.set.ts;
    $("set-badges").checked = state.set.badges;
    $("set-tags").checked = state.set.tags;
    $("set-icons").checked = state.set.icons;
    $("set-euler").value = state.set.euler;
    $("set-hl").value = state.set.highlights;
    $("set-sound").checked = state.set.sound;
    $("settings-dialog").showModal();
  }
  $("open-settings").addEventListener("click", openSettings);
  $("set-font").addEventListener("input", function () {
    state.set.font = +$("set-font").value;
    $("set-font-val").textContent = state.set.font + " px";
    applyLook();
  });
  $("settings-dialog").addEventListener("close", function () {
    state.set.ts = $("set-ts").checked;
    state.set.badges = $("set-badges").checked;
    state.set.tags = $("set-tags").checked;
    state.set.icons = $("set-icons").checked;
    state.set.highlights = $("set-hl").value.slice(0, 500);
    state.set.sound = $("set-sound").checked;
    var k = $("set-euler").value.trim().replace(/[^\w\-]/g, "").slice(0, 200);
    var keyChanged = k !== state.set.euler;
    state.set.euler = k;
    save(); applyLook(); renderAll();
    if (keyChanged) toast("Euler Stream key saved in this browser");
  });
  function applyLook() { document.documentElement.style.setProperty("--fs", state.set.font + "px"); }

  var toastTimer = 0;
  function toast(text) {
    var t = $("toast");
    if (!t) { t = el("div", "toast"); t.id = "toast"; t.setAttribute("role", "status"); document.body.appendChild(t); }
    t.textContent = text;
    t.classList.add("show");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { t.classList.remove("show"); }, 4000);
  }

  document.addEventListener("keydown", function (e) {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "t") { e.preventDefault(); $("new-tab").click(); }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "p") { e.preventDefault(); openSettings(); }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "e") {
      var b = document.querySelector(".split .input:not([hidden]) .emote-btn");
      if (b) { e.preventDefault(); b.click(); }
    }
  });

  // ------------------------------------------------------------------ start

  applyLook();
  Promise.all([finishLogin(), finishKickLogin(), finishYtLogin()]).then(function () {
    checkToken();
    syncConnections();
    renderAll();
    if (sourcesOf(state.tabs[state.selected]).length === 0 && state.tabs.length === 1) openAdd(0);
  });
})();
