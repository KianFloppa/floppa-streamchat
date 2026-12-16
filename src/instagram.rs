//! Instagram Live comments (read-only) through Instagram's official API.
//!
//! Instagram has no open chat. Two kinds of token work, told apart by how they start:
//! - "Log in with Instagram" (ig_login.rs) gives a Facebook Page token ("EAA..."), read through graph.facebook.com
//!   ("Instagram API with Facebook Login", where live_media is documented). It doesn't expire.
//! - A token pasted from an own Meta app's "API setup with Instagram business login" ("IG..."), read through
//!   graph.instagram.com, valid 60 days and refreshed here.
//! This reader:
//! - asks `GET /me` which account the token belongs to (for a Page token: its linked Instagram account),
//! - while that account is live, asks `GET /{user-id}/live_media?fields=id,comments{...}` every few seconds
//!   (comments on a live video can only be read while it is broadcast),
//! - refreshes the token (`GET /refresh_access_token`) when it is a week old, so it never runs out while used.
//! Only the streamer's own account can be read (that is what Standard Access allows).

use crate::model::{self, Elem, Event, Fix, Message, Source};
use crate::store::Store;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const API_IG: &str = "https://graph.instagram.com";
const API_FB: &str = "https://graph.facebook.com";

/// Instagram Login tokens start with "IG"; Facebook Login (Page or user) tokens with "EAA".
fn is_ig_token(token: &str) -> bool {
    token.starts_with("IG")
}

/// A login that picked the Instagram account directly comes as "<instagram id>|<user token>" (callback.js).
fn split_account(token: &str) -> (Option<&str>, &str) {
    match token.split_once('|') {
        Some((id, t)) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => (Some(id), t),
        _ => (None, token),
    }
}

/// Renews a "<id>|<user token>" login through floppastreamchat.pages.dev (only the app secret can, see refresh.js).
fn refresh_user_token(token: &str) -> Option<String> {
    let (id, t) = split_account(token);
    let id = id?;
    let mut r = crate::net::agent()
        .post("https://floppastreamchat.pages.dev/api/ig/refresh")
        .send_json(serde_json::json!({ "token": t }))
        .ok()?;
    let v: Value = r.body_mut().read_json().ok()?;
    v["token"].as_str().filter(|t| t.starts_with("EAA")).map(|t| format!("{id}|{t}"))
}
/// Instagram's pink for its tag in the chat.
pub const PINK: egui::Color32 = egui::Color32::from_rgb(0xD6, 0x29, 0x76);
/// While live: a new look every few seconds (well inside Instagram's limits for one account).
const LIVE_EVERY: Duration = Duration::from_secs(4);
/// While offline: is the account live now?
const OFFLINE_EVERY: Duration = Duration::from_secs(30);
/// The token is refreshed when it is older than this (Instagram allows it after 24 hours, it lasts 60 days).
const REFRESH_AFTER: u64 = 7 * 24 * 3600;

pub struct Instagram {
    stop: Arc<AtomicBool>,
}

