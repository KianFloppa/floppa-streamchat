import test from "node:test";
import assert from "node:assert/strict";
import { Rules, clean, hasLink, shouts, hasWord, howLong } from "../server/rules.js";

const line = (user, text, rank = 0, platform = "twitch") => ({ platform, id: "m", user, uid: "7", text, rank });
const live = { live: true, since: 0, title: "Fun", game: "Chess", name: "Kian" };

test("commands, waiting time, mods only", () => {
  const b = new Rules(), s = clean({ commands: [{ name: "!Discord", text: "Join {user}: discord.gg/x {count}" }, { name: "secret", text: "psst", mods: true }] });
  assert.deepEqual(b.hear(s, line("Ann", "!DISCORD now"), live, { discord: 4 }, 1000).say, ["Join Ann: discord.gg/x 5"]);
  assert.deepEqual(b.hear(s, line("Bob", "!discord"), live, {}, 2000).say, [], "too soon");
  assert.deepEqual(b.hear(s, line("Bob", "!discord", 0, "kick"), live, {}, 2000).say.length, 1, "the other chat has its own waiting time");
  assert.deepEqual(b.hear(s, line("Bob", "!secret"), live, {}, 9000).say, []);
  assert.deepEqual(b.hear(s, line("Mod", "!secret", 2), live, {}, 9000).say, ["psst"]);
  assert.deepEqual(b.hear(s, line("Bob", "!uptime"), live, {}, 3900000).say, ["Live for 1 h 5 min"]);
  assert.deepEqual(b.hear(s, line("Bob", "!commands"), live, {}, 9000).say, ["Commands: !discord !uptime !title !game"]);
});
test("only mods change commands", () => {
  const b = new Rules(), s = clean({});
  assert.equal(b.hear(s, line("Ann", "!addcom !hi Hello {touser}"), live, {}, 0).settings, undefined);
  const r = b.hear(s, line("Mod", "!addcom !hi Hello {touser}", 2), live, {}, 0);
  assert.equal(r.settings.v, 2);
  assert.deepEqual(b.hear(r.settings, line("Ann", "!hi @Bob"), live, {}, 0).say, ["Hello Bob"]);
  assert.equal(b.hear(r.settings, line("Mod", "!delcom hi", 2), live, {}, 0).settings.commands.length, 0);
});
test("nobody can make it do things", () => {
  const b = new Rules(), s = clean({ commands: [{ name: "echo", text: "{args}", wait: 0 }] });
  assert.deepEqual(b.hear(s, line("Ann", "!echo /ban bob"), live, {}, 0).say, ["ban bob"]);
  assert.deepEqual(b.hear(s, line("Ann", "!echo  . /!echo {user}"), live, {}, 0).say, ["echo {user}"]);
  b.wrote("kick", "!echo x", 0);
  assert.deepEqual(b.hear(s, line("Bot", "!echo x", 0, "kick"), live, {}, 100).say, [], "its own message");
  assert.deepEqual(b.hear(s, line("A", "!constructor"), live, {}, 0).say, []);
});
test("filter", () => {
  const b = new Rules(), s = clean({ noLinks: true, noCaps: true, words: ["bad word"], timeout: 60 });
  const gone = (u, t, r) => !!b.hear(s, line(u, t, r), live, {}, 0).remove;
  assert.ok(gone("Ann", "look discord.gg/abc") && gone("Ann", "THIS IS SO MUCH FUN GUYS") && gone("Ann", "a Bad, word!"));
  assert.ok(!gone("Ann", "badword is fine, ok.then 1.5") && !gone("Mod", "discord.gg/abc", 2));
  b.hear(s, line("Mod", "!permit @Ann", 2), live, {}, 0);
  assert.ok(!gone("ann", "discord.gg/abc"));
  assert.ok(hasLink("https://x") && hasLink("(twitch.tv/kian)") && !hasLink("wait...what e.g. Mr.Floppa") && !shouts("LOL OMG") && !hasWord("hi", ["", "!"]));
});
test("thanks once", () => {
  const b = new Rules(), s = clean({ subText: "" });
  assert.equal(b.event(s, "twitch", "sub", "Ann", 0), "");
  assert.equal(b.event(s, "kick", "raid", "Ann", 0), "Thank you for the raid, Ann! Go check them out: kick.com/ann");
  assert.equal(b.event(s, "kick", "raid", "Ann", 5000), "");
});
test("settings from outside stay in their limits", () => {
  const s = clean({ evil: 1, commands: [{ name: "a", text: "x".repeat(900), wait: -5 }, { name: "A", text: "twice" }, null, { name: "", text: "x" }], repeats: [{ text: "r", minutes: 0 }], words: Array(500).fill("w"), timeout: 1e9 });
  assert.deepEqual([s.evil, s.commands.length, s.commands[0].text.length, s.commands[0].wait, s.repeats[0].minutes, s.words.length, s.timeout], [undefined, 1, 400, 0, 5, 200, 86400]);
  assert.equal(howLong(59 * 60000), "59 min");
});
