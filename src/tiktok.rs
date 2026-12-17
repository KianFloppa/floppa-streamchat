//! TikTok LIVE chat reader (read-only) through Euler Stream.
//!
//! TikTok has no public chat API and its own feed needs signed requests, so the app uses
//! Euler Stream's WebSocket service: wss://ws.eulerstream.com?uniqueId=NAME&apiKey=KEY.
//! It sends JSON frames {"messages":[{"type":"WebcastChatMessage","data":{...}}]} where data is
//! TikTok's own message decoded to JSON. The user brings their own free Euler key (Settings).

use crate::model::{self, Badge, Elem, Emote, Event, Highlight, Message, Source};
use crate::net::{self, USER_AGENT};
use crate::store::Store;
use egui::Color32;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

const HOST: &str = "ws.eulerstream.com";

pub struct TikTok {
    stop: Arc<AtomicBool>,
}

impl Drop for TikTok {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl TikTok {
    pub fn start(source: Source, api_key: String, store: Arc<Store>, events: Sender<Event>, ctx: egui::Context) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        std::thread::Builder::new()
            .name(format!("tiktok-{}", source.name))
            .spawn(move || run(source, api_key.trim().to_string(), store, events, ctx, s))
            .expect("spawn tiktok thread");
        TikTok { stop }
    }
}

fn sleep_unless(stop: &AtomicBool, d: Duration) -> bool {
    let end = Instant::now() + d;
    while Instant::now() < end {
        if stop.load(Ordering::Relaxed) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    stop.load(Ordering::Relaxed)
}

type Ws = tungstenite::WebSocket<net::TlsStream>;

fn connect(user: &str, key: &str) -> Result<Ws, String> {
    let url = format!("wss://{HOST}/?uniqueId={}&apiKey={}", net::urlenc(user), net::urlenc(key));
    let tls = net::connect_tls(HOST, 443)?;
    tls.sock.set_read_timeout(Some(Duration::from_secs(20))).ok();
    let req = tungstenite::http::Request::builder()
        .uri(&url)
        .header("Host", HOST)
        .header("User-Agent", USER_AGENT)
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", tungstenite::handshake::client::generate_key())
        .body(())
        .map_err(|e| e.to_string())?;
    let (ws, _) = tungstenite::client(req, tls).map_err(|e| match e {
        tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r)) => format!("HTTP {}", r.status()),
        e => e.to_string(),
    })?;
    ws.get_ref().sock.set_read_timeout(Some(Duration::from_millis(250))).ok();
    Ok(ws)
}

/// TikTok's own answer to "is @name live right now" (the same check the TikTok LIVE page makes): Some(true) live,
/// Some(false) not live (status 4 = ended), None when TikTok didn't answer.
fn tiktok_live(name: &str) -> Option<bool> {
    let url = format!(
        "https://www.tiktok.com/api-live/user/room/?aid=1988&app_name=tiktok_web&device_platform=web_pc&sourceType=54&uniqueId={}",
        net::urlenc(name)
    );
    let mut r = net::agent()
        .get(&url)
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .header("Accept", "application/json")
        .call()
        .ok()?;
    if r.status().as_u16() != 200 {
        return None;
    }
    let v: Value = r.body_mut().read_json().ok()?;
    let st = v["data"]["liveRoom"]["status"].as_u64().or_else(|| v["data"]["user"]["status"].as_u64())?;
    Some(st == 2)
}

/// What a close code from Euler means, and how long to wait before trying again (None = stop).
fn close_reason(code: u16, reason: &str) -> (String, Option<u64>) {
    match code {
        4404 => ("Offline (connects when the stream starts)".into(), Some(60)),
        4005 => ("Stream ended".into(), Some(60)),
        4401 => ("Euler Stream key not accepted. Check Settings, TikTok & Instagram.".into(), None),
        4403 => ("Your Euler Stream plan does not allow this.".into(), None),
        4400 => (format!("Euler Stream refused the request: {reason}"), None),
        4429 => ("Too many TikTok chats open for your Euler Stream plan. Retrying.".into(), Some(120)),
        4555 => ("Reconnecting...".into(), Some(1)),
        _ if reason.is_empty() => (format!("Disconnected ({code}). Retrying."), Some(10)),
        _ => (format!("{reason}. Retrying."), Some(10)),
    }
}

