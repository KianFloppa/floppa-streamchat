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
            key: None,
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
                    key: None,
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

/// All emotes the logged-in account can use (subscriptions, follower emotes, bits tiers, globals).
pub fn load_user_emotes(store: &Store) {
    let Some(acc) = store.account.read().unwrap().clone() else { return };
    if !acc.scopes.iter().any(|s| s == "user:read:emotes") {
        return;
    }
    let mut map = HashMap::new();
    let mut after = String::new();
    for _ in 0..40 {
        let mut path = format!("chat/emotes/user?user_id={}", net::urlenc(&acc.user_id));
        if !after.is_empty() {
            path.push_str(&format!("&after={}", net::urlenc(&after)));
        }
        let Ok(v) = helix(&path, &acc.token, &acc.client_id) else { break };
        for e in v["data"].as_array().into_iter().flatten() {
            let (Some(id), Some(name)) = (e["id"].as_str(), e["name"].as_str()) else { continue };
            let animated = e["format"].as_array().is_some_and(|f| f.iter().any(|x| x == "animated"));
            map.insert(
                name.to_string(),
                Emote {
                    name: name.to_string(),
                    url: Arc::from(format!(
                        "https://static-cdn.jtvnw.net/emoticons/v2/{id}/{}/dark/{}.0",
                        if animated { "animated" } else { "static" },
                        net::img_scale()
                    )),
                    size: None,
                    scale: net::img_scale() as f32,
                    zero_width: false,
                    provider: "Twitch",
                },
            );
        }
        match v["pagination"]["cursor"].as_str() {
            Some(c) if !c.is_empty() => after = c.to_string(),
            _ => break,
        }
    }
    crate::log::log(format!("loaded {} of your Twitch emotes", map.len()));
    *store.my_emotes.write().unwrap() = map;
}

/// Moderator and streamer actions, all through Twitch's official Helix API.
#[derive(Clone, Debug)]
pub enum ModCmd {
    Ban { user: String, secs: Option<u32>, reason: String },
    Unban { user: String },
    Warn { user: String, reason: String },
    AddMod { user: String },
    RemoveMod { user: String },
    AddVip { user: String },
    RemoveVip { user: String },
    Shoutout { user: String },
    Clear,
    /// Chat settings, e.g. {"slow_mode": true, "slow_mode_wait_time": 30}
    Settings(Value),
    Shield(bool),
    Announce { text: String, color: String },
    Raid { user: String },
    Unraid,
    /// AutoMod held message: allow or deny
    Automod { msg_id: String, user: String, allow: bool },
    /// Channel point redemption of your own channel: fulfil or refund
    Redemption { reward_id: String, id: String, fulfil: bool },
}

/// One Helix request with the account's token. `body` None = no body.
pub fn helix_call(store: &Store, method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
    let acc = store.account.read().unwrap().clone().ok_or("Not logged in")?;
    let url = format!("https://api.twitch.tv/helix/{path}");
    let auth = format!("Bearer {}", acc.token);
    let a = net::agent();
    let resp = match (method, body) {
        ("GET", _) => a.get(&url).header("Authorization", &auth).header("Client-Id", &acc.client_id).call(),
        ("DELETE", _) => a.delete(&url).header("Authorization", &auth).header("Client-Id", &acc.client_id).call(),
        (m, b) => {
            let req = match m {
                "PATCH" => a.patch(&url),
                "PUT" => a.put(&url),
                _ => a.post(&url),
            };
            let req = req.header("Authorization", &auth).header("Client-Id", &acc.client_id).header("Content-Type", "application/json");
            match b {
                Some(b) => req.send(b.to_string().as_bytes()),
                None => req.send_empty(),
            }
        }
    };
    let mut resp = resp.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().unwrap_or_default();
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if (200..300).contains(&status) {
        Ok(v)
    } else {
        Err(v["message"].as_str().map(String::from).unwrap_or_else(|| format!("HTTP {status}")))
    }
}

