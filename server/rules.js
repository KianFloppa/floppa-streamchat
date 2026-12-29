// What FloppaBot does with a chat line or event. Only decides: no network, no storage (channel.js does that). Tests: test/rules.test.js

export const DEFAULTS = {
  v: 1, commands: [], repeats: [], builtIn: true, noLinks: false, noCaps: false, words: [], timeout: 0,
  followText: "", subText: "Thank you for the sub, {user}!", resubText: "Thank you for {months} months, {user}!", giftText: "Thank you for the gifted subs, {user}!",
  cheerText: "Thank you for the {amount}, {user}!", raidText: "Thank you for the raid, {user}! Go check them out: {link}", liveText: "",
  hype: false, polls: false, combo: 0, watch: false,
};
const TEXTS = ["followText", "subText", "resubText", "giftText", "cheerText", "raidText", "liveText"];
const PLACES = ["twitch", "kick", "youtube"];
const MOD_WORDS = ["so", "permit", "addcom", "editcom", "delcom", "setgame", "settitle"];
const LONGEST = 450; // Twitch and Kick take 500
export const YOUTUBE_LONGEST = 200;

const text = (t, most) => (typeof t === "string" ? squeeze(t).slice(0, most) : "");
const number = (n, min, max, or) => (Number.isFinite(n) ? Math.min(max, Math.max(min, Math.round(n))) : or);
export const squeeze = (t) => t.replace(/[\s\u0000-\u001f]+/g, " ").trim();
export const nameOf = (t) => (typeof t === "string" ? t : "").trim().replace(/^!+/, "").replace(/[^\p{L}\p{N}_-]/gu, "").toLowerCase().slice(0, 30);

/** Settings from a browser or old storage: only known fields, in their limits */
export function clean(s) {
  s = s && typeof s === "object" ? s : {};
  const list = (v, most) => (Array.isArray(v) ? v.slice(0, most) : []);
  const seen = new Set();
  return {
    v: number(s.v, 1, 1e12, 1),
    commands: list(s.commands, 100).map((c) => ({ name: nameOf(c?.name), text: text(c?.text, 400), wait: number(c?.wait, 0, 3600, 5), mods: c?.mods === true }))
      .filter((c) => c.name && c.text && !seen.has(c.name) && seen.add(c.name)),
    repeats: list(s.repeats, 10).map((r) => ({ text: text(r?.text, 400), minutes: number(r?.minutes, 5, 240, 15), where: PLACES.includes(r?.where) ? r.where : "" })).filter((r) => r.text),
    builtIn: s.builtIn !== false, noLinks: s.noLinks === true, noCaps: s.noCaps === true,
    words: list(s.words, 200).map((w) => text(w, 60)).filter(Boolean),
    timeout: number(s.timeout, 0, 86400, 0),
    ...Object.fromEntries(TEXTS.map((k) => [k, text(s[k] ?? DEFAULTS[k], 400)])),
    hype: s.hype === true, polls: s.polls === true, watch: s.watch === true, combo: number(s.combo, 0, 100, 0),
  };
}

