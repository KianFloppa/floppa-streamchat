// Floppa StreamChat: reads TikTok LIVE chat from TikTok's own LIVE page (option 2, no Euler key).
// Runs inside the app's hidden page. Sends each new chat line to the app with window.ipc.postMessage.
// TikTok marks its chat rows with data-e2e attributes ("chat-message", "message-owner-name"); only those are read.
(() => {
  if (window.__floppaTikTok) return;
  window.__floppaTikTok = true;
  const send = (o) => { try { window.ipc.postMessage(JSON.stringify(o)); } catch (e) { /* not in the app */ } };
  const txt = (el) => (el ? (el.textContent || "").replace(/\s+/g, " ").trim() : "");
  const lastOfRow = new WeakMap(); // what each row showed last (TikTok reuses rows for new messages)
  const recent = new Map(); // name + text -> time, so a row moving in the list is not sent twice
  let ready = false;

  function readRow(row) {
    const kind = row.getAttribute("data-e2e") || "";
    const nameEl = row.querySelector('[data-e2e="message-owner-name"]');
    const name = txt(nameEl) || (nameEl && nameEl.getAttribute("title")) || "";
    let body = "";
    const comment = row.querySelector('[class*="DivComment"], [class*="-comment"]');
    if (comment && comment !== nameEl && !comment.contains(nameEl)) body = txt(comment);
    if (!body) {
      // the row's text after the name (badges like a level number can come before it)
      body = txt(row);
      const at = name ? body.indexOf(name) : -1;
      if (at >= 0) body = body.slice(at + name.length).replace(/^[\s:]+/, "");
    }
    const sig = kind + "\n" + name + "\n" + body;
    if (lastOfRow.get(row) === sig) return;
    lastOfRow.set(row, sig);
    if (!ready || (!name && !body)) return;
    const now = Date.now();
    if (recent.has(sig) && now - recent.get(sig) < 30000) return;
    recent.set(sig, now);
    if (recent.size > 400) for (const [k, t] of recent) { if (now - t > 30000) recent.delete(k); }
    const img = row.querySelector("img");
    send({ t: kind === "chat-message" ? "chat" : "event", kind, name, text: body, avatar: img && img.src ? img.src : "" });
  }

  function scan() {
    document.querySelectorAll('[data-e2e="chat-message"], [data-e2e="social-message"]').forEach(readRow);
  }

  function live() {
    return !!document.querySelector('[data-e2e="live-chat-container"], [data-e2e="room-chat-input-field"]');
  }

  // the app only needs the chat: keep the video paused and muted (less CPU and data)
  setInterval(() => {
    document.querySelectorAll("video, audio").forEach((v) => { v.muted = true; if (!v.paused) { try { v.pause(); } catch (e) {} } });
  }, 1500);

  function start() {
    scan(); // rows already on the page are old messages
    ready = true;
    new MutationObserver(scan).observe(document.documentElement, { childList: true, subtree: true, characterData: true });
    setInterval(() => send({ t: "tick", live: live() }), 10000);
    send({ t: "tick", live: live() });
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", () => setTimeout(start, 3000));
  else setTimeout(start, 3000);
})();