/// User id from a login name ("@Name" works too).
pub fn user_id(store: &Store, login: &str) -> Result<String, String> {
    let login = login.trim().trim_start_matches('@').to_lowercase();
    let v = helix_call(store, "GET", &format!("users?login={}", net::urlenc(&login)), None)?;
    v["data"][0]["id"].as_str().map(String::from).ok_or_else(|| format!("No Twitch user named {login}"))
}

/// Run a moderator action in a channel (room = the channel's user id). Returns a short result text.
pub fn moderate(store: &Store, room: &str, cmd: ModCmd) -> Result<String, String> {
    let me = store.account.read().unwrap().clone().ok_or("Not logged in")?.user_id;
    let q = format!("broadcaster_id={room}&moderator_id={me}");
    let uid = |u: &str| if u.chars().all(|c| c.is_ascii_digit()) && !u.is_empty() { Ok(u.to_string()) } else { user_id(store, u) };
    match cmd {
        ModCmd::Ban { user, secs, reason } => {
            let mut data = serde_json::json!({ "user_id": uid(&user)? });
            if let Some(s) = secs {
                data["duration"] = s.into();
            }
            if !reason.is_empty() {
                data["reason"] = reason.into();
            }
            helix_call(store, "POST", &format!("moderation/bans?{q}"), Some(serde_json::json!({ "data": data })))?;
            Ok(if secs.is_some() { "Timed out".into() } else { "Banned".into() })
        }
        ModCmd::Unban { user } => {
            helix_call(store, "DELETE", &format!("moderation/bans?{q}&user_id={}", uid(&user)?), None)?;
            Ok("Unbanned".into())
        }
        ModCmd::Warn { user, reason } => {
            let reason = if reason.trim().is_empty() { "Please follow the chat rules".to_string() } else { reason };
            helix_call(store, "POST", &format!("moderation/warnings?{q}"), Some(serde_json::json!({ "data": { "user_id": uid(&user)?, "reason": reason } })))?;
            Ok("Warning sent".into())
        }
        ModCmd::AddMod { user } => helix_call(store, "POST", &format!("moderation/moderators?broadcaster_id={room}&user_id={}", uid(&user)?), None).map(|_| "Now a moderator".into()),
        ModCmd::RemoveMod { user } => helix_call(store, "DELETE", &format!("moderation/moderators?broadcaster_id={room}&user_id={}", uid(&user)?), None).map(|_| "No longer a moderator".into()),
        ModCmd::AddVip { user } => helix_call(store, "POST", &format!("channels/vips?broadcaster_id={room}&user_id={}", uid(&user)?), None).map(|_| "Now a VIP".into()),
        ModCmd::RemoveVip { user } => helix_call(store, "DELETE", &format!("channels/vips?broadcaster_id={room}&user_id={}", uid(&user)?), None).map(|_| "No longer a VIP".into()),
        ModCmd::Shoutout { user } => helix_call(
            store,
            "POST",
            &format!("chat/shoutouts?from_broadcaster_id={room}&to_broadcaster_id={}&moderator_id={me}", uid(&user)?),
            None,
        )
        .map(|_| "Shoutout sent".into()),
        ModCmd::Clear => helix_call(store, "DELETE", &format!("moderation/chat?{q}"), None).map(|_| "Chat cleared".into()),
        ModCmd::Settings(body) => helix_call(store, "PATCH", &format!("chat/settings?{q}"), Some(body)).map(|_| "Chat settings changed".into()),
        ModCmd::Shield(on) => helix_call(store, "PUT", &format!("moderation/shield_mode?{q}"), Some(serde_json::json!({ "is_active": on })))
            .map(|_| if on { "Shield Mode on".into() } else { "Shield Mode off".into() }),
        ModCmd::Announce { text, color } => helix_call(
            store,
            "POST",
            &format!("chat/announcements?{q}"),
            Some(serde_json::json!({ "message": text, "color": if color.is_empty() { "primary".to_string() } else { color } })),
        )
        .map(|_| "Announcement sent".into()),
        ModCmd::Raid { user } => helix_call(store, "POST", &format!("raids?from_broadcaster_id={room}&to_broadcaster_id={}", uid(&user)?), None)
            .map(|_| "Raid started: it goes out in about 90 seconds".into()),
        ModCmd::Unraid => helix_call(store, "DELETE", &format!("raids?broadcaster_id={room}"), None).map(|_| "Raid cancelled".into()),
        ModCmd::Automod { msg_id, user: _, allow } => helix_call(
            store,
            "POST",
            "moderation/automod/message",
            Some(serde_json::json!({ "user_id": me.clone(), "msg_id": msg_id, "action": if allow { "ALLOW" } else { "DENY" } })),
        )
        .map(|_| if allow { "Message allowed".into() } else { "Message denied".into() }),
        ModCmd::Redemption { reward_id, id, fulfil } => {
            helix_call(
                store,
                "PATCH",
                &format!("channel_points/custom_rewards/redemptions?broadcaster_id={room}&reward_id={reward_id}&id={id}"),
                Some(serde_json::json!({ "status": if fulfil { "FULFILLED" } else { "CANCELED" } })),
            )
            .map_err(|e| if e.contains("403") || e.to_lowercase().contains("forbidden") || e.contains("client") { format!("{e}: Twitch only lets the app that made a reward complete or refund it") } else { e })?;
            store.resolved_redemptions.write().unwrap().insert(id, fulfil);
            Ok(if fulfil { "Redemption completed".into() } else { "Redemption refunded, the points went back".into() })
        }
    }
}

