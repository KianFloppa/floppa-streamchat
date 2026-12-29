//! FloppaBot: commands, repeating messages, a spam filter and thanks for the chats that the user ticked (Settings, FloppaBot).
//! This file only decides; the app reads the chats and sends (app.rs, bot_do). It runs while the app is open and writes with the
//! accounts that are logged in. Off by default.

use crate::model::{Message, Platform, Source};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Command {
    /// without the "!"
    pub name: String,
    pub text: String,
    /// seconds until it answers again in the same chat
    pub wait: u32,
    pub mods_only: bool,
    pub count: u64,
}
impl Default for Command {
    fn default() -> Self {
        Command { name: String::new(), text: String::new(), wait: 5, mods_only: false, count: 0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Repeat {
    pub text: String,
    pub minutes: u32,
}
impl Default for Repeat {
    fn default() -> Self {
        Repeat { text: String::new(), minutes: 15 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotSettings {
    pub on: bool,
    /// where it works; nothing is ever written in a chat that isn't in here
    pub chats: Vec<Source>,
    pub commands: Vec<Command>,
    pub repeats: Vec<Repeat>,
    /// !uptime, !title, !game, !commands, !so, !permit, !addcom, !editcom, !delcom
    pub built_in: bool,
    pub no_links: bool,
    pub no_caps: bool,
    pub words: Vec<String>,
    /// seconds; 0 only deletes the message
    pub timeout: u32,
    pub thank_subs: bool,
    pub thank_raids: bool,
}
impl Default for BotSettings {
    fn default() -> Self {
        BotSettings { on: false, chats: vec![], commands: vec![], repeats: vec![], built_in: true, no_links: false, no_caps: false, words: vec![], timeout: 0, thank_subs: true, thank_raids: true }
    }
}

/// What the app has to do
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Say(Source, String),
    Remove { source: Source, message: String, user: String, timeout: u32 },
    /// The commands were changed from the chat: save
    Save,
}

/// What is known about the stream (Twitch), for {title}, {game}, {uptime}
#[derive(Clone, Default)]
pub struct Stream {
    pub title: String,
    pub game: String,
    pub since: Option<chrono::DateTime<chrono::Utc>>,
}

/// One chat line, only what the bot needs
pub struct Line<'a> {
    pub source: &'a Source,
    pub id: &'a str,
    pub user: &'a str,
    pub user_id: &'a str,
    pub text: &'a str,
    pub rank: Rank,
}
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub enum Rank {
    Viewer,
    Vip,
    Mod,
}

pub fn rank(m: &Message) -> Rank {
    m.badges.iter().map(|b| {
        let t = b.tooltip.to_lowercase();
        if matches!(b.label.as_str(), "MOD" | "HOST" | "OWNER") || ["moderator", "lead moderator", "broadcaster"].iter().any(|w| t.starts_with(w)) { Rank::Mod }
        else if b.label == "VIP" || t == "vip" || t == "vip 1" { Rank::Vip }
        else { Rank::Viewer }
    }).fold(Rank::Viewer, |a, b| if b > a { b } else { a })
}

const LONGEST: usize = 450; // Twitch and Kick take 500
const YOUTUBE_LONGEST: usize = 200;
/// Every message costs a part of the 10,000 points that Google gives the app for all its users together
pub const YOUTUBE_A_DAY: u32 = 40;

#[derive(Default)]
pub struct Bot {
    /// what waits to be written, and when the last one was
    queue: VecDeque<(Source, String)>,
    wrote: Option<Instant>,
    /// our own last messages: they come back from the chat and must not start anything
    own: VecDeque<(Instant, String)>,
    used: HashMap<(Source, String), Instant>,
    warned: HashMap<Source, Instant>,
    permits: HashMap<(Source, String), Instant>,
    /// per repeat: when it was last written, and the lines people wrote since
    repeated: HashMap<String, Instant>,
    lines: HashMap<Source, u32>,
    youtube: (String, u32),
    pub stream: Stream,
}

fn squeeze(t: &str) -> String {
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Something that looks like an address: "discord.gg/x", "https://...", "www.x.com". Not "ok.then" or "1.5"
pub fn has_link(text: &str) -> bool {
    const ENDS: [&str; 34] = ["com", "net", "org", "gg", "tv", "io", "me", "de", "co", "uk", "eu", "ru", "xyz", "app", "dev", "info", "shop", "store", "online", "site", "live", "link", "ly", "be", "fr", "nl", "pl", "us", "cc", "to", "top", "club", "pro", "vip"];
    text.split_whitespace().any(|w| {
        let w = w.to_lowercase();
        if w.contains("://") || w.starts_with("www.") { return true }
        let host = w.trim_matches(|c: char| !c.is_alphanumeric()).split(['/', '?', ':']).next().unwrap_or("").to_string();
        let Some((name, end)) = host.rsplit_once('.') else { return false };
        name.len() > 1 && name.chars().any(char::is_alphabetic) && name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '.') && ENDS.contains(&end)
    })
}

/// Mostly capital letters, and long enough to be shouting
pub fn shouts(text: &str) -> bool {
    let (up, all) = text.chars().filter(|c| c.is_alphabetic()).fold((0, 0), |(u, a), c| (u + usize::from(c.is_uppercase()), a + 1));
    all >= 15 && up * 10 >= all * 8
}

fn has_word(text: &str, words: &[String]) -> bool {
    let plain = |t: &str| format!(" {} ", t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    let text = plain(text);
    words.iter().map(|w| plain(w)).any(|w| !w.trim().is_empty() && text.contains(&w))
}

fn how_long(d: chrono::Duration) -> String {
    let m = d.num_minutes().max(0);
    if m >= 60 { format!("{} h {} min", m / 60, m % 60) } else { format!("{m} min") }
}

/// A word for a command's name: "!Discord" -> "discord"
pub fn name_of(t: &str) -> String {
    t.trim().trim_start_matches('!').chars().filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-').collect::<String>().to_lowercase()
}

impl Bot {
    fn say(&mut self, to: &Source, text: &str) {
        // a viewer's words can stand in it: never let them become a command of the platform (/ban, .timeout)
        let text = squeeze(text);
        let text = text.trim_start_matches(['/', '.', '!']);
        let most = if to.platform == Platform::YouTube { YOUTUBE_LONGEST } else { LONGEST };
        let text: String = text.chars().take(most).collect();
        if !text.is_empty() && self.queue.len() < 20 && matches!(to.platform, Platform::Twitch | Platform::Kick | Platform::YouTube) {
            self.queue.push_back((to.clone(), text));
        }
    }

    /// Not more often than every so many seconds
    fn may(&mut self, source: &Source, what: &str, wait: u32, now: Instant) -> bool {
        let key = (source.clone(), what.to_string());
        if self.used.get(&key).is_some_and(|t| now.duration_since(*t) < Duration::from_secs(wait.into())) { return false }
        self.used.insert(key, now);
        true
    }

    fn fill(&self, text: &str, l: &Line, args: &str, count: u64) -> String {
        let to = args.split_whitespace().next().map(|a| a.trim_start_matches('@')).unwrap_or(l.user);
        let up = self.stream.since.map(|s| how_long(chrono::Utc::now() - s)).unwrap_or("not live".into());
        // in one pass, so that what a viewer typed is never filled in itself
        let (mut out, mut rest) = (String::new(), text);
        while let Some(i) = rest.find('{') {
            out.push_str(&rest[..i]);
            rest = &rest[i..];
            let Some(e) = rest.find('}') else { break };
            match &rest[1..e] {
                "user" => out.push_str(l.user),
                "touser" => out.push_str(to),
                "args" => out.push_str(args),
                "channel" => out.push_str(&l.source.label()),
                "count" => out.push_str(&count.to_string()),
                "title" => out.push_str(&self.stream.title),
                "game" => out.push_str(&self.stream.game),
                "uptime" => out.push_str(&up),
                _ => out.push_str(&rest[..=e]),
            }
            rest = &rest[e + 1..];
        }
        out + rest
    }

    pub fn hear(&mut self, s: &mut BotSettings, l: &Line, now: Instant) -> Vec<Do> {
        if !s.on || !s.chats.contains(l.source) || l.text.is_empty() { return vec![] }
        self.own.retain(|(t, _)| now.duration_since(*t) < Duration::from_secs(60));
        let said = squeeze(l.text);
        if self.own.iter().any(|(_, t)| *t == said) { return vec![] }
        *self.lines.entry(l.source.clone()).or_default() += 1;

        // the filter: never for mods and VIPs, and only where a message can be removed
        if l.rank == Rank::Viewer && l.source.platform != Platform::YouTube {
            let allowed = self.permits.get(&(l.source.clone(), l.user.to_lowercase())).is_some_and(|t| now.duration_since(*t) < Duration::from_secs(60));
            let why = if has_word(l.text, &s.words) { Some("that word is not allowed here") }
                else if s.no_links && !allowed && has_link(l.text) { Some("no links please, ask a mod first") }
                else if s.no_caps && shouts(l.text) { Some("please less caps") }
                else { None };
            if let Some(why) = why {
                if self.warned.get(l.source).is_none_or(|t| now.duration_since(*t) > Duration::from_secs(10)) {
                    self.warned.insert(l.source.clone(), now);
                    self.say(l.source, &format!("@{}: {why}", l.user));
                }
                return vec![Do::Remove { source: l.source.clone(), message: l.id.into(), user: l.user_id.into(), timeout: s.timeout }];
            }
        }

        let Some(cmd) = said.strip_prefix('!') else { return vec![] };
        let (name, args) = cmd.split_once(' ').unwrap_or((cmd, ""));
        let (name, is_mod) = (name.to_lowercase(), l.rank == Rank::Mod);
        if let Some(i) = s.commands.iter().position(|c| name_of(&c.name) == name && !c.text.trim().is_empty()) {
            let c = &mut s.commands[i];
            if c.mods_only && !is_mod || !self.may(l.source, &name, if is_mod { 1 } else { c.wait }, now) { return vec![] }
            c.count += 1;
            let text = self.fill(&s.commands[i].text, l, args, s.commands[i].count);
            self.say(l.source, &text);
            return if s.commands[i].text.contains("{count}") { vec![Do::Save] } else { vec![] };
        }
        if !s.built_in { return vec![] }
        let known = ["uptime", "title", "game", "commands"].contains(&name.as_str());
        if known && self.may(l.source, &name, 5, now) {
            let text = match name.as_str() {
                "uptime" if self.stream.since.is_some() => self.fill("Live for {uptime}", l, "", 0),
                "uptime" => "Not live on Twitch right now".into(),
                "title" if !self.stream.title.is_empty() => self.stream.title.clone(),
                "game" if !self.stream.game.is_empty() => self.stream.game.clone(),
                "commands" => {
                    let own = s.commands.iter().filter(|c| !c.mods_only && !c.text.trim().is_empty()).map(|c| format!("!{}", name_of(&c.name)));
                    format!("Commands: {}", own.chain(["!uptime", "!title", "!game"].map(String::from)).collect::<Vec<_>>().join(" "))
                }
                _ => "I only know that while the stream is live on Twitch".into(),
            };
            self.say(l.source, &text);
            return vec![];
        }
        if !is_mod { return vec![] }
        let first = args.split_whitespace().next().unwrap_or("").trim_start_matches('@').to_string();
        match name.as_str() {
            "so" if !first.is_empty() => {
                let site = match l.source.platform { Platform::Kick => "kick.com/", Platform::YouTube => "youtube.com/@", _ => "twitch.tv/" };
                self.say(l.source, &format!("Go check out {first}: {site}{}", first.to_lowercase()));
                vec![]
            }
            "permit" if !first.is_empty() => {
                self.permits.insert((l.source.clone(), first.to_lowercase()), now);
                self.say(l.source, &format!("@{first}: you can post a link in the next 60 seconds"));
                vec![]
            }
            "addcom" | "editcom" | "delcom" => {
                let (n, text) = args.split_once(' ').unwrap_or((args, ""));
                let (n, text) = (name_of(n), text.trim());
                let at = s.commands.iter().position(|c| name_of(&c.name) == n);
                let answer = match (name.as_str(), at) {
                    _ if n.is_empty() => format!("Like this: !{name} !discord your text"),
                    ("delcom", Some(i)) => { s.commands.remove(i); format!("Command {n} is gone") }
                    ("delcom", None) => format!("There is no command {n}"),
                    _ if text.is_empty() => format!("Like this: !{name} !{n} your text"),
                    (_, Some(i)) => { s.commands[i].text = text.into(); format!("Command {n} is changed") }
                    ("addcom", None) => { s.commands.push(Command { name: n.clone(), text: text.into(), ..Default::default() }); format!("Command {n} is added") }
                    _ => format!("There is no command {n}"),
                };
                self.say(l.source, &answer);
                vec![Do::Save]
            }
            _ => vec![],
        }
    }

    /// A sub, gift, raid ... `kind` as the alerts call it
    pub fn event(&mut self, s: &BotSettings, source: &Source, kind: &str, user: &str, now: Instant) {
        if !s.on || !s.chats.contains(source) || user.is_empty() { return }
        // ten gifted subs come as eleven events: one thanks
        if !self.may(source, &format!("{kind} {user}"), 60, now) { return }
        match kind {
            "raid" if s.thank_raids => {
                let site = if source.platform == Platform::Kick { "kick.com/" } else { "twitch.tv/" };
                self.say(source, &format!("Thank you for the raid, {user}! Go check them out: {site}{}", user.to_lowercase()));
            }
            "sub" | "member" if s.thank_subs => self.say(source, &format!("Thank you for the sub, {user}!")),
            "gift" if s.thank_subs => self.say(source, &format!("Thank you for the gifted subs, {user}!")),
            _ => {}
        }
    }

    /// Called again and again: repeating messages, and what waits to be written (one message every 1.5 seconds). `live`: these are live
    pub fn tick(&mut self, s: &BotSettings, live: &[Source], today: &str, now: Instant) -> Vec<Do> {
        if !s.on {
            self.queue.clear();
            return vec![];
        }
        for r in s.repeats.iter().filter(|r| !r.text.trim().is_empty()) {
            let last = *self.repeated.entry(r.text.clone()).or_insert(now);
            if now.duration_since(last) < Duration::from_secs(u64::from(r.minutes.max(1)) * 60) { continue }
            self.repeated.insert(r.text.clone(), now);
            // not to YouTube (too few messages a day), and never into a chat where nobody wrote since the last one
            for c in s.chats.iter().filter(|c| c.platform != Platform::YouTube && live.contains(c)) {
                if self.lines.get(c).is_some_and(|n| *n > 0) {
                    self.lines.insert(c.clone(), 0);
                    let text = r.text.clone();
                    self.say(c, &text);
                }
            }
        }
        if self.wrote.is_some_and(|t| now.duration_since(t) < Duration::from_millis(1500)) { return vec![] }
        while let Some((to, text)) = self.queue.pop_front() {
            if !s.chats.contains(&to) { continue }
            if to.platform == Platform::YouTube {
                if self.youtube.0 != today { self.youtube = (today.into(), 0) }
                if self.youtube.1 >= YOUTUBE_A_DAY { continue }
                self.youtube.1 += 1;
            }
            self.wrote = Some(now);
            self.own.push_back((now, text.clone()));
            return vec![Do::Say(to, text)];
        }
        vec![]
    }

    pub fn waiting(&self) -> bool {
        !self.queue.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn line<'a>(source: &'a Source, user: &'a str, text: &'a str, rank: Rank) -> Line<'a> { Line { source, id: "m1", user, user_id: "7", text, rank } }
    fn all(b: &mut Bot, s: &BotSettings, t: &mut Instant) -> Vec<String> {
        let mut out = vec![];
        for _ in 0..12 {
            *t += Duration::from_secs(2);
            for d in b.tick(s, &s.chats, "today", *t) { if let Do::Say(_, x) = d { out.push(x) } }
        }
        out
    }

    #[test]
    fn commands() {
        let (tw, other) = (Source::twitch("kian"), Source::twitch("somebody"));
        let mut s = BotSettings { on: true, chats: vec![tw.clone()], commands: vec![Command { name: "!Discord".into(), text: "Join {user}: discord.gg/x {count}".into(), ..Default::default() }], ..Default::default() };
        let (mut b, mut t) = (Bot::default(), Instant::now());
        assert!(b.hear(&mut s, &line(&other, "Ann", "!discord", Rank::Mod), t).is_empty());
        assert!(!b.waiting(), "never in a chat that is not ticked");
        b.hear(&mut s, &line(&tw, "Ann", "!DISCORD now", Rank::Viewer), t);
        b.hear(&mut s, &line(&tw, "Bob", "!discord", Rank::Viewer), t); // too soon
        assert_eq!(all(&mut b, &s, &mut t), ["Join Ann: discord.gg/x 1"]);
        // viewers can't change commands, mods can
        b.hear(&mut s, &line(&tw, "Ann", "!addcom !hi Hello {touser}", Rank::Viewer), t);
        assert_eq!(s.commands.len(), 1);
        assert_eq!(b.hear(&mut s, &line(&tw, "Mod", "!addcom !hi Hello {touser}", Rank::Mod), t), [Do::Save]);
        b.hear(&mut s, &line(&tw, "Ann", "!hi @Bob", Rank::Viewer), t);
        assert_eq!(all(&mut b, &s, &mut t), ["Command hi is added", "Hello Bob"]);
        b.hear(&mut s, &line(&tw, "Mod", "!delcom hi", Rank::Mod), t);
        assert_eq!(s.commands.len(), 1);
    }

    #[test]
    fn nobody_can_make_it_do_things() {
        let tw = Source::twitch("kian");
        let mut s = BotSettings { on: true, chats: vec![tw.clone()], commands: vec![Command { name: "echo".into(), text: "{args}".into(), wait: 0, ..Default::default() }], ..Default::default() };
        let (mut b, mut t) = (Bot::default(), Instant::now());
        b.hear(&mut s, &line(&tw, "Ann", "!echo /ban bob", Rank::Viewer), t);
        b.hear(&mut s, &line(&tw, "Ann", "!echo !echo {user}", Rank::Viewer), t);
        assert_eq!(all(&mut b, &s, &mut t), ["ban bob", "echo {user}"]);
        // its own messages come back from the chat and start nothing, though the account is the streamer's
        s.commands[0].text = "hi".into();
        b.hear(&mut s, &line(&tw, "Ann", "!commands", Rank::Viewer), t);
        let said = all(&mut b, &s, &mut t);
        assert!(b.hear(&mut s, &line(&tw, "Kian", &said[0], Rank::Mod), t).is_empty() && !b.waiting());
    }

    #[test]
    fn filter() {
        let (tw, yt) = (Source::twitch("kian"), Source::youtube("@kian"));
        let mut s = BotSettings { on: true, chats: vec![tw.clone(), yt.clone()], no_links: true, no_caps: true, words: vec!["bad word".into()], timeout: 60, ..Default::default() };
        let (mut b, t) = (Bot::default(), Instant::now());
        let gone = |v: Vec<Do>| matches!(&v[..], [Do::Remove { timeout: 60, .. }]);
        assert!(gone(b.hear(&mut s, &line(&tw, "Ann", "look discord.gg/abc", Rank::Viewer), t)));
        assert!(gone(b.hear(&mut s, &line(&tw, "Ann", "THIS IS SO MUCH FUN GUYS", Rank::Viewer), t)));
        assert!(gone(b.hear(&mut s, &line(&tw, "Ann", "a Bad, word!", Rank::Viewer), t)));
        assert!(!gone(b.hear(&mut s, &line(&tw, "Ann", "badword is fine, ok.then 1.5", Rank::Viewer), t)));
        assert!(!gone(b.hear(&mut s, &line(&tw, "Mod", "discord.gg/abc", Rank::Mod), t)) && !gone(b.hear(&mut s, &line(&yt, "Ann", "discord.gg/abc", Rank::Viewer), t)));
        b.hear(&mut s, &line(&tw, "Mod", "!permit @Ann", Rank::Mod), t);
        assert!(!gone(b.hear(&mut s, &line(&tw, "ann", "discord.gg/abc", Rank::Viewer), t)));
        assert!(has_link("https://x") && has_link("(twitch.tv/kian)") && !has_link("wait...what e.g. Mr.Floppa") && !shouts("LOL OMG"));
    }

    #[test]
    fn repeats_only_when_somebody_writes_and_live() {
        let (tw, yt) = (Source::twitch("kian"), Source::youtube("@kian"));
        let mut s = BotSettings { on: true, chats: vec![tw.clone(), yt.clone()], repeats: vec![Repeat { text: "Follow me".into(), minutes: 10 }], ..Default::default() };
        let (mut b, mut t) = (Bot::default(), Instant::now());
        assert!(all(&mut b, &s, &mut t).is_empty());
        t += Duration::from_secs(700);
        assert!(all(&mut b, &s, &mut t).is_empty(), "nobody wrote");
        b.hear(&mut s, &line(&tw, "Ann", "hi", Rank::Viewer), t);
        b.hear(&mut s, &line(&yt, "Ann", "hi", Rank::Viewer), t);
        t += Duration::from_secs(700);
        assert_eq!(all(&mut b, &s, &mut t), ["Follow me"]);
        b.hear(&mut s, &line(&tw, "Ann", "hi", Rank::Viewer), t);
        t += Duration::from_secs(700);
        assert!(b.tick(&s, &[], "today", t).is_empty() && !b.waiting(), "not live");
    }

    #[test]
    fn youtube_has_a_limit() {
        let yt = Source::youtube("@kian");
        let s = BotSettings { on: true, chats: vec![yt.clone()], ..Default::default() };
        let (mut b, mut t, mut n) = (Bot::default(), Instant::now(), 0);
        for i in 0..60 { b.event(&s, &yt, "member", &format!("Ann{i}"), t); b.event(&s, &yt, "member", &format!("Ann{i}"), t); n += all(&mut b, &s, &mut t).len(); }
        assert_eq!(n as u32, YOUTUBE_A_DAY);
    }
}
