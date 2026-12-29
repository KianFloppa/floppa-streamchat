// One object per streamer ("twitch:123"): the settings, the chats that belong to it, and the work in them.
// A second chat (Kick next to Twitch) only keeps the name of its owner, so both share one set of settings.
import { DurableObject } from "cloudflare:workers";
import { Rules, clean, DEFAULTS } from "./rules.js";
import * as P from "./platforms.js";

const MINUTE = 60000, GAP = 1300; // between two messages: Twitch allows 20 in 30 seconds
const midnight = (now) => (Math.floor(now / 86400000) + 1) * 86400000;

export class Channel extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.rules = new Rules();
    this.queue = []; this.seen = new Set(); this.heardNow = 0;
    ctx.blockConcurrencyWhile(async () => {
      const m = await ctx.storage.get(["settings", "chats", "counts", "owner", "repeated", "heard", "day"]);
      this.settings = clean(m.get("settings") || DEFAULTS);
      this.chats = m.get("chats") || {};
      this.counts = m.get("counts") || {};
      this.owner = m.get("owner") || "";
      this.repeated = m.get("repeated") || {};
      this.heard = m.get("heard") || {};
      this.day = m.get("day") || { day: 0, lines: 0 };
    });
  }
  main() { return this.env.MAIN.get(this.env.MAIN.idFromName("main")); }
  save(...keys) { return this.ctx.storage.put(Object.fromEntries(keys.map((k) => [k, this[k]]))); }

  // ---- owner and settings
  whose() { return this.owner; }
  async linkTo(owner) { this.owner = owner; await (owner ? this.save("owner") : this.ctx.storage.delete("owner")); }
  /** What the website shows: never a token */
  view() {
    const chats = Object.fromEntries(Object.entries(this.chats).map(([p, c]) => [p, { name: c.name, on: c.on, live: !!c.stream?.live, problem: c.problem || "", paused: c.paused || 0 }]));
    return { settings: this.settings, counts: this.counts, chats };
  }
  chatIds() { return Object.entries(this.chats).map(([p, c]) => `${p}:${c.id}`); }
  async change(next) {
    if (next?.v !== this.settings.v) return { conflict: true, ...this.view() };
    this.settings = clean({ ...next, v: this.settings.v + 1 });
    for (const n of Object.keys(this.counts)) if (!this.settings.commands.some((c) => c.name === n)) delete this.counts[n];
    await this.save("settings", "counts");
    await this.plan();
    return this.view();
  }
  async takeOver(settings) { if (!this.settings.commands.length && settings) { this.settings = clean(settings); await this.save("settings"); } }

  async put(platform, who, creds) {
    const old = this.chats[platform];
    this.chats[platform] = { ...(old || { on: false }), ...who, ...(creds ? { creds } : {}), problem: "" };
    await this.save("chats");
  }
  async remove(platform) {
    await this.leave(platform);
    delete this.chats[platform];
    await this.save("chats");
  }
  async wipe() {
    for (const p of Object.keys(this.chats)) await this.leave(p);
    await this.ctx.storage.deleteAlarm();
    await this.ctx.storage.deleteAll();
    this.chats = {}; this.counts = {}; this.settings = clean(DEFAULTS); this.owner = ""; this.repeated = {}; this.heard = {};
  }

  // ---- in and out of a chat
  async kickToken(c) {
    if (Date.now() < c.creds.until) return c.creds.token;
    // Kick gives a new refresh token each time and the old one is dead: never ask twice at once
    this.refreshing ??= P.kickRefresh(this.env, c.creds.refresh).then(async (t) => { c.creds = { ...t, refresh: t.refresh || c.creds.refresh }; await this.save("chats"); }).finally(() => { this.refreshing = null; });
    await this.refreshing;
    return c.creds.token;
  }
  async listen(platform, c, onlyChat) {
    if (platform === "kick") return P.kickSubscribe(await this.kickToken(c), onlyChat);
    const { token, bot, hook } = await this.main().twitch();
    if (!bot) throw new P.ApiError(503, "The bot's own Twitch account is not set up yet");
    return P.twitchSubscribe(this.env, token, c.id, bot.id, `${this.env.HOOK}/hook/twitch?c=${encodeURIComponent(this.space)}`, hook, onlyChat);
  }
  async join(platform, space) {
    const c = this.chats[platform];
    if (!c) return { error: "Log in first" };
    this.space = space;
    if (c.on) return this.view();
    if (!(await this.main().mayJoin(`${platform}:${c.id}`))) return { error: "FloppaBot is full right now. Please try again another day." };
    try {
      c.subs = await this.listen(platform, c, false);
      c.on = true; c.problem = ""; c.paused = 0; c.space = space;
      c.stream = await (platform === "kick" ? P.kickStream(await this.kickToken(c), c.id) : P.twitchStream(this.env, (await this.main().twitch()).token, c.id)).catch(() => ({ live: false }));
      await this.save("chats");
    } catch (e) {
      await this.main().left(`${platform}:${c.id}`);
      return { error: e.status === 403 && platform === "twitch" ? "Twitch didn't let the bot in. Log out, log in again, and check that the bot isn't banned in your chat." : `That didn't work: ${e.message}` };
    }
    await this.plan();
    this.ctx.waitUntil(this.say(platform, "Hi, I'm here now! Type !commands to see what I can do."));
    return this.view();
  }
  async quiet(platform, c) {
    if (!c.subs?.length) return;
    try {
      if (platform === "kick") await P.kickUnsubscribe(await this.kickToken(c), c.subs);
      else await P.twitchUnsubscribe(this.env, (await this.main().twitch()).token, c.subs);
    } catch (e) { console.log("unsubscribe", platform, e.message); }
    c.subs = [];
  }
  async leave(platform) {
    const c = this.chats[platform];
    if (!c) return this.view();
    this.queue = this.queue.filter((q) => q.platform !== platform);
    await this.quiet(platform, c);
    c.on = false; c.paused = 0; c.problem = "";
    await this.save("chats");
    await this.main().left(`${platform}:${c.id}`);
    return this.view();
  }
  /** The platform took the permission away */
  async lost(platform, channel) {
    const c = this.chats[platform];
    if (!c || c.id !== channel || !c.on) return;
    await this.leave(platform);
    c.problem = "The permission was taken away. Log in again and press Join.";
    await this.save("chats");
  }

  // ---- what comes in
  /** e: { platform, channel, id, kind: "line" | "thanks" | "stream", ... } */
  async take(e) {
    const c = this.chats[e.platform], now = Date.now();
    if (!c?.on || c.id !== e.channel || this.seen.has(e.id)) return;
    this.seen.add(e.id);
    if (this.seen.size > 300) this.seen.delete(this.seen.values().next().value);
    if (e.kind === "stream") {
      c.stream = { ...c.stream, ...e.stream };
      await this.save("chats");
      return this.plan();
    }
    if (e.kind === "thanks") return this.say(e.platform, this.rules.event(this.settings, e.platform, e.what, e.user, now));
    if (!(await this.count(e.platform, c, now))) return;
    if (!this.heard[e.platform]) { this.heard[e.platform] = true; await this.save("heard"); }
    const r = this.rules.hear(this.settings, e.line, { ...c.stream, name: c.name }, this.counts, now);
    if (r.settings) { this.settings = r.settings; await this.save("settings"); }
    if (r.counted) { this.counts[r.counted] = (this.counts[r.counted] || 0) + 1; await this.save("counts"); }
    if (r.remove) await this.removeLine(e.platform, c, e.line, r.timeout);
    await Promise.all(r.say.map((t) => this.say(e.platform, t)));
  }
  /** Every line costs a part of what the free server may do in a day. Too much: this chat rests until midnight (UTC) */
  async count(platform, c, now) {
    const day = Math.floor(now / 86400000);
    if (this.day.day !== day) this.day = { day, lines: 0 };
    this.day.lines++;
    if (this.day.lines % 250) return true;
    await this.save("day");
    const all = await this.main().count(250);
    if (this.day.lines < Number(this.env.LINES_A_DAY) && all < Number(this.env.LINES_A_DAY_ALL)) return true;
    await this.quiet(platform, c);
    c.paused = midnight(now) + MINUTE;
    await this.save("chats");
    await this.plan();
    return false;
  }
  async removeLine(platform, c, line, seconds) {
    try {
      if (platform === "kick") await P.kickRemove(await this.kickToken(c), c.id, line.id, line.uid, seconds);
      else { const t = await this.main().twitch(); await P.twitchRemove(this.env, t.token, c.id, t.bot.id, line.id, line.uid, seconds); }
      await this.trouble(c, "");
    } catch (e) {
      await this.trouble(c, [401, 403].includes(e.status) && platform === "twitch" ? `The filter can't delete messages yet. Type /mod ${this.env.BOT_LOGIN} in your chat.` : `Deleting a message didn't work: ${e.message}`);
    }
  }
  async trouble(c, text) { if ((c.problem || "") !== text) { c.problem = text; await this.save("chats"); } }

  // ---- writing: one after the other
  say(platform, text) {
    if (!text || this.queue.length >= 10) return;
    this.queue.push({ platform, text });
    return (this.writing ??= this.write().finally(() => { this.writing = null; }));
  }
  async write() {
    while (this.queue.length) {
      const wait = (this.wrote || 0) + GAP - Date.now();
      if (wait > 0) await new Promise((r) => setTimeout(r, wait));
      const q = this.queue.shift(), c = q && this.chats[q.platform];
      if (!c?.on) continue;
      this.wrote = Date.now();
      this.rules.wrote(q.platform, q.text, this.wrote);
      try {
        if (q.platform === "kick") await P.kickSay(await this.kickToken(c), q.text);
        else { const t = await this.main().twitch(); await P.twitchSay(this.env, t.token, c.id, t.bot.id, q.text); }
        if (c.problem?.startsWith("Writing")) await this.trouble(c, "");
      } catch (e) { await this.trouble(c, `Writing in the chat didn't work: ${e.message}${q.platform === "twitch" ? ` Type /mod ${this.env.BOT_LOGIN} in your chat.` : ""}`); }
    }
  }

  // ---- repeating messages, and coming back after a rest
  due(r) { return (this.repeated[r.text] || 0) + r.minutes * MINUTE; }
  async plan() {
    const now = Date.now(), chats = Object.values(this.chats).filter((c) => c.on), times = chats.map((c) => c.paused).filter(Boolean);
    if (chats.some((c) => c.stream?.live && !c.paused) && this.settings.repeats.length) {
      const kept = {};
      for (const r of this.settings.repeats) kept[r.text] = this.repeated[r.text] || now;
      this.repeated = kept;
      await this.save("repeated");
      times.push(Math.max(now + MINUTE, Math.min(...this.settings.repeats.map((r) => this.due(r)))));
    } else if (Object.keys(this.repeated).length) { this.repeated = {}; await this.save("repeated"); }
    if (times.length) await this.ctx.storage.setAlarm(Math.min(...times)); else await this.ctx.storage.deleteAlarm();
  }
  async alarm() {
    const now = Date.now();
    for (const [p, c] of Object.entries(this.chats)) {
      if (!c.on || !c.paused || now < c.paused) continue;
      this.space = c.space;
      try { c.subs = await this.listen(p, c, false); c.paused = 0; } catch (e) { c.problem = `Coming back didn't work: ${e.message}`; c.paused = now + 60 * MINUTE; }
      await this.save("chats");
    }
    const next = this.settings.repeats.filter((r) => this.repeated[r.text] && now >= this.due(r)).sort((a, b) => this.due(a) - this.due(b))[0];
    if (next) {
      this.repeated[next.text] = now;
      await this.save("repeated");
      // only where somebody wrote since the last one, so it never talks to itself
      const where = Object.entries(this.chats).filter(([p, c]) => c.on && !c.paused && c.stream?.live && this.heard[p]).map(([p]) => p);
      for (const p of where) this.heard[p] = false;
      if (where.length) { await this.save("heard"); await Promise.all(where.map((p) => this.say(p, next.text.replace(/^[/.!\s]+/, "")))); }
    }
    await this.plan();
  }
}

