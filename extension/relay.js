// Floppa StreamChat Connector: passes what hook.js found in this tab on to the extension (bg.js).
window.addEventListener("message", function (ev) {
  if (ev.source !== window || !ev.data || ev.data.__floppaConnector !== 1) return;
  try { chrome.runtime.sendMessage({ instagram: ev.data.data }); } catch (e) {}
});
