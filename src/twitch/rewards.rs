//! Channel points of your own channel through the official Twitch API.
//!
//! What Twitch allows (and what it doesn't, see the site's Limitations page):
//! - every reward can be listed (title, cost, color, paused, enabled)
//! - only rewards made by this app can be changed, deleted, completed or refunded
//! - viewers can't see their points balance, redeem, or claim the bonus chest through the API

use super::api::helix_call;
use crate::store::Store;
use egui::Color32;
use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub struct Reward {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub cost: u64,
    pub color: Color32,
    pub enabled: bool,
    pub paused: bool,
    pub input: bool,
    pub skip_queue: bool,
    pub cooldown: u64,
    pub max_per_stream: u64,
    /// Made by this app: only these can be changed and their redemptions completed or refunded.
    pub manageable: bool,
}

#[derive(Clone, Debug)]
pub struct Redemption {
    pub id: String,
    pub reward_id: String,
    pub reward_title: String,
    pub cost: u64,
    pub user: String,
    pub input: String,
    pub time: String,
}

/// New reward or changes to one (all fields are sent).
#[derive(Clone, Debug)]
pub struct RewardForm {
    pub title: String,
    pub cost: String,
    pub prompt: String,
    pub input: bool,
    pub skip_queue: bool,
    pub cooldown_min: String,
    pub max_per_stream: String,
    pub color: [u8; 3],
}

impl Default for RewardForm {
    fn default() -> Self {
        RewardForm {
            title: String::new(),
            cost: "1000".into(),
            prompt: String::new(),
            input: false,
            skip_queue: false,
            cooldown_min: String::new(),
            max_per_stream: String::new(),
            color: [0x91, 0x46, 0xff],
        }
    }
}

impl RewardForm {
    pub fn from_reward(r: &Reward) -> Self {
        RewardForm {
            title: r.title.clone(),
            cost: r.cost.to_string(),
            prompt: r.prompt.clone(),
            input: r.input,
            skip_queue: r.skip_queue,
            cooldown_min: if r.cooldown > 0 { (r.cooldown / 60).max(1).to_string() } else { String::new() },
            max_per_stream: if r.max_per_stream > 0 { r.max_per_stream.to_string() } else { String::new() },
            color: [r.color.r(), r.color.g(), r.color.b()],
        }
    }

    /// The JSON body for Create / Update Custom Reward, or a short error for the form.
    pub fn body(&self) -> Result<Value, String> {
        let title = self.title.trim();
        if title.is_empty() || title.chars().count() > 45 {
            return Err("The title needs 1 to 45 letters".into());
        }
        let cost: u64 = self.cost.trim().replace(['.', ','], "").parse().map_err(|_| "The cost must be a number".to_string())?;
        if cost == 0 {
            return Err("The cost must be at least 1".into());
        }
        if self.input && self.prompt.trim().is_empty() {
            return Err("Write a text for viewers when they have to type something".into());
        }
        let num = |s: &str| s.trim().parse::<u64>().ok().filter(|n| *n > 0);
        let cooldown = num(&self.cooldown_min);
        let max = num(&self.max_per_stream);
        let [r, g, b] = self.color;
        Ok(json!({
            "title": title,
            "cost": cost,
            "prompt": self.prompt.trim(),
            "is_user_input_required": self.input,
            "should_redemptions_skip_request_queue": self.skip_queue,
            "background_color": format!("#{r:02X}{g:02X}{b:02X}"),
            "is_global_cooldown_enabled": cooldown.is_some(),
            "global_cooldown_seconds": cooldown.map(|m| m * 60).unwrap_or(60),
            "is_max_per_stream_enabled": max.is_some(),
            "max_per_stream": max.unwrap_or(1),
        }))
    }
}

pub fn parse_color(hex: &str) -> Color32 {
    let h = hex.trim_start_matches('#');
    let p = |i: usize| h.get(i..i + 2).and_then(|s| u8::from_str_radix(s, 16).ok()).unwrap_or(0x91);
    if h.len() >= 6 { Color32::from_rgb(p(0), p(2), p(4)) } else { Color32::from_rgb(0x91, 0x46, 0xff) }
}

fn parse_reward(v: &Value, manageable: bool) -> Reward {
    Reward {
        id: v["id"].as_str().unwrap_or_default().to_string(),
        title: v["title"].as_str().unwrap_or_default().to_string(),
        prompt: v["prompt"].as_str().unwrap_or_default().to_string(),
        cost: v["cost"].as_u64().unwrap_or(0),
        color: parse_color(v["background_color"].as_str().unwrap_or("")),
        enabled: v["is_enabled"].as_bool().unwrap_or(true),
        paused: v["is_paused"].as_bool().unwrap_or(false),
        input: v["is_user_input_required"].as_bool().unwrap_or(false),
        skip_queue: v["should_redemptions_skip_request_queue"].as_bool().unwrap_or(false),
        cooldown: if v["global_cooldown_setting"]["is_enabled"].as_bool() == Some(true) {
            v["global_cooldown_setting"]["global_cooldown_seconds"].as_u64().unwrap_or(0)
        } else {
            0
        },
        max_per_stream: if v["max_per_stream_setting"]["is_enabled"].as_bool() == Some(true) {
            v["max_per_stream_setting"]["max_per_stream"].as_u64().unwrap_or(0)
        } else {
            0
        },
        manageable,
    }
}