fn run(source: Source, key: String, store: Arc<Store>, events: Sender<Event>, ctx: egui::Context, stop: Arc<AtomicBool>) {
    let status = |text: String, live: bool| {
        let _ = events.send(Event::Status { source: source.clone(), text, live });
        ctx.request_repaint();
    };
    let attention = |need: Option<(String, model::Fix)>| {
        let _ = events.send(Event::Attention { source: source.clone(), need });
        ctx.request_repaint();
    };
    if key.is_empty() {
        status(if cfg!(windows) { "Not connected: needs option 2 (no key) or a free Euler Stream key".into() } else { "Not connected: needs a free Euler Stream key (Settings, TikTok & Instagram)".into() }, false);
        attention(Some(if cfg!(windows) {
            (format!("TikTok @{} is not connected yet. Connect it without a key: the app then reads TikTok's own LIVE page in the background.", source.name), model::Fix::UseTikTokPage)
        } else {
            (format!("TikTok @{} is not connected yet: it needs a free Euler Stream key.", source.name), model::Fix::OpenLive)
        }));
        return;
    }
    let mut announced = false;
    let mut backoff = 5u64;
    // a re-check while known offline keeps saying "Offline": "Checking if live..." every minute flashed the
    // "not connected yet" note above the chat (Kian 2026-12-16)
    let mut known_offline = false;
    while !stop.load(Ordering::Relaxed) {
        if !known_offline {
            status("Checking if live...".into(), false);
        }
        let mut ws = match connect(&source.name, &key) {
            Ok(ws) => {
                attention(None);
                ws
            }
            Err(e) => {
                crate::log::log(format!("tiktok {}: connect failed: {e}", source.name));
                status(format!("Could not reach Euler Stream ({e}). Retrying in {backoff}s."), false);
                if sleep_unless(&stop, Duration::from_secs(backoff)) {
                    return;
                }
                backoff = (backoff * 2).min(120);
                continue;
            }
        };
        let mut live = false;
        let wait;
        let mut last_ping = Instant::now();
        // Euler doesn't always say when a LIVE ends (the socket just goes quiet and the viewer count stays): while
        // live, TikTok itself is asked once a minute; if TikTok doesn't answer, a minute and a half without any
        // message from Euler reconnects (Euler then says whether the LIVE is still on)
        let mut last_frame = Instant::now();
        let mut last_check = Instant::now();
        let ended = |announced: &mut bool| {
            status("Stream ended".into(), false);
            let _ = events.send(Event::Viewers { source: source.clone(), viewers: None });
            let _ = events.send(Event::Message(Arc::new(Message::system(source.clone(), format!("TikTok LIVE ended (@{})", source.name)))));
            crate::log::log(format!("tiktok {}: live ended", source.name));
            *announced = false;
        };
        loop {
            if stop.load(Ordering::Relaxed) {
                let _ = ws.close(None);
                return;
            }
            if last_ping.elapsed() > Duration::from_secs(20) {
                last_ping = Instant::now();
                let _ = ws.send(tungstenite::Message::Ping(Vec::new().into()));
            }
            if live && last_check.elapsed() > Duration::from_secs(60) {
                last_check = Instant::now();
                match tiktok_live(&source.name) {
                    Some(false) => {
                        ended(&mut announced);
                        let _ = ws.close(None);
                        known_offline = true;
                        wait = Some(60);
                        break;
                    }
                    Some(true) => last_frame = Instant::now(),
                    None if last_frame.elapsed() > Duration::from_secs(90) => {
                        crate::log::log(format!("tiktok {}: no message for {}s, reconnecting", source.name, last_frame.elapsed().as_secs()));
                        let _ = ws.close(None);
                        let _ = events.send(Event::Viewers { source: source.clone(), viewers: None });
                        known_offline = false;
                        wait = Some(1);
                        break;
                    }
                    None => {}
                }
            }
            let frame = match ws.read() {
                Ok(tungstenite::Message::Text(t)) => t,
                Ok(tungstenite::Message::Close(c)) => {
                    let (code, reason) = c.map(|c| (u16::from(c.code), c.reason.to_string())).unwrap_or((1000, String::new()));
                    let (text, w) = close_reason(code, &reason);
                    crate::log::log(format!("tiktok {}: closed {code} {reason}", source.name));
                    if w.is_none() {
                        attention(Some((format!("TikTok @{}: {text}", source.name), model::Fix::OpenLive)));
                    }
                    known_offline = code == 4404 || code == 4005;
                    if live && (code == 4404 || code == 4005) {
                        ended(&mut announced);
                    } else {
                        let _ = events.send(Event::Viewers { source: source.clone(), viewers: None });
                        status(text, false);
                    }
                    wait = w;
                    break;
                }
                Ok(_) => continue,
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                Err(e) => {
                    crate::log::log(format!("tiktok {}: read error {e}", source.name));
                    known_offline = false;
                    status("Connection lost. Reconnecting...".into(), false);
                    wait = Some(5);
                    break;
                }
            };
            last_frame = Instant::now();
            let Ok(v) = serde_json::from_str::<Value>(frame.as_str()) else { continue };
            let list: Vec<&Value> = match v.get("messages").and_then(|m| m.as_array()) {
                Some(a) => a.iter().collect(),
                None => vec![&v],
            };
            for m in list {
                let kind = m["type"].as_str().unwrap_or("");
                let data = &m["data"];
                if !live && (kind.contains("Chat") || kind.contains("Member") || kind.contains("RoomUserSeq") || kind == "tiktok.connect") {
                    live = true;
                    backoff = 5;
                    status("Live".into(), true);
                    if !announced {
                        announced = true;
                        let _ = events.send(Event::Message(Arc::new(Message::system(source.clone(), format!("TikTok chat connected (@{})", source.name)))));
                    }
                }
                // action 3 = the LIVE ended (a number or a string, depending on the format)
                if kind.trim_start_matches("Webcast") == "ControlMessage" && live {
                    let a = &data["action"];
                    if a.as_u64() == Some(3) || a.as_str().is_some_and(|x| x == "3" || x.contains("END")) {
                        ended(&mut announced);
                        live = false;
                        last_check = Instant::now();
                        continue;
                    }
                }
                handle(kind, data, &source, &store, &events, &status);
            }
            crate::images::repaint_on_tick(&ctx);
        }
        match wait {
            Some(w) => {
                if sleep_unless(&stop, Duration::from_secs(w)) {
                    return;
                }
            }
            None => return,
        }
    }
}