/// Twitch chat commands typed into the input (like Chatterino): /ban, /timeout, /slow, /raid ...
/// Returns None when the text isn't one of these.
pub fn parse_command(text: &str) -> Option<Result<ModCmd, String>> {
    let t = text.trim();
    let t = t.strip_prefix('/').or_else(|| t.strip_prefix('.'))?;
    let mut it = t.split_whitespace();
    let cmd = it.next()?.to_lowercase();
    let args: Vec<&str> = it.collect();
    let rest = |from: usize| args.get(from..).map(|a| a.join(" ")).unwrap_or_default();
    let user = |i: usize| args.get(i).map(|s| s.trim_start_matches('@').to_string()).ok_or_else(|| format!("/{cmd} needs a user name"));
    let dur = |s: &str| -> Option<u32> {
        let s = s.to_lowercase();
        let (n, unit) = s.split_at(s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len()));
        let n: u32 = n.parse().ok()?;
        Some(n * match unit { "" | "s" => 1, "m" => 60, "h" => 3600, "d" => 86400, "w" => 604800, _ => return None })
    };
    let settings = |v: Value| Some(Ok(ModCmd::Settings(v)));
    Some(match cmd.as_str() {
        "ban" => user(0).map(|u| ModCmd::Ban { user: u, secs: None, reason: rest(1) }),
        "timeout" => user(0).map(|u| ModCmd::Ban {
            user: u,
            secs: Some(args.get(1).and_then(|d| dur(d)).unwrap_or(600)),
            reason: rest(2),
        }),
        "untimeout" | "unban" => user(0).map(|u| ModCmd::Unban { user: u }),
        "warn" => user(0).map(|u| ModCmd::Warn { user: u, reason: rest(1) }),
        "mod" => user(0).map(|u| ModCmd::AddMod { user: u }),
        "unmod" => user(0).map(|u| ModCmd::RemoveMod { user: u }),
        "vip" => user(0).map(|u| ModCmd::AddVip { user: u }),
        "unvip" => user(0).map(|u| ModCmd::RemoveVip { user: u }),
        "shoutout" | "so" => user(0).map(|u| ModCmd::Shoutout { user: u }),
        "raid" => user(0).map(|u| ModCmd::Raid { user: u }),
        "unraid" => Ok(ModCmd::Unraid),
        "clear" => Ok(ModCmd::Clear),
        "shield" => Ok(ModCmd::Shield(true)),
        "shieldoff" => Ok(ModCmd::Shield(false)),
        "announce" | "announceblue" | "announcegreen" | "announceorange" | "announcepurple" => {
            if args.is_empty() {
                Err("/announce needs a message".into())
            } else {
                Ok(ModCmd::Announce { text: rest(0), color: cmd.trim_start_matches("announce").to_string() })
            }
        }
        "slow" => return settings(serde_json::json!({ "slow_mode": true, "slow_mode_wait_time": args.first().and_then(|d| dur(d)).unwrap_or(30).clamp(3, 120) })),
        "slowoff" => return settings(serde_json::json!({ "slow_mode": false })),
        "followers" => return settings(serde_json::json!({ "follower_mode": true, "follower_mode_duration": args.first().and_then(|d| dur(d)).map(|s| s / 60).unwrap_or(0) })),
        "followersoff" => return settings(serde_json::json!({ "follower_mode": false })),
        "subscribers" | "subs" => return settings(serde_json::json!({ "subscriber_mode": true })),
        "subscribersoff" | "subsoff" => return settings(serde_json::json!({ "subscriber_mode": false })),
        "emoteonly" => return settings(serde_json::json!({ "emote_mode": true })),
        "emoteonlyoff" => return settings(serde_json::json!({ "emote_mode": false })),
        "uniquechat" | "r9kbeta" => return settings(serde_json::json!({ "unique_chat_mode": true })),
        "uniquechatoff" | "r9kbetaoff" => return settings(serde_json::json!({ "unique_chat_mode": false })),
        _ => return None,
    })
}

