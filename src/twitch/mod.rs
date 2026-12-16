//! Twitch chat over IRC (WebSocket). One connection serves every Twitch channel.

pub mod api;
pub mod auth;
pub mod eventsub;
pub mod rewards;

use crate::model::{self, Badge, Elem, Emote, Event, Highlight, Kind, Message, Source};
use crate::store::Store;
use auth::Account;
use egui::Color32;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub enum Cmd {
    Join(String),
    Part(String),
    Send { channel: String, text: String, reply_to: Option<String> },
    Relogin,
}

pub struct Twitch {
    tx: Sender<Cmd>,
}

impl Twitch {
    pub fn start(store: Arc<Store>, events: Sender<Event>, ctx: egui::Context) -> Self {
        let _ = BADGE_STORE.set(store.clone());
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("twitch-irc".into())
            .spawn(move || run(rx, store, events, ctx))
            .expect("spawn twitch thread");
        Twitch { tx }
    }
    pub fn join(&self, ch: &str) {
        let _ = self.tx.send(Cmd::Join(ch.to_string()));
    }
    pub fn part(&self, ch: &str) {
        let _ = self.tx.send(Cmd::Part(ch.to_string()));
    }
    pub fn send(&self, channel: &str, text: &str, reply_to: Option<String>) {
        let _ = self.tx.send(Cmd::Send { channel: channel.into(), text: text.into(), reply_to });
    }
    pub fn relogin(&self) {
        let _ = self.tx.send(Cmd::Relogin);
    }
}

// ---------------------------------------------------------------- IRC parsing

pub struct IrcMsg<'a> {
    pub tags: HashMap<&'a str, String>,
    pub nick: &'a str,
    pub command: &'a str,
    pub params: Vec<&'a str>,
    pub trailing: Option<&'a str>,
}

fn unescape_tag(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut it = v.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('s') => out.push(' '),
                Some(':') => out.push(';'),
                Some('\\') => out.push('\\'),
                Some('r') => out.push('\r'),
                Some('n') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn parse_line(line: &str) -> Option<IrcMsg<'_>> {
    let mut rest = line.trim_end_matches(['\r', '\n']);
    let mut tags = HashMap::new();
    if let Some(r) = rest.strip_prefix('@') {
        let (t, r) = r.split_once(' ')?;
        for kv in t.split(';') {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            tags.insert(k, unescape_tag(v));
        }
        rest = r;
    }
    let mut nick = "";
    if let Some(r) = rest.strip_prefix(':') {
        let (prefix, r) = r.split_once(' ').unwrap_or((r, ""));
        nick = prefix.split('!').next().unwrap_or("");
        rest = r;
    }
    let (head, trailing) = match rest.split_once(" :") {
        Some((h, t)) => (h, Some(t)),
        None => (rest, None),
    };
    let mut parts = head.split(' ').filter(|s| !s.is_empty());
    let command = parts.next()?;
    let mut params: Vec<&str> = parts.collect();
    // The last parameter may come without the ':' when it is a single word
    // ("PRIVMSG #chan gg"); it is the same trailing text either way.
    let trailing = match trailing {
        Some(t) => Some(t),
        None if params.len() >= 2 => params.pop(),
        None => None,
    };
    Some(IrcMsg { tags, nick, command, params, trailing })
}

// ---------------------------------------------------------------- message building

/// The shared store, for looking badges up again while measuring (`lookup_badge`).
static BADGE_STORE: std::sync::OnceLock<Arc<Store>> = std::sync::OnceLock::new();

/// A Twitch badge by "set/version" for a channel: the channel's own badge first (custom sub and bits badges), then
/// Twitch's global one. Used for badges that weren't loaded yet when their message came in.
pub fn lookup_badge(channel: &str, key: &str) -> Option<Badge> {
    let store = BADGE_STORE.get()?;
    if let Some(b) = store.channel_badges.read().unwrap().get(channel).and_then(|m| m.get(key)) {
        return Some(b.clone());
    }
    store.global_badges.read().unwrap().get(key).filter(|b| b.url.is_some()).cloned()
}

