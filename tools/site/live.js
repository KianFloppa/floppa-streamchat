// Live visitor counter (same counter worker as floppamining.com, with its own stats "floppastreamchat").
// Keeps one WebSocket to /api/live while the page is open, shows a small "N online now" chip on
// desktop (linked to /stats/) and hands every update to the stats page through window.fbLive.on().
(function () {
  "use strict";
  var subs = [], last = null, ws = null, ping = null, timer = null, tries = 0, everOpen = false, lastMsg = 0, closing = false;
  window.fbLive = { on: function (f) { subs.push(f); if (last) f(last); }, state: function (f) { stateSubs.push(f); } };
  var stateSubs = [];
  var onStats = location.pathname === "/stats/";
  var chip = document.createElement("a");
  chip.id = "fb-live";
  chip.href = "/stats/";
  chip.title = "Live stats";
  var dot = document.createElement("span"); dot.className = "dot";
  var txt = document.createElement("span"); txt.textContent = "online now";
  chip.appendChild(dot); chip.appendChild(txt);
  if (!onStats) document.addEventListener("DOMContentLoaded", function () { document.body.appendChild(chip); });

  function setOnline(on) {
    dot.classList.toggle("on", on);
    stateSubs.forEach(function (f) { f(on); });
  }
  function retry(delay) { clearTimeout(timer); timer = setTimeout(connect, delay); }
  function connect() {
    if (closing) return;
    clearTimeout(timer);
    if (ws && (ws.readyState === 0 || ws.readyState === 1)) return;
    var sock;
    try {
      sock = new WebSocket((location.protocol === "https:" ? "wss:" : "ws:") + "//" + location.host + "/api/live?p=" +
        encodeURIComponent(location.pathname) + (tries > 0 || everOpen ? "&r=1" : ""));
    } catch (e) { retry(Math.min(15000, 1500 * ++tries)); return; }
    ws = sock;
    sock.onopen = function () {
      tries = 0; everOpen = true; lastMsg = Date.now();
      clearInterval(ping);
      ping = setInterval(function () {
        if (Date.now() - lastMsg > 50000) { try { sock.close(); } catch (e) {} return; }
        try { sock.send("ping"); } catch (e) {}
      }, 20000);
    };
    sock.onmessage = function (ev) {
      lastMsg = Date.now();
      if (ev.data === "pong") { setOnline(true); return; }
      var d; try { d = JSON.parse(ev.data); } catch (x) { return; }
      if (!d || typeof d.total !== "number") return;
      last = d;
      txt.textContent = d.total + " online now";
      chip.classList.add("show");
      setOnline(true);
      subs.forEach(function (f) { f(d); });
    };
    sock.onclose = function () {
      if (ws !== sock) return;
      clearInterval(ping);
      if (closing) return;
      setOnline(false);
      retry(Math.min(15000, 1000 * Math.pow(1.6, tries++)));
    };
  }
  function wake() {
    closing = false;
    if (!ws || ws.readyState > 1) { tries = 0; connect(); }
    else if (ws.readyState === 1 && Date.now() - lastMsg > 25000) { try { ws.send("ping"); } catch (e) {} }
  }
  if ("WebSocket" in window) {
    connect();
    addEventListener("pageshow", function (ev) { if (ev.persisted) wake(); });
    addEventListener("online", wake);
    addEventListener("focus", wake);
    document.addEventListener("visibilitychange", function () { if (document.visibilityState === "visible") wake(); });
  }
  // close cleanly when the tab closes, so the count drops right away
  addEventListener("pagehide", function () { closing = true; clearTimeout(timer); clearInterval(ping); try { ws.close(1000); } catch (e) {} });
})();