#[cfg(test)]
mod command_tests {
    use super::*;
    #[test]
    fn commands() {
        assert!(matches!(parse_command("/timeout @bob 10m spam"), Some(Ok(ModCmd::Ban { secs: Some(600), .. }))));
        assert!(matches!(parse_command("/ban bob"), Some(Ok(ModCmd::Ban { secs: None, .. }))));
        assert!(matches!(parse_command("/slow 45"), Some(Ok(ModCmd::Settings(_)))));
        assert!(matches!(parse_command("/announce hello all"), Some(Ok(ModCmd::Announce { .. }))));
        assert!(matches!(parse_command("/ban"), Some(Err(_))));
        assert!(parse_command("/me waves").is_none());
        assert!(parse_command("hello").is_none());
    }
}

/// Cheer images (Cheer100 etc.) of a channel, including the global ones.
pub fn load_cheermotes(store: &Store, room: &str) {
    let Ok(v) = helix_call(store, "GET", &format!("bits/cheermotes?broadcaster_id={room}"), None) else { return };
    let mut list = Vec::new();
    for c in v["data"].as_array().into_iter().flatten() {
        let Some(prefix) = c["prefix"].as_str() else { continue };
        let mut tiers = Vec::new();
        for t in c["tiers"].as_array().into_iter().flatten() {
            let scale = if net::hidpi() { "2" } else { "1" };
            let Some(url) = t["images"]["dark"]["animated"][scale].as_str().or(t["images"]["dark"]["static"][scale].as_str()) else { continue };
            let color = t["color"].as_str().and_then(crate::model::parse_hex_color).unwrap_or(egui::Color32::from_rgb(0x91, 0x47, 0xff));
            tiers.push((t["min_bits"].as_u64().unwrap_or(1), Arc::from(url), color));
        }
        tiers.sort_by_key(|t| t.0);
        list.push((prefix.to_lowercase(), tiers));
    }
    store.cheermotes.write().unwrap().insert(room.to_string(), list);
}