fn badges_for(store: &Store, channel: &str, tag: &str) -> Vec<Badge> {
    let mut out = Vec::new();
    if tag.is_empty() {
        return out;
    }
    let chan = store.channel_badges.read().unwrap();
    let chan = chan.get(channel);
    let global = store.global_badges.read().unwrap();
    for b in tag.split(',') {
        let set = b.split('/').next().unwrap_or("");
        if let Some(badge) = chan.and_then(|m| m.get(b)).or_else(|| global.get(b)) {
            out.push(badge.clone());
            continue;
        }
        // Built-in images exist for version 1 of the global badges.
        if let Some(badge) = global.get(&format!("{set}/1")) {
            if set != "subscriber" && set != "bits" {
                out.push(badge.clone());
                continue;
            }
        }
        // Not known yet (the channel's badges load a moment after joining, Twitch's global list needs a login):
        // a placeholder that remembers the badge, so it shows its real image once that has loaded. Without an image
        // only these three show a short text; other unknown badges stay hidden until their image is known.
        let (label, color) = match set {
            "subscriber" | "founder" => ("SUB", Color32::from_rgb(0x82, 0x48, 0xd8)),
            "bits" => ("BITS", Color32::from_rgb(0x9c, 0x5c, 0xd6)),
            "sub-gifter" => ("GIFT", Color32::from_rgb(0x2f, 0x7f, 0x8f)),
            _ => ("", Color32::TRANSPARENT),
        };
        out.push(Badge { key: Some(Arc::from(b)), url: None, label: label.into(), color, tooltip: b.replace('/', " ") });
    }
    out
}

/// Split message text into elements: Twitch emotes by position, then 3rd-party
/// emotes, emoji, links and mentions word by word.
fn build_elems(store: &Store, channel: &str, text: &str, emotes_tag: &str, out: &mut Vec<Elem>) {
    let chars: Vec<char> = text.chars().collect();
    let mut ranges: Vec<(usize, usize, &str)> = Vec::new();
    for part in emotes_tag.split('/').filter(|s| !s.is_empty()) {
        let Some((id, pos)) = part.split_once(':') else { continue };
        for r in pos.split(',') {
            if let Some((a, b)) = r.split_once('-') {
                if let (Ok(a), Ok(b)) = (a.parse::<usize>(), b.parse::<usize>()) {
                    if a <= b && b < chars.len() {
                        ranges.push((a, b, id));
                    }
                }
            }
        }
    }
    ranges.sort_unstable_by_key(|r| r.0);
    let words = |s: &str, out: &mut Vec<Elem>| {
        for w in s.split(' ').filter(|w| !w.is_empty()) {
            if let Some(e) = store.find_emote(channel, w) {
                out.push(Elem::Emote(e));
            } else {
                crate::emoji::push_word(w, out, model::text_elems);
            }
        }
    };
    let mut pos = 0;
    for (a, b, id) in ranges {
        if a < pos {
            continue;
        }
        let before: String = chars[pos..a].iter().collect();
        words(&before, out);
        let name: String = chars[a..=b].iter().collect();
        let emote = Emote {
            name: name.clone(),
            url: Arc::from(format!("https://static-cdn.jtvnw.net/emoticons/v2/{id}/default/dark/{}.0", crate::net::img_scale())),
            size: None,
            scale: crate::net::img_scale() as f32,
            zero_width: false,
            provider: "Twitch",
        };
        store.seen_twitch_emotes.write().unwrap().entry(name).or_insert_with(|| emote.clone());
        out.push(Elem::Emote(emote));
        pos = b + 1;
    }
    let rest: String = chars[pos..].iter().collect();
    words(&rest, out);
}

