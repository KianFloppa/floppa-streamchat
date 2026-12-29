// The dashboard: reads /api/me, shows it, sends changes back. Everything from outside is set as plain text.
const $ = (id) => document.getElementById(id);
const el = (tag, props = {}, ...children) => { const e = Object.assign(document.createElement(tag), props); e.append(...children); return e; };
const NAMES = { twitch: "Twitch", kick: "Kick", youtube: "YouTube" };
let data = null;

function problem(text) { $("problem").textContent = text; $("problem").hidden = !text; if (text) $("problem").scrollIntoView({ block: "nearest" }); }
async function call(method, path, body) {
  let r;
  try { r = await fetch(`/api/${path}`, { method, ...(body ? { body: JSON.stringify(body), headers: { "content-type": "application/json" } } : {}) }); }
  catch { throw new Error("The server doesn't answer. Is your internet working?"); }
  const v = await r.json().catch(() => ({ error: `The server answered ${r.status}` }));
  if (r.status === 401) { show(null); throw new Error("Please log in again."); }
  if (r.status !== 409 && v.error) throw new Error(v.error);
  return { ...v, status: r.status };
}
const button = (text, run, main) => el("button", { type: "button", className: `small-btn${main ? " main" : ""}`, textContent: text, onclick: async (e) => {
  e.target.disabled = true; problem("");
  try { await run(); } catch (x) { problem(x.message); }
  e.target.disabled = false;
} });
const changed = () => { $("save").hidden = false; $("saved").textContent = "Not saved yet"; };

