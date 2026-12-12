// Live stats page: live numbers from the counter (live.js) and download totals from /api/downloads.
// Everything from the server goes in with textContent only. Countries show their 2-letter code, no flag emoji.
(function () {
  "use strict";
  var names = null;
  try { names = new Intl.DisplayNames(["en"], { type: "region" }); } catch (e) {}
  var PAGES = { "/": "Home", "/download/": "Download", "/features/": "Features", "/safety/": "Safety", "/patch-notes/": "Patch notes",
    "/stats/": "Live stats", "/privacy/": "Privacy policy", "/legal/": "Terms and license", "/contact/": "Contact" };
  function $(id) { return document.getElementById(id); }
  function num(n) { return typeof n === "number" ? n.toLocaleString("en") : "0"; }
  function cc(c) { return /^[A-Z]{2}$/.test(c) && c !== "XX" && c !== "T1" ? c : "--"; }
  function cname(c) {
    if (cc(c) === "--") return "Unknown";
    try { return names ? names.of(c) : c; } catch (e) { return c; }
  }
  function row(code, name, value, extra) {
    var r = document.createElement("div"); r.className = "r";
    var a = document.createElement("span"); a.className = "cc"; a.textContent = code;
    var n = document.createElement("span"); n.textContent = name;
    var b = document.createElement("b"); b.textContent = value;
    if (extra) { var s = document.createElement("small"); s.textContent = extra; b.appendChild(s); }
    r.appendChild(a); r.appendChild(n); r.appendChild(b);
    return r;
  }
  function fill(box, list, empty) {
    box.textContent = "";
    if (!list.length) { var p = document.createElement("p"); p.className = "muted"; p.textContent = empty; box.appendChild(p); return; }
    list.forEach(function (x) { box.appendChild(x); });
  }
  function sorted(obj) { return Object.keys(obj || {}).map(function (k) { return [k, obj[k]]; }).sort(function (a, b) { return b[1] - a[1]; }); }

  document.addEventListener("DOMContentLoaded", function () {
    window.fbLive.state(function (on) { $("dot").classList.toggle("on", on); });
    window.fbLive.on(function (d) {
      var nc = Object.keys(d.countries || {}).length;
      $("total").textContent = num(d.total);
      $("sub").textContent = d.total === 1 ? "that's you" : "including you, from " + nc + (nc === 1 ? " country" : " countries");
      fill($("countries"), sorted(d.countries).slice(0, 12).map(function (x) { return row(cc(x[0]), cname(x[0]), num(x[1])); }), "Nobody yet");
      fill($("pages"), sorted(d.pages).slice(0, 12).map(function (x) {
        return row("", PAGES[x[0]] || x[0].slice(0, 40), num(x[1]));
      }), "Nobody yet");
      if (d.records) { $("r-m").textContent = num(d.records.month); $("r-a").textContent = num(d.records.all); }
      if (d.month) {
        $("m-u").textContent = num(d.month.uniques);
        $("m-v").textContent = num(d.month.visits);
        fill($("rank"), (d.month.countries || []).slice(0, 15).map(function (x, i) {
          return row(String(i + 1), cc(x[0]) === "--" ? "Unknown" : cname(x[0]) + " (" + cc(x[0]) + ")", num(x[2]), num(x[1]) + " visits");
        }), "No visits yet");
      }
    });
    function downloads() {
      fetch("/api/downloads", { cache: "no-store" }).then(function (r) { return r.json(); }).then(function (d) {
        $("dl-30").textContent = num(d.download && d.download.d30);
        $("dl-all").textContent = num(d.download && d.download.all);
        $("up-30").textContent = num(d.update && d.update.d30);
        $("up-all").textContent = num(d.update && d.update.all);
      }).catch(function () { ["dl-30", "dl-all", "up-30", "up-all"].forEach(function (id) { $(id).textContent = "?"; }); });
    }
    downloads(); setInterval(downloads, 60000);
    setTimeout(function () {
      if ($("total").textContent === "…") { $("total").textContent = "?"; $("sub").textContent = "the counter is offline right now"; }
    }, 8000);
  });
})();
