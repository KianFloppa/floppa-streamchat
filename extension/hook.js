// Floppa StreamChat Connector (runs in Instagram's page). Instagram's live pages (Live Producer and
// instagram.com/<name>/live) ask Instagram every few seconds for the viewer count, new joins and new comments.
// This only listens to those answers of the page itself; it never sends a request of its own. What it finds goes
// to relay.js (same tab), from there to the extension and to Floppa StreamChat on this PC (127.0.0.1).
(function () {
  if (window.__floppaConnector) return;
  window.__floppaConnector = true;
  var LIVE = /\/api\/v1\/live\/(\d+)\//;

  function pick(url, text) {
    var m = LIVE.exec(url || "");
    if (!m || typeof text !== "string" || text.charAt(0) !== "{") return;
    var j;
    try { j = JSON.parse(text); } catch (e) { return; }
    var out = { broadcast: m[1] };
    var any = false;
    if (typeof j.viewer_count === "number") {
      out.viewers = j.viewer_count;
      if (typeof j.total_unique_viewer_count === "number") out.total = j.total_unique_viewer_count;
      out.status = String(j.broadcast_status || "");
      any = true;
    }
    var line = function (c) {
      var u = c.user || {};
      return { id: String(c.pk || c.id || ""), name: String(u.username || ""), text: String(c.text || "") };
    };
    if (Array.isArray(j.comments) && j.comments.length) { out.comments = j.comments.map(line); any = true; }
    if (Array.isArray(j.system_comments) && j.system_comments.length) { out.joins = j.system_comments.map(line); any = true; }
    if (any) window.postMessage({ __floppaConnector: 1, data: out }, location.origin);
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
