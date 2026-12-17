//! YouTube live chat reader.
//!
//! Uses the same endpoints as YouTube's own chat popout, so no API key or
//! quota is needed. Give it a channel (@handle, channel URL or UC... id) and it
//! waits until the channel goes live, then follows the chat. A video URL works too.

use crate::model::{self, Badge, Elem, Emote, Event, Highlight, Message, Source};
use crate::net::{self, BROWSER_UA};
use crate::store::Store;
use egui::Color32;
use serde_json::Value;
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

const COOKIE: &str = "SOCS=CAI; CONSENT=YES+1";

pub struct YouTube {
    stop: Arc<AtomicBool>,
}

impl Drop for YouTube {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl YouTube {
    pub fn start(source: Source, store: Arc<Store>, events: Sender<Event>, ctx: egui::Context) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        std::thread::Builder::new()
            .name(format!("youtube-{}", source.name))
            .spawn(move || run(source, store, events, ctx, s))
            .expect("spawn youtube thread");
        YouTube { stop }
    }
}

enum Target {
    Video(String),
    /// URL of the channel's /live page.
    Channel(String),
}

fn parse_target(input: &str) -> Target {
    let s = input.trim();
    let after = |pat: &str| s.split_once(pat).map(|(_, r)| r.chars().take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect::<String>());
    for pat in ["watch?v=", "&v=", "youtu.be/", "/live/", "/shorts/"] {
        if let Some(id) = after(pat) {
            if id.len() == 11 {
                return Target::Video(id);
            }
        }
    }
    let is_id_char = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if s.len() == 11 && s.chars().all(is_id_char) && !s.starts_with("UC") {
        return Target::Video(s.to_string());
    }
    if let Some(i) = s.find("youtube.com/") {
        let path = s[i + 12..].trim_end_matches('/');
        let path = path.split(['?', '#']).next().unwrap_or(path);
        let path = path.trim_end_matches("/live").trim_end_matches("/streams").trim_end_matches("/featured");
        return Target::Channel(format!("https://www.youtube.com/{path}/live"));
    }
    if s.starts_with("UC") && s.len() == 24 {
        return Target::Channel(format!("https://www.youtube.com/channel/{s}/live"));
    }
    let handle = s.trim_start_matches('@');
    Target::Channel(format!("https://www.youtube.com/@{handle}/live"))
}

fn get_page(url: &str) -> Result<String, String> {
    net::get_text(url, &[("User-Agent", BROWSER_UA), ("Cookie", COOKIE), ("Accept-Language", "en-US,en;q=0.9")])
}

/// Parse the JSON object assigned right after `marker` in a page.
fn json_after(html: &str, marker: &str) -> Option<Value> {
    let i = html.find(marker)? + marker.len();
    let rest = html[i..].trim_start_matches([' ', '=']).trim_start();
    serde_json::Deserializer::from_str(rest).into_iter::<Value>().next()?.ok()
}

fn string_after(html: &str, key: &str) -> Option<String> {
    let i = html.find(key)? + key.len();
    let end = html[i..].find('"')?;
    Some(html[i..i + end].to_string())
}

/// Find the current live (or upcoming) video of a channel. Returns (video id, title).
fn find_live(url: &str) -> Result<Option<(String, String)>, String> {
    let html = get_page(url)?;
    let player = json_after(&html, "ytInitialPlayerResponse = ");
    if let Some(p) = &player {
        let d = &p["videoDetails"];
        if let Some(id) = d["videoId"].as_str() {
            let live = d["isLive"].as_bool().unwrap_or(false) || d["isUpcoming"].as_bool().unwrap_or(false);
            if live || d["isLiveContent"].as_bool().unwrap_or(false) {
                return Ok(Some((id.to_string(), d["title"].as_str().unwrap_or_default().to_string())));
            }
        }
    }
    if let Some(c) = string_after(&html, "<link rel=\"canonical\" href=\"https://www.youtube.com/watch?v=") {
        return Ok(Some((c, String::new())));
    }
    // Some page variants have neither: the watch page data still names the current video
    // and marks it live in its view count ("1,234 watching now").
    if let Some(i) = html.find("\"currentVideoEndpoint\":") {
        if html.contains("\"isLive\":true") {
            if let Some(id) = string_after(&html[i..], "\"videoId\":\"").filter(|v| v.len() == 11) {
                return Ok(Some((id, String::new())));
            }
        }
    }
    Ok(None)
}

