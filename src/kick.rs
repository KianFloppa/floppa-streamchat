//! Kick chat reader (read-only).
//!
//! Kick's website reads chat from Kick's realtime service (Centrifugo):
//! 1. channel info: GET kick.com/api/v2/channels/{slug} (chatroom id, user id, sub badges, live state)
//! 2. a connection token: POST web.kick.com/api/v1/realtime/auth/connection (no login needed)
//! 3. the socket address: POST web.kick.com/api/v1/realtime/channels/{id}/chat/connection
//! 4. connect, subscribe to "chatrooms.{chatroom}.v2" and read App\Events\* messages.
//! Tokens expire after about 45 minutes; the server then closes the socket and we reconnect.

use crate::model::{self, Badge, Elem, Emote, Event, Highlight, Message, Source};
use crate::net::{self, BROWSER_UA};
use crate::store::Store;
use egui::Color32;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DEFAULT_WS: &str = "wss://realtime.us-east-1.platform.kick.com/connection/websocket";
/// Floppa StreamChat's own Kick relay (relay/kick.js, the Cloudflare worker the web version uses). Kick's website
/// answers some PCs' direct requests with 403 (its bot protection); then the app reads the chat through the relay,
/// which sends Kick's own chat events unchanged. Nothing about the user is sent, only the channel name.
const RELAY_HOST: &str = "floppastreamchat-kick.eggers-kian.workers.dev";

pub struct Kick {
    stop: Arc<AtomicBool>,
}

impl Drop for Kick {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Kick {
    pub fn start(source: Source, store: Arc<Store>, events: Sender<Event>, ctx: egui::Context) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        std::thread::Builder::new()
            .name(format!("kick-{}", source.name))
            .spawn(move || run(source, store, events, ctx, s))
            .expect("spawn kick thread");
        Kick { stop }
    }
}

/// Emote key used in the store, so Kick channels never mix with Twitch channels of the same name.
pub fn store_key(slug: &str) -> String {
    format!("kick:{slug}")
}

struct ChannelInfo {
    channel_id: u64,
    chatroom_id: u64,
    user_id: u64,
    live: bool,
    viewers: u64,
    title: String,
    /// months -> badge image
    sub_badges: Vec<(u64, Arc<str>)>,
}

fn kick_get(url: &str) -> Result<Value, String> {
    net::get_json(url, &[("User-Agent", BROWSER_UA), ("Accept", "application/json")])
}

