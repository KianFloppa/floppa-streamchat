//! Data shared between the network threads and the UI: emotes, badges, account.

use crate::model::{Badge, Emote};
use crate::twitch::auth::Account;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

#[derive(Default)]
pub struct Store {
    /// BTTV / FFZ / 7TV global emotes by name.
    pub global_emotes: RwLock<HashMap<String, Emote>>,
    /// Channel login -> third-party channel emotes by name.
    pub channel_emotes: RwLock<HashMap<String, HashMap<String, Emote>>>,
    /// Twitch emotes seen in chat (for tab completion).
    pub seen_twitch_emotes: RwLock<HashMap<String, Emote>>,
    /// Twitch emotes the logged-in account owns (sub emotes etc.), for own messages, picker, Tab.
    pub my_emotes: RwLock<HashMap<String, Emote>>,
    /// "set/version" -> badge, from Twitch (needs login) or built in.
    pub global_badges: RwLock<HashMap<String, Badge>>,
    /// Channel login -> "set/version" -> badge.
    pub channel_badges: RwLock<HashMap<String, HashMap<String, Badge>>>,
    pub account: RwLock<Option<Account>>,
    pub room_ids: RwLock<HashMap<String, String>>,
    /// Lowercase words that highlight a message (your name + custom words).
    pub highlight_words: RwLock<Vec<String>>,
    /// Load recent messages when joining a Twitch channel.
    pub load_history: std::sync::atomic::AtomicBool,
    /// "Twitch style": cheer images, gift bombs as one line, colored sub / bits notices.
    pub twitch_style: std::sync::atomic::AtomicBool,
    /// Cheer images per channel id ("" = global): (prefix lower case, tiers (min bits, image, color)).
    pub cheermotes: RwLock<HashMap<String, Vec<(String, Vec<(u64, Arc<str>, egui::Color32)>)>>>,
    /// Channel points of your own channel: reward id -> (color, made by this app). Only rewards
    /// made by this app can be completed or refunded here (a Twitch rule).
    pub rewards: RwLock<HashMap<String, (egui::Color32, bool)>>,
    /// EventSub delivers redemptions of your own channel (so IRC copies of them are skipped).
    pub own_redemptions_live: std::sync::atomic::AtomicBool,
    /// Redemption id -> true when completed, false when refunded.
    pub resolved_redemptions: RwLock<HashMap<String, bool>>,
    /// YouTube source name -> the live video its chat reader is on (sending needs the video's live chat id)
    pub yt_live_video: RwLock<HashMap<String, String>>,
}

impl Store {
    pub fn find_emote(&self, channel: &str, word: &str) -> Option<Emote> {
        if let Some(e) = self.channel_emotes.read().unwrap().get(channel).and_then(|m| m.get(word)) {
            return Some(e.clone());
        }
        self.global_emotes.read().unwrap().get(word).cloned()
    }

    pub fn is_highlight(&self, text: &str) -> bool {
        let words = self.highlight_words.read().unwrap();
        if words.is_empty() {
            return false;
        }
        let lower = text.to_lowercase();
        words.iter().any(|w| {
            if w.is_empty() {
                return false;
            }
            lower.match_indices(w.as_str()).any(|(i, _)| {
                let before = lower[..i].chars().next_back();
                let after = lower[i + w.len()..].chars().next();
                let boundary = |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
                boundary(before) && boundary(after)
            })
        })
    }

    /// Emotes for the picker: (section title, emotes sorted by name).
    pub fn emote_sections(&self, channel: &str) -> Vec<(String, Vec<Emote>)> {
        let sort = |m: Vec<Emote>| {
            let mut v = m;
            v.sort_by_key(|e| e.name.to_lowercase());
            v
        };
        let mut out = Vec::new();
        if let Some(m) = self.channel_emotes.read().unwrap().get(channel) {
            if !m.is_empty() {
                out.push((format!("#{channel}"), sort(m.values().cloned().collect())));
            }
        }
        let mine: Vec<Emote> = self.my_emotes.read().unwrap().values().cloned().collect();
        if !mine.is_empty() {
            out.push(("Your Twitch emotes".to_string(), sort(mine)));
        }
        let seen: Vec<Emote> = self.seen_twitch_emotes.read().unwrap().values().cloned().collect();
        if !seen.is_empty() {
            out.push(("Twitch emotes seen in chat".to_string(), sort(seen)));
        }
        out.push(("Global".to_string(), sort(self.global_emotes.read().unwrap().values().cloned().collect())));
        out
    }

    pub fn emote_names(&self, channel: &str) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        if let Some(m) = self.channel_emotes.read().unwrap().get(channel) {
            v.extend(m.keys().cloned());
        }
        v.extend(self.global_emotes.read().unwrap().keys().cloned());
        v.extend(self.seen_twitch_emotes.read().unwrap().keys().cloned());
        v.extend(self.my_emotes.read().unwrap().keys().cloned());
        v.sort_unstable_by_key(|s| s.to_lowercase());
        v.dedup();
        v
    }
}