struct Chat {
    key: Option<String>,
    client_version: String,
    continuation: Option<String>,
}

fn open_chat(video: &str, out: &mut Vec<Value>) -> Result<Chat, String> {
    let html = get_page(&format!("https://www.youtube.com/live_chat?is_popout=1&v={video}"))?;
    let key = string_after(&html, "\"INNERTUBE_API_KEY\":\"");
    let client_version = string_after(&html, "\"INNERTUBE_CLIENT_VERSION\":\"").unwrap_or_else(|| "2.20241210.01.00".into());
    let data = json_after(&html, "window[\"ytInitialData\"] = ")
        .or_else(|| json_after(&html, "var ytInitialData = "))
        .or_else(|| json_after(&html, "ytInitialData\"] = "))
        .ok_or("Live chat is not available for this stream")?;
    let renderer = &data["contents"]["liveChatRenderer"];
    if renderer.is_null() {
        return Err("Live chat is turned off or not available".into());
    }
    if let Some(a) = renderer["actions"].as_array() {
        out.extend(a.iter().cloned());
    }
    Ok(Chat { key, client_version, continuation: continuation(&renderer["continuations"]).map(|c| c.0) })
}

/// (continuation token, wait ms)
fn continuation(conts: &Value) -> Option<(String, u64)> {
    for c in conts.as_array()? {
        for kind in ["invalidationContinuationData", "timedContinuationData", "reloadContinuationData", "liveChatReplayContinuationData"] {
            if let Some(token) = c[kind]["continuation"].as_str() {
                return Some((token.to_string(), c[kind]["timeoutMs"].as_u64().unwrap_or(2000)));
            }
        }
    }
    None
}

fn poll(chat: &Chat, token: &str) -> Result<Value, String> {
    innertube(chat, "live_chat/get_live_chat", serde_json::json!({ "continuation": token }))
}

/// "watching now" count of a live video (the number youtube.com shows under the player).
fn viewers(chat: &Chat, video: &str) -> Option<u64> {
    let v = innertube(chat, "updated_metadata", serde_json::json!({ "videoId": video })).ok()?;
    v["actions"].as_array()?.iter().find_map(|a| {
        let r = &a["updateViewershipAction"]["viewCount"]["videoViewCountRenderer"];
        if r["isLive"].as_bool() != Some(true) {
            return None;
        }
        r["originalViewCount"].as_str()?.parse().ok()
    })
}