const ENDS = new Set("com net org gg tv io me de co uk eu ru xyz app dev info shop store online site live link ly be fr nl pl us cc to top club pro vip".split(" "));
/** Looks like an address: "discord.gg/x", "https://...", "www.x.com". Not "ok.then" or "1.5" */
export function hasLink(t) {
  return t.toLowerCase().split(/\s+/).some((w) => {
    if (w.includes("://") || w.startsWith("www.")) return true;
    const host = w.replace(/^[^\p{L}\p{N}]+/u, "").split(/[/?:]/)[0].replace(/[^\p{L}\p{N}]+$/u, "");
    const m = /^([\p{L}\p{N}.-]{2,})\.([a-z]+)$/u.exec(host);
    return !!m && /\p{L}/u.test(m[1]) && ENDS.has(m[2]);
  });
}
/** Mostly capital letters, and long enough to be shouting */
export function shouts(t) {
  const all = t.match(/\p{L}/gu)?.length ?? 0, up = t.match(/\p{Lu}/gu)?.length ?? 0;
  return all >= 15 && up * 10 >= all * 8;
}
const plain = (t) => ` ${t.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean).join(" ")} `;
export function hasWord(t, words) {
  const p = plain(t);
  return words.some((w) => plain(w).trim() && p.includes(plain(w)));
}
export function howLong(ms) {
  const m = Math.max(0, Math.floor(ms / 60000));
  return m >= 60 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${m} min`;
}
/** Filled in one pass, so what a viewer typed is never filled in itself */
const fill = (t, values) => t.replace(/\{(\w+)\}/g, (all, k) => (Object.hasOwn(values, k) ? String(values[k]) : all));
/** A viewer's words can stand in it: never let them become a command of the platform (/ban, .timeout) or of a bot */
const safe = (t) => squeeze(t).replace(/^[/.!\s]+/, "").slice(0, LONGEST);
const page = (platform, name) => ({ kick: "kick.com/", youtube: "youtube.com/@" }[platform] || "twitch.tv/") + name.toLowerCase();

/** The short-lived memory of one streamer's chats. Losing it (the server sleeps) does no harm. */
export class Rules {
  used = new Map(); warned = new Map(); permits = new Map(); own = []; combos = new Map();

  may(key, seconds, now) {
    if (now - (this.used.get(key) ?? -Infinity) < seconds * 1000) return false;
    if (this.used.size > 500) this.used.clear();
    this.used.set(key, now);
    return true;
  }
  wrote(platform, t, now) {
    this.own = this.own.filter((o) => now - o.at < 60000);
    this.own.push({ platform, t, at: now });
  }

  /**
   * l: { platform, id, user, uid, text, rank: 0 viewer, 1 VIP, 2 mod }, stream: { live, since, title, game, name }
   * Answers { say: [text], remove: bool, timeout, settings: changed settings, counted: command name,
   *   ask: { what, text } something the platform has to be asked for (channel.js, lookUp) }
   * {followers} and {subs} stay in the text; channel.js fills them in
   */
  hear(s, l, stream, counts, now) {
    const out = { say: [] }, said = squeeze(l.text || "");
    if (!said || this.own.some((o) => o.platform === l.platform && o.t === said && now - o.at < 60000)) return out;
    const say = (t) => { t = safe(t); if (t) out.say.push(t); };
    const mod = l.rank === 2;

    if (l.rank === 0 && l.platform !== "youtube") {
      const allowed = now - (this.permits.get(`${l.platform} ${l.user.toLowerCase()}`) ?? -Infinity) < 60000;
      const why = hasWord(said, s.words) ? "that word is not allowed here" : s.noLinks && !allowed && hasLink(said) ? "no links please, ask a mod first" : s.noCaps && shouts(said) ? "please less caps" : "";
      if (why) {
        if (now - (this.warned.get(l.platform) ?? -Infinity) > 10000) { this.warned.set(l.platform, now); say(`@${l.user}: ${why}`); }
        return { ...out, remove: true, timeout: s.timeout };
      }
    }
    if (said[0] !== "!") { const t = this.combo(s, l, said, now); if (t) say(t); return out; }
    const [, word, args] = /^!(\S*)\s*(.*)$/s.exec(said), name = word.toLowerCase();
    const first = (args.split(" ")[0] || "").replace(/^@/, "");
    const key = `${l.platform} ${name}`;

    const c = s.commands.find((x) => x.name === name);
    if (c) {
      if ((c.mods && !mod) || !this.may(key, mod ? 1 : c.wait, now)) return out;
      const count = (counts[name] || 0) + 1;
      if (c.text.includes("{count}")) out.counted = name;
      say(fill(c.text, { user: l.user, touser: first || l.user, args, count, channel: stream.name || "", title: stream.title || "", game: stream.game || "", uptime: stream.live ? howLong(now - stream.since) : "not live" }));
      return out;
    }
    if (!s.builtIn) return out;
    if (["uptime", "title", "game", "commands"].includes(name)) {
      if (!this.may(key, 5, now)) return out;
      if (name === "uptime") say(stream.live ? `Live for ${howLong(now - stream.since)}` : "Not live right now");
      else if (name === "commands") say(`Commands: ${[...s.commands.filter((x) => !x.mods).map((x) => x.name), "uptime", "title", "game"].map((n) => `!${n}`).join(" ")}`);
      else say(stream[name] || `No ${name} set`);
      return out;
    }
    if (["followage", "accountage", "watchtime"].includes(name)) {
      if (l.platform === "twitch" && this.may(`${key} ${l.uid}`, 15, now)) out.ask = { what: name };
      return out;
    }
    // everybody may make their own last messages disappear; mods and the streamer can't be timed out
    if (name === "vanish" || name === "v") { if (l.rank < 2 && l.platform !== "youtube") { out.remove = true; out.timeout = 1; } return out; }
    if (!mod || !MOD_WORDS.includes(name)) return out;
    if (name === "setgame" || name === "settitle") { if (l.platform === "twitch" && args) out.ask = { what: name, text: args.slice(0, 140) }; return out; }
    if (name === "so") { if (first) say(`Go check out ${first}: ${page(l.platform, first)}`); return out; }
    if (name === "permit") {
      if (first) { this.permits.set(`${l.platform} ${first.toLowerCase()}`, now); say(`@${first}: you can post a link in the next 60 seconds`); }
      return out;
    }
    const n = nameOf(args.split(" ")[0]), t = args.split(" ").slice(1).join(" ").trim(), at = s.commands.findIndex((x) => x.name === n);
    const change = (commands, answer) => { out.settings = clean({ ...s, v: s.v + 1, commands }); say(answer); };
    if (!n) say(`Like this: !${name} !discord your text`);
    else if (name === "delcom") at < 0 ? say(`There is no command ${n}`) : change(s.commands.filter((_, i) => i !== at), `Command ${n} is gone`);
    else if (!t) say(`Like this: !${name} !${n} your text`);
    else if (at >= 0) change(s.commands.map((x, i) => (i === at ? { ...x, text: t } : x)), `Command ${n} is changed`);
    else if (name === "editcom") say(`There is no command ${n}`);
    else if (s.commands.length >= 100) say("100 commands are the most");
    else change([...s.commands, { name: n, text: t, wait: 5, mods: false }], `Command ${n} is added`);
    return out;
  }

  /** The same emote in one message after the other: told when somebody ends it */
  combo(s, l, said, now) {
    const words = said.split(" "), one = words.every((w) => w === words[0]) ? words[0] : "";
    // Twitch says which words are its emotes; those of 7TV and BTTV look like peepoHappy or KEKW
    const emote = one && (l.emotes?.includes(one) || (/^[A-Za-z0-9]{3,25}$/.test(one) && (/[a-z][A-Z]/.test(one) || /^[A-Z]{3,}\d*$/.test(one)))) ? one : "";
    const c = this.combos.get(l.platform) || { emote: "", n: 0 };
    if (emote && emote === c.emote) { c.n++; return ""; }
    this.combos.set(l.platform, { emote, n: emote ? 1 : 0 });
    return s.combo > 1 && c.n >= s.combo && this.may(`${l.platform} combo`, 10, now) ? `${c.n}x ${c.emote} combo` : "";
  }

  /** kind: follow, sub, resub, gift, cheer, raid, live. more: { months, amount, title, game }. Answers the text or "" */
  event(s, platform, kind, user, now, more = {}) {
    const t = s[`${kind}Text`];
    // going live flickers sometimes; following again and again must not fill the chat
    if (!t || !user || !this.may(`${platform} ${kind} ${user}`, { live: 1800, follow: 3600 }[kind] || 60, now)) return "";
    return safe(fill(t, { user, link: page(platform, user), months: more.months ?? "", amount: more.amount ?? "", title: more.title ?? "", game: more.game ?? "" }));
  }
}
