// Floppa StreamChat: reads viewers and joins from Instagram's own live page (ig_page.rs, Windows).
// Instagram's page asks its server every few seconds for the viewer count (heartbeat_and_get_viewer_count) and for
// new comments and joins (get_comment). This script only listens to those answers of the page itself; it never
// sends a request of its own. The app takes what is new with take() every 1.5 seconds.
(function () {
  if (window.__floppaIg) return;
  var queue = [], seen = {}, seenCount = 0;
  var viewers = null, total = null, status = "", lastBeat = 0, error = "";

  function beat(text) {
    try {
      var j = JSON.parse(text);
      if (typeof j.viewer_count === "number") {
        viewers = j.viewer_count;
        total = typeof j.total_unique_viewer_count === "number" ? j.total_unique_viewer_count : null;
        status = String(j.broadcast_status || "");
        lastBeat = Date.now();
      }
    } catch (e) { error = String(e && e.message || e); }
  }

  function comments(text) {
    try {
      var j = JSON.parse(text);
      (j.system_comments || []).forEach(function (c) {
        var id = String(c.pk || c.id || "");
        if (!id || seen[id]) return;
        seen[id] = 1;
        if (++seenCount > 3000) { seen = {}; seenCount = 0; }
        var u = c.user || {};
        queue.push({ t: "join", name: String(u.username || ""), text: String(c.text || "") });
      });
    } catch (e) { error = String(e && e.message || e); }
  }

  function route(url, text) {
    if (!url || typeof text !== "string") return;
    if (url.indexOf("heartbeat_and_get_viewer_count") >= 0) beat(text);
    else if (/\/live\/\d+\/get_comment/.test(url)) comments(text);
  }

  try {
    var open = XMLHttpRequest.prototype.open, send = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.open = function (m, u) { this.__floppaUrl = String(u || ""); return open.apply(this, arguments); };
    XMLHttpRequest.prototype.send = function () {
      var x = this;
      if (/heartbeat_and_get_viewer_count|get_comment/.test(x.__floppaUrl || "")) {
        x.addEventListener("load", function () {
          try { route(x.__floppaUrl, x.responseType === "" || x.responseType === "text" ? x.responseText : ""); } catch (e) {}
        });
      }
      return send.apply(this, arguments);
    };
    var f = window.fetch;
    if (f) {
      window.fetch = function (input) {
        var p = f.apply(this, arguments);
        try {
          var url = typeof input === "string" ? input : (input && input.url) || "";
          if (/heartbeat_and_get_viewer_count|get_comment/.test(url)) {
            p.then(function (r) { r.clone().text().then(function (t) { route(url, t); }, function () {}); }, function () {});
          }
        } catch (e) {}
        return p;
      };
    }
  } catch (e) { error = String(e && e.message || e); }

  function state() {
    if (/\/accounts\/login|\/challenge\//.test(location.pathname) || document.querySelector("input[name=password]")) return "login";
    if (Date.now() - lastBeat < 25000 && status !== "stopped" && status !== "post_live") return "live";
    return "offline";
  }

  window.__floppaIg = {
    take: function () {
      var out = queue.splice(0, queue.length);
      var s = state();
      out.push({ t: "tick", state: s, live: s === "live", viewers: s === "live" ? viewers : null, total: total, error: error });
      return JSON.stringify(out);
    }
  };
})();