fn kick_post(path: &str, body: Value) -> Result<Value, String> {
    let mut resp = net::agent()
        .post(&format!("https://web.kick.com/api{path}"))
        .header("User-Agent", BROWSER_UA)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .header("Origin", "https://kick.com")
        .header("Referer", "https://kick.com/")
        .send(body.to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// Kick user id of a channel (for sending through Kick's official chat API, kick_login.rs)
/// Broadcaster ids the chat reader already got (Kick's site or the relay): sending uses them without a request,
/// because Kick's site can refuse this PC (403) and Kick's official channel lookup needs a scope the login hasn't got.
fn known_ids() -> &'static std::sync::Mutex<std::collections::HashMap<String, u64>> {
    static IDS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, u64>>> = std::sync::OnceLock::new();
    IDS.get_or_init(Default::default)
}

fn remember_id(slug: &str, id: u64) {
    if id != 0 {
        known_ids().lock().unwrap_or_else(|e| e.into_inner()).insert(slug.to_lowercase(), id);
    }
}

pub fn known_id(slug: &str) -> Option<u64> {
    known_ids().lock().unwrap_or_else(|e| e.into_inner()).get(&slug.to_lowercase()).copied()
}

pub fn user_id(slug: &str) -> Result<u64, String> {
    if let Some(id) = known_id(slug) {
        return Ok(id);
    }
    let id = channel_info(slug)?.user_id;
    remember_id(slug, id);
    if id == 0 {
        return Err("Kick channel not found".into());
    }
    Ok(id)
}

fn channel_info(slug: &str) -> Result<ChannelInfo, String> {
    let v = kick_get(&format!("https://kick.com/api/v2/channels/{}", net::urlenc(slug)))?;
    let ls = &v["livestream"];
    let mut sub_badges: Vec<(u64, Arc<str>)> = v["subscriber_badges"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| Some((b["months"].as_u64()?, Arc::from(b["badge_image"]["src"].as_str()?))))
        .collect();
    sub_badges.sort_by_key(|b| b.0);
    Ok(ChannelInfo {
        channel_id: v["id"].as_u64().ok_or("channel not found")?,
        chatroom_id: v["chatroom"]["id"].as_u64().ok_or("no chatroom")?,
        user_id: v["user_id"].as_u64().unwrap_or(0),
        live: ls.is_object() && ls["is_live"].as_bool().unwrap_or(true),
        viewers: ls["viewer_count"].as_u64().unwrap_or(0),
        title: ls["session_title"].as_str().unwrap_or_default().to_string(),
        sub_badges,
    })
}

/// 7TV emotes of a Kick channel (7TV supports Kick accounts).
fn load_7tv(store: &Store, slug: &str, user_id: u64) {
    if user_id == 0 {
        return;
    }
    let Ok(v) = net::get_json(&format!("https://7tv.io/v3/users/kick/{user_id}"), &[]) else { return };
    let mut map = HashMap::new();
    for e in v["emote_set"]["emotes"].as_array().into_iter().flatten() {
        let Some(name) = e["name"].as_str() else { continue };
        let host = &e["data"]["host"];
        let Some(base) = host["url"].as_str() else { continue };
        let size = host["files"]
            .as_array()
            .and_then(|f| f.iter().find(|f| f["name"].as_str() == Some("1x.webp")))
            .and_then(|f| Some(egui::vec2(f["width"].as_f64()? as f32, f["height"].as_f64()? as f32)));
        map.insert(
            name.to_string(),
            Emote {
                name: name.to_string(),
                url: Arc::from(format!("https:{base}/{}x.webp", net::img_scale())),
                size,
                scale: net::img_scale() as f32,
                zero_width: e["flags"].as_u64().unwrap_or(0) & 1 == 1,
                provider: "7TV",
            },
        );
    }
    store.channel_emotes.write().unwrap().insert(store_key(slug), map);
}

fn badges(identity: &Value, info: &ChannelInfo) -> Vec<Badge> {
    let mut out = Vec::new();
    for b in identity["badges"].as_array().into_iter().flatten() {
        let kind = b["type"].as_str().unwrap_or("");
        let text = b["text"].as_str().unwrap_or(kind).to_string();
        if kind == "subscriber" {
            let months = b["count"].as_u64().unwrap_or(1);
            if let Some((_, url)) = info.sub_badges.iter().rev().find(|(m, _)| *m <= months) {
                out.push(Badge { key: None, url: Some(url.clone()), label: String::new(), color: Color32::TRANSPARENT, tooltip: format!("Subscriber ({months} months)") });
                continue;
            }
        }
        let (label, color) = match kind {
            "broadcaster" => ("HOST", Color32::from_rgb(0xD9, 0x3A, 0x3A)),
            "moderator" => ("MOD", Color32::from_rgb(0x2F, 0x9E, 0x44)),
            "vip" => ("VIP", Color32::from_rgb(0xC2, 0x3C, 0xB4)),
            "og" => ("OG", Color32::from_rgb(0x3A, 0x7B, 0xD5)),
            "founder" => ("FOUNDER", Color32::from_rgb(0xB0, 0x7D, 0x1A)),
            "subscriber" => ("SUB", Color32::from_rgb(0x2E, 0x8B, 0x57)),
            "sub_gifter" => ("GIFT", Color32::from_rgb(0x6A, 0x4C, 0xC9)),
            "verified" => ("VERIFIED", Color32::from_rgb(0x55, 0x55, 0x55)),
            "staff" => ("STAFF", Color32::from_rgb(0x30, 0x30, 0x30)),
            _ => continue,
        };
        out.push(Badge { key: None, url: None, label: label.into(), color, tooltip: text });
    }
    out
}

/// "[emote:37226:KEKW] hi" -> emote image + words
fn content_elems(store: &Store, slug: &str, content: &str, out: &mut Vec<Elem>) {
    let key = store_key(slug);
    let mut rest = content;
    let words = |s: &str, out: &mut Vec<Elem>| {
        for w in s.split(' ').filter(|w| !w.is_empty()) {
            if let Some(e) = store.find_emote(&key, w) {
                out.push(Elem::Emote(e));
            } else {
                crate::emoji::push_word(w, out, model::text_elems);
            }
        }
    };
    while let Some(i) = rest.find("[emote:") {
        words(&rest[..i], out);
        let after = &rest[i + 7..];
        let Some(end) = after.find(']') else {
            words(&rest[i..], out);
            return;
        };
        let inner = &after[..end];
        let (id, name) = inner.split_once(':').unwrap_or((inner, inner));
        if id.chars().all(|c| c.is_ascii_digit()) && !id.is_empty() {
            out.push(Elem::Emote(Emote {
                name: name.to_string(),
                url: Arc::from(format!("https://files.kick.com/emoticons/{id}/fullsize")),
                size: Some(egui::vec2(28.0, 28.0)),
                scale: 1.0,
                zero_width: false,
                provider: "Kick",
            }));
        } else {
            words(&format!("[emote:{inner}]"), out);
        }
        rest = &after[end + 1..];
    }
    words(rest, out);
}

fn chat_message(store: &Store, source: &Source, info: &ChannelInfo, d: &Value) -> Message {
    let mut msg = Message::new(source.clone());
    msg.server_id = d["id"].as_str().unwrap_or_default().to_string();
    let sender = &d["sender"];
    msg.display_name = sender["username"].as_str().unwrap_or_default().to_string();
    msg.user_login = sender["slug"].as_str().map(String::from).unwrap_or_else(|| msg.display_name.to_lowercase());
    msg.user_id = sender["id"].as_u64().map(|i| i.to_string()).unwrap_or_default();
    msg.color = sender["identity"]["color"]
        .as_str()
        .and_then(model::parse_hex_color)
        .unwrap_or_else(|| model::default_color(&msg.user_login));
    msg.badges = badges(&sender["identity"], info);
    if let Some(t) = d["created_at"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()) {
        msg.time = t.with_timezone(&chrono::Local);
    }
    let content = d["content"].as_str().unwrap_or_default();
    content_elems(store, &source.name, content, &mut msg.elems);
    // Plain text with emote names, for search and copying.
    msg.text = msg
        .elems
        .iter()
        .filter_map(|e| match e {
            Elem::Text(t) | Elem::Colored(t, _) => Some(t.clone()),
            Elem::Link { text, .. } | Elem::Mention { text, .. } => Some(text.clone()),
            Elem::Emote(e) => Some(e.name.clone()),
            Elem::Glue => None,
        })
        .collect::<Vec<_>>()
        .join(" ");
    if d["type"].as_str() == Some("reply") {
        let m = &d["metadata"];
        if let (Some(name), Some(body)) = (m["original_sender"]["username"].as_str(), m["original_message"]["content"].as_str()) {
            msg.reply = Some((name.to_string(), body.to_string()));
        }
    }
    if store.is_highlight(&msg.text) {
        msg.highlight = Highlight::Mention;
    }
    msg
}

fn notice(source: &Source, text: String) -> Message {
    let mut m = Message::new(source.clone());
    m.system_text = Some(text);
    m.highlight = Highlight::Notice;
    m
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

fn connect(url: &str, token: &str, chatroom: u64) -> Result<Ws, String> {
    let host = url.trim_start_matches("wss://").split('/').next().unwrap_or("").to_string();
    let tls = net::connect_tls(&host, 443)?;
    tls.sock.set_read_timeout(Some(Duration::from_secs(15))).ok();
    let req = tungstenite::http::Request::builder()
        .uri(url)
        .header("Host", &host)
        .header("Origin", "https://kick.com")
        .header("User-Agent", BROWSER_UA)
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", tungstenite::handshake::client::generate_key())
        .body(())
        .map_err(|e| e.to_string())?;
    let (mut ws, _) = tungstenite::client(req, tls).map_err(|e| e.to_string())?;
    let send = |ws: &mut Ws, v: Value| ws.send(tungstenite::Message::Text(v.to_string().into())).map_err(|e| e.to_string());
    send(&mut ws, serde_json::json!({"connect": {"token": token, "name": "js"}, "id": 1}))?;
    send(&mut ws, serde_json::json!({"subscribe": {"channel": format!("chatrooms.{chatroom}.v2")}, "id": 2}))?;
    ws.get_mut().sock.set_read_timeout(Some(Duration::from_millis(200))).ok();
    Ok(ws)
}

fn run(source: Source, store: Arc<Store>, events: Sender<Event>, ctx: egui::Context, stop: Arc<AtomicBool>) {
    let status = |text: String, live: bool| {
        let _ = events.send(Event::Status { source: source.clone(), text, live });
        ctx.request_repaint();
    };
    let slug = source.name.clone();
    let mut backoff = 2u64;
    let mut announced = false;
    while !stop.load(Ordering::Relaxed) {
        let info = match channel_info(&slug) {
            Ok(i) => i,
            Err(e) => {
                // Kick blocks this PC's direct requests (usually HTTP 403 from its bot protection): read the chat
                // through Floppa StreamChat's relay instead, for the rest of this session.
                crate::log::log(format!("kick {slug}: channel info failed: {e}; using the relay"));
                run_relay(&source, &store, &events, &ctx, &stop, &mut announced);
                return;
            }
        };
        remember_id(&slug, info.user_id);
        {
            let (store, slug, uid, ctx) = (store.clone(), slug.clone(), info.user_id, ctx.clone());
            std::thread::spawn(move || {
                load_7tv(&store, &slug, uid);
                ctx.request_repaint();
            });
        }
        let client_id = format!("{:x}{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(), std::process::id());
        let token = match kick_post("/v1/realtime/auth/connection", serde_json::json!({"client_id": client_id})) {
            Ok(v) => v["data"]["token"].as_str().unwrap_or_default().to_string(),
            Err(e) => {
                status(format!("Kick chat login failed ({e}). Retrying."), false);
                crate::log::log(format!("kick {slug}: token failed: {e}"));
                if sleep_unless(&stop, Duration::from_secs(backoff)) {
                    return;
                }
                backoff = (backoff * 2).min(60);
                continue;
            }
        };
        let url = kick_post(
            &format!("/v1/realtime/channels/{}/chat/connection", info.channel_id),
            serde_json::json!({"client": {"id": client_id, "type": "web"}, "capabilities": {"accepted_providers": [{"provider": "centrifugo"}]}}),
        )
        .ok()
        .and_then(|v| {
            v["data"]["connections"]
                .as_array()?
                .iter()
                .find(|c| c["provider"].as_str() == Some("centrifugo"))?["credentials"]["url"]
                .as_str()
                .map(String::from)
        })
        .unwrap_or_else(|| DEFAULT_WS.to_string());
        let mut ws = match connect(&url, &token, info.chatroom_id) {
            Ok(ws) => ws,
            Err(e) => {
                status(format!("Kick chat connection failed ({e}). Retrying in {backoff}s."), false);
                crate::log::log(format!("kick {slug}: connect failed: {e}"));
                if sleep_unless(&stop, Duration::from_secs(backoff)) {
                    return;
                }
                backoff = (backoff * 2).min(60);
                continue;
            }
        };
        backoff = 2;
        let send_viewers = |i: &ChannelInfo| {
            let _ = events.send(Event::Viewers { source: source.clone(), viewers: i.live.then_some(i.viewers) });
        };
        let live_text = |i: &ChannelInfo| if i.live { format!("Live: {} {}. {}", i.viewers, if i.viewers == 1 { "viewer" } else { "viewers" }, i.title) } else { "Offline (chat still works)".to_string() };
        status(live_text(&info), info.live);
        send_viewers(&info);
        if !announced {
            let _ = events.send(Event::Message(Arc::new(Message::system(source.clone(), format!("Kick chat connected (#{slug})")))));
            announced = true;
        }
        let mut info = info;
        let mut last_info = Instant::now();
        loop {
            if stop.load(Ordering::Relaxed) {
                let _ = ws.close(None);
                return;
            }
            // Live state and viewer count every 2 minutes.
            if last_info.elapsed() > Duration::from_secs(120) {
                last_info = Instant::now();
                if let Ok(i) = channel_info(&slug) {
                    info.live = i.live;
                    info.viewers = i.viewers;
                    info.title = i.title;
                    status(live_text(&info), info.live);
                    send_viewers(&info);
                }
            }
            let frame = match ws.read() {
                Ok(tungstenite::Message::Text(t)) => t,
                Ok(tungstenite::Message::Close(_)) => break,
                Ok(_) => continue,
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                Err(_) => break,
            };
            for line in frame.as_str().split('\n').filter(|l| !l.trim().is_empty()) {
                if line.trim() == "{}" {
                    // server ping
                    let _ = ws.send(tungstenite::Message::Text("{}".into()));
                    continue;
                }
                let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
                if let Some(err) = v.get("error") {
                    crate::log::log(format!("kick {slug}: server error {err}"));
                    continue;
                }
                let pub_data = &v["push"]["pub"]["data"];
                let Some(ev) = pub_data["event"].as_str() else { continue };
                let data: Value = match &pub_data["data"] {
                    Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
                    other => other.clone(),
                };
                handle(ev, &data, &source, &info, &store, &events);
                crate::images::repaint_on_tick(&ctx);
            }
        }
        status("Reconnecting...".into(), info.live);
        if sleep_unless(&stop, Duration::from_secs(1)) {
            return;
        }
    }
}

fn connect_relay(slug: &str) -> Result<tungstenite::WebSocket<net::TlsStream>, String> {
    let tls = net::connect_tls(RELAY_HOST, 443)?;
    tls.sock.set_read_timeout(Some(Duration::from_secs(15))).ok();
    let req = tungstenite::http::Request::builder()
        .uri(format!("wss://{RELAY_HOST}/kick?channel={}", net::urlenc(slug)))
        .header("Host", RELAY_HOST)
        .header("Origin", "https://floppastreamchat.pages.dev")
        .header("User-Agent", concat!("FloppaStreamChat/", env!("CARGO_PKG_VERSION")))
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", tungstenite::handshake::client::generate_key())
        .body(())
        .map_err(|e| e.to_string())?;
    let (ws, _) = tungstenite::client(req, tls).map_err(|e| e.to_string())?;
    ws.get_ref().sock.set_read_timeout(Some(Duration::from_millis(200))).ok();
    Ok(ws)
}

/// Kick chat through the relay: {"info": {...}} (live state, viewers, title, user id, sub badges),
/// {"ev": "...", "data": {...}} (Kick's chat events as Kick sends them) and {"status": "..."}.
fn run_relay(source: &Source, store: &Arc<Store>, events: &Sender<Event>, ctx: &egui::Context, stop: &AtomicBool, announced: &mut bool) {
    let status = |text: String, live: bool| {
        let _ = events.send(Event::Status { source: source.clone(), text, live });
        ctx.request_repaint();
    };
    let slug = source.name.clone();
    let mut backoff = 2u64;
    let mut seventv_for = 0u64;
    while !stop.load(Ordering::Relaxed) {
        let mut ws = match connect_relay(&slug) {
            Ok(ws) => ws,
            Err(e) => {
                status(format!("Could not reach Kick ({e}). Retrying in {backoff}s."), false);
                crate::log::log(format!("kick {slug}: relay connect failed: {e}"));
                if sleep_unless(stop, Duration::from_secs(backoff)) {
                    return;
                }
                backoff = (backoff * 2).min(60);
                continue;
            }
        };
        let mut info = ChannelInfo { channel_id: 0, chatroom_id: 0, user_id: 0, live: false, viewers: 0, title: String::new(), sub_badges: vec![] };
        let mut got_data = false;
        loop {
            if stop.load(Ordering::Relaxed) {
                let _ = ws.close(None);
                return;
            }
            let frame = match ws.read() {
                Ok(tungstenite::Message::Text(t)) => t,
                Ok(tungstenite::Message::Close(_)) => break,
                Ok(_) => continue,
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                Err(_) => break,
            };
            let Ok(v) = serde_json::from_str::<Value>(frame.as_str()) else { continue };
            if let Some(i) = v.get("info") {
                got_data = true;
                backoff = 2;
                info.live = i["live"].as_bool().unwrap_or(false);
                info.viewers = i["viewers"].as_u64().unwrap_or(0);
                info.title = i["title"].as_str().unwrap_or("").to_string();
                info.user_id = i["user_id"].as_u64().unwrap_or(0);
                remember_id(&slug, info.user_id);
                let mut badges: Vec<(u64, Arc<str>)> = i["sub_badges"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|b| Some((b["months"].as_u64()?, Arc::from(b["src"].as_str()?))))
                    .collect();
                badges.sort_by_key(|b| b.0);
                info.sub_badges = badges;
                let text = if info.live { format!("Live: {} {}. {}", info.viewers, if info.viewers == 1 { "viewer" } else { "viewers" }, info.title) } else { "Offline (chat still works)".to_string() };
                status(text, info.live);
                let _ = events.send(Event::Viewers { source: source.clone(), viewers: info.live.then_some(info.viewers) });
                if info.user_id != 0 && seventv_for != info.user_id {
                    seventv_for = info.user_id;
                    let (store, slug, uid, ctx) = (store.clone(), slug.clone(), info.user_id, ctx.clone());
                    std::thread::spawn(move || {
                        load_7tv(&store, &slug, uid);
                        ctx.request_repaint();
                    });
                }
                if !*announced {
                    let _ = events.send(Event::Message(Arc::new(Message::system(source.clone(), format!("Kick chat connected (#{slug})")))));
                    *announced = true;
                }
            } else if let Some(ev) = v["ev"].as_str() {
                got_data = true;
                handle(ev, &v["data"], source, &info, store, events);
                crate::images::repaint_on_tick(ctx);
            } else if let Some(t) = v["status"].as_str() {
                if t != "Connected" {
                    status(t.to_string(), false);
                }
            }
        }
        status("Reconnecting...".into(), info.live);
        let wait = if got_data { 1 } else { backoff };
        if !got_data {
            backoff = (backoff * 2).min(60);
        }
        if sleep_unless(stop, Duration::from_secs(wait)) {
            return;
        }
    }
}

fn handle(ev: &str, d: &Value, source: &Source, info: &ChannelInfo, store: &Store, events: &Sender<Event>) {
    let send = |m: Message| {
        if model::has_cjk(&m.text) {
            let _ = events.send(Event::NeedCjkFont);
        }
        let _ = events.send(Event::Message(Arc::new(m)));
    };
    match ev.rsplit('\\').next().unwrap_or(ev) {
        "ChatMessageEvent" => {
            if d["type"].as_str() == Some("celebration") {
                return;
            }
            send(chat_message(store, source, info, d));
        }
        "MessageDeletedEvent" => {
            if let Some(id) = d["message"]["id"].as_str() {
                let _ = events.send(Event::Delete { source: source.clone(), server_id: id.to_string() });
            }
        }
        "UserBannedEvent" => {
            let user = d["user"]["username"].as_str().unwrap_or("A user");
            let text = if d["permanent"].as_bool().unwrap_or(false) || d["expires_at"].is_null() {
                format!("{user} has been banned.")
            } else {
                format!("{user} has been timed out.")
            };
            let _ = events.send(Event::ClearUser {
                source: source.clone(),
                user_id: d["user"]["id"].as_u64().map(|i| i.to_string()).unwrap_or_default(),
                text,
            });
        }
        "ChatroomClearEvent" => {
            let _ = events.send(Event::ClearChat { source: source.clone() });
        }
        "SubscriptionEvent" => {
            let user = d["username"].as_str().unwrap_or("Someone");
            let months = d["months"].as_u64().unwrap_or(1);
            send(notice(source, format!("{user} subscribed ({months} months)")));
        }
        "GiftedSubscriptionsEvent" => {
            let gifter = d["gifter_username"].as_str().unwrap_or("Someone");
            let n = d["gifted_usernames"].as_array().map(|a| a.len()).unwrap_or(1);
            send(notice(source, format!("{gifter} gifted {n} subscription{}", if n == 1 { "" } else { "s" })));
        }
        "StreamHostEvent" => {
            let host = d["host_username"].as_str().unwrap_or("Someone");
            let viewers = d["number_viewers"].as_u64().unwrap_or(0);
            send(notice(source, format!("{host} is hosting with {viewers} viewers")));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_emotes() {
        let store = Store::default();
        let mut out = Vec::new();
        content_elems(&store, "x", "hi [emote:37226:KEKW] there", &mut out);
        assert!(matches!(&out[1], Elem::Emote(e) if e.name == "KEKW" && e.url.ends_with("/37226/fullsize")));
        assert_eq!(out.len(), 3);
    }

    /// cargo test live_kick -- --ignored --nocapture  (KICK_CHANNEL=name)
    #[test]
    #[ignore]
    fn live_kick() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let ch = std::env::var("KICK_CHANNEL").unwrap_or_else(|_| "absi".into());
        let (tx, rx) = std::sync::mpsc::channel();
        let k = Kick::start(Source::kick(&ch), Arc::new(Store::default()), tx, egui::Context::default());
        let end = Instant::now() + Duration::from_secs(25);
        let mut chats = 0;
        while Instant::now() < end {
            if let Ok(ev) = rx.recv_timeout(Duration::from_millis(500)) {
                match ev {
                    Event::Status { text, live, .. } => println!("STATUS live={live} {text}"),
                    Event::Message(m) => {
                        chats += 1;
                        if chats <= 8 {
                            println!("MSG [{}] {} badges={} elems={} reply={:?}: {}", m.source.platform.tag(), m.display_name, m.badges.len(), m.elems.len(), m.reply.is_some(), m.text);
                        }
                    }
                    _ => {}
                }
            }
        }
        drop(k);
        println!("total messages: {chats}");
        assert!(chats > 1);
    }
}
#[cfg(test)]
mod socket_test {
    use super::*;
    /// Chat socket only, with a known chatroom id: KICK_CHATROOM=26581095
    #[test]
    #[ignore]
    fn live_kick_socket() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let room: u64 = std::env::var("KICK_CHATROOM").unwrap().parse().unwrap();
        let tok = kick_post("/v1/realtime/auth/connection", serde_json::json!({"client_id": "floppatest1"})).unwrap();
        let tok = tok["data"]["token"].as_str().unwrap().to_string();
        let mut ws = connect(DEFAULT_WS, &tok, room).unwrap();
        let info = ChannelInfo { channel_id: 0, chatroom_id: room, user_id: 0, live: true, viewers: 0, title: String::new(), sub_badges: vec![] };
        let (tx, rx) = std::sync::mpsc::channel();
        let store = Store::default();
        let src = Source::kick("test");
        let end = Instant::now() + Duration::from_secs(15);
        while Instant::now() < end {
            let t = match ws.read() {
                Ok(tungstenite::Message::Text(t)) => t,
                Ok(_) => continue,
                Err(tungstenite::Error::Io(_)) => continue,
                Err(e) => panic!("{e}"),
            };
            for line in t.as_str().split('\n') {
                if line.trim() == "{}" { let _ = ws.send(tungstenite::Message::Text("{}".into())); continue; }
                let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
                let p = &v["push"]["pub"]["data"];
                if let Some(ev) = p["event"].as_str() {
                    let d: Value = serde_json::from_str(p["data"].as_str().unwrap_or("null")).unwrap_or(Value::Null);
                    handle(ev, &d, &src, &info, &store, &tx);
                } else { println!("FRAME {}", &line[..line.len().min(120)]); }
            }
        }
        let mut n = 0;
        while let Ok(Event::Message(m)) = rx.try_recv() {
            n += 1;
            if n <= 8 { println!("MSG {} color={:?} badges={} elems={} reply={}: {}", m.display_name, m.color, m.badges.len(), m.elems.len(), m.reply.is_some(), m.text); }
        }
        println!("total {n}");
        assert!(n > 0);
    }
}