fn s(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn first_url(img: &Value) -> Option<Arc<str>> {
    img["urlList"].as_array()?.iter().filter_map(|u| u.as_str()).find(|u| u.contains(".webp") || u.contains(".png")).or_else(|| img["urlList"][0].as_str()).map(Arc::from)
}

fn user_fields(msg: &mut Message, user: &Value) {
    msg.user_login = user["displayId"].as_str().or(user["uniqueId"].as_str()).unwrap_or_default().to_string();
    let nick = user["nickname"].as_str().unwrap_or_default().trim();
    msg.display_name = if nick.is_empty() { msg.user_login.clone() } else { nick.to_string() };
    msg.user_id = s(&user["id"]);
    msg.color = model::default_color(&msg.user_login);
}

fn badges(user: &Value, identity: &Value) -> Vec<Badge> {
    let mut out = Vec::new();
    let flag = |k: &str| identity[k].as_bool().unwrap_or(false);
    let mut push = |label: &str, color: Color32, tip: &str| out.push(Badge { key: None, url: None, label: label.into(), color, tooltip: tip.into() });
    if flag("isAnchor") {
        push("HOST", Color32::from_rgb(0xFE, 0x2C, 0x55), "Streamer");
    }
    if flag("isModeratorOfAnchor") {
        push("MOD", Color32::from_rgb(0x2F, 0x9E, 0x44), "Moderator");
    }
    if flag("isSubscriberOfAnchor") {
        push("SUB", Color32::from_rgb(0x6A, 0x4C, 0xC9), "Subscriber");
    }
    // Image badges (level, fan club, team) as TikTok shows them.
    for b in user["badgeList"].as_array().into_iter().flatten().take(3) {
        if let Some(url) = first_url(&b["image"]["image"]) {
            let tip = b["text"]["defaultPattern"].as_str().or(b["str"]["str"].as_str()).unwrap_or("Badge").to_string();
            out.push(Badge { key: None, url: Some(url), label: String::new(), color: Color32::TRANSPARENT, tooltip: tip });
        }
    }
    out
}

fn words(text: &str, out: &mut Vec<Elem>) {
    for w in text.split(' ').filter(|w| !w.is_empty()) {
        crate::emoji::push_word(w, out, model::text_elems);
    }
}

fn chat(source: &Source, store: &Store, d: &Value) -> Message {
    let mut msg = Message::new(source.clone());
    msg.server_id = s(&d["common"]["msgId"]);
    user_fields(&mut msg, &d["user"]);
    msg.badges = badges(&d["user"], &d["userIdentity"]);
    // Euler's JSON names the text "comment" (TikTok's own field name); older docs and other tools say "content"
    // (0.4.12: only "content" was read, so Euler chat showed names with empty messages, Kian 2026-12-14)
    let content = ["comment", "content", "text"].iter().find_map(|k| d[*k].as_str().filter(|t| !t.is_empty())).unwrap_or_default();
    // Subscriber emotes come as images inserted at a character index.
    let mut emotes: Vec<(usize, Emote)> = d["emotes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let idx = s(&e["index"]).parse::<usize>().ok()?;
            let url = first_url(&e["emote"]["image"])?;
            Some((idx, Emote { name: "emote".into(), url, size: Some(egui::vec2(28.0, 28.0)), scale: 1.0, zero_width: false, provider: "TikTok" }))
        })
        .collect();
    emotes.sort_by_key(|e| e.0);
    let chars: Vec<char> = content.chars().collect();
    let mut at = 0;
    for (idx, e) in emotes {
        let idx = idx.min(chars.len());
        words(&chars[at.min(idx)..idx].iter().collect::<String>(), &mut msg.elems);
        msg.elems.push(Elem::Emote(e));
        at = idx;
    }
    words(&chars[at.min(chars.len())..].iter().collect::<String>(), &mut msg.elems);
    msg.text = content.to_string();
    if store.is_highlight(&msg.text) {
        msg.highlight = Highlight::Mention;
    }
    msg
}

