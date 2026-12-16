// Floppa StreamChat Connector (runs in Instagram's page). Instagram's live pages (Live Producer and
// instagram.com/<name>/live) ask Instagram every few seconds for the viewer count, new joins and new comments.
// This only listens to those answers of the page itself; it never sends a request of its own. What it finds goes
// to relay.js (same tab), from there to the extension and to Floppa StreamChat on this PC (127.0.0.1).
(function () {
  if (window.__floppaConnector) return;
  window.__floppaConnector = true;
  var LIVE = /\/api\/v1\/live\/(\d+)\//;
  // only what is new goes on: a changed viewer count (or the same one again after 30 s, so the app knows the live
  // still runs), and joins and comments not sent before
  var lastViewers = -1, lastSent = 0, seen = {}, seenCount = 0;
  function fresh(list) {
    return list.filter(function (x) {
      if (!x.id || seen[x.id]) return false;
      seen[x.id] = 1;
      if (++seenCount > 5000) { seen = {}; seenCount = 0; }
      return true;
    });
  }

  function pick(url, text) {
    var m = LIVE.exec(url || "");
    if (!m || typeof text !== "string" || text.charAt(0) !== "{") return;
    var j;
    try { j = JSON.parse(text); } catch (e) { return; }
    var out = { broadcast: m[1] };
    var any = false;
    if (typeof j.viewer_count === "number") {
      var status = String(j.broadcast_status || "");
      var ended = status === "stopped" || status === "post_live" || status === "interrupted";
      if (j.viewer_count !== lastViewers || ended || Date.now() - lastSent > 30000) {
        lastViewers = j.viewer_count;
        out.viewers = j.viewer_count;
        if (typeof j.total_unique_viewer_count === "number") out.total = j.total_unique_viewer_count;
        out.status = status;
        any = true;
      }
    }
    var line = function (c) {
      var u = c.user || {};
      return { id: String(c.pk || c.id || ""), name: String(u.username || ""), text: String(c.text || "") };
    };
    if (Array.isArray(j.comments) && j.comments.length) {
      var c = fresh(j.comments.map(line).map(function (x) { x.id = "c" + x.id; return x; }));
      if (c.length) { out.comments = c.map(function (x) { x.id = x.id.slice(1); return x; }); any = true; }
    }
    if (Array.isArray(j.system_comments) && j.system_comments.length) {
      var s = fresh(j.system_comments.map(line).map(function (x) { x.id = "j" + x.id; return x; }));
      if (s.length) { out.joins = s.map(function (x) { x.id = x.id.slice(1); return x; }); any = true; }
    }
    if (any) {
      lastSent = Date.now();
      window.postMessage({ __floppaConnector: 1, data: out }, location.origin);
    }
  }

  try {
    var open = XMLHttpRequest.prototype.open, send = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.open = function (method, url) { this.__floppaUrl = String(url || ""); return open.apply(this, arguments); };
    XMLHttpRequest.prototype.send = function () {
      var x = this;
      if (LIVE.test(x.__floppaUrl || "")) {
        x.addEventListener("load", function () {
          try { if (x.responseType === "" || x.responseType === "text") pick(x.__floppaUrl, x.responseText); } catch (e) {}
        });
      }
      return send.apply(this, arguments);
    };
  } catch (e) {}
  try {
    var f = window.fetch;
    if (f) {
      window.fetch = function (input) {
        var p = f.apply(this, arguments);
        try {
          var url = typeof input === "string" ? input : (input && input.url) || "";
          if (LIVE.test(url)) p.then(function (r) { r.clone().text().then(function (t) { pick(url, t); }, function () {}); }, function () {});
        } catch (e) {}
        return p;
      };
    }
  } catch (e) {}
})();
