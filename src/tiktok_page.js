// Floppa StreamChat: reads TikTok LIVE chat from TikTok's own LIVE page (option 2, no Euler key).
// Runs inside the app's hidden page. TikTok marks its chat rows with data-e2e attributes ("chat-message",
// "social-message", "enter-message", "message-owner-name"); only those are read.
//
// 0.4.9: the app asks the page every 1.5 seconds (window.__floppaTikTok.take(), run by the app itself) instead of
// waiting for the page to post messages, and nothing here runs before the page has a document: in 0.4.6 to 0.4.8
// the script could stop at its first line when WebView2 ran it before the page existed, so no chat ever arrived.
(() => {
  if (window.__floppaTikTok) return;
  const queue = []; // what the app has not taken yet
  const push = (o) => { queue.push(o); if (queue.length > 400) queue.shift(); };
  const txt = (el) => (el ? (el.textContent || "").replace(/\s+/g, " ").trim() : "");
  const lastOfRow = new WeakMap(); // what each row showed last (TikTok reuses rows for new messages)
  const recent = new Map(); // kind + name + text -> time, so a row moving in the list is not sent twice
  let ready = false;
  let started = false;
  let error = "";

  function readRow(row) {
    const kind = row.getAttribute("data-e2e") || "";
    const nameEl = row.querySelector('[data-e2e="message-owner-name"]');
    const name = txt(nameEl) || (nameEl && nameEl.getAttribute("title")) || "";
    let body = "";
    const comment = row.querySelector('[class*="DivComment"], [class*="-comment"]');
    if (comment && comment !== nameEl && !comment.contains(nameEl)) body = txt(comment);
    if (!body) {
      // the row's text after the name and its badges: TikTok puts the name and badges like "Nr. 1" or a level in one
      // box (checked 2026-12-14), so everything after that box is the message
      const all = txt(row);
      const box = nameEl && nameEl.parentElement && nameEl.parentElement !== row && row.contains(nameEl.parentElement) ? nameEl.parentElement : nameEl;
      const head = txt(box);
      const at = head ? all.indexOf(head) : -1;
      if (at >= 0 && head.length < all.length) body = all.slice(at + head.length);
      else {
        const n = name ? all.indexOf(name) : -1;
        body = n >= 0 ? all.slice(n + name.length) : all;
      }
      body = body.replace(/^[\s:]+/, "").trim();
    }
    const sig = kind + "\n" + name + "\n" + body;
    if (lastOfRow.get(row) === sig) return;
    lastOfRow.set(row, sig);
    if (!ready || (!name && !body)) return;
    const now = Date.now();
    if (recent.has(sig) && now - recent.get(sig) < 30000) return;
    recent.set(sig, now);
    if (recent.size > 400) for (const [k, t] of recent) { if (now - t > 30000) recent.delete(k); }
    push({ t: kind === "chat-message" ? "chat" : "event", kind, name, text: body });
  }

  function scan() {
    try {
      document.querySelectorAll('[data-e2e="chat-message"], [data-e2e="social-message"]').forEach(readRow);
    } catch (e) { error = String(e && e.message || e); }
  }

  // viewers: the count TikTok shows for this room ("person-count" on the link to this LIVE, or "· 12" over the chat)
  function viewers() {
    const me = location.pathname.split("/")[1] || "";
    for (const el of document.querySelectorAll('[data-e2e="person-count"]')) {
      const a = el.closest("a");
      if (a && me && (a.getAttribute("href") || "").toLowerCase().startsWith("/" + me.toLowerCase() + "/live")) return num(txt(el));
    }
    const chat = document.querySelector('[data-e2e="live-chat-container"]');
    if (chat) for (const el of chat.querySelectorAll("div,span")) {
      const m = /^·\s*([\d.,]+\s*[KkMm]?)$/.exec(txt(el));
      if (m) return num(m[1]);
    }
    return null;
  }
  function num(t) {
    const m = /^([\d.,]+)\s*([KkMm]?)$/.exec((t || "").trim());
    if (!m) return null;
    const unit = m[2].toLowerCase() === "k" ? 1e3 : m[2].toLowerCase() === "m" ? 1e6 : 1;
    const n = unit > 1 ? parseFloat(m[1].replace(",", ".")) * unit : parseInt(m[1].replace(/[.,]/g, ""), 10);
    return isFinite(n) ? Math.round(n) : null;
  }

  const shown = (el) => !!el && el.getClientRects().length > 0;
  // what the page shows: the live room, a check (captcha), a login wall, an offline room, or still loading
  function state() {
    if (!document.documentElement) return "loading";
    if (document.querySelector('[data-e2e="live-chat-container"], [data-e2e="room-chat-input-field"]')) return "live";
    if (shown(document.querySelector('[id*="captcha" i], [class*="captcha" i], [class*="Captcha"], [id*="verify-container" i]'))) return "check";
    if (shown(document.querySelector('[data-e2e="login-modal"], [data-e2e="modal-login"], [id="loginContainer"], [class*="LoginModal"], [class*="login-modal"]'))) return "login";
    if (document.readyState === "complete" && document.querySelector("[data-e2e]")) return "offline";
    return "loading";
  }

  // chat only: hide the video, pictures and everything that moves (the app blocks their downloads too), and keep
  // the page "visible" so TikTok keeps adding messages while the window is out of sight
  function quiet() {
    const css = document.createElement("style");
    css.textContent = "video,audio,canvas,img,picture,svg image{display:none!important}" +
      "*,*::before,*::after{animation:none!important;transition:none!important}";
    (document.head || document.documentElement).appendChild(css);
    try {
      Object.defineProperty(document, "hidden", { configurable: true, get: () => false });
      Object.defineProperty(document, "visibilityState", { configurable: true, get: () => "visible" });
      document.addEventListener("visibilitychange", (e) => e.stopImmediatePropagation(), true);
    } catch (e) { /* keep going */ }
    setInterval(() => {
      document.querySelectorAll("video, audio").forEach((v) => { v.muted = true; if (!v.paused) { try { v.pause(); } catch (e) {} } });
    }, 1500);
  }

  function start() {
    if (started) return;
    if (!document.documentElement || !document.body) { setTimeout(start, 300); return; }
    started = true;
    try { quiet(); } catch (e) { error = String(e && e.message || e); }
    // rows already on the page, and those TikTok adds while the room opens, are old messages
    scan();
    setTimeout(() => { scan(); ready = true; }, 4000);
    new MutationObserver(scan).observe(document.documentElement, { childList: true, subtree: true, characterData: true });
    setInterval(scan, 2000); // and a plain look every 2 s, in case TikTok swaps the whole list
  }

  window.__floppaTikTok = {
    // called by the app every 1.5 s: new lines since the last call, then the page's state
    take() {
      if (!started) start();
      const out = queue.splice(0);
      const st = state();
      out.push({ t: "tick", live: st === "live", state: st, viewers: st === "live" ? viewers() : null, started, error });
      return JSON.stringify(out);
    },
  };
  start();
})();
