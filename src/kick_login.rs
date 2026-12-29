//! "Log in with Kick" / "Log in with YouTube" and sending to their chats (docs/KICK_LOGIN.md, docs/YOUTUBE_LOGIN.md).
//!
//! Kick's official API uses OAuth 2.1 with PKCE, and the token swap needs the app secret, which only the site's
//! functions know (functions/api/kick/). The app asks /api/kick/start for a login address (the server keeps the PKCE
//! verifier 10 minutes under a random state), opens it in the browser and asks /api/kick/pickup every 2 seconds for
//! the result. Tokens last a few hours; /api/kick/refresh swaps the refresh token for new ones. Messages go straight
//! to api.kick.com (POST /public/v1/chat, scope chat:write), sent as the logged-in account.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Which login: the site's functions live under /api/kick/ and /api/yt/.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Provider {
    Kick,
    YouTube,
}

impl Provider {
    fn site(self) -> &'static str {
        match self {
            Provider::Kick => "https://floppastreamchat.pages.dev/api/kick",
            Provider::YouTube => "https://floppastreamchat.pages.dev/api/yt",
        }
    }
    fn login_host(self) -> &'static str {
        match self {
            Provider::Kick => "https://id.kick.com/",
            Provider::YouTube => "https://accounts.google.com/",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Provider::Kick => "Kick",
            Provider::YouTube => "YouTube",
        }
    }
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Creds {
    pub token: String,
    pub refresh: String,
    /// Unix seconds when `token` stops working
    pub expires: u64,
    pub login: String,
    /// Kick only: timeouts, bans and deleting messages were allowed at the login
    pub moderate: bool,
}