fn user_message(store: &Store, m: &IrcMsg, channel: &str, text: &str) -> Message {
    let mut msg = Message::new(Source::twitch(channel));
    msg.server_id = m.tags.get("id").cloned().unwrap_or_default();
    msg.user_login = m.tags.get("login").cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| m.nick.to_string());
    msg.user_id = m.tags.get("user-id").cloned().unwrap_or_default();
    msg.display_name = m.tags.get("display-name").cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| msg.user_login.clone());
    // Show "DisplayName (login)" for names in other scripts, like Chatterino.
    if !msg.display_name.eq_ignore_ascii_case(&msg.user_login) && !msg.user_login.is_empty() {
        msg.display_name = format!("{} ({})", msg.display_name, msg.user_login);
    }
    msg.color = m
        .tags
        .get("color")
        .and_then(|c| model::parse_hex_color(c))
        .unwrap_or_else(|| model::default_color(&msg.user_login));
    if let Some(ts) = m.tags.get("tmi-sent-ts").and_then(|t| t.parse::<i64>().ok()) {
        if let chrono::LocalResult::Single(t) = chrono::TimeZone::timestamp_millis_opt(&chrono::Local, ts) {
            msg.time = t;
        }
    }
    msg.badges = badges_for(store, channel, m.tags.get("badges").map(|s| s.as_str()).unwrap_or(""));
    let mut text = text;
    if let Some(t) = text.strip_prefix("\u{1}ACTION ") {
        text = t.trim_end_matches('\u{1}');
        msg.kind = Kind::Action;
    }
    // Chat tools append invisible characters to get around Twitch's duplicate filter.
    let mut body: String = text.chars().filter(|c| !matches!(*c as u32, 0xE0000 | 0x034F | 0x200B | 0x2060 | 0xFEFF)).collect();
    let body_trim = body.trim_end().len();
    body.truncate(body_trim);
    if let (Some(name), Some(parent)) = (m.tags.get("reply-parent-display-name"), m.tags.get("reply-parent-msg-body")) {
        msg.reply = Some((name.clone(), parent.clone()));
        // Twitch puts "@name " in front of replies; the reply line already shows it.
        if let Some(login) = m.tags.get("reply-parent-user-login") {
            let prefix = format!("@{login} ");
            if body.to_lowercase().starts_with(&prefix) && m.tags.get("emotes").is_none_or(|e| e.is_empty()) {
                body = body[prefix.len()..].to_string();
            }
        }
    }
    let emotes_tag = m.tags.get("emotes").map(|s| s.as_str()).unwrap_or("");
    build_elems(store, channel, &body, emotes_tag, &mut msg.elems);
    if msg.kind == Kind::Action {
        let color = msg.color;
        for e in msg.elems.iter_mut() {
            if let Elem::Text(t) = e {
                *e = Elem::Colored(std::mem::take(t), color);
            }
        }
    }
    msg.text = body;
    let own = store.account.read().unwrap().as_ref().is_some_and(|a| a.login == msg.user_login);
    if !own && store.is_highlight(&msg.text) {
        msg.highlight = Highlight::Mention;
    } else if m.tags.get("msg-id").map(|s| s.as_str()) == Some("highlighted-message") {
        msg.highlight = Highlight::Redeemed;
        msg.system_text = Some("Redeemed Highlight My Message".into());
    } else if m.tags.contains_key("custom-reward-id") {
        // Twitch only tells other channels that a reward with a text was redeemed, not which one.
        msg.highlight = Highlight::Redeemed;
        msg.system_text = Some("Redeemed a reward with channel points".into());
    } else if m.tags.get("msg-id").map(|s| s.as_str()) == Some("gigantified-emote-message") {
        msg.system_text = Some("Redeemed Gigantify an Emote".into());
        gigantify(&mut msg);
    } else if m.tags.get("msg-id").map(|s| s.as_str()) == Some("animated-message") {
        let (name, c) = match m.tags.get("animation-id").map(|s| s.as_str()).unwrap_or("") {
            "simmer" => ("Simmer", Color32::from_rgb(0xd0, 0x5a, 0x1e)),
            "rainbow-eclipse" => ("Rainbow Eclipse", Color32::from_rgb(0xc8, 0x3c, 0xc8)),
            "cosmic-abyss" => ("Cosmic Abyss", Color32::from_rgb(0x3c, 0x50, 0xd2)),
            _ => ("a message effect", Color32::from_rgb(0x91, 0x46, 0xff)),
        };
        msg.highlight = Highlight::Paid(c);
        msg.system_text = Some(format!("Redeemed Message Effects: {name}"));
    } else if m.tags.get("first-msg").map(|s| s.as_str()) == Some("1") {
        msg.highlight = Highlight::FirstMessage;
        msg.system_text = Some("First message in this channel".into());
    }
    if let Some(bits) = m.tags.get("bits") {
        msg.system_text = Some(format!("Cheered {bits} bits"));
        msg.highlight = Highlight::Notice;
        if store.twitch_style.load(std::sync::atomic::Ordering::Relaxed) {
            msg.highlight = Highlight::Paid(Color32::from_rgb(0x3b, 0x22, 0x6e));
            cheer_images(store, m.tags.get("room-id").map(|s| s.as_str()).unwrap_or(""), &mut msg);
        }
    }
    msg
}