/** One object for everybody: the keys it makes itself, Twitch's app token, the bot's account, who takes part */
export class Main extends DurableObject {
  async keys() {
    let k = await this.ctx.storage.get("keys");
    if (!k) {
      const make = () => [...crypto.getRandomValues(new Uint8Array(32))].map((b) => b.toString(16).padStart(2, "0")).join("");
      k = { session: make(), hook: make() };
      await this.ctx.storage.put("keys", k);
    }
    return k;
  }
  async twitch() {
    if (!this.app || Date.now() > this.app.until) {
      this.app = await this.ctx.storage.get("app");
      if (!this.app || Date.now() > this.app.until) { this.app = await P.twitchAppToken(this.env); await this.ctx.storage.put("app", this.app); }
    }
    this.bot ??= await this.ctx.storage.get("bot");
    return { token: this.app.token, bot: this.bot, hook: (await this.keys()).hook };
  }
  async setBot(who) { this.bot = who; await this.ctx.storage.put("bot", who); }
  async botName() { return (await this.ctx.storage.get("bot"))?.name || ""; }
  async mayJoin(chat) {
    const all = await this.ctx.storage.list({ prefix: "in:" });
    if (!all.has(`in:${chat}`) && all.size >= Number(this.env.MOST_CHATS)) return false;
    await this.ctx.storage.put(`in:${chat}`, Date.now());
    return true;
  }
  async left(chat) { await this.ctx.storage.delete(`in:${chat}`); }
  async count(n) {
    const day = Math.floor(Date.now() / 86400000);
    let d = await this.ctx.storage.get("lines");
    if (d?.day !== day) d = { day, n: 0 };
    d.n += n;
    await this.ctx.storage.put("lines", d);
    return d.n;
  }
}