#[derive(Clone, Default)]
pub enum Login {
    #[default]
    Idle,
    /// asking the server for the login address, or the browser is open
    Waiting,
    Done(Creds),
    Failed(String),
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn set(slot: &Mutex<Login>, v: Login) {
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = v;
}

fn creds_from(v: &serde_json::Value, login: &str) -> Option<Creds> {
    let token = v["token"].as_str().filter(|t| !t.is_empty())?.to_string();
    Some(Creds {
        token,
        refresh: v["refresh"].as_str().unwrap_or("").to_string(),
        expires: v["expires"].as_u64().unwrap_or(0),
        login: v["login"].as_str().filter(|l| !l.is_empty()).unwrap_or(login).to_string(),
        moderate: v["scope"].as_str().is_some_and(|s| s.contains("moderation:ban")),
    })
}

/// Opens Kick's login in the browser and waits for the result in the background
/// moderate: asks for timeouts and bans too (Kick only)
pub fn start(p: Provider, moderate: bool, slot: Arc<Mutex<Login>>, ctx: egui::Context) {
    set(&slot, Login::Waiting);
    std::thread::spawn(move || {
        let v = match crate::net::get_json(&format!("{}/start?from=app{}", p.site(), if moderate { "&mod=1" } else { "" }), &[]) {
            Ok(v) => v,
            Err(e) => {
                let msg = if e.contains("503") { format!("Log in with {} is not set up on the Floppa StreamChat server yet.", p.name()) } else { format!("Could not reach floppastreamchat.pages.dev ({e})") };
                set(&slot, Login::Failed(msg));
                ctx.request_repaint();
                return;
            }
        };
        let (Some(state), Some(url)) = (v["state"].as_str().map(String::from), v["url"].as_str()) else {
            set(&slot, Login::Failed(v["error"].as_str().unwrap_or("The server sent no login address").to_string()));
            ctx.request_repaint();
            return;
        };
        if !url.starts_with(p.login_host()) {
            set(&slot, Login::Failed("The server sent an unexpected login address".into()));
            ctx.request_repaint();
            return;
        }
        if let Err(e) = crate::platform::open_url(url) {
            set(&slot, Login::Failed(format!("Could not open the browser ({e})")));
            ctx.request_repaint();
            return;
        }
        let until = Instant::now() + Duration::from_secs(600);
        while Instant::now() < until {
            std::thread::sleep(Duration::from_secs(2));
            if !matches!(*slot.lock().unwrap_or_else(|e| e.into_inner()), Login::Waiting) {
                return;
            }
            let Ok(mut r) = crate::net::agent().get(&format!("{}/pickup?state={state}", p.site())).call() else { continue };
            if r.status() != 200 {
                continue;
            }
            let Ok(v) = r.body_mut().read_json::<serde_json::Value>() else { continue };
            if let Some(e) = v["error"].as_str().filter(|e| !e.is_empty()) {
                set(&slot, Login::Failed(e.to_string()));
            } else if let Some(c) = creds_from(&v, "") {
                set(&slot, Login::Done(c));
            } else {
                set(&slot, Login::Failed(format!("{} sent no token", p.name())));
            }
            ctx.request_repaint();
            return;
        }
        set(&slot, Login::Failed(format!("The {} login took longer than 10 minutes. Try again.", p.name())));
        ctx.request_repaint();
    });
}

/// New tokens from the refresh token (they last a few hours)
pub fn refresh(p: Provider, c: &Creds) -> Result<Creds, String> {
    if c.refresh.is_empty() {
        return Err(format!("Log in with {} again (Settings, Accounts)", p.name()));
    }
    let mut r = crate::net::agent()
        .post(&format!("{}/refresh", p.site()))
        .header("Content-Type", "application/json")
        .send(serde_json::json!({ "refresh": c.refresh }).to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    let status = r.status().as_u16();
    let v: serde_json::Value = r.body_mut().read_json().map_err(|e| e.to_string())?;
    if status != 200 {
        return Err(format!("{0} login ran out, log in with {0} again ({1})", p.name(), v["error"].as_str().unwrap_or("")));
    }
    let mut n = creds_from(&v, &c.login).ok_or_else(|| format!("{} sent no token", p.name()))?;
    n.moderate |= c.moderate && v["scope"].as_str().unwrap_or("").is_empty();
    Ok(n)
}

/// Kick user id of a channel (the chat API wants the broadcaster's id), cached
fn broadcaster_id(slug: &str, token: &str) -> Result<u64, String> {
    static CACHE: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let key = slug.to_lowercase();
    if let Some(id) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return Ok(*id);
    }
    // the id the chat reader already has (no request), then Kick's official API, then Kick's website
    if let Some(id) = crate::kick::known_id(slug) {
        return Ok(id);
    }
    let id = official_broadcaster_id(slug, token).or_else(|e| crate::kick::user_id(slug).map_err(|_| format!("Kick channel {slug}: {e}")))?;
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(key, id);
    Ok(id)
}

fn official_broadcaster_id(slug: &str, token: &str) -> Result<u64, String> {
    let mut r = crate::net::agent()
        .get(&format!("https://api.kick.com/public/v1/channels?slug={}", crate::net::urlenc(slug)))
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/json")
        .call()
        .map_err(|e| e.to_string())?;
    let status = r.status().as_u16();
    let v: serde_json::Value = r.body_mut().read_json().map_err(|e| e.to_string())?;
    if status != 200 {
        return Err(format!("Kick answered {status}"));
    }
    v["data"][0]["broadcaster_user_id"].as_u64().ok_or_else(|| format!("Kick channel {slug} not found"))
}

/// Sends a chat message as the logged-in account. Returns new tokens when they had to be refreshed first.
pub fn send(creds: &Creds, slug: &str, text: &str, reply_to: Option<&str>) -> Result<Option<Creds>, String> {
    ask(creds, "the message", "POST", "chat", Some(slug), |id| {
        let mut body = serde_json::json!({ "type": "user", "content": text, "broadcaster_user_id": id });
        if let Some(r) = reply_to.filter(|r| !r.is_empty()) {
            body["reply_to_message_id"] = serde_json::Value::from(r);
        }
        body
    })
}

pub enum Mod {
    /// seconds, as the buttons say it
    Timeout(u32),
    Ban,
    Unban,
}

/// Kick counts timeouts in whole minutes, from 1 to 10,080 (7 days)
fn minutes(secs: u32) -> u32 {
    secs.div_ceil(60).clamp(1, 10_080)
}

/// Times a user out, bans or unbans them (POST / DELETE /public/v1/moderation/bans, scope moderation:ban)
pub fn moderate(creds: &Creds, slug: &str, user: u64, what: &Mod) -> Result<Option<Creds>, String> {
    let how = if matches!(what, Mod::Unban) { "DELETE" } else { "POST" };
    ask(creds, "that. Are you a moderator there?", how, "moderation/bans", Some(slug), |id| {
        let mut body = serde_json::json!({ "broadcaster_user_id": id, "user_id": user });
        if let Mod::Timeout(secs) = what {
            body["duration"] = minutes(*secs).into();
        }
        body
    })
}

/// Deletes one message (scope moderation:chat_message:manage)
pub fn delete_message(creds: &Creds, message: &str) -> Result<Option<Creds>, String> {
    ask(creds, "that. Are you a moderator there?", "DELETE", &format!("chat/{}", crate::net::urlenc(message)), None, |_| serde_json::Value::Null)
}

/// One request to Kick's API as the logged-in account; `slug`: the channel whose id the body needs
fn ask(creds: &Creds, what: &str, how: &str, path: &str, slug: Option<&str>, body: impl Fn(u64) -> serde_json::Value) -> Result<Option<Creds>, String> {
    let mut fresh = None;
    let mut c = creds.clone();
    if c.expires != 0 && c.expires < now() + 60 {
        c = refresh(Provider::Kick, &c)?;
        fresh = Some(c.clone());
    }
    let id = slug.map_or(Ok(0), |s| broadcaster_id(s, &c.token))?;
    let body = body(id);
    let url = format!("https://api.kick.com/public/v1/{path}");
    for attempt in 0..2 {
        let (auth, a) = (format!("Bearer {}", c.token), crate::net::agent());
        let r = match (how, body.is_null()) {
            ("DELETE", true) => a.delete(&url).header("Authorization", &auth).header("Accept", "application/json").call(),
            ("DELETE", false) => a.delete(&url).force_send_body().header("Authorization", &auth).header("Content-Type", "application/json").header("Accept", "application/json").send(body.to_string().as_bytes()),
            _ => a.post(&url).header("Authorization", &auth).header("Content-Type", "application/json").header("Accept", "application/json").send(body.to_string().as_bytes()),
        };
        let mut r = r.map_err(|e| e.to_string())?;
        let status = r.status().as_u16();
        let text = r.body_mut().read_to_string().unwrap_or_default();
        if (200..300).contains(&status) {
            return Ok(fresh);
        }
        if status == 401 && attempt == 0 {
            c = refresh(Provider::Kick, &c)?;
            fresh = Some(c.clone());
            continue;
        }
        let why = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v["message"].as_str().map(String::from)).unwrap_or_default();
        return Err(match status {
            401 | 403 => format!("Kick did not allow {what}{}", if why.is_empty() { String::new() } else { format!(" ({why})") }),
            429 => "Kick: too many requests, wait a moment".into(),
            _ => format!("Kick answered {status}{}", if why.is_empty() { String::new() } else { format!(" ({why})") }),
        });
    }
    Err(format!("Kick did not take {what}"))
}

