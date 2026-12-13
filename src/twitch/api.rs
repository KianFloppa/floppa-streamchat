//! Third-party emotes (BTTV, FFZ, 7TV), Twitch badges and Helix calls.

use crate::model::{Badge, Emote};
use crate::net;
use crate::store::Store;
use egui::{Color32, Vec2};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

/// BTTV's zero-width (overlay) emotes.
const BTTV_ZERO_WIDTH: &[&str] = &["SoSnowy", "IceCold", "SantaHat", "TopHat", "ReinDeer", "CandyCane", "cvMask", "cvHazmat"];

fn bttv(v: &Value, out: &mut HashMap<String, Emote>) {
    let Some(arr) = v.as_array() else { return };
    for e in arr {
        let (Some(id), Some(code)) = (e["id"].as_str(), e["code"].as_str()) else { continue };
        out.insert(
            code.to_string(),
            Emote {
                name: code.to_string(),
                url: Arc::from(format!("https://cdn.betterttv.net/emote/{id}/{}x", net::img_scale())),
                size: None,
                scale: net::img_scale() as f32,
                zero_width: BTTV_ZERO_WIDTH.contains(&code),
                provider: "BetterTTV",
            },
        );
    }
}

fn ffz_set(set: &Value, out: &mut HashMap<String, Emote>) {
    let Some(arr) = set["emoticons"].as_array() else { return };
    for e in arr {
        let Some(name) = e["name"].as_str() else { continue };
        let urls = if e["animated"].is_object() { &e["animated"] } else { &e["urls"] };
        let (url, scale) = match (urls["2"].as_str().filter(|_| net::hidpi()), urls["1"].as_str()) {
            (Some(u), _) => (u, 2.0),
            (None, Some(u)) => (u, 1.0),
            _ => continue,
        };
        let url = if url.starts_with("//") { format!("https:{url}") } else { url.to_string() };
        let size = match (e["width"].as_f64(), e["height"].as_f64()) {
            (Some(w), Some(h)) => Some(Vec2::new(w as f32, h as f32)),
            _ => None,
        };
        out.insert(
            name.to_string(),
            Emote { name: name.to_string(), url: Arc::from(url), size, scale, zero_width: false, provider: "FrankerFaceZ" },
        );
    }
}

fn seventv(emotes: &Value, out: &mut HashMap<String, Emote>) {
    let Some(arr) = emotes.as_array() else { return };
    for e in arr {
        let Some(name) = e["name"].as_str() else { continue };
        let host = &e["data"]["host"];
        let Some(base) = host["url"].as_str() else { continue };
        let files = host["files"].as_array();
        let size = files
            .and_then(|f| f.iter().find(|f| f["name"].as_str() == Some("1x.webp")))
            .and_then(|f| Some(Vec2::new(f["width"].as_f64()? as f32, f["height"].as_f64()? as f32)));
        let zero_width = e["flags"].as_u64().unwrap_or(0) & 1 == 1;
        out.insert(
            name.to_string(),
            Emote {
                name: name.to_string(),
                url: Arc::from(format!("https:{base}/{}x.webp", net::img_scale())),
                size,
                scale: net::img_scale() as f32,
                zero_width,
                provider: "7TV",
            },
        );
    }
}

pub fn load_global_emotes(store: &Store) {
    let mut map = HashMap::new();
    if let Ok(v) = net::get_json("https://api.frankerfacez.com/v1/set/global", &[]) {
        if let Some(sets) = v["sets"].as_object() {
            let defaults: Vec<String> = v["default_sets"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x.as_u64().map(|n| n.to_string())).collect())
                .unwrap_or_default();
            for (id, set) in sets {
                if defaults.is_empty() || defaults.contains(id) {
                    ffz_set(set, &mut map);
                }
            }
        }
    }
    if let Ok(v) = net::get_json("https://api.betterttv.net/3/cached/emotes/global", &[]) {
        bttv(&v, &mut map);
    }
    if let Ok(v) = net::get_json("https://7tv.io/v3/emote-sets/global", &[]) {
        seventv(&v["emotes"], &mut map);
    }
    store.global_emotes.write().unwrap().extend(map);
}

pub fn load_channel_emotes(store: &Store, channel: &str, room_id: &str) {
    let mut map = HashMap::new();
    if let Ok(v) = net::get_json(&format!("https://api.frankerfacez.com/v1/room/id/{room_id}"), &[]) {
        if let Some(sets) = v["sets"].as_object() {
            for set in sets.values() {
                ffz_set(set, &mut map);
            }
        }
    }
    if let Ok(v) = net::get_json(&format!("https://api.betterttv.net/3/cached/users/twitch/{room_id}"), &[]) {
        bttv(&v["channelEmotes"], &mut map);
        bttv(&v["sharedEmotes"], &mut map);
    }
    if let Ok(v) = net::get_json(&format!("https://7tv.io/v3/users/twitch/{room_id}"), &[]) {
        seventv(&v["emote_set"]["emotes"], &mut map);
    }
    store.channel_emotes.write().unwrap().insert(channel.to_string(), map);
}

