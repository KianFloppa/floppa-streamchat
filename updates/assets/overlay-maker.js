// Chat overlay maker: builds the OBS link from the form and updates the preview.
(function () {
  "use strict";
  var form = document.getElementById("om");
  if (!form) return;
  var url = document.getElementById("om-url"), preview = document.getElementById("om-preview");
  var open = document.getElementById("om-open"), msg = document.getElementById("om-msg");
  var base = location.origin + "/overlay/chat/";
  var timer = null;
  function build(demo) {
    var p = new URLSearchParams();
    var tw = form.twitch.value.trim().toLowerCase().replace(/^https?:\/\/(www\.)?twitch\.tv\//, "").replace(/[^a-z0-9_]/g, "").slice(0, 25);
    var tt = form.tiktok.value.trim().toLowerCase().replace(/^.*tiktok\.com\/@?/, "").replace(/^@/, "").replace(/[^a-z0-9_.]/g, "").slice(0, 30);
    var key = form.key.value.trim().replace(/[^\w\-]/g, "");
    if (!demo) {
      if (tw) p.set("twitch", tw);
      if (tt) { p.set("tiktok", tt); if (key) p.set("key", key); }
    } else p.set("demo", "1");
    ["size", "font", "shadow", "stroke", "fade"].forEach(function (k) { p.set(k, form[k].value); });
    if (form.animate.checked) p.set("animate", "1");
    if (form.caps.checked) p.set("caps", "1");
    if (form.commands.checked) p.set("commands", "0");
    if (form.bots.checked) p.set("bots", "0");
    if (form.badges.checked) p.set("badges", "0");
    if (form.tags.checked) p.set("tags", "0");
    if (form.tagtext.checked) p.set("tagtext", "1");
    return { link: base + "?" + p.toString(), ready: !!(tw || (tt && key)), tikNoKey: !!(tt && !key) };
  }
  function update() {
    var r = build(false);
    url.value = r.ready ? r.link : "";
    open.href = r.ready ? r.link : "/overlay/chat/?demo=1";
    msg.textContent = r.tikNoKey ? "TikTok needs your free Euler Stream key." : (r.ready ? "" : "Enter your Twitch channel (or TikTok user and key) to get your link.");
    clearTimeout(timer);
    timer = setTimeout(function () { preview.src = build(true).link; }, 300);
  }
  form.addEventListener("input", update);
  form.addEventListener("change", update);
  document.getElementById("om-copy").addEventListener("click", function () {
    if (!url.value) { msg.textContent = "Enter your Twitch channel first."; return; }
    url.select();
    (navigator.clipboard ? navigator.clipboard.writeText(url.value) : Promise.reject()).then(function () {
      msg.textContent = "Copied. In OBS: add a Browser source and paste it as the URL.";
    }, function () { document.execCommand && document.execCommand("copy"); msg.textContent = "Copied."; });
  });
  // the preview is the overlay at its OBS size (600 x 720), scaled to the box
  var box = document.getElementById("om-pv");
  function fit() { if (box) box.style.setProperty("--s", (box.clientWidth / 600).toFixed(4)); }
  window.addEventListener("resize", fit);
  fit();
  update();
})();