/// Gigantify an Emote: the last emote of the message three times as big, like on Twitch.
fn gigantify(msg: &mut Message) {
    let Some(em) = msg.elems.iter_mut().rev().find_map(|e| if let Elem::Emote(em) = e { Some(em) } else { None }) else { return };
    if em.url.contains("/emoticons/v2/") {
        if let Some(cut) = em.url.rfind('/') {
            em.url = Arc::from(format!("{}/3.0", &em.url[..cut]));
        }
        em.scale = 1.0;
    }
    em.size = Some(egui::vec2(112.0, 112.0));
}

/// "Cheer100" -> the animated cheer image and "100" in the tier's color (like on Twitch).
fn cheer_images(store: &Store, room: &str, msg: &mut Message) {
    let all = store.cheermotes.read().unwrap();
    let Some(list) = all.get(room) else { return };
    let mut out = Vec::with_capacity(msg.elems.len() + 4);
    for el in msg.elems.drain(..) {
        let found = match &el {
            Elem::Text(w) => {
                let split = w.find(|c: char| c.is_ascii_digit()).filter(|&i| i > 0);
                split.and_then(|i| {
                    let (p, n) = w.split_at(i);
                    let n: u64 = n.parse().ok()?;
                    let (_, tiers) = list.iter().find(|(pre, _)| *pre == p.to_lowercase())?;
                    let tier = tiers.iter().rev().find(|t| t.0 <= n).or(tiers.first())?;
                    Some((w.clone(), n, tier.1.clone(), tier.2))
                })
            }
            _ => None,
        };
        match found {
            Some((name, n, url, color)) => {
                out.push(Elem::Emote(Emote { name, url, size: None, scale: if crate::net::hidpi() { 2.0 } else { 1.0 }, zero_width: false, provider: "Cheer" }));
                out.push(Elem::Glue);
                out.push(Elem::Colored(n.to_string(), color));
            }
            None => out.push(el),
        }
    }
    msg.elems = out;
}

fn send_msg(events: &Sender<Event>, ctx: &egui::Context, msg: Message) {
    if model::has_cjk(&msg.text) {
        let _ = events.send(Event::NeedCjkFont);
    }
    let _ = events.send(Event::Message(Arc::new(msg)));
    crate::images::repaint_on_tick(&ctx);
}

// ---------------------------------------------------------------- connection

type Ws = tungstenite::WebSocket<crate::net::TlsStream>;

fn connect(account: &Option<Account>) -> Result<Ws, String> {
    let tls = crate::net::connect_tls("irc-ws.chat.twitch.tv", 443)?;
    tls.sock.set_read_timeout(Some(Duration::from_secs(15))).ok();
    let (mut ws, _) = tungstenite::client("wss://irc-ws.chat.twitch.tv/", tls).map_err(|e| e.to_string())?;
    ws.get_mut().sock.set_read_timeout(Some(Duration::from_millis(50))).ok();
    let send = |ws: &mut Ws, s: String| ws.send(tungstenite::Message::Text(s.into())).map_err(|e| e.to_string());
    send(&mut ws, "CAP REQ :twitch.tv/tags twitch.tv/commands".into())?;
    match account {
        Some(a) => {
            send(&mut ws, format!("PASS oauth:{}", a.token))?;
            send(&mut ws, format!("NICK {}", a.login))?;
        }
        None => {
            let n: u32 = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()) % 89999 + 10000;
            send(&mut ws, "PASS SCHMOOPIIE".into())?;
            send(&mut ws, format!("NICK justinfan{n}"))?;
        }
    }
    Ok(ws)
}

struct ChanState {
    room_id: String,
    emotes_loaded: bool,
}