/// The live video itself (FLV / HLS pulls from TikTok's video servers): the chat-only page never loads it.
pub fn is_stream_url(uri: &str) -> bool {
    let u = uri.to_ascii_lowercase();
    let path = u.split('?').next().unwrap_or("");
    path.ends_with(".flv") || path.ends_with(".m3u8") || path.ends_with(".ts") || path.ends_with(".mp4") || path.ends_with(".m4s")
        || path.contains("/stage/stream") || (path.contains("pull-") && path.contains("tiktokcdn"))
}

/// A chat line read from TikTok's own LIVE page (option 2, see tiktok_page.rs): only the shown name and the text.
pub fn page_line(source: &Source, store: &Store, is_chat: bool, name: &str, text: &str) -> Option<Message> {
    if name.is_empty() && text.is_empty() {
        return None;
    }
    let mut m = Message::new(source.clone());
    m.user_login = name.to_string();
    m.display_name = if name.is_empty() { "TikTok".to_string() } else { name.to_string() };
    m.color = model::default_color(&m.user_login);
    if is_chat {
        words(text, &mut m.elems);
        m.text = text.to_string();
        if store.is_highlight(&m.text) {
            m.highlight = Highlight::Mention;
        }
    } else {
        m.system_text = Some(format!("{name} {text}").trim().to_string());
        m.highlight = Highlight::Notice;
    }
    Some(m)
}

