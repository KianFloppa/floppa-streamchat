// Home page: the chat preview keeps getting new messages from every platform, like the app.
// Messages are written into the page by build_site.py too, so it looks right without scripts.
(function () {
  "use strict";
  var POOL = [
    ["tw", "c2", "pixel_otter", "that clutch was clean"],
    ["yt", "c5", "Mara Lindqvist", "hello from YouTube!"],
    ["kk", "c3", "sleepyfrog_", "gg from kick"],
    ["tw", "c6", "nightowl88", "what settings do you use?"],
    ["yt", "c7", "Jonas K", "first time watching, love the vibe"],
    ["tw", "c1", "crate_digger", "LETS GO"],
    ["tt", "c4", "minty_lynx", "watching on tiktok"],
    ["yt", "c8", "Ana Ruiz", "what game is next?"],
    ["tw", "c2", "bytebandit", "chat is merged? nice"],
    ["tw", "c5", "lowkey_lava", "one more round"],
    ["yt", "c3", "Theo M", "that was insane"],
    ["kk", "c7", "quietstorm", "hi chat"]
  ];
  document.addEventListener("DOMContentLoaded", function () {
    var list = document.getElementById("chat");
    if (!list || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    var i = 0, minute = 12;
    function add() {
      var m = POOL[i % POOL.length];
      i++;
      if (i % POOL.length === 0) minute++;
      var li = document.createElement("li");
      li.className = "new";
      var t = document.createElement("time");
      t.textContent = "20:" + (minute < 10 ? "0" : "") + (minute % 60);
      var tag = document.createElement("img");
      tag.className = "pi";
      tag.src = "/assets/platforms/" + m[0] + ".svg";
      tag.alt = m[0].toUpperCase();
      tag.width = 16; tag.height = 16;
      var name = document.createElement("b");
      name.className = m[1];
      name.textContent = m[2] + ":";
      li.appendChild(t);
      li.appendChild(tag);
      li.appendChild(name);
      li.appendChild(document.createTextNode(" " + m[3]));
      list.appendChild(li);
      while (list.children.length > 16) list.removeChild(list.firstChild);
    }
    setInterval(function () { if (!document.hidden) add(); }, 1700);
  });
})();