fn run(rx: Receiver<Cmd>, store: Arc<Store>, events: Sender<Event>, ctx: egui::Context) {
    let mut channels: HashSet<String> = HashSet::new();
    let mut state: HashMap<String, ChanState> = HashMap::new();
    let mut backoff = 1u64;
    // User state per channel for echoing our own messages.
    let mut own: HashMap<String, (Color32, Vec<Badge>, String)> = HashMap::new();
    'outer: loop {
        let account = store.account.read().unwrap().clone();
        let status = |text: &str, ch: &str| {
            let _ = events.send(Event::Status { source: Source::twitch(ch), text: text.into(), live: false });
        };
        let mut ws = match connect(&account) {
            Ok(ws) => ws,
            Err(e) => {
                for ch in &channels {
                    status(&format!("Disconnected: {e}. Retrying in {backoff}s"), ch);
                }
                ctx.request_repaint();
                // Keep handling commands while waiting.
                let until = Instant::now() + Duration::from_secs(backoff);
                while Instant::now() < until {
                    match rx.recv_timeout(Duration::from_millis(200)) {
                        Ok(Cmd::Join(c)) => {
                            channels.insert(c);
                        }
                        Ok(Cmd::Part(c)) => {
                            channels.remove(&c);
                        }
                        Ok(_) => {}
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                        Err(_) => {}
                    }
                }
                backoff = (backoff * 2).min(30);
                continue;
            }
        };
        let mut pending_joins: Vec<String> = channels.iter().cloned().collect();
        let mut last_rx = Instant::now();
        let mut ping_sent: Option<Instant> = None;
        let my_login = account.as_ref().map(|a| a.login.clone());
        loop {
            // Commands from the UI.
            loop {
                match rx.try_recv() {
                    Ok(Cmd::Join(c)) => {
                        if channels.insert(c.clone()) {
                            pending_joins.push(c);
                        }
                    }
                    Ok(Cmd::Part(c)) => {
                        if channels.remove(&c) {
                            let _ = ws.send(tungstenite::Message::Text(format!("PART #{c}").into()));
                        }
                    }
                    Ok(Cmd::Send { channel, text, reply_to }) => {
                        let Some(login) = &my_login else {
                            let _ = events.send(Event::Message(Arc::new(Message::system(
                                Source::twitch(&channel),
                                "You need to log in to Twitch to send messages (Settings > Accounts).",
                            ))));
                            continue;
                        };
                        let text = text.replace(['\r', '\n'], " ");
                        let line = match &reply_to {
                            Some(id) => format!("@reply-parent-msg-id={id} PRIVMSG #{channel} :{text}"),
                            None => format!("PRIVMSG #{channel} :{text}"),
                        };
                        if ws.send(tungstenite::Message::Text(line.into())).is_ok() && !text.starts_with('/') && !text.starts_with('.') {
                            // Twitch does not echo our own messages: show them locally.
                            let (color, badges, name) = own.get(&channel).cloned().unwrap_or((
                                model::default_color(login),
                                Vec::new(),
                                login.clone(),
                            ));
                            let mut tags = HashMap::new();
                            tags.insert("display-name", name);
                            tags.insert("color", format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b()));
                            let fake = IrcMsg { tags, nick: login, command: "PRIVMSG", params: vec![], trailing: None };
                            let mut msg = user_message(&store, &fake, &channel, &text);
                            msg.badges = badges;
                            // Twitch marks emotes only in other people's messages: mark our own here.
                            {
                                let mine = store.my_emotes.read().unwrap();
                                if !mine.is_empty() {
                                    for el in msg.elems.iter_mut() {
                                        if let Elem::Text(t) = el {
                                            if let Some(e) = mine.get(t.as_str()) {
                                                *el = Elem::Emote(e.clone());
                                            }
                                        }
                                    }
                                }
                            }
                            send_msg(&events, &ctx, msg);
                        }
                    }
                    Ok(Cmd::Relogin) => {
                        let _ = ws.close(None);
                        continue 'outer;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            // Join in batches (Twitch rate limits joins).
            if !pending_joins.is_empty() {
                let batch: Vec<String> = pending_joins.drain(..pending_joins.len().min(10)).collect();
                let list: Vec<String> = batch.iter().map(|c| format!("#{c}")).collect();
                let _ = ws.send(tungstenite::Message::Text(format!("JOIN {}", list.join(",")).into()));
                for c in &batch {
                    status("Joining...", c);
                }
            }
            // Keepalive.
            if last_rx.elapsed() > Duration::from_secs(240) && ping_sent.is_none() {
                let _ = ws.send(tungstenite::Message::Text("PING :tmi.twitch.tv".into()));
                ping_sent = Some(Instant::now());
            }
            if ping_sent.is_some_and(|p| p.elapsed() > Duration::from_secs(15)) {
                break;
            }
            let data = match ws.read() {
                Ok(tungstenite::Message::Text(t)) => t,
                Ok(tungstenite::Message::Close(_)) => break,
                Ok(_) => continue,
                Err(tungstenite::Error::Io(e))
                    if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
                {
                    continue
                }
                Err(_) => break,
            };
            last_rx = Instant::now();
            ping_sent = None;
            for line in data.as_str().split("\r\n").filter(|l| !l.is_empty()) {
                let Some(m) = parse_line(line) else { continue };
                let chan = m.params.first().map(|c| c.trim_start_matches('#').to_string()).unwrap_or_default();
                match m.command {
                    "PING" => {
                        let _ = ws.send(tungstenite::Message::Text(format!("PONG :{}", m.trailing.unwrap_or("tmi.twitch.tv")).into()));
                    }
                    "001" => backoff = 1,
                    "RECONNECT" => break,
                    "PRIVMSG" => {
                        // Your own channel: EventSub already shows the redemption with the reward name and cost.
                        if m.tags.contains_key("custom-reward-id")
                            && store.own_redemptions_live.load(std::sync::atomic::Ordering::Relaxed)
                            && store.account.read().unwrap().as_ref().is_some_and(|a| a.login == chan)
                        {
                            continue;
                        }
                        let msg = user_message(&store, &m, &chan, m.trailing.unwrap_or(""));
                        send_msg(&events, &ctx, msg);
                    }
                    "USERNOTICE" => {
                        let style = store.twitch_style.load(std::sync::atomic::Ordering::Relaxed);
                        let kind = m.tags.get("msg-id").map(|s| s.as_str()).unwrap_or("");
                        // Twitch style: a gift bomb is one line ("X is gifting 50 subs"), not 50 more.
                        if style && kind == "subgift" && m.tags.contains_key("msg-param-community-gift-id") {
                            continue;
                        }
                        let mut msg = user_message(&store, &m, &chan, m.trailing.unwrap_or(""));
                        msg.system_text = m.tags.get("system-msg").cloned();
                        if msg.system_text.is_none() && kind == "announcement" {
                            msg.system_text = Some("Announcement".into());
                        }
                        msg.highlight = Highlight::Notice;
                        if style {
                            msg.highlight = match kind {
                                "sub" | "resub" | "subgift" | "submysterygift" | "giftpaidupgrade" | "primepaidupgrade" => {
                                    Highlight::Paid(Color32::from_rgb(0x2e, 0x1f, 0x52))
                                }
                                "raid" => Highlight::Paid(Color32::from_rgb(0x12, 0x3a, 0x4a)),
                                "announcement" => Highlight::Paid(Color32::from_rgb(0x2a, 0x2a, 0x40)),
                                _ => Highlight::Notice,
                            };
                        }
                        if m.trailing.is_none() {
                            msg.display_name.clear();
                            msg.badges.clear();
                        }
                        send_msg(&events, &ctx, msg);
                    }
                    "CLEARCHAT" => {
                        let source = Source::twitch(&chan);
                        match m.trailing {
                            Some(user) => {
                                let text = match m.tags.get("ban-duration") {
                                    Some(d) => format!("{user} has been timed out for {}.", fmt_duration(d.parse().unwrap_or(0))),
                                    None => format!("{user} has been permanently banned."),
                                };
                                let _ = events.send(Event::ClearUser {
                                    source,
                                    user_id: m.tags.get("target-user-id").cloned().unwrap_or_default(),
                                    text,
                                });
                            }
                            None => {
                                let _ = events.send(Event::ClearChat { source });
                            }
                        }
                        ctx.request_repaint();
                    }
                    "CLEARMSG" => {
                        if let Some(id) = m.tags.get("target-msg-id") {
                            let _ = events.send(Event::Delete { source: Source::twitch(&chan), server_id: id.clone() });
                            ctx.request_repaint();
                        }
                    }
                    "NOTICE" => {
                        let text = m.trailing.unwrap_or("").to_string();
                        if chan == "*" || chan.is_empty() {
                            if text.contains("Login authentication failed") || text.contains("Improperly formatted auth") {
                                let _ = events.send(Event::Toast("Twitch login expired. Please log in again in Settings.".into()));
                                *store.account.write().unwrap() = None;
                                continue 'outer;
                            }
                            for ch in &channels {
                                send_msg(&events, &ctx, Message::system(Source::twitch(ch), text.clone()));
                            }
                        } else {
                            send_msg(&events, &ctx, Message::system(Source::twitch(&chan), text));
                        }
                    }
                    "ROOMSTATE" => {
                        if let Some(room_id) = m.tags.get("room-id") {
                            let st = state.entry(chan.clone()).or_insert(ChanState { room_id: room_id.clone(), emotes_loaded: false });
                            if !st.emotes_loaded {
                                st.emotes_loaded = true;
                                st.room_id = room_id.clone();
                                store.room_ids.write().unwrap().insert(chan.clone(), room_id.clone());
                                let _ = events.send(Event::RoomId { channel: chan.clone(), room_id: room_id.clone() });
                                status("Connected", &chan);
                                let (store, ch, rid, ctx) = (store.clone(), chan.clone(), room_id.clone(), ctx.clone());
                                let ev = events.clone();
                                std::thread::spawn(move || {
                                    if store.account.read().unwrap().is_some() {
                                        api::load_cheermotes(&store, &rid);
                                    }
                                    api::load_channel_emotes(&store, &ch, &rid);
                                    api::load_channel_badges(&store, &ch, &rid);
                                    let _ = ev.send(Event::BadgesLoaded);
                                    if store.load_history.load(std::sync::atomic::Ordering::Relaxed) {
                                        load_history(&store, &ch, &ev);
                                    }
                                    ctx.request_repaint();
                                });
                            }
                        }
                    }
                    "USERSTATE" => {
                        let color = m.tags.get("color").and_then(|c| model::parse_hex_color(c));
                        let badges_tag = m.tags.get("badges").cloned().unwrap_or_default();
                        let badges = badges_for(&store, &chan, &badges_tag);
                        let is_mod = m.tags.get("mod").map(|s| s.as_str()) == Some("1") || badges_tag.contains("broadcaster/");
                        let name = m.tags.get("display-name").cloned().unwrap_or_default();
                        let c = color.unwrap_or_else(|| model::default_color(my_login.as_deref().unwrap_or("")));
                        own.insert(chan.clone(), (c, badges.clone(), name));
                        let _ = events.send(Event::UserState { channel: chan, color, badges, is_mod });
                    }
                    _ => {}
                }
            }
        }
        // Lost connection: reconnect (rejoins all channels).
        for ch in &channels {
            status("Reconnecting...", ch);
            state.remove(ch);
        }
        ctx.request_repaint();
        std::thread::sleep(Duration::from_secs(backoff));
        backoff = (backoff * 2).min(30);
    }
}

/// Recent messages from recent-messages.robotty.de (the service Chatterino uses),
/// loaded after the channel's emotes so they show up in the history too.
fn load_history(store: &Store, channel: &str, events: &Sender<Event>) {
    let url = format!("https://recent-messages.robotty.de/api/v2/recent-messages/{channel}?limit=200");
    let Ok(v) = crate::net::get_json(&url, &[]) else { return };
    let mut msgs = Vec::new();
    for line in v["messages"].as_array().into_iter().flatten().filter_map(|l| l.as_str()) {
        let Some(m) = parse_line(line) else { continue };
        let msg = match m.command {
            "PRIVMSG" => user_message(store, &m, channel, m.trailing.unwrap_or("")),
            "USERNOTICE" => {
                let mut msg = user_message(store, &m, channel, m.trailing.unwrap_or(""));
                msg.system_text = m.tags.get("system-msg").cloned();
                msg.highlight = Highlight::Notice;
                if m.trailing.is_none() {
                    msg.display_name.clear();
                    msg.badges.clear();
                }
                msg
            }
            _ => continue,
        };
        if m.tags.get("rm-deleted").map(|s| s.as_str()) == Some("1") {
            msg.deleted.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        // History never pings.
        let mut msg = msg;
        if msg.highlight == Highlight::Mention {
            msg.highlight = Highlight::None;
        }
        msgs.push(Arc::new(msg));
    }
    if !msgs.is_empty() {
        let _ = events.send(Event::History { source: Source::twitch(channel), msgs });
    }
}

fn fmt_duration(s: u64) -> String {
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        3600..=86399 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86400),
    }
}

