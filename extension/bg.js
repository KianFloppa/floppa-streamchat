// Floppa StreamChat Connector: sends Instagram Live numbers, joins and comments to Floppa StreamChat on this PC.
// Only to 127.0.0.1 (this computer). If StreamChat isn't running, nothing happens.
chrome.runtime.onMessage.addListener(function (msg) {
  if (!msg || !msg.instagram) return;
  fetch("http://127.0.0.1:17565/instagram", {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Floppa-Connector": "1" },
    body: JSON.stringify(Object.assign({ v: chrome.runtime.getManifest().version }, msg.instagram)),
  }).catch(function () {});
});
