/* Floppa StreamChat chat overlay (OBS browser source). MIT license.
 *
 * Two ways to get messages:
 *  - App mode: the Floppa StreamChat app serves this page on http://localhost:17564/ and pushes every
 *    message of every platform (Twitch, YouTube, Kick, TikTok) over Server-Sent Events (/events).
 *    With the plain link (no look options) the page looks exactly like the app: the app sends its own look
 *    ({style: {mode: "app", ...}}) and the open tab's messages ({reset: 1} then the messages), and sends them
 *    again whenever a setting changes or another tab is opened.
 *  - Web mode (https://floppastreamchat.pages.dev/overlay/chat/?twitch=NAME&tiktok=NAME&key=EULER_KEY):
 *    the page itself connects to Twitch chat (anonymous, read-only) and, with the streamer's own free
 *    Euler Stream key, to TikTok LIVE. YouTube and Kick don't allow other websites to read their chat,
 *    so those need the app.
 *
 * Link options (same numbers as ChatIS where they overlap):
 *   size=1-3  font=1-12  fontCustom=Name  shadow=0-3  stroke=0-4  fade=seconds (0 = never)
 *   tags=0 (no platform tags or icons)  tagtext=1 (TW/TT text instead of icons)  badges=0  bots=0 (hide bots)  commands=0 (hide !commands)
 *   caps=1 (upper case)  animate=1 (slide in)  max=lines  hide=name,name  demo=1
 * Everything shown comes from chat: text goes in with textContent and images only from https URLs.
 */