#[cfg(test)]
mod parse_tests {
    use super::{parse_line, user_message};
    use crate::model::{Elem, Highlight};
    use crate::store::Store;

    #[test]
    fn channel_points_in_chat() {
        let store = Store::default();
        let m = parse_line("@custom-reward-id=abc;display-name=A :a!a@a.tmi.twitch.tv PRIVMSG #x :hello there").unwrap();
        let msg = user_message(&store, &m, "x", m.trailing.unwrap());
        assert_eq!(msg.highlight, Highlight::Redeemed);
        assert!(msg.system_text.unwrap().contains("channel points"));
        let m = parse_line("@msg-id=gigantified-emote-message;emotes=25:4-8;display-name=A :a!a@a.tmi.twitch.tv PRIVMSG #x :wow Kappa").unwrap();
        let msg = user_message(&store, &m, "x", m.trailing.unwrap());
        let big = msg.elems.iter().find_map(|e| if let Elem::Emote(em) = e { Some(em.clone()) } else { None }).unwrap();
        assert_eq!(big.size, Some(egui::vec2(112.0, 112.0)));
        assert!(big.url.ends_with("/3.0"));
        let m = parse_line("@msg-id=animated-message;animation-id=simmer;display-name=A :a!a@a.tmi.twitch.tv PRIVMSG #x :hot").unwrap();
        let msg = user_message(&store, &m, "x", m.trailing.unwrap());
        assert!(matches!(msg.highlight, Highlight::Paid(_)));
    }