function places() {
  const box = $("places");
  box.replaceChildren();
  for (const p of Object.keys(NAMES)) {
    const c = data.chats[p], row = el("div", { className: "place" }, el("span", { className: "who", textContent: c ? `${NAMES[p]}: ${c.name}` : NAMES[p] }));
    if (!c) row.append(el("span", { className: "state", textContent: "not connected" }), el("a", { className: "small-btn", href: `/api/login/${p}?add`, textContent: `Connect ${NAMES[p]}` }));
    else {
      const state = !c.on ? "FloppaBot is not in this chat" : c.paused ? "Resting until midnight UTC: too many messages today" : c.live ? "FloppaBot is here, you're live" : p === "youtube" ? "FloppaBot comes when you go live" : "FloppaBot is here";
      const act = async (what) => { const v = await call("POST", `${what}/${p}`); data.chats = v.chats; places(); };
      row.append(el("span", { className: "state", textContent: state }), c.on ? button("Leave", () => act("leave")) : button("Join my channel", () => act("join"), true));
      if (c.problem) row.append(el("span", { className: "bad", textContent: c.problem }), el("a", { className: "small-btn", href: `/api/login/${p}?add`, textContent: "Log in again" }));
    }
    box.append(row);
  }
  $("modtip").hidden = !data.chats.twitch;
  $("modcmd").textContent = `/mod ${data.login}`;
}
function command(c = { name: "", text: "", wait: 5, mods: false }) {
  const name = el("input", { className: "field", value: c.name && `!${c.name}`, placeholder: "!discord", maxLength: 31, ariaLabel: "Command" });
  const text = el("input", { className: "field", value: c.text, placeholder: "What the bot answers", maxLength: 400, ariaLabel: "Answer" });
  const wait = el("input", { className: "field num", type: "number", min: 0, max: 3600, value: c.wait });
  const mods = el("input", { type: "checkbox", checked: c.mods });
  const row = el("div", { className: "item" }, name, text, button("Remove", () => { row.remove(); changed(); }),
    el("div", { className: "more" }, el("label", {}, "Wait ", wait, " seconds between uses"), el("label", { className: "check" }, mods, "Only for mods"), ...(data.counts[c.name] ? [el("span", { textContent: `Used ${data.counts[c.name]} times` })] : [])));
  row.read = () => ({ name: name.value, text: text.value, wait: Number(wait.value), mods: mods.checked });
  return row;
}
function repeat(r = { text: "", minutes: 15, where: "" }) {
  const text = el("input", { className: "field", value: r.text, placeholder: "Follow me on TikTok too: ...", maxLength: 400, ariaLabel: "Message" });
  const minutes = el("input", { className: "field num", type: "number", min: 5, max: 240, value: r.minutes });
  const where = el("select", { className: "field where", ariaLabel: "Where" }, ...[["", "All chats"], ...Object.entries(NAMES)].map(([value, t]) => el("option", { value, textContent: t })));
  where.value = r.where;
  const row = el("div", { className: "item rep" }, text, el("label", {}, "every ", minutes, " min ", where), button("Remove", () => { row.remove(); changed(); }));
  row.read = () => ({ text: text.value, minutes: Number(minutes.value), where: where.value });
  return row;
}
const CHECKS = ["builtIn", "noLinks", "noCaps", "hype", "polls", "watch"], TEXTS = ["followText", "subText", "resubText", "giftText", "cheerText", "raidText", "liveText"];
function fields() {
  const s = data.settings;
  $("commands").replaceChildren(...s.commands.map(command));
  $("repeats").replaceChildren(...s.repeats.map(repeat));
  for (const k of CHECKS) $(k).checked = s[k];
  for (const k of TEXTS) $(k).value = s[k];
  $("words").value = s.words.join(", ");
  $("combo").value = s.combo;
  if (![...$("timeout").options].some((o) => o.value === String(s.timeout))) $("timeout").append(el("option", { value: s.timeout, textContent: `Delete it and time out for ${s.timeout} seconds` }));
  $("timeout").value = String(s.timeout);
  $("save").hidden = true;
}
function show(v) {
  data = v;
  $("loading").hidden = true; $("login").hidden = !!v; $("panel").hidden = !v; $("out").hidden = !v;
  if (v) { places(); fields(); }
}
async function save() {
  const s = { v: data.settings.v, commands: [...$("commands").children].map((r) => r.read()), repeats: [...$("repeats").children].map((r) => r.read()), words: $("words").value.split(","), timeout: Number($("timeout").value), combo: Number($("combo").value) };
  if (s.commands.some((c) => !!c.name.trim() !== !!c.text.trim())) throw new Error("A command needs a name and an answer.");
  for (const k of CHECKS) s[k] = $(k).checked;
  for (const k of TEXTS) s[k] = $(k).value;
  const v = await call("PUT", "me", s);
  data = { ...data, settings: v.settings, counts: v.counts, chats: v.chats };
  // a mod may have changed a command from the chat in the meantime
  if (v.status === 409) { data.settings = { ...data.settings }; $("saved").textContent = "Not saved yet"; throw new Error("The settings were changed somewhere else, maybe by a mod in the chat. Press Save once more to keep what you see here, or reload the page."); }
  fields(); places();
  $("save").hidden = false; $("saved").textContent = "Saved";
}

document.addEventListener("DOMContentLoaded", async () => {
  $("addcommand").onclick = () => { const r = command(); $("commands").append(r); r.querySelector("input").focus(); changed(); };
  $("addrepeat").onclick = () => { if ($("repeats").children.length < 10) { const r = repeat(); $("repeats").append(r); r.querySelector("input").focus(); changed(); } };
  $("panel").addEventListener("input", changed);
  $("savebtn").replaceWith(button("Save", save, true));
  $("out").onclick = async () => { await call("POST", "logout").catch(() => {}); location.assign("/"); };
  $("deletebtn").replaceWith(button("Delete everything", async () => {
    if (!confirm("FloppaBot leaves your chats, and your commands and settings are deleted for good. Do it?")) return;
    await call("DELETE", "me"); location.assign("/");
  }));
  const h = new URLSearchParams(location.hash.slice(1));
  if (h.get("problem")) problem(h.get("problem").slice(0, 300));
  if (h.has("bot")) problem("The bot's account is connected.");
  if (location.hash) history.replaceState(null, "", location.pathname);
  try {
    const r = await fetch("/api/me");
    show(r.ok ? await r.json() : null);
    if (!r.ok && r.status !== 401) problem("The server doesn't answer right now. Please try again in a few minutes.");
  } catch { show(null); problem("The server doesn't answer right now. Please try again in a few minutes."); }
});