(function () {
  "use strict";
  var q = new URLSearchParams(location.search);
  // any look option in the link = own look; the plain link = the app's look (sent by the app)
  var OWN_KEYS = ["size", "font", "fontCustom", "shadow", "stroke", "fade", "tags", "tagtext", "badges", "bots", "commands", "caps", "animate", "max", "hide"];
  var ownLook = OWN_KEYS.some(function (k) { return q.has(k); });
  var app = null; // the app's look once it arrived (same-as-the-app overlay)
  var appRow = 0;
  function num(k, d) { var v = parseInt(q.get(k), 10); return isNaN(v) ? d : v; }
  var fade = num("fade", 0), size = num("size", 3), font = num("font", 0), shadow = num("shadow", 0), stroke = num("stroke", 0);
  var showTags = num("tags", 1) !== 0, showBadges = num("badges", 1) !== 0, hideBots = num("bots", 1) === 0;
  // tagtext=1: the TW / YT text tags even when the app sends platform icons
  var tagText = num("tagtext", 0) === 1;
  var hideCommands = num("commands", 1) === 0, caps = num("caps", 0) === 1, animate = num("animate", 0) === 1;
  var MAX = Math.min(200, Math.max(5, num("max", 100)));
  var hidden = (q.get("hide") || "").toLowerCase().split(",").map(function (s) { return s.trim(); }).filter(Boolean);
  // Font list in ChatIS order, so font=11 means the same here.
  var FONTS = [
    ["Baloo Tammudu 2", "Baloo+Tammudu+2:wght@400;800"], ["Segoe UI", ""], ["Roboto", "Roboto:wght@400;900"],
    ["Lato", "Lato:wght@400;900"], ["Noto Sans JP", "Noto+Sans+JP:wght@400;800"], ["Source Code Pro", "Source+Code+Pro:wght@400;800"],
    ["Impact", ""], ["Comfortaa", "Comfortaa:wght@400;700"], ["Dancing Script", "Dancing+Script:wght@400;700"],
    ["Indie Flower", "Indie+Flower"], ["Open Sans", "Open+Sans:wght@400;800"], ["Alsina", ""]
  ];
  var BOTS = ["nightbot", "streamelements", "streamlabs", "moobot", "fossabot", "wizebot", "botrixoficial", "kicklet", "sery_bot", "soundalerts", "pokemoncommunitygame"];
  var cls = "s" + Math.min(3, Math.max(1, size));
  if (shadow >= 1 && shadow <= 3) cls += " sh" + shadow;
  if (stroke >= 1 && stroke <= 4) cls += " st" + stroke;
  if (caps) cls += " caps";
  if (animate) cls += " anim";
  document.body.className = cls;
  var chat = document.getElementById("chat");
  var custom = (q.get("fontCustom") || "").replace(/[^\w \-]/g, "").slice(0, 40);
  if (custom) {
    chat.style.fontFamily = "'" + custom + "', sans-serif";
  } else if (font >= 1 && font <= 12) {
    var f = FONTS[font - 1];
    if (f[1]) {
      var l = document.createElement("link");
      l.rel = "stylesheet";
      l.href = "https://fonts.googleapis.com/css2?family=" + f[1] + "&display=swap";
      document.head.appendChild(l);
    }
    chat.style.fontFamily = "'" + f[0] + "', sans-serif";
  }

  function el(tag, c, text) {
    var e = document.createElement(tag);
    if (c) e.className = c;
    if (text != null) e.textContent = text;
    return e;
  }
  function safeUrl(u) { return typeof u === "string" && /^https:\/\/[\w.-]+\//.test(u) ? u : ""; }
  // Bigger emote and badge files for the large overlay; falls back to the original if missing.
  function big(u) {
    return u
      .replace(/(cdn\.7tv\.app\/emote\/[^/]+\/)[12]x\.webp$/, "$14x.webp")
      .replace(/(cdn\.betterttv\.net\/emote\/[^/]+\/)[12]x(\.webp)?$/, "$13x$2")
      .replace(/(cdn\.frankerfacez\.com\/emote\/\d+\/)[12]$/, "$14")
      .replace(/(static-cdn\.jtvnw\.net\/emoticons\/v2\/[^/]+\/[^/]+\/dark\/)[12]\.0$/, "$13.0")
      .replace(/(static-cdn\.jtvnw\.net\/badges\/v1\/[^/]+\/)[12]$/, "$13");
  }
  function img(c, url, alt) {
    var i = el("img", c);
    var b = size >= 2 ? big(url) : url;
    if (b !== url) i.onerror = function () { i.onerror = null; i.src = url; };
    i.src = b; i.alt = alt || "";
    return i;
  }

  // ------------------------------------------------------------------ drawing

  function add(m) {
    var user = (m.user || "").toLowerCase();
    if (hideBots && BOTS.indexOf(user) >= 0) return;
    if (hidden.indexOf(user) >= 0) return;
    if (hideCommands && m.parts && m.parts.length && m.parts[0].t && m.parts[0].t.charAt(0) === "!") return;
    var line = el("div", "line" + (m.notice ? " notice" : ""));
    line.dataset.id = m.id || "";
    line.dataset.uid = m.uid || "";
    line.dataset.src = m.src || "";
    line.dataset.time = Date.now();
    if (m.sys) line.appendChild(el("span", "sys", m.sys));
    var hasBody = m.parts && m.parts.length;
    if (m.name && (hasBody || !m.sys)) {
      var info = el("span", "info");
      if (showTags && m.tag) {
        // a picture from the internet (the app's icons), or one of this page's own icons (data: pictures, only ours)
        var ti = safeUrl(m.tagIcon) || (typeof ICON === "object" && Object.keys(ICON).some(function (k) { return ICON[k] === m.tagIcon; }) ? m.tagIcon : "");
        var t = el("span", "tag", m.tag);
        t.style.background = m.tagBg; t.style.color = m.tagFg;
        if (ti && !tagText) {
          // the text tag takes the icon's place if the icon can't load
          var ic = img("badge tagicon", ti, m.tag);
          ic.addEventListener("error", function () { if (ic.parentNode) ic.replaceWith(t); });
          info.appendChild(ic);
        } else {
          info.appendChild(t);
        }
      }
      if (showBadges) (m.badges || []).forEach(function (b) {
        var u = safeUrl(b.u);
        if (u) info.appendChild(img("badge", u, ""));
        else if (b.l) { var s = el("span", "lbadge badge", b.l); s.style.background = b.c; info.appendChild(s); }
      });
      var name = el("span", "name", m.name);
      name.style.color = m.color;
      info.appendChild(name);
      if (hasBody) info.appendChild(el("span", "colon", m.me ? " " : ":"));
      line.appendChild(info);
    }
    if (hasBody) {
      var msg = el("span", "msg");
      if (m.me) msg.style.color = m.color;
      var glue = false, lastEmote = null;
      m.parts.forEach(function (p) {
        if (p.g) { glue = true; return; }
        if (!glue && msg.childNodes.length) msg.appendChild(document.createTextNode(" "));
        glue = false;
        var u = p.e && safeUrl(p.e);
        if (u) {
          var im = img("emote", u, p.n);
          if (p.z && lastEmote) { im.className = "emote zw"; lastEmote.appendChild(im); return; }
          var c = el("span", "ec"); c.appendChild(im); msg.appendChild(c); lastEmote = c;
        } else {
          msg.appendChild(document.createTextNode(p.t || p.n || "")); lastEmote = null;
        }
      });
      line.appendChild(msg);
    }
    chat.appendChild(line);
    while (chat.children.length > MAX) chat.removeChild(chat.firstChild);
  }

  function removeWhere(fn) {
    Array.prototype.slice.call(chat.children).forEach(function (l) { if (fn(l)) l.remove(); });
  }

  function handle(d) {
    if (d.style) return applyStyle(d.style);
    if (d.reset) { chat.textContent = ""; appRow = 0; return; }
    // deleted messages: the app can keep them dimmed (its "show deleted messages" setting)
    var gone = function (fn) {
      if (app && app.deleted) Array.prototype.forEach.call(chat.children, function (l) { if (fn(l)) l.classList.add("deleted"); });
      else removeWhere(fn);
    };
    if (d.del) return gone(function (l) { return l.dataset.id === d.del && l.dataset.src === d.src; });
    if (d.clearUser) return gone(function (l) { return l.dataset.uid === d.clearUser && l.dataset.src === d.src; });
    if (d.clear) return removeWhere(function (l) { return l.dataset.src === d.clear; });
    if (app) addApp(d); else add(d);
  }

  // ------------------------------------------------------------------ same as the app

  function applyStyle(st) {
    if (ownLook || st.mode !== "app") {
      if (app) { app = null; document.body.className = cls; document.body.removeAttribute("style"); chat.removeAttribute("style"); chat.textContent = ""; }
      return;
    }
    app = st;
    document.body.className = "app" + (st.transparent ? " clear" : "");
    var b = document.body.style;
    b.setProperty("--font", st.font + "px");
    b.setProperty("--row", st.row + "px");
    b.setProperty("--small", st.small + "px");
    b.setProperty("--tagfont", st.tagFont + "px");
    b.setProperty("--padx", 6 * st.ppp + "px");
    b.setProperty("--pady", 3 * st.ppp + "px");
    b.setProperty("--text", st.text);
    b.setProperty("--system", st.system);
    b.setProperty("--link", st.link);
    b.setProperty("--sep", st.sepColor);
    b.setProperty("--bgalt", st.bgAlt);
    b.background = st.transparent ? "transparent" : st.bg;
    chat.removeAttribute("style");
    document.body.classList.toggle("sepOn", !!st.sep);
    document.body.classList.toggle("bold", !!st.bold);
  }

  function addApp(m) {
    var st = app;
    var line = el("div", "line");
    line.dataset.id = m.id || "";
    line.dataset.uid = m.uid || "";
    line.dataset.src = m.src || "";
    if (m.deleted) {
      if (!st.deleted) return;
      line.classList.add("deleted");
    }
    appRow++;
    if (m.hl) line.style.background = m.hl;
    else if (st.alt && !st.transparent && appRow % 2 === 0) line.style.background = st.bgAlt;
    if (m.bar) line.style.boxShadow = "inset " + 3 * st.ppp + "px 0 0 " + m.bar;
    if (m.reply) { line.appendChild(el("span", "reply", m.reply)); line.appendChild(document.createElement("br")); }
    if (m.sys) {
      var sy = el("span", "sysline", m.sys);
      sy.style.color = m.paid ? "#ffffff" : "#b8b8b8";
      line.appendChild(sy);
    }
    var hasBody = m.parts && m.parts.length;
    if (m.name || m.system) {
      if (m.sys) line.appendChild(document.createElement("br"));
      if (st.ts && m.ts) line.appendChild(el("span", "ts", m.ts));
      if (st.tags && m.tag && !m.system) {
        var ai = safeUrl(m.tagIcon);
        if (ai) {
          var tim = el("img", "abadge"); tim.src = ai; tim.alt = m.tag; line.appendChild(tim);
        } else {
          var t = el("span", "tagbox", m.tag);
          t.style.background = m.tagBg; t.style.color = m.tagFg;
          line.appendChild(t);
        }
      }
      if (st.badges) (m.badges || []).forEach(function (b) {
        var u = safeUrl(b.u);
        if (u) { var bi = el("img", "abadge"); bi.src = u; bi.alt = ""; line.appendChild(bi); }
        else if (b.l) { var bl = el("span", "tagbox", b.l); bl.style.background = b.c; bl.style.color = "#ffffff"; line.appendChild(bl); }
      });
      if (m.name) {
        var name = el("span", "aname", m.action ? m.name : m.name + ":");
        name.style.color = m.mcolor || m.color;
        line.appendChild(name);
      }
      var glue = false, lastEmote = null;
      (m.parts || []).forEach(function (p) {
        if (p.g) { glue = true; return; }
        if (!glue) line.appendChild(document.createTextNode(" "));
        glue = false;
        var u = p.e && safeUrl(p.e);
        if (u) {
          var im = el("img", "aemote");
          im.alt = p.n || "";
          var cap = st.compact ? st.row * 1.5 : 1e9;
          var setSize = function (w, h) { var k = h > cap ? cap / h : 1; im.style.width = w * k + "px"; im.style.height = h * k + "px"; };
          if (p.emoji) setSize(st.row * 1.1, st.row * 1.1);
          else if (p.w && p.h) setSize(p.w * st.ppp, p.h * st.ppp);
          else im.onload = function () { var sc = p.s || 1; setSize(im.naturalWidth / sc * st.ppp, im.naturalHeight / sc * st.ppp); };
          im.onerror = function () { im.replaceWith(document.createTextNode(p.n || "")); };
          im.src = u;
          if (p.z && lastEmote) { im.className = "aemote zw"; lastEmote.appendChild(im); return; }
          var c = el("span", "ec"); c.appendChild(im); line.appendChild(c); lastEmote = c;
          return;
        }
        lastEmote = null;
        var tx = el("span", p.m ? "amention" : p.l ? "alink" : "", p.t || p.n || "");
        if (p.c) tx.style.color = p.c;
        else if (m.system) tx.style.color = st.system;
        line.appendChild(tx);
      });
      if (!hasBody && !m.name) { /* system line without text: nothing more */ }
    }
    chat.appendChild(line);
    while (chat.children.length > 200) chat.removeChild(chat.firstChild);
  }

  if (fade > 0) setInterval(function () {
    var now = Date.now();
    Array.prototype.forEach.call(chat.children, function (l) {
      if (!l.classList.contains("out") && now - l.dataset.time >= fade * 1000) {
        l.classList.add("out");
        setTimeout(function () { l.remove(); }, 450);
      }
    });
  }, 200);

  // the platforms' icons for this page's own Twitch/TikTok chat and the demo (the app sends its own icons)
  var ICON = {
    tw: "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI+PHJlY3Qgd2lkdGg9IjI0IiBoZWlnaHQ9IjI0IiByeD0iNSIgZmlsbD0iIzkxNDZmZiIvPjxwYXRoIHRyYW5zZm9ybT0idHJhbnNsYXRlKDQuNSA0LjUpIHNjYWxlKC42MjUpIiBmaWxsPSIjZmZmZmZmIiBkPSJNMTEuNTcxIDQuNzE0aDEuNzE1djUuMTQzSDExLjU3em00LjcxNSAwSDE4djUuMTQzaC0xLjcxNHpNNiAwTDEuNzE0IDQuMjg2djE1LjQyOGg1LjE0M1YyNGw0LjI4Ni00LjI4NmgzLjQyOEwyMi4yODYgMTJWMHptMTQuNTcxIDExLjE0M2wtMy40MjggMy40MjhoLTMuNDI5bC0zIDN2LTNINi44NTdWMS43MTRoMTMuNzE0WiIvPjwvc3ZnPg==",
    yt: "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI+PHJlY3Qgd2lkdGg9IjI0IiBoZWlnaHQ9IjI0IiByeD0iNSIgZmlsbD0iI2ZmMDAzMyIvPjxwYXRoIHRyYW5zZm9ybT0idHJhbnNsYXRlKDQuNSA0LjUpIHNjYWxlKC42MjUpIiBmaWxsPSIjZmZmZmZmIiBkPSJNMjMuNDk4IDYuMTg2YTMuMDE2IDMuMDE2IDAgMCAwLTIuMTIyLTIuMTM2QzE5LjUwNSAzLjU0NSAxMiAzLjU0NSAxMiAzLjU0NXMtNy41MDUgMC05LjM3Ny41MDVBMy4wMTcgMy4wMTcgMCAwIDAgLjUwMiA2LjE4NkMwIDguMDcgMCAxMiAwIDEyczAgMy45My41MDIgNS44MTRhMy4wMTYgMy4wMTYgMCAwIDAgMi4xMjIgMi4xMzZjMS44NzEuNTA1IDkuMzc2LjUwNSA5LjM3Ni41MDVzNy41MDUgMCA5LjM3Ny0uNTA1YTMuMDE1IDMuMDE1IDAgMCAwIDIuMTIyLTIuMTM2QzI0IDE1LjkzIDI0IDEyIDI0IDEyczAtMy45My0uNTAyLTUuODE0ek05LjU0NSAxNS41NjhWOC40MzJMMTUuODE4IDEybC02LjI3MyAzLjU2OHoiLz48L3N2Zz4=",
    kk: "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI+PHJlY3Qgd2lkdGg9IjI0IiBoZWlnaHQ9IjI0IiByeD0iNSIgZmlsbD0iIzUzZmMxOCIvPjxwYXRoIHRyYW5zZm9ybT0idHJhbnNsYXRlKDQuNSA0LjUpIHNjYWxlKC42MjUpIiBmaWxsPSIjMGIwZTBmIiBkPSJNMS4zMzMgMGg4djUuMzMzSDEyVjIuNjY3aDIuNjY3VjBoOHY4SDIwdjIuNjY3aC0yLjY2N3YyLjY2NkgyMFYxNmgyLjY2N3Y4aC04di0yLjY2N0gxMnYtMi42NjZIOS4zMzNWMjRoLThaIi8+PC9zdmc+",
    tt: "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI+PHJlY3Qgd2lkdGg9IjI0IiBoZWlnaHQ9IjI0IiByeD0iNSIgZmlsbD0iIzAwMDAwMCIvPjxwYXRoIHRyYW5zZm9ybT0idHJhbnNsYXRlKDQuNSA0LjUpIHNjYWxlKC42MjUpIiBmaWxsPSIjZmZmZmZmIiBkPSJNMTIuNTI1LjAyYzEuMzEtLjAyIDIuNjEtLjAxIDMuOTEtLjAyLjA4IDEuNTMuNjMgMy4wOSAxLjc1IDQuMTcgMS4xMiAxLjExIDIuNyAxLjYyIDQuMjQgMS43OXY0LjAzYy0xLjQ0LS4wNS0yLjg5LS4zNS00LjItLjk3LS41Ny0uMjYtMS4xLS41OS0xLjYyLS45My0uMDEgMi45Mi4wMSA1Ljg0LS4wMiA4Ljc1LS4wOCAxLjQtLjU0IDIuNzktMS4zNSAzLjk0LTEuMzEgMS45Mi0zLjU4IDMuMTctNS45MSAzLjIxLTEuNDMuMDgtMi44Ni0uMzEtNC4wOC0xLjAzLTIuMDItMS4xOS0zLjQ0LTMuMzctMy42NS01LjcxLS4wMi0uNS0uMDMtMS0uMDEtMS40OS4xOC0xLjkgMS4xMi0zLjcyIDIuNTgtNC45NiAxLjY2LTEuNDQgMy45OC0yLjEzIDYuMTUtMS43Mi4wMiAxLjQ4LS4wNCAyLjk2LS4wNCA0LjQ0LS45OS0uMzItMi4xNS0uMjMtMy4wMi4zNy0uNjMuNDEtMS4xMSAxLjA0LTEuMzYgMS43NS0uMjEuNTEtLjE1IDEuMDctLjE0IDEuNjEuMjQgMS42NCAxLjgyIDMuMDIgMy41IDIuODcgMS4xMi0uMDEgMi4xOS0uNjYgMi43Ny0xLjYxLjE5LS4zMy40LS42Ny40MS0xLjA2LjEtMS43OS4wNi0zLjU3LjA3LTUuMzYuMDEtNC4wMy0uMDEtOC4wNS4wMi0xMi4wN3oiLz48L3N2Zz4="
  };
  var TW = { tag: "TW", tagBg: "#9146ff", tagFg: "#ffffff", tagIcon: ICON.tw };
  var TT = { tag: "TT", tagBg: "#25f4ee", tagFg: "#101010", tagIcon: ICON.tt };
  var YT = { tag: "YT", tagBg: "#e51a1a", tagFg: "#ffffff", tagIcon: ICON.yt };
  var KK = { tag: "KK", tagBg: "#53fc18", tagFg: "#101010", tagIcon: ICON.kk };
  function withTag(t, m) { m.tag = t.tag; m.tagBg = t.tagBg; m.tagFg = t.tagFg; m.tagIcon = t.tagIcon; return m; }
  // Twitch's own badge pictures for the demo
  var BADGE = "https://static-cdn.jtvnw.net/badges/v1/";
  var MOD = { u: BADGE + "3267646d-33f0-4b17-b3df-f923a41db1d0/1" }, SUBB = { u: BADGE + "5d9f2208-5dd8-11e7-8513-2ff4adfae661/1" }, VIP = { u: BADGE + "b817aba4-fad8-49e2-b88a-7cc744dfa6ec/1" };

  if (q.get("demo") === "1") {
    var demo = [
      withTag(TW, { name: "pixel_otter", user: "pixel_otter", color: "#ff7f50", badges: [MOD], parts: [{ t: "that" }, { t: "clutch" }, { t: "was" }, { t: "clean" }] }),
      withTag(YT, { name: "Mara Lindqvist", color: "#7fd1ff", badges: [], parts: [{ t: "hello" }, { t: "from" }, { t: "YouTube!" }] }),
      withTag(KK, { name: "sleepyfrog_", color: "#c18cff", badges: [], parts: [{ t: "gg" }, { t: "from" }, { t: "kick" }] }),
      withTag(TT, { name: "nightowl88", color: "#ffd54f", badges: [], parts: [{ t: "watching" }, { t: "on" }, { t: "tiktok" }] }),
      withTag(TW, { name: "crate_digger", user: "crate_digger", color: "#00ff7f", badges: [SUBB], parts: [{ t: "!song" }] }),
      withTag(TW, { name: "crate_digger", user: "crate_digger", color: "#00ff7f", badges: [SUBB], parts: [{ t: "LETS" }, { t: "GO" }] }),
      withTag(TW, { name: "lowkey_lava", user: "lowkey_lava", color: "#ff69b4", badges: [VIP], parts: [{ t: "one" }, { t: "more" }, { t: "round" }] })
    ];
    var di = 0;
    (function next() { add(demo[di % demo.length]); di++; setTimeout(next, 1500); })();
    return;
  }

  var twitch = (q.get("twitch") || q.get("channel") || "").toLowerCase().replace(/[^a-z0-9_]/g, "").slice(0, 25);
  var tiktok = (q.get("tiktok") || "").toLowerCase().replace(/^@/, "").replace(/[^a-z0-9_.]/g, "").slice(0, 30);
  if (twitch || tiktok) {
    if (twitch) twitchChat(twitch);
    if (tiktok) tiktokChat(tiktok, (q.get("key") || "").replace(/[^\w\-]/g, "").slice(0, 200));
    return;
  }

  // App mode: the Floppa StreamChat app pushes every message.
  var es = new EventSource("/events");
  es.onmessage = function (ev) { try { handle(JSON.parse(ev.data)); } catch (e) { /* ignore bad frames */ } };

  // ------------------------------------------------------------------ Twitch (web mode)

  function getJson(url) {
    return fetch(url).then(function (r) { return r.ok ? r.json() : null; }).catch(function () { return null; });
  }

  function twitchChat(channel) {
    var emotes = {};   // name -> {u, z}
    var badges = {};   // "set/version" -> url
    var roomId = "";
    var src = "TW:" + channel;
    function addEmote(name, url, zw) { if (name && url) emotes[name] = { u: url, z: !!zw }; }
    function loadBadges(list) {
      (list || []).forEach(function (s) {
        (s.versions || []).forEach(function (v) { badges[s.set_id + "/" + v.id] = v.image_url_1x || v.image_url_2x; });
      });
    }
    getJson("https://api.ivr.fi/v2/twitch/badges/global").then(loadBadges);
    getJson("https://api.ivr.fi/v2/twitch/badges/channel?login=" + channel).then(loadBadges);
    function loadGlobal() {
      getJson("https://api.betterttv.net/3/cached/emotes/global").then(function (d) {
        (d || []).forEach(function (e) { addEmote(e.code, "https://cdn.betterttv.net/emote/" + e.id + "/1x"); });
      });
      getJson("https://api.frankerfacez.com/v1/set/global").then(function (d) {
        if (!d || !d.sets) return;
        (d.default_sets || []).forEach(function (id) {
          ((d.sets[id] || {}).emoticons || []).forEach(function (e) { addEmote(e.name, "https://cdn.frankerfacez.com/emote/" + e.id + "/1"); });
        });
      });
      getJson("https://7tv.io/v3/emote-sets/global").then(function (d) { seven(d && d.emotes); });
    }
    function seven(list) {
      (list || []).forEach(function (e) {
        var h = e.data && e.data.host;
        if (h && h.url) addEmote(e.name, "https:" + h.url + "/1x.webp", (e.flags || 0) & 1);
      });
    }
    function loadChannel(id) {
      getJson("https://api.betterttv.net/3/cached/users/twitch/" + id).then(function (d) {
        if (!d) return;
        (d.channelEmotes || []).concat(d.sharedEmotes || []).forEach(function (e) { addEmote(e.code, "https://cdn.betterttv.net/emote/" + e.id + "/1x"); });
      });
      getJson("https://api.frankerfacez.com/v1/room/id/" + id).then(function (d) {
        if (!d || !d.sets) return;
        Object.keys(d.sets).forEach(function (k) {
          (d.sets[k].emoticons || []).forEach(function (e) { addEmote(e.name, "https://cdn.frankerfacez.com/emote/" + e.id + "/1"); });
        });
      });
      getJson("https://7tv.io/v3/users/twitch/" + id).then(function (d) { seven(d && d.emote_set && d.emote_set.emotes); });
    }
    loadGlobal();

    function tags(raw) {
      var o = {};
      raw.split(";").forEach(function (kv) {
        var i = kv.indexOf("=");
        o[kv.slice(0, i)] = kv.slice(i + 1).replace(/\\s/g, " ").replace(/\\:/g, ";").replace(/\\\\/g, "\\");
      });
      return o;
    }
    function words(text, out) {
      text.split(" ").forEach(function (w) {
        if (!w) return;
        var e = emotes[w];
        out.push(e ? { e: e.u, n: w, z: e.z ? 1 : 0 } : { t: w });
      });
    }
    function message(t, text) {
      var me = false;
      var m = text.match(/^\u0001ACTION (.*)\u0001$/);
      if (m) { text = m[1]; me = true; }
      // Twitch emote positions count code points.
      var cps = Array.from(text), parts = [], spans = [];
      (t.emotes || "").split("/").forEach(function (e) {
        if (!e) return;
        var id = e.split(":")[0];
        e.split(":")[1].split(",").forEach(function (r) {
          var a = r.split("-");
          spans.push([+a[0], +a[1], id]);
        });
      });
      spans.sort(function (a, b) { return a[0] - b[0]; });
      var at = 0;
      spans.forEach(function (s) {
        if (s[0] < at) return;
        words(cps.slice(at, s[0]).join(""), parts);
        parts.push({ e: "https://static-cdn.jtvnw.net/emoticons/v2/" + s[2] + "/default/dark/1.0", n: cps.slice(s[0], s[1] + 1).join("") });
        at = s[1] + 1;
      });
      words(cps.slice(at).join(""), parts);
      var b = [];
      (t.badges || "").split(",").forEach(function (x) { if (x && badges[x]) b.push({ u: badges[x] }); });
      var name = t["display-name"] || t.login || "";
      return withTag(TW, { id: t.id, src: src, uid: t["user-id"], user: name.toLowerCase(), name: name,
        color: t.color || defaultColor(name), badges: b, parts: parts, me: me });
    }
    function connect() {
      var ws = new WebSocket("wss://irc-ws.chat.twitch.tv:443");
      ws.onopen = function () {
        ws.send("CAP REQ :twitch.tv/tags twitch.tv/commands");
        ws.send("PASS SCHMOOPIIE");
        ws.send("NICK justinfan" + Math.floor(10000 + Math.random() * 80000));
        ws.send("JOIN #" + channel);
      };
      ws.onmessage = function (ev) {
        ev.data.split("\r\n").forEach(function (line) {
          if (!line) return;
          if (line.indexOf("PING") === 0) { ws.send("PONG :tmi.twitch.tv"); return; }
          var t = {}, rest = line;
          if (rest.charAt(0) === "@") { var sp = rest.indexOf(" "); t = tags(rest.slice(1, sp)); rest = rest.slice(sp + 1); }
          var parts = rest.split(" ");
          var cmd = parts[1];
          var ci = rest.indexOf(" :", 1);
          var trailing = ci >= 0 ? rest.slice(ci + 2) : parts[parts.length - 1];
          if (cmd === "ROOMSTATE" && t["room-id"] && t["room-id"] !== roomId) { roomId = t["room-id"]; loadChannel(roomId); }
          else if (cmd === "PRIVMSG") handle(message(t, trailing));
          else if (cmd === "CLEARMSG") handle({ del: t["target-msg-id"], src: src });
          else if (cmd === "CLEARCHAT") handle(t["target-user-id"] ? { clearUser: t["target-user-id"], src: src } : { clear: src });
          else if (cmd === "USERNOTICE" && t["system-msg"]) {
            var n = message(t, ci >= 0 ? trailing : "");
            n.sys = t["system-msg"]; n.notice = true;
            if (!n.parts.length) n.name = "";
            handle(n);
          }
        });
      };
      ws.onclose = function () { setTimeout(connect, 3000); };
    }
    connect();
  }

  function defaultColor(name) {
    var c = ["#ff0000", "#0000ff", "#008000", "#b22222", "#ff7f50", "#9acd32", "#ff4500", "#2e8b57", "#daa520", "#d2691e", "#5f9ea0", "#1e90ff", "#ff69b4", "#8a2be2", "#00ff7f"];
    var h = 0;
    for (var i = 0; i < name.length; i++) h = (h * 31 + name.charCodeAt(i)) >>> 0;
    return c[h % c.length];
  }

  // ------------------------------------------------------------------ TikTok via Euler Stream (web mode)

  function tiktokChat(user, key) {
    var src = "TT:" + user;
    if (!key) return;
    function first(img) { var l = img && img.urlList; return l && l.length ? l[0] : ""; }
    function connect() {
      var ws = new WebSocket("wss://ws.eulerstream.com?uniqueId=" + encodeURIComponent(user) + "&apiKey=" + encodeURIComponent(key));
      ws.onmessage = function (ev) {
        var d;
        try { d = JSON.parse(ev.data); } catch (e) { return; }
        (d.messages || []).forEach(function (m) {
          var x = m.data || {}, u = x.user || {};
          var name = u.nickname || u.displayId || "";
          var base = withTag(TT, { src: src, uid: String(u.id || ""), user: (u.displayId || "").toLowerCase(), name: name, color: defaultColor(name), badges: [] });
          var type = (m.type || "").replace(/^Webcast/, "");
          if (type === "ChatMessage") {
            base.id = String((x.common || {}).msgId || "");
            base.parts = [];
            String(x.content || "").split(" ").forEach(function (w) { if (w) base.parts.push({ t: w }); });
            (x.emotes || []).forEach(function (e) { var url = first(e.emote && e.emote.image); if (url) base.parts.push({ e: url, n: "emote" }); });
            handle(base);
          } else if (type === "GiftMessage") {
            var g = x.gift || {};
            if (g.type === 1 && !x.repeatEnd) return;
            var n = parseInt(x.repeatCount, 10) || 1;
            base.sys = name + " sent " + (g.name || "a gift") + (n > 1 ? " x" + n : "");
            base.notice = true; base.name = "";
            handle(base);
          } else if (type === "ImDeleteMessage") {
            (x.deleteMsgIds || []).forEach(function (id) { handle({ del: String(id), src: src }); });
          }
        });
      };
      ws.onclose = function (ev) {
        // 4401 bad key, 4403 not allowed: stop. Offline (4404) and others: try again later.
        if (ev.code === 4401 || ev.code === 4403 || ev.code === 4400) return;
        setTimeout(connect, ev.code === 4404 ? 60000 : 10000);
      };
    }
    connect();
  }
})();
