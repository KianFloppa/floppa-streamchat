// Floppa StreamChat Connector: sends Instagram Live numbers, joins and comments to Floppa StreamChat on this PC.
// Only to 127.0.0.1 (this computer). If StreamChat isn't running, nothing happens.
var HOST = "http://127.0.0.1:17565";
var HEAD = { "Content-Type": "application/json", "X-Floppa-Connector": "1" };
var me = chrome.runtime.getManifest().version;

chrome.runtime.onMessage.addListener(function (msg) {
  if (!msg || !msg.instagram) return;
  fetch(HOST + "/instagram", {
    method: "POST",
    headers: HEAD,
    body: JSON.stringify(Object.assign({ v: me }, msg.instagram)),
  }).catch(function () {});
});

function newer(a, b) {
  var x = a.split("."), y = b.split(".");
  for (var i = 0; i < Math.max(x.length, y.length); i++) {
    var p = parseInt(x[i] || "0", 10), q = parseInt(y[i] || "0", 10);
    if (p !== q) return p > q;
  }
  return false;
}

// Says hello to StreamChat once a minute (so it can show "installed"), and reloads itself from its folder when
// StreamChat has put a newer version there (it writes the folder at every start).
function hello() {
  fetch(HOST + "/hello", { method: "POST", headers: HEAD, body: JSON.stringify({ v: me }) })
    .then(function (r) { return r.ok ? r.json() : null; })
    .then(function (a) {
      if (!a || !a.version || !newer(a.version, me)) return;
      // Once per version (if the folder Chrome loads from is an old copy, reloading wouldn't help), and not while an
      // Instagram tab is open: a reload cuts that tab off until it is reloaded too.
      chrome.storage.local.get("tried", function (s) {
        if (s && s.tried === a.version) return;
        chrome.tabs.query({ url: "https://www.instagram.com/*" }, function (tabs) {
          if (tabs && tabs.length) return;
          chrome.storage.local.set({ tried: a.version }, function () { chrome.runtime.reload(); });
        });
      });
    })
    .catch(function () {});
}

chrome.alarms.create("hello", { periodInMinutes: 1 });
chrome.alarms.onAlarm.addListener(function (a) { if (a.name === "hello") hello(); });
chrome.runtime.onStartup.addListener(hello);
chrome.runtime.onInstalled.addListener(hello);
hello();
