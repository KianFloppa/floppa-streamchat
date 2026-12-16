//! Twitch EventSub over WebSocket (official): things IRC doesn't carry.
//! - AutoMod held messages (moderators): shown with Allow / Deny in the right-click menu
//! - messages of restricted suspicious users, which only moderators see
//! - channel point redemptions (your own channel) in the reward's color, with Complete / Refund
//!   for rewards made in this app; built-in rewards (emote unlocks, highlights...); status changes
//! - hype trains (your own channel)
//! The app keeps `channels` up to date (where you are a moderator or the streamer); new ones are
//! subscribed within a few seconds. Subscriptions belong to the session and end with it.

use crate::model::{Event, Highlight, Message, MsgAction, Source};
use crate::store::Store;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::mpsc::Sender;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct EsChannel {
    pub login: String,
    pub room_id: String,
    /// Your own channel (redemptions, hype trains).
    pub owner: bool,
}

pub type Channels = Arc<RwLock<Vec<EsChannel>>>;

pub fn start(store: Arc<Store>, channels: Channels, events: Sender<Event>, ctx: egui::Context) {
    std::thread::Builder::new()
        .name("eventsub".into())
        .spawn(move || run(store, channels, events, ctx))
        .expect("spawn eventsub");
}

type Ws = tungstenite::WebSocket<crate::net::TlsStream>;

fn connect(url: &str) -> Result<Ws, String> {
    let host = url.trim_start_matches("wss://").split('/').next().unwrap_or("").to_string();
    let tls = crate::net::connect_tls(&host, 443)?;
    tls.sock.set_read_timeout(Some(Duration::from_secs(15))).ok();
    let req = tungstenite::http::Request::builder()
        .uri(url)
        .header("Host", &host)
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", tungstenite::handshake::client::generate_key())
        .body(())
        .map_err(|e| e.to_string())?;
    let (ws, _) = tungstenite::client(req, tls).map_err(|e| e.to_string())?;
    ws.get_ref().sock.set_read_timeout(Some(Duration::from_millis(500))).ok();
    Ok(ws)
}