/// YouTube: the live chat id of a live video (videos.list, 1 quota unit), cached per video
fn yt_chat_id(video: &str, token: &str) -> Result<String, String> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(id) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(video) {
        return Ok(id.clone());
    }
    let mut r = crate::net::agent()
        .get(&format!("https://www.googleapis.com/youtube/v3/videos?part=liveStreamingDetails&id={}", crate::net::urlenc(video)))
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/json")
        .call()
        .map_err(|e| e.to_string())?;
    let status = r.status().as_u16();
    let v: serde_json::Value = r.body_mut().read_json().map_err(|e| e.to_string())?;
    if status == 401 {
        return Err("401".into());
    }
    if status != 200 {
        return Err(format!("YouTube answered {status}{}", google_error(&v)));
    }
    let id = v["items"][0]["liveStreamingDetails"]["activeLiveChatId"].as_str().ok_or("This YouTube stream has no live chat right now")?.to_string();
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(video.to_string(), id.clone());
    Ok(id)
}

fn google_error(v: &serde_json::Value) -> String {
    v["error"]["message"].as_str().map(|m| format!(" ({})", m.chars().take(160).collect::<String>())).unwrap_or_default()
}

/// Sends a message to a YouTube live chat as the logged-in account (liveChatMessages.insert, 50 quota units of the
/// project's 10,000 a day). `video` is the live video the chat reader found. Returns new tokens when refreshed.
pub fn send_youtube(creds: &Creds, video: &str, text: &str) -> Result<Option<Creds>, String> {
    let mut fresh = None;
    let mut c = creds.clone();
    if c.expires != 0 && c.expires < now() + 60 {
        c = refresh(Provider::YouTube, &c)?;
        fresh = Some(c.clone());
    }
    let chat = match yt_chat_id(video, &c.token) {
        Err(e) if e == "401" => {
            c = refresh(Provider::YouTube, &c)?;
            fresh = Some(c.clone());
            yt_chat_id(video, &c.token)?
        }
        r => r?,
    };
    let body = serde_json::json!({ "snippet": { "liveChatId": chat, "type": "textMessageEvent", "textMessageDetails": { "messageText": text } } });
    for attempt in 0..2 {
        let mut r = crate::net::agent()
            .post("https://www.googleapis.com/youtube/v3/liveChat/messages?part=snippet")
            .header("Authorization", &format!("Bearer {}", c.token))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .send(body.to_string().as_bytes())
            .map_err(|e| e.to_string())?;
        let status = r.status().as_u16();
        let v: serde_json::Value = r.body_mut().read_json().unwrap_or(serde_json::Value::Null);
        if (200..300).contains(&status) {
            return Ok(fresh);
        }
        if status == 401 && attempt == 0 {
            c = refresh(Provider::YouTube, &c)?;
            fresh = Some(c.clone());
            continue;
        }
        return Err(match status {
            403 => format!("YouTube did not allow the message{}", google_error(&v)),
            429 => "YouTube: too many messages, wait a moment".into(),
            _ => format!("YouTube answered {status}{}", google_error(&v)),
        });
    }
    Err("YouTube did not take the message".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kick_counts_in_minutes() {
        assert_eq!([60, 600, 3600, 86400, 1, 61, 9_999_999].map(minutes), [1, 10, 60, 1440, 1, 2, 10_080]);
    }
    #[test]
    fn what_was_allowed() {
        let c = |scope: &str| creds_from(&serde_json::json!({"token": "t", "login": "Kian", "scope": scope}), "").unwrap().moderate;
        assert!(c("user:read chat:write moderation:ban moderation:chat_message:manage") && !c("user:read chat:write") && !c(""));
    }
}
