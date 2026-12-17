//! Chat data model shared by Twitch, YouTube and the UI.

use egui::Color32;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Platform {
    Twitch,
    YouTube,
    Kick,
    TikTok,
    Instagram,
}

impl Platform {
    pub fn tag(self) -> &'static str {
        match self {
            Platform::Twitch => "TW",
            Platform::YouTube => "YT",
            Platform::Kick => "KK",
            Platform::TikTok => "TT",
            Platform::Instagram => "IG",
        }
    }
    pub fn color(self) -> Color32 {
        match self {
            Platform::Twitch => Color32::from_rgb(0x91, 0x46, 0xFF),
            Platform::YouTube => Color32::from_rgb(0xE5, 0x1A, 0x1A),
            Platform::Kick => Color32::from_rgb(0x53, 0xFC, 0x18),
            Platform::TikTok => Color32::from_rgb(0x25, 0xF4, 0xEE),
            Platform::Instagram => crate::instagram::PINK,
        }
    }
    /// The platform's color for text on the dark background (viewer counts): a little lighter where needed.
    pub fn text_color(self) -> Color32 {
        match self {
            Platform::Twitch => Color32::from_rgb(0xB4, 0x8C, 0xFF),
            Platform::YouTube => Color32::from_rgb(0xFF, 0x5C, 0x52),
            Platform::Kick => Color32::from_rgb(0x53, 0xFC, 0x18),
            Platform::TikTok => Color32::from_rgb(0x25, 0xF4, 0xEE),
            Platform::Instagram => Color32::from_rgb(0xFF, 0x6E, 0xB0),
        }
    }
    /// Text color on the tag box (dark on the bright Kick green and TikTok cyan).
    pub fn tag_text(self) -> Color32 {
        match self {
            Platform::Kick | Platform::TikTok => Color32::from_rgb(0x10, 0x10, 0x10),
            _ => Color32::WHITE,
        }
    }
    /// Small square icon of the platform (its own website icon, as PNG through Google's icon service).
    pub fn icon_url(self) -> &'static str {
        match self {
            Platform::Twitch => "https://www.google.com/s2/favicons?domain=twitch.tv&sz=64",
            Platform::YouTube => "https://www.google.com/s2/favicons?domain=youtube.com&sz=64",
            Platform::Kick => "https://www.google.com/s2/favicons?domain=kick.com&sz=64",
            Platform::TikTok => "https://www.google.com/s2/favicons?domain=tiktok.com&sz=64",
            Platform::Instagram => "https://www.google.com/s2/favicons?domain=instagram.com&sz=64",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Platform::Twitch => "Twitch",
            Platform::YouTube => "YouTube",
            Platform::Kick => "Kick",
            Platform::TikTok => "TikTok",
            Platform::Instagram => "Instagram",
        }
    }
}

/// Identifies one chat source, e.g. Twitch channel "kianfloppa" or YouTube "@KianFloppa".
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Source {
    pub platform: Platform,
    /// Twitch: lowercase login. YouTube: what the user typed (@handle, channel id or video URL).
    pub name: String,
}

impl Source {
    pub fn twitch(name: &str) -> Self {
        Source {
            platform: Platform::Twitch,
            name: name.trim().trim_start_matches('#').to_lowercase(),
        }
    }
    pub fn youtube(name: &str) -> Self {
        Source {
            platform: Platform::YouTube,
            name: name.trim().to_string(),
        }
    }

    /// Kick channel slug from "xqc", "kick.com/xqc" or a full link.
    pub fn kick(name: &str) -> Self {
        Source { platform: Platform::Kick, name: last_path_part(name, "kick.com/").to_lowercase() }
    }
    /// TikTok user from "name", "@name" or a tiktok.com/@name/live link.
    pub fn tiktok(name: &str) -> Self {
        let n = last_path_part(name, "tiktok.com/");
        Source { platform: Platform::TikTok, name: n.trim_start_matches('@').to_lowercase() }
    }

    /// Instagram account from "name", "@name" or an instagram.com/name link (comments of its own lives, needs a token).
    pub fn instagram(name: &str) -> Self {
        let n = last_path_part(name, "instagram.com/");
        Source { platform: Platform::Instagram, name: n.trim_start_matches('@').to_lowercase() }
    }

    /// Short name for headers and tabs (long YouTube links become "youtu.be/ID").
    pub fn label(&self) -> String {
        if self.platform == Platform::YouTube && self.name.contains('/') {
            for pat in ["watch?v=", "youtu.be/", "/live/"] {
                if let Some((_, rest)) = self.name.split_once(pat) {
                    let id: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
                    return format!("youtu.be/{id}");
                }
            }
            if let Some(i) = self.name.find("youtube.com/") {
                return self.name[i + 12..].trim_end_matches('/').trim_end_matches("/live").to_string();
            }
        }
        self.name.clone()
    }
}