fn run(store: Arc<Store>, channels: Channels, events: Sender<Event>, ctx: egui::Context) {
    let mut backoff = 5;
    loop {
        // Nothing to do without a login or without channels where you moderate.
        let Some(acc) = store.account.read().unwrap().clone() else {
            std::thread::sleep(Duration::from_secs(10));
            continue;
        };
        if channels.read().unwrap().is_empty() {
            std::thread::sleep(Duration::from_secs(5));
            continue;
        }
        let mut ws = match connect("wss://eventsub.wss.twitch.tv/ws") {
            Ok(ws) => ws,
            Err(e) => {
                crate::log::log(format!("eventsub: connect failed: {e}"));
                std::thread::sleep(Duration::from_secs(backoff));
                backoff = (backoff * 2).min(120);
                continue;
            }
        };
        let mut session = String::new();
        let mut keepalive = Duration::from_secs(30);
        let mut last_msg = Instant::now();
        let mut subscribed: HashSet<EsChannel> = HashSet::new();
        store.own_redemptions_live.store(false, std::sync::atomic::Ordering::Relaxed);
        let mut last_check = Instant::now() - Duration::from_secs(60);
        loop {
            // logged out or another account: start over
            if store.account.read().unwrap().as_ref().map(|a| &a.user_id) != Some(&acc.user_id) {
                let _ = ws.close(None);
                break;
            }
            if !session.is_empty() && last_check.elapsed() > Duration::from_secs(5) {
                last_check = Instant::now();
                let want: Vec<EsChannel> = channels.read().unwrap().clone();
                for ch in want {
                    if subscribed.insert(ch.clone()) {
                        subscribe(&store, &session, &acc.user_id, &ch);
                    }
                }
            }
            if last_msg.elapsed() > keepalive + Duration::from_secs(10) {
                crate::log::log("eventsub: no keepalive, reconnecting");
                break;
            }
            let text = match ws.read() {
                Ok(tungstenite::Message::Text(t)) => t,
                Ok(tungstenite::Message::Close(_)) => break,
                Ok(_) => continue,
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                Err(_) => break,
            };
            last_msg = Instant::now();
            let Ok(v) = serde_json::from_str::<Value>(text.as_str()) else { continue };
            match v["metadata"]["message_type"].as_str().unwrap_or("") {
                "session_welcome" => {
                    session = v["payload"]["session"]["id"].as_str().unwrap_or_default().to_string();
                    keepalive = Duration::from_secs(v["payload"]["session"]["keepalive_timeout_seconds"].as_u64().unwrap_or(30));
                    backoff = 5;
                }
                "session_reconnect" => break,
                "notification" => {
                    let kind = v["payload"]["subscription"]["type"].as_str().unwrap_or("");
                    if kind == "channel.follow" {
                        let ev = &v["payload"]["event"];
                        let mut m = base(ev);
                        m.system_text = Some(format!("{} followed", m.display_name));
                        m.highlight = Highlight::Notice;
                        let _ = events.send(Event::Activity(Arc::new(m)));
                        ctx.request_repaint();
                    } else if kind == "channel.channel_points_custom_reward_redemption.update" {
                        let ev = &v["payload"]["event"];
                        let done = ev["status"].as_str() == Some("fulfilled");
                        if let Some(id) = ev["id"].as_str() {
                            store.resolved_redemptions.write().unwrap().insert(id.to_string(), done);
                        }
                        let mut m = base(ev);
                        let title = ev["reward"]["title"].as_str().unwrap_or("a reward");
                        m.system_text = Some(if done {
                            format!("Completed: {title} for {}", m.display_name)
                        } else {
                            format!("Refunded: {title} for {}", m.display_name)
                        });
                        m.highlight = Highlight::Notice;
                        let _ = events.send(Event::Activity(Arc::new(m)));
                        ctx.request_repaint();
                    } else if kind == "channel.channel_points_automatic_reward_redemption.add" {
                        let (m, in_chat) = automatic(&v["payload"]["event"]);
                        let m = Arc::new(m);
                        let _ = events.send(if in_chat { Event::Message(m) } else { Event::Activity(m) });
                        ctx.request_repaint();
                    } else if let Some(m) = notification(&store, kind, &v["payload"]["event"]) {
                        let _ = events.send(Event::Message(Arc::new(m)));
                        ctx.request_repaint();
                    }
                }
                "revocation" => {
                    crate::log::log(format!("eventsub: revoked {}", v["payload"]["subscription"]["type"]));
                }
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

fn subscribe(store: &Store, session: &str, me: &str, ch: &EsChannel) {
    let modr = json!({ "broadcaster_user_id": ch.room_id, "moderator_user_id": me });
    let own = json!({ "broadcaster_user_id": ch.room_id });
    let mut list: Vec<(&str, &str, Value)> = vec![
        ("automod.message.hold", "2", modr.clone()),
        ("channel.suspicious_user.message", "1", modr.clone()),
        ("channel.follow", "2", modr),
    ];
    if ch.owner {
        // Reward colors and which rewards this app may complete (fails quietly without channel points).
        if let Err(e) = super::rewards::load(store, &ch.room_id) {
            crate::log::log(format!("rewards: {e}"));
        }
        list.push(("channel.channel_points_custom_reward_redemption.add", "1", own.clone()));
        list.push(("channel.channel_points_custom_reward_redemption.update", "1", own.clone()));
        list.push(("channel.channel_points_automatic_reward_redemption.add", "2", own.clone()));
        list.push(("channel.hype_train.begin", "2", own.clone()));
        list.push(("channel.hype_train.end", "2", own));
    }
    for (kind, version, condition) in list {
        let body = json!({ "type": kind, "version": version, "condition": condition, "transport": { "method": "websocket", "session_id": session } });
        match super::api::helix_call(store, "POST", "eventsub/subscriptions", Some(body)) {
            Ok(_) if kind == "channel.channel_points_custom_reward_redemption.add" => {
                store.own_redemptions_live.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            Ok(_) => {}
            Err(e) => crate::log::log(format!("eventsub: {kind} for #{}: {e}", ch.login)),
        }
    }
}

fn base(ev: &Value) -> Message {
    let login = ev["broadcaster_user_login"].as_str().unwrap_or_default();
    let mut m = Message::new(Source::twitch(login));
    m.user_login = ev["user_login"].as_str().unwrap_or_default().to_string();
    m.user_id = ev["user_id"].as_str().unwrap_or_default().to_string();
    m.display_name = ev["user_name"].as_str().unwrap_or(&m.user_login).to_string();
    m.color = crate::model::default_color(&m.user_login);
    m
}

fn text_message(m: &mut Message, text: &str) {
    m.text = text.to_string();
    for w in text.split(' ').filter(|w| !w.is_empty()) {
        crate::emoji::push_word(w, &mut m.elems, crate::model::text_elems);
    }
}

/// A built-in channel point reward (not one you made). Returns the message and whether it belongs
/// in chat; highlights, sub-only messages, giant emotes and message effects already come with the
/// chat message itself, so those only go to the activity feed.
fn automatic(ev: &Value) -> (Message, bool) {
    let mut m = base(ev);
    let r = &ev["reward"];
    let cost = r["channel_points"].as_u64().or(r["cost"].as_u64()).unwrap_or(0);
    let emote = r["emote"]["name"].as_str().or(r["unlocked_emote"]["name"].as_str()).unwrap_or("");
    let (title, in_chat) = match r["type"].as_str().unwrap_or("") {
        "send_highlighted_message" => ("Highlight My Message".to_string(), false),
        "single_message_bypass_sub_mode" => ("Send a Message in Sub-Only Mode".to_string(), false),
        "gigantify_an_emote" => ("Gigantify an Emote".to_string(), false),
        "message_effect" => ("Message Effects".to_string(), false),
        "random_sub_emote_unlock" => (format!("Unlock a Random Sub Emote{}", if emote.is_empty() { String::new() } else { format!(": {emote}") }), true),
        "chosen_sub_emote_unlock" => (format!("Choose an Emote to Unlock{}", if emote.is_empty() { String::new() } else { format!(": {emote}") }), true),
        "chosen_modified_sub_emote_unlock" => (format!("Modify a Single Emote{}", if emote.is_empty() { String::new() } else { format!(": {emote}") }), true),
        other => (other.replace('_', " "), true),
    };
    m.system_text = Some(format!("{} redeemed {title} - {} points", m.display_name, fmt_points(cost)));
    m.highlight = Highlight::Redeemed;
    (m, in_chat)
}

/// 12500 -> "12.5K" like Twitch, small numbers as they are.
pub fn fmt_points(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{}M", trim_num(n as f64 / 1_000_000.0))
    } else if n >= 10_000 {
        format!("{}K", trim_num(n as f64 / 1_000.0))
    } else {
        n.to_string()
    }
}

fn trim_num(x: f64) -> String {
    let s = format!("{x:.1}");
    s.trim_end_matches(".0").to_string()
}

fn notification(store: &Store, kind: &str, ev: &Value) -> Option<Message> {
    match kind {
        "automod.message.hold" => {
            let mut m = base(ev);
            let reason = match ev["reason"].as_str() {
                Some("blocked_term") => "a blocked term".to_string(),
                _ => ev["automod"]["category"].as_str().map(|c| format!("AutoMod ({c})")).unwrap_or_else(|| "AutoMod".into()),
            };
            m.system_text = Some(format!("Held by {reason}: only moderators see this. Right-click to allow or deny."));
            text_message(&mut m, ev["message"]["text"].as_str().unwrap_or_default());
            m.highlight = Highlight::Paid(egui::Color32::from_rgb(0x5a, 0x3a, 0x10));
            m.action = Some(MsgAction::Automod { msg_id: ev["message_id"].as_str()?.to_string() });
            Some(m)
        }
        "channel.suspicious_user.message" => {
            // Monitored users' messages already show in chat; restricted ones only reach moderators.
            if ev["low_trust_status"].as_str() != Some("restricted") {
                return None;
            }
            let mut m = base(ev);
            m.system_text = Some("Restricted user: only moderators see this message".into());
            text_message(&mut m, ev["message"]["text"].as_str().unwrap_or_default());
            m.highlight = Highlight::Paid(egui::Color32::from_rgb(0x4a, 0x1e, 0x1e));
            Some(m)
        }
        "channel.channel_points_custom_reward_redemption.add" => {
            let mut m = base(ev);
            let title = ev["reward"]["title"].as_str().unwrap_or("a reward");
            let cost = ev["reward"]["cost"].as_u64().unwrap_or(0);
            let reward_id = ev["reward"]["id"].as_str().unwrap_or_default();
            // Your own channel: the reward's own color; Complete / Refund only where Twitch allows it.
            let known = store.rewards.read().unwrap().get(reward_id).copied();
            let waiting = ev["status"].as_str() == Some("unfulfilled");
            let state = match (waiting, known) {
                (false, _) => " (done automatically)",
                (true, Some((_, true))) | (true, None) => " (right-click: Complete or Refund)",
                (true, Some((_, false))) => " (waiting in your Twitch reward queue)",
            };
            m.system_text = Some(format!("{} redeemed {title} - {} points{state}", m.display_name, fmt_points(cost)));
            text_message(&mut m, ev["user_input"].as_str().unwrap_or_default());
            m.highlight = match known {
                Some((c, _)) => Highlight::Paid(c),
                None => Highlight::Redeemed,
            };
            if waiting && known.is_none_or(|k| k.1) {
                m.action = Some(MsgAction::Redemption {
                    reward_id: ev["reward"]["id"].as_str()?.to_string(),
                    id: ev["id"].as_str()?.to_string(),
                });
            }
            Some(m)
        }
        "channel.hype_train.begin" | "channel.hype_train.end" => {
            let login = ev["broadcaster_user_login"].as_str().unwrap_or_default();
            let mut m = Message::new(Source::twitch(login));
            let level = ev["level"].as_u64().unwrap_or(1);
            m.system_text = Some(if kind.ends_with("begin") {
                "A hype train started!".to_string()
            } else {
                format!("The hype train ended at level {level}")
            });
            m.highlight = Highlight::Notice;
            Some(m)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_like_twitch() {
        assert_eq!(fmt_points(500), "500");
        assert_eq!(fmt_points(9999), "9999");
        assert_eq!(fmt_points(12_500), "12.5K");
        assert_eq!(fmt_points(50_000), "50K");
        assert_eq!(fmt_points(1_200_000), "1.2M");
    }

    #[test]
    fn built_in_rewards() {
        let ev = json!({ "broadcaster_user_login": "kian", "user_login": "a", "user_name": "A",
            "reward": { "type": "random_sub_emote_unlock", "channel_points": 2400, "emote": { "id": "1", "name": "kianHype" } } });
        let (m, chat) = automatic(&ev);
        assert!(chat);
        assert_eq!(m.system_text.as_deref(), Some("A redeemed Unlock a Random Sub Emote: kianHype - 2400 points"));
        let ev = json!({ "broadcaster_user_login": "kian", "user_login": "a", "user_name": "A", "reward": { "type": "send_highlighted_message", "channel_points": 300 } });
        assert!(!automatic(&ev).1);
    }

    #[test]
    fn own_redemption_buttons_only_for_app_rewards() {
        let store = Store::default();
        store.rewards.write().unwrap().insert("dash".into(), (egui::Color32::RED, false));
        store.rewards.write().unwrap().insert("app".into(), (egui::Color32::BLUE, true));
        let ev = |rid: &str| json!({ "broadcaster_user_login": "kian", "user_login": "a", "user_name": "A", "id": "r1", "status": "unfulfilled",
            "user_input": "hi", "reward": { "id": rid, "title": "Hydrate", "cost": 1000 } });
        let kind = "channel.channel_points_custom_reward_redemption.add";
        let m = notification(&store, kind, &ev("dash")).unwrap();
        assert!(m.action.is_none());
        assert_eq!(m.highlight, Highlight::Paid(egui::Color32::RED));
        let m = notification(&store, kind, &ev("app")).unwrap();
        assert!(m.action.is_some());
    }
}