fn innertube(chat: &Chat, endpoint: &str, mut body: Value) -> Result<Value, String> {
    let url = match &chat.key {
        Some(k) => format!("https://www.youtube.com/youtubei/v1/{endpoint}?key={k}&prettyPrint=false"),
        None => format!("https://www.youtube.com/youtubei/v1/{endpoint}?prettyPrint=false"),
    };
    body["context"] = serde_json::json!({ "client": { "clientName": "WEB", "clientVersion": chat.client_version, "hl": "en" } });
    let body = body.to_string();
    let mut resp = net::agent()
        .post(&url)
        .header("Content-Type", "application/json")
        .header("User-Agent", BROWSER_UA)
        .header("Cookie", COOKIE)
        .send(body.as_bytes())
        .map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    let text = resp.body_mut().with_config().limit(16 << 20).read_to_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn runs_text(v: &Value) -> String {
    if let Some(s) = v["simpleText"].as_str() {
        return s.to_string();
    }
    v["runs"]
        .as_array()
        .map(|r| r.iter().map(|x| x["text"].as_str().or(x["emoji"]["emojiId"].as_str()).unwrap_or("")).collect())
        .unwrap_or_default()
}

fn thumb(v: &Value) -> Option<String> {
    v["thumbnails"].as_array()?.last()?["url"].as_str().map(|u| if u.starts_with("//") { format!("https:{u}") } else { u.to_string() })
}

fn message_elems(runs: &Value, out: &mut Vec<Elem>, text: &mut String) {
    for r in runs["runs"].as_array().into_iter().flatten() {
        if let Some(t) = r["text"].as_str() {
            text.push_str(t);
            for w in t.split(' ').filter(|w| !w.is_empty()) {
                crate::emoji::push_word(w, out, model::text_elems);
            }
        } else if r["emoji"].is_object() {
            let e = &r["emoji"];
            let id = e["emojiId"].as_str().unwrap_or("");
            if e["isCustomEmoji"].as_bool().unwrap_or(false) {
                let name = e["shortcuts"][0].as_str().unwrap_or(id).to_string();
                text.push_str(&name);
                if let Some(url) = thumb(&e["image"]) {
                    out.push(Elem::Emote(Emote {
                        name,
                        url: Arc::from(url),
                        size: Some(egui::vec2(24.0, 24.0)),
                        scale: 1.0,
                        zero_width: false,
                        provider: "YouTube",
                    }));
                }
            } else {
                text.push_str(id);
                crate::emoji::push_word(id, out, model::text_elems);
            }
        }
    }
}

fn author(r: &Value, msg: &mut Message) {
    let name = runs_text(&r["authorName"]);
    let name = name.trim_start_matches('@').to_string();
    msg.user_login = name.to_lowercase();
    msg.display_name = name;
    msg.user_id = r["authorExternalChannelId"].as_str().unwrap_or_default().to_string();
    msg.color = model::default_color(&msg.user_id);
    if let Some(us) = r["timestampUsec"].as_str().and_then(|t| t.parse::<i64>().ok()) {
        if let chrono::LocalResult::Single(t) = chrono::TimeZone::timestamp_millis_opt(&chrono::Local, us / 1000) {
            msg.time = t;
        }
    }
    for b in r["authorBadges"].as_array().into_iter().flatten() {
        let b = &b["liveChatAuthorBadgeRenderer"];
        let tooltip = b["tooltip"].as_str().unwrap_or_default().to_string();
        if let Some(url) = thumb(&b["customThumbnail"]) {
            msg.badges.push(Badge { key: None, url: Some(Arc::from(url)), label: String::new(), color: Color32::TRANSPARENT, tooltip });
            msg.color = Color32::from_rgb(0x2b, 0xa6, 0x40);
            continue;
        }
        let (label, color) = match b["icon"]["iconType"].as_str().unwrap_or("") {
            "OWNER" => ("OWNER", Color32::from_rgb(0xc9, 0x9a, 0x00)),
            "MODERATOR" => ("MOD", Color32::from_rgb(0x5e, 0x84, 0xf1)),
            "VERIFIED" => ("VERIFIED", Color32::from_rgb(0x60, 0x60, 0x60)),
            _ => continue,
        };
        if label == "OWNER" {
            msg.color = Color32::from_rgb(0xff, 0xd6, 0x00);
        } else if label == "MOD" {
            msg.color = Color32::from_rgb(0x5e, 0x84, 0xf1);
        }
        msg.badges.push(Badge { key: None, url: None, label: label.into(), color, tooltip });
    }
}

fn argb(v: &Value) -> Option<Color32> {
    let n = v.as_u64()? as u32;
    Some(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

fn handle_actions(
    actions: &[Value],
    source: &Source,
    store: &Store,
    events: &Sender<Event>,
    seen: &mut HashSet<String>,
    seen_order: &mut VecDeque<String>,
) -> usize {
    let mut count = 0;
    for a in actions {
        let a = if a["addChatItemAction"].is_object() || a["markChatItemAsDeletedAction"].is_object() { a } else { &a["replayChatItemAction"]["actions"][0] };
        if let Some(id) = a["markChatItemAsDeletedAction"]["targetItemId"].as_str().or(a["removeChatItemAction"]["targetItemId"].as_str()) {
            let _ = events.send(Event::Delete { source: source.clone(), server_id: id.to_string() });
            continue;
        }
        if let Some(ch) = a["markChatItemsByAuthorAsDeletedAction"]["externalChannelId"].as_str() {
            let _ = events.send(Event::ClearUser { source: source.clone(), user_id: ch.to_string(), text: "A user's messages were removed by a moderator.".into() });
            continue;
        }
        let item = &a["addChatItemAction"]["item"];
        let Some((kind, r)) = item.as_object().and_then(|o| o.iter().next()) else { continue };
        let id = r["id"].as_str().unwrap_or_default().to_string();
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        seen_order.push_back(id.clone());
        if seen_order.len() > 5000 {
            if let Some(old) = seen_order.pop_front() {
                seen.remove(&old);
            }
        }
        let mut msg = Message::new(source.clone());
        msg.server_id = id;
        match kind.as_str() {
            "liveChatTextMessageRenderer" => {
                author(r, &mut msg);
                message_elems(&r["message"], &mut msg.elems, &mut msg.text);
            }
            "liveChatPaidMessageRenderer" => {
                author(r, &mut msg);
                message_elems(&r["message"], &mut msg.elems, &mut msg.text);
                msg.system_text = Some(format!("Super Chat {}", runs_text(&r["purchaseAmountText"])));
                msg.highlight = Highlight::Paid(argb(&r["bodyBackgroundColor"]).unwrap_or(Color32::from_rgb(0x1e, 0x88, 0xe5)));
            }
            "liveChatPaidStickerRenderer" => {
                author(r, &mut msg);
                msg.system_text = Some(format!("Super Sticker {}", runs_text(&r["purchaseAmountText"])));
                msg.highlight = Highlight::Paid(argb(&r["backgroundColor"]).unwrap_or(Color32::from_rgb(0x1e, 0x88, 0xe5)));
            }
            "liveChatMembershipItemRenderer" => {
                author(r, &mut msg);
                let header = runs_text(&r["headerSubtext"]);
                let primary = runs_text(&r["headerPrimaryText"]);
                msg.system_text = Some(if primary.is_empty() { header } else { format!("{primary} {header}") });
                message_elems(&r["message"], &mut msg.elems, &mut msg.text);
                msg.highlight = Highlight::Notice;
            }
            "liveChatSponsorshipsGiftPurchaseAnnouncementRenderer" => {
                let h = &r["header"]["liveChatSponsorshipsHeaderRenderer"];
                author(h, &mut msg);
                msg.system_text = Some(runs_text(&h["primaryText"]));
                msg.highlight = Highlight::Notice;
            }
            "liveChatSponsorshipsGiftRedemptionAnnouncementRenderer" => {
                author(r, &mut msg);
                msg.system_text = Some(runs_text(&r["message"]));
                msg.highlight = Highlight::Notice;
            }
            _ => continue,
        }
        if msg.highlight == Highlight::None && store.is_highlight(&msg.text) {
            msg.highlight = Highlight::Mention;
        }
        if model::has_cjk(&msg.text) {
            let _ = events.send(Event::NeedCjkFont);
        }
        let _ = events.send(Event::Message(Arc::new(msg)));
        count += 1;
    }
    count
}

fn sleep_unless(stop: &AtomicBool, d: Duration) -> bool {
    let end = std::time::Instant::now() + d;
    while std::time::Instant::now() < end {
        if stop.load(Ordering::Relaxed) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    stop.load(Ordering::Relaxed)
}

fn run(source: Source, store: Arc<Store>, events: Sender<Event>, ctx: egui::Context, stop: Arc<AtomicBool>) {
    let status = |text: &str, live: bool| {
        let _ = events.send(Event::Status { source: source.clone(), text: text.into(), live });
        ctx.request_repaint();
    };
    let target = parse_target(&source.name);
    let mut seen = HashSet::new();
    let mut seen_order = VecDeque::new();
    let mut last_video = String::new();
    while !stop.load(Ordering::Relaxed) {
        let (video, title) = match &target {
            Target::Video(v) => (v.clone(), String::new()),
            Target::Channel(url) => {
                status("Checking if live...", false);
                match find_live(url) {
                    Ok(Some(v)) => v,
                    Ok(None) => {
                        status("Offline. Checking again every minute.", false);
                        if sleep_unless(&stop, Duration::from_secs(60)) {
                            return;
                        }
                        continue;
                    }
                    Err(e) => {
                        status(&format!("Could not reach YouTube ({e}). Retrying in 30s."), false);
                        if sleep_unless(&stop, Duration::from_secs(30)) {
                            return;
                        }
                        continue;
                    }
                }
            }
        };
        let mut initial = Vec::new();
        let chat = match open_chat(&video, &mut initial) {
            Ok(c) => c,
            Err(e) => {
                status(&format!("{e}. Retrying in 60s."), false);
                if sleep_unless(&stop, Duration::from_secs(60)) {
                    return;
                }
                continue;
            }
        };
        store.yt_live_video.write().unwrap().insert(source.name.clone(), video.clone());
        if video != last_video {
            let label = if title.is_empty() { format!("Live chat connected ({video})") } else { format!("Live: {title}") };
            let _ = events.send(Event::Message(Arc::new(Message::system(source.clone(), label))));
            last_video = video.clone();
        }
        status(if title.is_empty() { "Live" } else { &title }, true);
        handle_actions(&initial, &source, &store, &events, &mut seen, &mut seen_order);
        ctx.request_repaint();
        let mut token = chat.continuation.clone();
        let mut errors = 0;
        let mut last_viewers: Option<std::time::Instant> = None;
        while let Some(t) = token.clone() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            if last_viewers.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
                last_viewers = Some(std::time::Instant::now());
                if let Some(n) = viewers(&chat, &video) {
                    let _ = events.send(Event::Viewers { source: source.clone(), viewers: Some(n) });
                    ctx.request_repaint();
                }
            }
            match poll(&chat, &t) {
                Ok(v) => {
                    errors = 0;
                    let lc = &v["continuationContents"]["liveChatContinuation"];
                    if let Some(a) = lc["actions"].as_array() {
                        if handle_actions(a, &source, &store, &events, &mut seen, &mut seen_order) > 0 {
                            crate::images::repaint_on_tick(&ctx);
                        }
                    }
                    match continuation(&lc["continuations"]) {
                        Some((next, wait)) => {
                            token = Some(next);
                            if sleep_unless(&stop, Duration::from_millis(wait.clamp(1000, 4000))) {
                                return;
                            }
                        }
                        None => token = None,
                    }
                }
                Err(e) => {
                    errors += 1;
                    if errors > 5 {
                        status(&format!("Chat connection lost ({e})"), false);
                        token = None;
                    } else if sleep_unless(&stop, Duration::from_secs(3)) {
                        return;
                    }
                }
            }
        }
        let _ = events.send(Event::Viewers { source: source.clone(), viewers: None });
        let _ = events.send(Event::Message(Arc::new(Message::system(source.clone(), "Stream ended or chat closed."))));
        status("Offline. Checking again every minute.", false);
        if sleep_unless(&stop, Duration::from_secs(30)) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn targets() {
        assert!(matches!(parse_target("@KianFloppa"), Target::Channel(u) if u == "https://www.youtube.com/@KianFloppa/live"));
        assert!(matches!(parse_target("https://www.youtube.com/watch?v=4t4AQ15yj1M"), Target::Video(v) if v == "4t4AQ15yj1M"));
        assert!(matches!(parse_target("https://youtu.be/4t4AQ15yj1M?si=x"), Target::Video(v) if v == "4t4AQ15yj1M"));
        assert!(matches!(parse_target("https://www.youtube.com/@KianFloppa/streams"), Target::Channel(u) if u == "https://www.youtube.com/@KianFloppa/live"));
        assert!(matches!(parse_target("kianfloppa"), Target::Channel(_)));
    }
}