impl Drop for Instagram {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Instagram {
    /// `token_age` is how many seconds ago the token was made or last refreshed (0 = unknown, treat as new).
    pub fn start(source: Source, token: String, token_age: u64, store: Arc<Store>, events: Sender<Event>, ctx: egui::Context) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        std::thread::Builder::new()
            .name(format!("instagram-{}", source.name))
            .spawn(move || run(source, token.trim().to_string(), token_age, store, events, ctx, s))
            .expect("spawn instagram thread");
        Instagram { stop }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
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

#[derive(Debug, PartialEq)]
enum ApiError {
    /// The token is wrong, expired or lacks a permission (Graph API error 190, 10, 200).
    Token(String),
    /// Too many requests (Graph API error 4, 17, 32, 613): wait a while.
    Slow,
    /// Instagram refuses this request for this kind of token or app (Graph API error 3 or 100), so asking again
    /// soon won't help. Meta documents live_media with the Facebook Login host, its IG User page lists it for
    /// Instagram Login too; if a real broadcast ever answers this, the message says so plainly.
    Unsupported(String),
    Other(String),
}

/// What a Graph API answer means: the JSON, or which kind of error.
fn classify(status: u16, body: &str) -> Result<Value, ApiError> {
    let v: Value = serde_json::from_str(body).map_err(|_| ApiError::Other(format!("HTTP {status}")))?;
    if let Some(e) = v.get("error") {
        let code = e["code"].as_i64().unwrap_or(0);
        let msg = e["message"].as_str().unwrap_or("error").to_string();
        return Err(match code {
            4 | 17 | 32 | 613 => ApiError::Slow,
            10 | 190 | 200 => ApiError::Token(msg),
            3 | 100 => ApiError::Unsupported(msg),
            _ => ApiError::Other(msg),
        });
    }
    if !(200..300).contains(&status) {
        return Err(ApiError::Other(format!("HTTP {status}")));
    }
    Ok(v)
}

fn api_get(path: &str, token: &str) -> Result<Value, ApiError> {
    let sep = if path.contains('?') { '&' } else { '?' };
    let token = split_account(token).1;
    let api = if is_ig_token(token) { API_IG } else { API_FB };
    let url = format!("{api}{path}{sep}access_token={}", crate::net::urlenc(token));
    let mut resp = crate::net::agent().get(&url).call().map_err(|e| ApiError::Other(e.to_string()))?;
    let status = resp.status().as_u16();
    let body = resp.body_mut().with_config().limit(4 * 1024 * 1024).read_to_string().map_err(|e| ApiError::Other(e.to_string()))?;
    classify(status, &body)
}

/// Which Instagram account a token reads: (Instagram user id, username).
fn find_account(token: &str, want: &str) -> Result<(String, String), ApiError> {
    if is_ig_token(token) {
        let me = api_get("/me?fields=user_id,username", token)?;
        let uid = me["user_id"].as_str().or(me["id"].as_str()).unwrap_or_default().to_string();
        return Ok((uid, me["username"].as_str().unwrap_or_default().to_lowercase()));
    }
    // A login that picked the account itself
    if let (Some(id), _) = split_account(token) {
        let a = api_get(&format!("/{id}?fields=id,username"), token)?;
        return Ok((id.to_string(), a["username"].as_str().unwrap_or_default().to_lowercase()));
    }
    // A Page token: the Page's own linked account.
    match api_get("/me?fields=instagram_business_account{id,username}", token) {
        Ok(me) => {
            let a = &me["instagram_business_account"];
            if let Some(id) = a["id"].as_str() {
                return Ok((id.to_string(), a["username"].as_str().unwrap_or_default().to_lowercase()));
            }
        }
        // a user token has no such field on /me: fall through to its Pages
        Err(ApiError::Unsupported(_)) => {}
        Err(e) => return Err(e),
    }
    let pages = api_get("/me/accounts?fields=instagram_business_account{id,username}&limit=100", token)?;
    let accounts: Vec<(String, String)> = pages["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let a = &p["instagram_business_account"];
            Some((a["id"].as_str()?.to_string(), a["username"].as_str().unwrap_or_default().to_lowercase()))
        })
        .collect();
    accounts
        .iter()
        .find(|(_, u)| u == want)
        .or(accounts.first())
        .cloned()
        .ok_or_else(|| ApiError::Token("no Instagram professional account is linked to a Facebook Page of this login".into()))
}

/// One comment from the API as a chat message (plain text; Instagram sends emoji as text).
pub fn comment_message(source: &Source, store: &Store, c: &Value) -> Option<Message> {
    let text = c["text"].as_str()?.trim();
    if text.is_empty() {
        return None;
    }
    let mut msg = Message::new(source.clone());
    msg.server_id = c["id"].as_str().unwrap_or_default().to_string();
    msg.user_login = c["username"].as_str().or(c["from"]["username"].as_str()).unwrap_or("instagram").to_string();
    msg.user_id = c["from"]["id"].as_str().unwrap_or_default().to_string();
    msg.display_name = msg.user_login.clone();
    msg.color = model::default_color(&msg.user_login);
    for w in text.split(' ').filter(|w| !w.is_empty()) {
        crate::emoji::push_word(w, &mut msg.elems, model::text_elems);
    }
    if msg.elems.is_empty() {
        msg.elems.push(Elem::Text(text.to_string()));
    }
    msg.text = text.to_string();
    if store.is_highlight(&msg.text) {
        msg.highlight = model::Highlight::Mention;
    }
    Some(msg)
}

/// New comments of a live_media answer, oldest first, skipping ones already shown.
fn new_comments(live: &Value, seen: &mut HashSet<String>) -> Vec<Value> {
    let mut out: Vec<Value> = live["comments"]["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["id"].as_str().map(|id| seen.insert(id.to_string())).unwrap_or(false))
        .cloned()
        .collect();
    out.sort_by(|a, b| a["timestamp"].as_str().unwrap_or("").cmp(b["timestamp"].as_str().unwrap_or("")));
    out
}

/// Meta's time format ("2026-12-16T12:07:00+0000") as Unix seconds
fn unix(t: &str) -> Option<i64> {
    chrono::DateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S%z").ok().map(|d| d.timestamp())
}

/// Meta sometimes keeps listing a live in live_media long after it ended (seen 2026-12-16: the 13:07 live was still
/// listed at 14:19, with no comments any more). A listed live with nothing new (start, newest comment, a comment seen
/// here) for this long counts as ended; a new comment or a new live makes it live again at once.
const STALE_AFTER: i64 = 20 * 60;

/// The newest sign of life of a live_media entry: its start or its newest comment
fn last_activity(live: &Value) -> Option<i64> {
    let start = live["timestamp"].as_str().and_then(unix);
    let newest = live["comments"]["data"].as_array().into_iter().flatten().filter_map(|c| c["timestamp"].as_str().and_then(unix)).max();
    start.max(newest)
}

fn run(source: Source, mut token: String, token_age: u64, store: Arc<Store>, events: Sender<Event>, ctx: egui::Context, stop: Arc<AtomicBool>) {
    let status = |text: String, live: bool| {
        let _ = events.send(Event::Status { source: source.clone(), text, live });
        ctx.request_repaint();
    };
    let attention = |need: Option<(String, Fix)>| {
        let _ = events.send(Event::Attention { source: source.clone(), need });
        ctx.request_repaint();
    };
    let system = |text: String| {
        let _ = events.send(Event::Message(Arc::new(Message::system(source.clone(), text))));
        ctx.request_repaint();
    };
    if token.is_empty() {
        status("Not connected: needs an Instagram access token (Settings, TikTok & Instagram)".into(), false);
        attention(Some(("Instagram is not connected yet: Settings, TikTok & Instagram, Log in with Instagram.".into(), Fix::OpenLive)));
        return;
    }
    let mut made_at = if token_age == 0 { now() } else { now().saturating_sub(token_age) };
    let mut backoff = 5u64;
    'outer: while !stop.load(Ordering::Relaxed) {
        // Refresh a week-old token (works once it is 24 hours old; each refresh gives 60 more days).
        if split_account(&token).0.is_some() && now().saturating_sub(made_at) > REFRESH_AFTER {
            match refresh_user_token(&token) {
                Some(t) => {
                    token = t;
                    made_at = now();
                    let _ = events.send(Event::InstagramToken(token.clone()));
                    crate::log::log("instagram: login renewed for 60 more days");
                }
                None => crate::log::log("instagram: login renewal failed"),
            }
        }
        if is_ig_token(&token) && now().saturating_sub(made_at) > REFRESH_AFTER {
            match api_get("/refresh_access_token?grant_type=ig_refresh_token", &token) {
                Ok(v) => {
                    if let Some(t) = v["access_token"].as_str().filter(|t| !t.is_empty()) {
                        token = t.to_string();
                        made_at = now();
                        let _ = events.send(Event::InstagramToken(token.clone()));
                        crate::log::log("instagram: token refreshed for 60 more days");
                    }
                }
                Err(e) => crate::log::log(format!("instagram: token refresh failed: {e:?}")),
            }
        }
        status("Checking if live...".into(), false);
        let (uid, account) = match find_account(&token, &source.name) {
            Ok(v) => v,
            Err(ApiError::Token(m)) => {
                crate::log::log(format!("instagram {}: account lookup refused: {m}", source.name));
                status(format!("Not connected: Instagram refused the token ({m})"), false);
                attention(Some(("Instagram refused the access token: log in again (Settings, TikTok & Instagram).".into(), Fix::OpenLive)));
                return;
            }
            Err(ApiError::Slow) => {
                status("Instagram asks to slow down. Trying again in 2 minutes.".into(), false);
                if sleep_unless(&stop, Duration::from_secs(120)) {
                    return;
                }
                continue;
            }
            Err(ApiError::Unsupported(e)) => {
                status(format!("Not connected: Instagram refused the account request ({e}). Trying again in 10 minutes."), false);
                if sleep_unless(&stop, Duration::from_secs(600)) {
                    return;
                }
                continue;
            }
            Err(ApiError::Other(e)) => {
                status(format!("Could not reach Instagram ({e}). Retrying in {backoff}s."), false);
                if sleep_unless(&stop, Duration::from_secs(backoff)) {
                    return;
                }
                backoff = (backoff * 2).min(300);
                continue;
            }
        };
        backoff = 5;
        attention(None);
        crate::log::log(format!("instagram {}: reading account {uid} (@{account})", source.name));
        if !account.is_empty() && account != source.name {
            system(format!("Instagram: this token belongs to @{account}, so its live comments are shown here."));
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut live_id = String::new();
        let mut offline_logged = false;
        // newest sign of life of the listed live (Unix seconds), and whether it was reported as stale
        let mut active_at: i64 = 0;
        let mut stale_logged = false;
        loop {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let path = format!("/{uid}/live_media?fields=id,timestamp,comments.limit(50){{id,text,username,timestamp,from}}");
            match api_get(&path, &token) {
                Ok(v) => {
                    backoff = 5;
                    let live = v["data"].as_array().and_then(|a| a.first()).cloned();
                    match live {
                        Some(l) => {
                            let id = l["id"].as_str().unwrap_or_default().to_string();
                            let fresh = id != live_id;
                            let now_s = now() as i64;
                            if fresh {
                                crate::log::log(format!("instagram {}: live {id} found, {} comments", source.name, l["comments"]["data"].as_array().map(|a| a.len()).unwrap_or(0)));
                                live_id = id;
                                offline_logged = false;
                                stale_logged = false;
                                seen.clear();
                                // a live without a start time counts from now
                                active_at = last_activity(&l).unwrap_or(now_s);
                            }
                            let was_stale = now_s - active_at > STALE_AFTER;
                            let new = new_comments(&l, &mut seen);
                            if !new.is_empty() {
                                active_at = active_at.max(last_activity(&l).unwrap_or(now_s)).max(if fresh { 0 } else { now_s });
                            }
                            let stale = now_s - active_at > STALE_AFTER;
                            if stale {
                                if !stale_logged {
                                    stale_logged = true;
                                    crate::log::log(format!("instagram {}: live {live_id} still listed, nothing new for {} min: counted as ended", source.name, (now_s - active_at) / 60));
                                }
                                status("Offline (your last live is still listed by Instagram, but nothing happened for 20 min)".into(), false);
                                if sleep_unless(&stop, OFFLINE_EVERY) {
                                    return;
                                }
                                continue;
                            }
                            if fresh || was_stale {
                                stale_logged = false;
                                system(format!("Instagram chat connected (@{})", if account.is_empty() { &source.name } else { &account }));
                            }
                            status("Live".into(), true);
                            for c in new {
                                if let Some(m) = comment_message(&source, &store, &c) {
                                    let _ = events.send(Event::Message(Arc::new(m)));
                                }
                            }
                            ctx.request_repaint();
                            if sleep_unless(&stop, LIVE_EVERY) {
                                return;
                            }
                        }
                        None => {
                            if !offline_logged {
                                offline_logged = true;
                                crate::log::log(format!("instagram {}: no live right now (answer: {})", source.name, v.to_string().chars().take(200).collect::<String>()));
                            }
                            if !live_id.is_empty() {
                                live_id.clear();
                                system("Instagram live ended".into());
                            }
                            status("Offline (checks every 30 s)".into(), false);
                            if sleep_unless(&stop, OFFLINE_EVERY) {
                                return;
                            }
                            if (is_ig_token(&token) || split_account(&token).0.is_some()) && now().saturating_sub(made_at) > REFRESH_AFTER {
                                continue 'outer;
                            }
                        }
                    }
                }
                Err(ApiError::Token(m)) => {
                    crate::log::log(format!("instagram {}: token refused: {m}", source.name));
                    status(format!("Not connected: Instagram refused the token ({m})"), false);
                    attention(Some(("Instagram refused the access token: log in again (Settings, TikTok & Instagram).".into(), Fix::OpenLive)));
                    return;
                }
                Err(ApiError::Slow) => {
                    status("Instagram asks to slow down. Trying again in 2 minutes.".into(), !live_id.is_empty());
                    if sleep_unless(&stop, Duration::from_secs(120)) {
                        return;
                    }
                }
                Err(ApiError::Unsupported(e)) => {
                    crate::log::log(format!("instagram: live_media refused: {e}"));
                    status(format!("Not connected: Instagram doesn't give live comments to this token ({e}). Trying again in 10 minutes."), false);
                    if sleep_unless(&stop, Duration::from_secs(600)) {
                        return;
                    }
                }
                Err(ApiError::Other(e)) => {
                    crate::log::log(format!("instagram {}: live_media error: {e}", source.name));
                    status(format!("Could not reach Instagram ({e}). Retrying in {backoff}s."), !live_id.is_empty());
                    if sleep_unless(&stop, Duration::from_secs(backoff)) {
                        return;
                    }
                    backoff = (backoff * 2).min(300);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stale_lives() {
        let l = json!({"id": "1", "timestamp": "2026-12-16T12:07:00+0000", "comments": {"data": [
            {"id": "c1", "timestamp": "2026-12-16T12:20:00+0000"}, {"id": "c2", "timestamp": "2026-12-16T12:10:00+0000"}]}});
        assert_eq!(last_activity(&l), unix("2026-12-16T12:20:00+0000"));
        assert_eq!(unix("2026-12-16T12:20:00+0000"), Some(1_797_423_600));
        assert_eq!(last_activity(&json!({"id": "1"})), None);
    }

    #[test]
    fn account_tokens() {
        assert_eq!(split_account("17841400|EAAxyz"), (Some("17841400"), "EAAxyz"));
        assert_eq!(split_account("EAAxyz"), (None, "EAAxyz"));
        assert_eq!(split_account("IGAA|x"), (None, "IGAA|x"));
    }

    #[test]
    fn token_kinds() {
        assert!(is_ig_token("IGAAabc"));
        assert!(!is_ig_token("EAAabc"));
    }

    #[test]
    fn errors_are_sorted() {
        assert_eq!(classify(400, r#"{"error":{"message":"bad token","code":190}}"#), Err(ApiError::Token("bad token".into())));
        assert_eq!(classify(400, r#"{"error":{"message":"slow","code":4}}"#), Err(ApiError::Slow));
        assert_eq!(classify(500, "not json"), Err(ApiError::Other("HTTP 500".into())));
        assert_eq!(
            classify(400, r#"{"error":{"message":"Unsupported get request","code":100}}"#),
            Err(ApiError::Unsupported("Unsupported get request".into()))
        );
        assert!(classify(200, r#"{"data":[]}"#).is_ok());
    }

    #[test]
    fn new_comments_oldest_first_and_once() {
        let live = json!({"id": "1", "comments": {"data": [
            {"id": "c2", "text": "second", "username": "b", "timestamp": "2026-12-14T20:00:02+0000"},
            {"id": "c1", "text": "first", "username": "a", "timestamp": "2026-12-14T20:00:01+0000"}]}});
        let mut seen = HashSet::new();
        let got = new_comments(&live, &mut seen);
        assert_eq!(got.iter().map(|c| c["id"].as_str().unwrap()).collect::<Vec<_>>(), ["c1", "c2"]);
        assert!(new_comments(&live, &mut seen).is_empty());
    }
}