/// Badges that work without logging in.
pub fn builtin_badges(store: &Store) {
    let list = [
        ("broadcaster/1", "5527c58c-fb7d-422d-b71b-f309dcb85cc1", "Broadcaster"),
        ("moderator/1", "3267646d-33f0-4b17-b3df-f923a41db1d0", "Moderator"),
        ("vip/1", "b817aba4-fad8-49e2-b88a-7cc744dfa6ec", "VIP"),
        ("partner/1", "d12a2e27-16f6-41d0-ab77-b780518f00a3", "Verified"),
        ("premium/1", "bbbe0db0-a598-423e-86d0-f9fb98ca1933", "Prime Gaming"),
        ("turbo/1", "bd444ec6-8f34-4bf9-91f4-af1e3428d80f", "Turbo"),
        ("staff/1", "d97c37bd-a6f5-4c38-8f57-4e4bef88af34", "Staff"),
        ("artist-badge/1", "4300a897-03dc-4e83-8c0e-c332fee7057f", "Artist"),
        ("founder/0", "511b78a9-ab37-472f-9569-457753bbe7d3", "Founder"),
    ];
    let mut map = store.global_badges.write().unwrap();
    for (key, uuid, title) in list {
        map.entry(key.to_string()).or_insert(Badge {
            url: Some(Arc::from(format!("https://static-cdn.jtvnw.net/badges/v1/{uuid}/{}", net::img_scale()))),
            label: String::new(),
            color: Color32::TRANSPARENT,
            tooltip: title.to_string(),
        });
    }
}

fn helix(path: &str, token: &str, client_id: &str) -> Result<Value, String> {
    let auth = format!("Bearer {token}");
    net::get_json(&format!("https://api.twitch.tv/helix/{path}"), &[("Authorization", &auth), ("Client-Id", client_id)])
}

fn parse_badges(v: &Value) -> HashMap<String, Badge> {
    let mut out = HashMap::new();
    for set in v["data"].as_array().into_iter().flatten() {
        let Some(set_id) = set["set_id"].as_str() else { continue };
        for ver in set["versions"].as_array().into_iter().flatten() {
            let Some(id) = ver["id"].as_str() else { continue };
            let url = if net::hidpi() { ver["image_url_2x"].as_str() } else { None }.or(ver["image_url_1x"].as_str());
            out.insert(
                format!("{set_id}/{id}"),
                Badge {
                    url: url.map(Arc::from),
                    label: String::new(),
                    color: Color32::TRANSPARENT,
                    tooltip: ver["title"].as_str().unwrap_or(set_id).to_string(),
                },
            );
        }
    }
    out
}

pub fn load_global_badges(store: &Store) {
    let Some(acc) = store.account.read().unwrap().clone() else { return };
    if let Ok(v) = helix("chat/badges/global", &acc.token, &acc.client_id) {
        store.global_badges.write().unwrap().extend(parse_badges(&v));
    }
}

pub fn load_channel_badges(store: &Store, channel: &str, room_id: &str) {
    let Some(acc) = store.account.read().unwrap().clone() else { return };
    if let Ok(v) = helix(&format!("chat/badges?broadcaster_id={room_id}"), &acc.token, &acc.client_id) {
        store.channel_badges.write().unwrap().insert(channel.to_string(), parse_badges(&v));
    }
}

/// Live status of several channels (needs login). Returns login -> (title, viewers, game).
pub fn live_streams(store: &Store, logins: &[String]) -> Option<HashMap<String, (String, u64, String)>> {
    let Some(acc) = store.account.read().unwrap().clone() else { return ivr_live(logins) };
    let mut out = HashMap::new();
    for chunk in logins.chunks(100) {
        let q: Vec<String> = chunk.iter().map(|l| format!("user_login={}", net::urlenc(l))).collect();
        let v = helix(&format!("streams?{}", q.join("&")), &acc.token, &acc.client_id).ok()?;
        for s in v["data"].as_array().into_iter().flatten() {
            let login = s["user_login"].as_str().unwrap_or_default().to_lowercase();
            out.insert(
                login,
                (
                    s["title"].as_str().unwrap_or_default().to_string(),
                    s["viewer_count"].as_u64().unwrap_or(0),
                    s["game_name"].as_str().unwrap_or_default().to_string(),
                ),
            );
        }
    }
    Some(out)
}

/// Moderation through Helix. `duration` None = permanent ban.
pub fn ban(store: &Store, room_id: &str, user_id: &str, duration: Option<u32>) -> Result<(), String> {
    let acc = store.account.read().unwrap().clone().ok_or("Not logged in")?;
    let mut data = serde_json::json!({ "user_id": user_id });
    if let Some(d) = duration {
        data["duration"] = d.into();
    }
    let body = serde_json::json!({ "data": data }).to_string();
    let url = format!("https://api.twitch.tv/helix/moderation/bans?broadcaster_id={room_id}&moderator_id={}", acc.user_id);
    let resp = net::agent()
        .post(&url)
        .header("Authorization", &format!("Bearer {}", acc.token))
        .header("Client-Id", &acc.client_id)
        .header("Content-Type", "application/json")
        .send(body.as_bytes())
        .map_err(|e| e.to_string())?;
    check(resp)
}

