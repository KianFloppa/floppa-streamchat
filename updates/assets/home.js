// Home page: the chat preview keeps getting new messages from both platforms, like the app.
// Messages are written into the page by build_site.py too, so it looks right without scripts.
(function () {
  "use strict";
  var POOL = [
    ["tw", "c2", "pixel_otter", "that clutch was clean"],
    ["yt", "c5", "Mara Lindqvist", "hello from YouTube!"],
    ["tw", "c3", "sleepyfrog_", "gg"],
    ["tw", "c6", "nightowl88", "what settings do you use?"],
    ["yt", "c7", "Jonas K", "first time watching, love the vibe"],
    ["tw", "c1", "crate_digger", "LETS GO"],
    ["tw", "c4", "minty_lynx", "@pixel_otter true lol"],
    ["yt", "c8", "Ana Ruiz", "what game is next?"],
    ["tw", "c2", "bytebandit", "chat is merged? nice"],
    ["tw", "c5", "lowkey_lava", "one more round"],
    ["yt", "c3", "Theo M", "that was insane"],
    ["tw", "c7", "quietstorm", "hi chat"]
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
      var tag = document.createElement("span");
      tag.className = "pt " + m[0];
      tag.textContent = m[0] === "tw" ? "TW" : "YT";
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