/// "https://kick.com/xqc/" -> "xqc"; plain names stay as they are.
fn last_path_part(input: &str, host: &str) -> String {
    let t = input.trim();
    let rest = match t.find(host) {
        Some(i) => &t[i + host.len()..],
        None => t,
    };
    rest.split(['/', '?', '#']).find(|p| !p.is_empty()).unwrap_or("").trim().to_string()
}

#[derive(Clone, Debug)]
pub enum Elem {
    Text(String),
    /// Text in the author's color (used for /me actions).
    Colored(String, Color32),
    Emote(Emote),
    Link { text: String, url: String },
    Mention { text: String, login: String },
    /// No space between the previous and next element (emoji inside a word).
    Glue,
}

#[derive(Clone, Debug)]
pub struct Emote {
    pub name: String,
    pub url: Arc<str>,
    /// Size in points when known up front (from the provider API).
    pub size: Option<egui::Vec2>,
    /// Pixel density of the image (2.0 for "2x" files).
    pub scale: f32,
    pub zero_width: bool,
    pub provider: &'static str,
}

#[derive(Clone, Debug)]
pub struct Badge {
    /// Twitch: "set/version" (for example "subscriber/12") of a badge whose image wasn't known yet when the message
    /// came in. It is looked up again when the message is measured, so badges that load a moment later (the channel's
    /// sub badges, which load right after joining) still show up. None for everything else.
    pub key: Option<Arc<str>>,
    pub url: Option<Arc<str>>,
    pub label: String,
    pub color: Color32,
    pub tooltip: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Highlight {
    None,
    Mention,
    FirstMessage,
    Redeemed,
    Notice,
    Paid(Color32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Chat,
    Action,
    /// Grey info line (connected, cleared chat, notices).
    System,
}

pub struct Message {
    pub uid: u64,
    pub server_id: String,
    pub source: Source,
    pub time: chrono::DateTime<chrono::Local>,
    pub kind: Kind,
    pub user_login: String,
    pub user_id: String,
    pub display_name: String,
    pub color: Color32,
    pub badges: Vec<Badge>,
    pub elems: Vec<Elem>,
    /// Plain text, for search and copying.
    pub text: String,
    /// "Replying to @name: text"
    pub reply: Option<(String, String)>,
    /// Shown as its own line above the message (sub notices, Super Chat amount).
    pub system_text: Option<String>,
    pub highlight: Highlight,
    pub deleted: AtomicBool,
    /// Something a moderator / the streamer can answer from the right-click menu.
    pub action: Option<MsgAction>,
}

/// Right-click actions on special Twitch messages (from EventSub).
#[derive(Clone, Debug)]
pub enum MsgAction {
    /// A message AutoMod held back: Allow or Deny.
    Automod { msg_id: String },
    /// A channel point redemption waiting in your own channel: Complete or Refund.
    Redemption { reward_id: String, id: String },
}

static NEXT_UID: AtomicU64 = AtomicU64::new(1);

impl Message {
    pub fn new(source: Source) -> Self {
        Message {
            uid: NEXT_UID.fetch_add(1, Ordering::Relaxed),
            server_id: String::new(),
            source,
            time: chrono::Local::now(),
            kind: Kind::Chat,
            user_login: String::new(),
            user_id: String::new(),
            display_name: String::new(),
            color: Color32::GRAY,
            badges: Vec::new(),
            elems: Vec::new(),
            text: String::new(),
            reply: None,
            system_text: None,
            highlight: Highlight::None,
            deleted: AtomicBool::new(false),
            action: None,
        }
    }

    pub fn system(source: Source, text: impl Into<String>) -> Self {
        let text = text.into();
        let mut m = Message::new(source);
        m.kind = Kind::System;
        m.elems = text.split(' ').filter(|w| !w.is_empty()).map(|w| Elem::Text(w.to_string())).collect();
        m.text = text;
        m
    }

    pub fn is_deleted(&self) -> bool {
        self.deleted.load(Ordering::Relaxed)
    }
}

pub type MessageRef = Arc<Message>;

/// Events from the network threads to the UI thread.
pub enum Event {
    Message(MessageRef),
    /// Twitch badges (global or a channel's own) finished loading: messages are measured again, so badges that were
    /// still unknown when the message came in (see `Badge::key`) show their images.
    BadgesLoaded,
    /// Recent messages loaded when a chat is opened (oldest first).
    History { source: Source, msgs: Vec<MessageRef> },
    /// One message was deleted (Twitch CLEARMSG / YouTube removal).
    Delete { source: Source, server_id: String },
    /// All messages of a user were deleted (timeout / ban).
    ClearUser { source: Source, user_id: String, text: String },
    /// Whole chat cleared by a moderator.
    ClearChat { source: Source },
    /// Connection / live status for a source, shown in the split header.
    Status { source: Source, text: String, live: bool },
    /// Current viewer count of a live source (None = offline / unknown).
    Viewers { source: Source, viewers: Option<u64> },
    /// What the Chrome extension read from Instagram's live page (connector.rs): viewers, joins, comments
    IgConnector(serde_json::Value),
    /// Kick tokens were refreshed while sending (kick_login.rs): keep the new ones
    KickCreds(crate::kick_login::Creds),
    /// YouTube tokens were refreshed while sending
    YtCreds(crate::kick_login::Creds),
    /// A chat that is not connected and needs the user (Some: what to tell them and what fixes it), or that is fine again (None).
    Attention { source: Source, need: Option<(String, Fix)> },
    /// The update was downloaded and checked in the background: "Restart now" can swap it in.
    UpdateReady(String),
    /// Only for the activity feed (not chat), e.g. a new follower.
    Activity(Arc<Message>),
    /// A manual update check finished (About page).
    UpdateChecked,
    /// What the logged-in Twitch user is in a channel (for sending + mod buttons).
    UserState { channel: String, color: Option<Color32>, badges: Vec<Badge>, is_mod: bool },
    RoomId { channel: String, room_id: String },
    /// A message contained CJK text: load the Asian font fallback.
    NeedCjkFont,
    Login(Result<crate::twitch::auth::Account, String>),
    /// Result of a moderation action or other one-off notice.
    Toast(String),
    /// New version found; the bool is true for the check right after start.
    UpdateAvailable(crate::update::UpdateInfo, bool),
    /// Twitch live status (login -> title, viewers, game), needs login.
    Live(std::collections::HashMap<String, (String, u64, String)>),
    /// The Instagram reader refreshed the access token (60 more days): save it.
    InstagramToken(String),
    /// Channel points window: your rewards and the waiting redemptions (or what went wrong).
    Rewards(Result<(Vec<crate::twitch::rewards::Reward>, Vec<crate::twitch::rewards::Redemption>), String>),
}

/// What fixes a chat that is not connected (the button next to the notice above the chat).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    /// TikTok without a key: switch to option 2 (TikTok's own page, read in the background).
    UseTikTokPage,
    /// TikTok's page asks for a login or a check: show it over the chat.
    ShowTikTokPage,
    /// Something in Settings, Accounts (a key).
    OpenAccounts,
    /// The Instagram access token (Settings, TikTok & Instagram).
    OpenLive,
}

/// Twitch's default colors for users who never picked one.
const DEFAULT_COLORS: [Color32; 15] = [
    Color32::from_rgb(0xFF, 0x00, 0x00),
    Color32::from_rgb(0x00, 0x00, 0xFF),
    Color32::from_rgb(0x00, 0x80, 0x00),
    Color32::from_rgb(0xB2, 0x22, 0x22),
    Color32::from_rgb(0xFF, 0x7F, 0x50),
    Color32::from_rgb(0x9A, 0xCD, 0x32),
    Color32::from_rgb(0xFF, 0x45, 0x00),
    Color32::from_rgb(0x2E, 0x8B, 0x57),
    Color32::from_rgb(0xDA, 0xA5, 0x20),
    Color32::from_rgb(0xD2, 0x69, 0x1E),
    Color32::from_rgb(0x5F, 0x9E, 0xA0),
    Color32::from_rgb(0x1E, 0x90, 0xFF),
    Color32::from_rgb(0xFF, 0x69, 0xB4),
    Color32::from_rgb(0x8A, 0x2B, 0xE2),
    Color32::from_rgb(0x00, 0xFF, 0x7F),
];

pub fn default_color(key: &str) -> Color32 {
    let mut h: u32 = 2166136261;
    for b in key.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    DEFAULT_COLORS[(h % 15) as usize]
}

pub fn parse_hex_color(s: &str) -> Option<Color32> {
    let s = s.trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

fn rel_lum(c: Color32) -> f32 {
    let f = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

/// Brighten colors that would be hard to read on the dark background (like Chatterino does).
pub fn readable(c: Color32, bg: Color32) -> Color32 {
    let lb = rel_lum(bg);
    let contrast = |c: Color32| {
        let l = rel_lum(c);
        (l.max(lb) + 0.05) / (l.min(lb) + 0.05)
    };
    let mut out = c;
    let mut t = 0.0;
    while contrast(out) < 4.0 && t < 1.0 {
        t += 0.08;
        out = Color32::from_rgb(
            (c.r() as f32 + (255.0 - c.r() as f32) * t) as u8,
            (c.g() as f32 + (255.0 - c.g() as f32) * t) as u8,
            (c.b() as f32 + (255.0 - c.b() as f32) * t) as u8,
        );
    }
    out
}

/// Split message text into words, turning links and @mentions into their own elements.
pub fn text_elems(word: &str, out: &mut Vec<Elem>) {
    let lower = word.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || (lower.starts_with("www.") && word.len() > 5) {
        let url = if lower.starts_with("www.") { format!("https://{word}") } else { word.to_string() };
        out.push(Elem::Link { text: word.to_string(), url });
    } else if word.len() > 1 && word.starts_with('@') {
        let login: String = word[1..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect::<String>()
            .to_lowercase();
        out.push(Elem::Mention { text: word.to_string(), login });
    } else {
        out.push(Elem::Text(word.to_string()));
    }
}

pub fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(c as u32,
            0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF66..=0xFF9F)
    })
}