/// A gift read from TikTok's own LIVE page (option 2): shown like a paid message, in TikTok's pink.
pub fn page_gift(source: &Source, name: &str, text: &str, gift: &str) -> Option<Message> {
    if name.is_empty() && text.is_empty() {
        return None;
    }
    let mut m = Message::new(source.clone());
    m.user_login = name.to_string();
    m.display_name = String::new();
    m.color = model::default_color(&m.user_login);
    let mut line = format!("{name} {text}").trim().to_string();
    if !gift.is_empty() && !line.to_lowercase().contains(&gift.to_lowercase()) {
        line.push_str(&format!(" ({gift})"));
    }
    m.system_text = Some(line);
    m.highlight = Highlight::Paid(egui::Color32::from_rgb(0xFE, 0x2C, 0x55));
    Some(m)
}

fn notice(source: &Source, user: &Value, text: String) -> Message {
    let mut m = Message::new(source.clone());
    user_fields(&mut m, user);
    m.system_text = Some(text);
    m.highlight = Highlight::Notice;
    m
}

fn handle(kind: &str, d: &Value, source: &Source, store: &Store, events: &Sender<Event>, status: &dyn Fn(String, bool)) {
    let send = |m: Message| {
        if model::has_cjk(&m.text) || model::has_cjk(&m.display_name) {
            let _ = events.send(Event::NeedCjkFont);
        }
        let _ = events.send(Event::Message(Arc::new(m)));
    };
    let name = |u: &Value| -> String {
        let n = u["nickname"].as_str().unwrap_or_default();
        if n.is_empty() { u["displayId"].as_str().unwrap_or("Someone").to_string() } else { n.to_string() }
    };
    {
        use std::sync::{Mutex, OnceLock};
        static SEEN: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
        let first = SEEN.get_or_init(|| Mutex::new(Default::default())).lock().map(|mut x| x.insert(kind.to_string())).unwrap_or(false);
        if first {
            let keys: Vec<&str> = d.as_object().map(|o| o.keys().map(|k| k.as_str()).collect()).unwrap_or_default();
            crate::log::log(format!("tiktok euler: first {kind}, fields {}", keys.join(", ")));
        }
    }
    match kind.trim_start_matches("Webcast") {
        "ChatMessage" => send(chat(source, store, d)),
        "GiftMessage" => {
            // the gift's details: "gift" (older format) or "giftDetails" / "extendedGiftInfo" (TikTok's own names)
            let gift = if d["gift"].is_object() { &d["gift"] } else if d["giftDetails"].is_object() { &d["giftDetails"] } else { &d["extendedGiftInfo"] };
            let num = |v: &Value| v.as_u64().or_else(|| v.as_str().and_then(|x| x.parse().ok()));
            let gtype = num(&gift["type"]).or_else(|| num(&gift["giftType"]));
            let end = num(&d["repeatEnd"]).unwrap_or(0) != 0 || d["repeatEnd"] == Value::Bool(true);
            // Streak gifts send one message per step; show only the final one.
            if gtype == Some(1) && !end {
                return;
            }
            let count = s(&d["repeatCount"]).parse::<u64>().unwrap_or(1).max(1);
            let gname = ["name", "giftName"].iter().find_map(|k| gift[*k].as_str().filter(|t| !t.is_empty())).unwrap_or("a gift");
            let diamonds = num(&gift["diamondCount"]).unwrap_or(0) * count;
            let mut text = format!("{} sent {gname}", name(&d["user"]));
            if count > 1 {
                text.push_str(&format!(" x{count}"));
            }
            if diamonds > 0 {
                text.push_str(&format!(" ({diamonds} diamonds)"));
            }
            let mut m = notice(source, &d["user"], text);
            let pic = gift["giftImage"]["giftPictureUrl"].as_str().filter(|u| u.starts_with("https://")).map(Arc::from);
            if let Some(url) = first_url(&gift["image"]).or(pic) {
                m.elems.push(Elem::Emote(Emote { name: gname.into(), url, size: Some(egui::vec2(28.0, 28.0)), scale: 1.0, zero_width: false, provider: "TikTok gift" }));
            }
            send(m);
        }
        "SubNotifyMessage" => {
            let months = s(&d["subMonth"]).parse::<u64>().unwrap_or(1).max(1);
            send(notice(source, &d["user"], format!("{} subscribed ({months} months)", name(&d["user"]))));
        }
        "SocialMessage" => {
            let action = d["common"]["displayText"]["key"].as_str().unwrap_or("");
            if action.contains("follow") {
                send(notice(source, &d["user"], format!("{} followed", name(&d["user"]))));
            }
        }
        "ImDeleteMessage" => {
            for id in d["deleteMsgIds"].as_array().into_iter().flatten() {
                let _ = events.send(Event::Delete { source: source.clone(), server_id: s(id) });
            }
            for id in d["deleteUserIds"].as_array().into_iter().flatten() {
                let _ = events.send(Event::ClearUser { source: source.clone(), user_id: s(id), text: "A moderator removed messages of a user.".into() });
            }
        }
        "RoomUserSeqMessage" => {
            // viewers right now: "total" (TikTok's name) or "viewerCount"; never "totalUser" (everyone who came by)
            let viewers = ["total", "viewerCount", "onlineUserForAnchor"].iter().map(|k| s(&d[*k])).find(|v| !v.is_empty() && v != "0").unwrap_or_default();
            if !viewers.is_empty() && viewers != "0" {
                status(format!("Live: {viewers} {}", if viewers == "1" { "viewer" } else { "viewers" }), true);
                if let Ok(n) = viewers.parse() {
                    let _ = events.send(Event::Viewers { source: source.clone(), viewers: Some(n) });
                }
            }
        }
        // ControlMessage (the LIVE ended) is handled in run, which knows whether it was live
        "room.status" => match d["state"].as_str() {
            Some("offline") | Some("ended") => status("Offline (connects when the stream starts)".into(), false),
            Some("error") => status(format!("TikTok error: {}", d["message"].as_str().unwrap_or("unknown")), false),
            _ => {}
        },
        _ => {}
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn page_gifts() {
        let src = Source { platform: crate::model::Platform::TikTok, name: "x".into() };
        let m = page_gift(&src, "Gifter", "sent Rose x5", "Rose").unwrap();
        assert_eq!(m.system_text.as_deref(), Some("Gifter sent Rose x5"));
        assert!(matches!(m.highlight, Highlight::Paid(_)));
        let m = page_gift(&src, "Gifter", "x3", "Galaxy").unwrap();
        assert_eq!(m.system_text.as_deref(), Some("Gifter x3 (Galaxy)"));
    }

    #[test]
    fn page_lines() {
        let store = Store::default();
        let src = Source::tiktok("@kianfloppa");
        let m = super::page_line(&src, &store, true, "Kyan", "hello there").unwrap();
        assert_eq!((m.display_name.as_str(), m.text.as_str()), ("Kyan", "hello there"));
        let e = super::page_line(&src, &store, false, "Kyan", "followed the host").unwrap();
        assert_eq!(e.system_text.as_deref(), Some("Kyan followed the host"));
        assert!(super::page_line(&src, &store, true, "", "").is_none());
        // the video is refused, the chat and TikTok's scripts are not
        assert!(super::is_stream_url("https://pull-flv-l1.tiktokcdn.com/stage/stream-123_or4.flv?expire=1"));
        assert!(super::is_stream_url("https://pull-hls-f16.tiktokcdn.com/game/stream-1/index.m3u8"));
        assert!(!super::is_stream_url("https://webcast.tiktok.com/webcast/im/fetch/?room_id=1"));
        assert!(!super::is_stream_url("https://sf16-website-login.neutral.ttwstatic.com/obj/x/lib-react.js"));
    }

    use super::*;

    #[test]
    fn parses_euler_frames() {
        let frame = serde_json::json!({"messages": [
            {"type": "WebcastChatMessage", "data": {
                "common": {"msgId": "7449"},
                "user": {"id": "123", "displayId": "floppa_fan", "nickname": "Floppa Fan",
                         "badgeList": [{"image": {"image": {"urlList": ["https://p16.tiktokcdn.com/badge.png"]}}, "text": {"defaultPattern": "Level 12"}}]},
                "userIdentity": {"isModeratorOfAnchor": true},
                "comment": "hello world",
                "emotes": [{"index": "5", "emote": {"emoteId": "1", "image": {"urlList": ["https://p16.tiktokcdn.com/e.webp"]}}}]
            }},
            {"type": "WebcastGiftMessage", "data": {"user": {"displayId": "rich", "nickname": "Rich"}, "repeatCount": "3", "repeatEnd": 1,
                "gift": {"name": "Rose", "diamondCount": 1, "type": 1, "image": {"urlList": ["https://p16.tiktokcdn.com/rose.webp"]}}}},
            {"type": "WebcastGiftMessage", "data": {"user": {"displayId": "rich"}, "repeatCount": "2", "repeatEnd": 0, "gift": {"name": "Rose", "type": 1}}},
            {"type": "WebcastImDeleteMessage", "data": {"deleteMsgIds": ["7449"], "deleteUserIds": []}},
            {"type": "WebcastRoomUserSeqMessage", "data": {"total": "1234"}}
        ]});
        let (tx, rx) = std::sync::mpsc::channel();
        let src = Source::tiktok("@SomeOne");
        assert_eq!(src.name, "someone");
        assert_eq!(Source::tiktok("https://www.tiktok.com/@abc/live").name, "abc");
        let store = Store::default();
        let statuses = std::cell::RefCell::new(Vec::new());
        let status = |t: String, l: bool| statuses.borrow_mut().push((t, l));
        for m in frame["messages"].as_array().unwrap() {
            handle(m["type"].as_str().unwrap(), &m["data"], &src, &store, &tx, &status);
        }
        let evs: Vec<Event> = rx.try_iter().collect();
        let msgs: Vec<_> = evs.iter().filter_map(|e| if let Event::Message(m) = e { Some(m.clone()) } else { None }).collect();
        assert_eq!(msgs.len(), 2, "chat + one final gift");
        let chat = &msgs[0];
        assert_eq!(chat.display_name, "Floppa Fan");
        assert_eq!(chat.user_login, "floppa_fan");
        assert_eq!(chat.badges.len(), 2);
        assert!(matches!(chat.elems[1], Elem::Emote(_)), "emote after 'hello'");
        assert_eq!(chat.server_id, "7449");
        assert_eq!(msgs[1].system_text.as_deref(), Some("Rich sent Rose x3 (3 diamonds)"));
        assert!(evs.iter().any(|e| matches!(e, Event::Delete { server_id, .. } if server_id == "7449")));
        assert_eq!(statuses.borrow().last().unwrap().0, "Live: 1234 viewers");
    }
}

#[cfg(test)]
mod live_check {
    #[test]
    #[ignore]
    fn asks_tiktok() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let r = super::tiktok_live("kianfloppa");
        eprintln!("kianfloppa live: {r:?}");
        assert!(r.is_some());
    }
}