/// All rewards of your channel (room = your user id), app-made ones marked. Also fills
/// `store.rewards` so chat knows reward colors and where Complete / Refund works.
pub fn load(store: &Store, room: &str) -> Result<Vec<Reward>, String> {
    let all = helix_call(store, "GET", &format!("channel_points/custom_rewards?broadcaster_id={room}"), None).map_err(explain)?;
    let mine = helix_call(store, "GET", &format!("channel_points/custom_rewards?broadcaster_id={room}&only_manageable_rewards=true"), None)
        .unwrap_or(Value::Null);
    let mine: Vec<&str> = mine["data"].as_array().map(|a| a.iter().filter_map(|r| r["id"].as_str()).collect()).unwrap_or_default();
    let mut list: Vec<Reward> = all["data"]
        .as_array()
        .map(|a| a.iter().map(|r| parse_reward(r, mine.contains(&r["id"].as_str().unwrap_or_default()))).collect())
        .unwrap_or_default();
    list.sort_by_key(|r| r.cost);
    let mut map = store.rewards.write().unwrap();
    map.clear();
    for r in &list {
        map.insert(r.id.clone(), (r.color, r.manageable));
    }
    Ok(list)
}

/// Waiting redemptions of the app-made rewards (Twitch shows the others only to the app that made them).
pub fn queue(store: &Store, room: &str, rewards: &[Reward]) -> Vec<Redemption> {
    let mut out = Vec::new();
    for r in rewards.iter().filter(|r| r.manageable) {
        let Ok(v) = helix_call(
            store,
            "GET",
            &format!("channel_points/custom_rewards/redemptions?broadcaster_id={room}&reward_id={}&status=UNFULFILLED&first=50", r.id),
            None,
        ) else {
            continue;
        };
        for d in v["data"].as_array().into_iter().flatten() {
            out.push(Redemption {
                id: d["id"].as_str().unwrap_or_default().to_string(),
                reward_id: r.id.clone(),
                reward_title: r.title.clone(),
                cost: r.cost,
                user: d["user_name"].as_str().unwrap_or_default().to_string(),
                input: d["user_input"].as_str().unwrap_or_default().to_string(),
                time: d["redeemed_at"].as_str().unwrap_or_default().get(11..16).unwrap_or("").to_string(),
            });
        }
    }
    out.sort_by(|a, b| a.time.cmp(&b.time));
    out
}

pub fn create(store: &Store, room: &str, form: &RewardForm) -> Result<String, String> {
    let body = form.body()?;
    helix_call(store, "POST", &format!("channel_points/custom_rewards?broadcaster_id={room}"), Some(body)).map_err(explain)?;
    Ok(format!("Reward \"{}\" created", form.title.trim()))
}

pub fn update(store: &Store, room: &str, id: &str, body: Value) -> Result<(), String> {
    helix_call(store, "PATCH", &format!("channel_points/custom_rewards?broadcaster_id={room}&id={id}"), Some(body)).map(|_| ()).map_err(explain)
}

pub fn delete(store: &Store, room: &str, id: &str) -> Result<(), String> {
    helix_call(store, "DELETE", &format!("channel_points/custom_rewards?broadcaster_id={room}&id={id}"), None).map(|_| ()).map_err(explain)
}

/// Twitch's error texts in plain words.
fn explain(e: String) -> String {
    let l = e.to_lowercase();
    if l.contains("partner") || l.contains("affiliate") {
        "Channel points need a Twitch Affiliate or Partner channel".into()
    } else if l.contains("scope") || l.contains("missing") {
        format!("{e}. Log out and log in once in Settings, Accounts to allow channel points")
    } else if l.contains("client") || l.contains("forbidden") || l.contains("403") {
        format!("{e}: only rewards made in this app can be changed here")
    } else if l.contains("duplicate") {
        "A reward with this title already exists".into()
    } else {
        e
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_checks() {
        let mut f = RewardForm { title: "Hydrate".into(), ..Default::default() };
        let b = f.body().unwrap();
        assert_eq!(b["cost"], 1000);
        assert_eq!(b["background_color"], "#9146FF");
        assert_eq!(b["is_global_cooldown_enabled"], false);
        f.cooldown_min = "5".into();
        f.cost = "2.500".into();
        let b = f.body().unwrap();
        assert_eq!(b["global_cooldown_seconds"], 300);
        assert_eq!(b["cost"], 2500);
        f.input = true;
        assert!(f.body().is_err());
        f.title = String::new();
        assert!(f.body().is_err());
    }

    #[test]
    fn json_key_variable() {
        let key = "is_paused";
        assert_eq!(json!({ key: true })["is_paused"], true);
    }

    #[test]
    fn colors() {
        assert_eq!(parse_color("#FF0000"), Color32::from_rgb(255, 0, 0));
        assert_eq!(parse_color("bad"), Color32::from_rgb(0x91, 0x46, 0xff));
    }
}