pub fn unban(store: &Store, room_id: &str, user_id: &str) -> Result<(), String> {
    let acc = store.account.read().unwrap().clone().ok_or("Not logged in")?;
    let url = format!(
        "https://api.twitch.tv/helix/moderation/bans?broadcaster_id={room_id}&moderator_id={}&user_id={user_id}",
        acc.user_id
    );
    let resp = net::agent()
        .delete(&url)
        .header("Authorization", &format!("Bearer {}", acc.token))
        .header("Client-Id", &acc.client_id)
        .call()
        .map_err(|e| e.to_string())?;
    check(resp)
}

pub fn delete_message(store: &Store, room_id: &str, msg_id: &str) -> Result<(), String> {
    let acc = store.account.read().unwrap().clone().ok_or("Not logged in")?;
    let url = format!(
        "https://api.twitch.tv/helix/moderation/chat?broadcaster_id={room_id}&moderator_id={}&message_id={msg_id}",
        acc.user_id
    );
    let resp = net::agent()
        .delete(&url)
        .header("Authorization", &format!("Bearer {}", acc.token))
        .header("Client-Id", &acc.client_id)
        .call()
        .map_err(|e| e.to_string())?;
    check(resp)
}

fn check(mut resp: ureq::http::Response<ureq::Body>) -> Result<(), String> {
    let status = resp.status().as_u16();
    if (200..300).contains(&status) {
        return Ok(());
    }
    let body = resp.body_mut().read_to_string().unwrap_or_default();
    let msg = serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|v| v["message"].as_str().map(String::from))
        .unwrap_or_else(|| format!("HTTP {status}"));
    Err(msg)
}

/// Profile shown on a user card: picture, follower count, account creation date.
#[derive(Clone, Default)]
pub struct Profile {
    pub avatar: Option<std::sync::Arc<str>>,
    pub followers: Option<u64>,
    pub created: Option<String>,
}

pub fn profile(store: &Store, user_id: &str, login: &str) -> Option<Profile> {
    let Some(acc) = store.account.read().unwrap().clone() else { return ivr_profile(user_id, login) };
    let q = if user_id.is_empty() { format!("login={}", net::urlenc(login)) } else { format!("id={}", net::urlenc(user_id)) };
    let v = helix(&format!("users?{q}"), &acc.token, &acc.client_id).ok()?;
    let u = v["data"].get(0)?;
    let id = u["id"].as_str().unwrap_or(user_id).to_string();
    let followers = helix(&format!("channels/followers?broadcaster_id={id}&first=1"), &acc.token, &acc.client_id)
        .ok()
        .and_then(|f| f["total"].as_u64());
    let created = u["created_at"]
        .as_str()
        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
        .map(|t| t.format("%-d %B %Y").to_string());
    Some(Profile { avatar: u["profile_image_url"].as_str().map(std::sync::Arc::from), followers, created })
}

// Without a Twitch login: the public ivr.fi Twitch API (same data, no account needed).

fn ivr_users(query: &str) -> Option<Vec<Value>> {
    net::get_json(&format!("https://api.ivr.fi/v2/twitch/user?{query}"), &[]).ok()?.as_array().cloned()
}

fn ivr_live(logins: &[String]) -> Option<HashMap<String, (String, u64, String)>> {
    let mut out = HashMap::new();
    for chunk in logins.chunks(25) {
        let list: Vec<String> = chunk.iter().map(|l| net::urlenc(l)).collect();
        for u in ivr_users(&format!("login={}", list.join(",")))? {
            let s = &u["stream"];
            if s.is_object() {
                out.insert(
                    u["login"].as_str().unwrap_or_default().to_lowercase(),
                    (
                        s["title"].as_str().unwrap_or_default().to_string(),
                        s["viewersCount"].as_u64().unwrap_or(0),
                        s["game"]["displayName"].as_str().unwrap_or_default().to_string(),
                    ),
                );
            }
        }
    }
    Some(out)
}

fn ivr_profile(user_id: &str, login: &str) -> Option<Profile> {
    let q = if user_id.is_empty() { format!("login={}", net::urlenc(login)) } else { format!("id={}", net::urlenc(user_id)) };
    let u = ivr_users(&q)?.into_iter().next()?;
    Some(Profile {
        avatar: u["logo"].as_str().map(std::sync::Arc::from),
        followers: u["followers"].as_u64(),
        created: u["createdAt"]
            .as_str()
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
            .map(|t| t.format("%-d %B %Y").to_string()),
    })
}