    #[test]
    fn single_word_without_colon() {
        let m = parse_line("@id=1 :a!a@a.tmi.twitch.tv PRIVMSG #kaicenat Kaaaai").unwrap();
        assert_eq!(m.params, vec!["#kaicenat"]);
        assert_eq!(m.trailing, Some("Kaaaai"));
        let m = parse_line(":a!a@a.tmi.twitch.tv PRIVMSG #kaicenat :two words").unwrap();
        assert_eq!(m.trailing, Some("two words"));
        let m = parse_line(":tmi.twitch.tv ROOMSTATE #kaicenat").unwrap();
        assert_eq!(m.params, vec!["#kaicenat"]);
        assert_eq!(m.trailing, None);
    }
}

#[cfg(test)]
mod badge_tests {
    use super::*;

    /// A sub badge that wasn't loaded yet shows "SUB", remembers its key, and finds the channel's real badge once
    /// the channel's badges have loaded (what happened to your own messages right after joining).
    #[test]
    fn late_channel_badges_are_found() {
        let store = Arc::new(Store::default());
        let _ = BADGE_STORE.set(store.clone());
        let b = badges_for(&store, "latechan", "broadcaster/1,subscriber/12,some-new-badge/1");
        assert_eq!(b.len(), 3);
        assert_eq!(b[1].label, "SUB");
        assert_eq!(b[1].key.as_deref(), Some("subscriber/12"));
        // unknown badges get no text (they stay hidden until their image is known)
        assert_eq!(b[2].label, "");
        assert!(lookup_badge("latechan", "subscriber/12").is_none());
        let real = Badge { key: None, url: Some(Arc::from("https://example.com/sub12")), label: String::new(), color: Color32::TRANSPARENT, tooltip: "1-Year Subscriber".into() };
        store.channel_badges.write().unwrap().insert("latechan".into(), HashMap::from([("subscriber/12".to_string(), real)]));
        let found = lookup_badge("latechan", "subscriber/12").expect("found after loading");
        assert_eq!(found.url.as_deref(), Some("https://example.com/sub12"));
        assert!(lookup_badge("otherchan", "subscriber/12").is_none());
    }
}
