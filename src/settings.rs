//! Settings saved as JSON in %APPDATA%\FloppaStreamChat\settings.json.

use crate::model::Source;
use crate::twitch::auth::Account;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SplitConfig {
    pub sources: Vec<Source>,
    /// Relative width (splits can be resized by dragging the line between them).
    pub weight: f32,
}

impl Default for SplitConfig {
    fn default() -> Self {
        SplitConfig { sources: Vec::new(), weight: 1.0 }
    }
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TabConfig {
    /// Custom tab title; empty = channel names.
    pub title: String,
    pub splits: Vec<SplitConfig>,
    /// Last time the tab's title or chats changed (unix seconds; 0 = before 0.5.28)
    pub edited: u64,
}

/// How the tabs on top are ordered. The tabs are kept in the custom order; the other orders only change how
/// they're shown.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, Debug)]
#[serde(rename_all = "snake_case")]
pub enum TabSort {
    /// most live viewers (all chats of the tab together) first; offline tabs keep the custom order
    #[default]
    Viewers,
    /// the order the tabs are dragged into
    Custom,
    /// last edited first
    EditedNewest,
    /// first edited first
    EditedOldest,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub tabs: Vec<TabConfig>,
    /// True when there was no settings file yet (first start): the app shows its welcome window.
    #[serde(skip)]
    pub first_start: bool,
    /// Settings changes for people who already have a settings file (see `migrate`).
    #[serde(default)]
    pub settings_rev: u32,
    pub selected_tab: usize,
    pub tab_sort: TabSort,
    pub account: Option<Account>,
    pub twitch_client_id: String,
    /// Free key from eulerstream.com, needed to read TikTok LIVE chat.
    pub euler_api_key: String,
    /// TikTok chat from TikTok's own LIVE page instead of Euler Stream (option 2, Windows, no key).
    #[serde(default)]
    pub tiktok_page: bool,
    /// Show "joined" lines from the Chrome connector (connector.rs) in the chat.
    #[serde(default = "yes")]
    pub ig_joins: bool,

    // Appearance
    pub font_size: f32,
    pub ui_scale: f32,
    pub show_timestamps: bool,
    pub timestamp_24h: bool,
    pub timestamp_seconds: bool,
    pub show_badges: bool,
    pub show_platform_tags: bool,
    /// Square platform icons instead of text tags (optional, still being improved).
    #[serde(default)]
    pub platform_icons: bool,
    pub alternate_rows: bool,
    /// Split header: one total of the viewers of all live chats in the split, instead of a count per chat.
    #[serde(default = "yes")]
    pub total_viewers: bool,
    /// Windows, Linux: an icon in the tray (Show, Check for updates, Quit).
    #[serde(default = "yes")]
    pub tray_icon: bool,
    /// Windows, Linux: closing the window keeps the app running in the tray.
    #[serde(default)]
    pub close_to_tray: bool,
    /// Optional Twitch look: cheer images, gift bombs as one line, colored sub / bits / raid notices.
    #[serde(default)]
    pub twitch_style: bool,
    /// Animations at 12.5 fps instead of 25 while the window isn't focused (less GPU while gaming).
    #[serde(default = "yes")]
    pub slow_background: bool,
    pub separator_lines: bool,
    pub animate_emotes: bool,
    pub bold_usernames: bool,
    pub readable_colors: bool,
    pub compact_emotes: bool,

    // Behavior
    pub message_limit: usize,
    pub pause_on_hover: bool,
    pub load_recent_messages: bool,
    pub show_deleted: bool,
    pub highlight_own_name: bool,
    pub highlight_words: Vec<String>,
    pub highlight_sound: bool,
    pub flash_taskbar: bool,
    pub notify_live: bool,
    pub auto_update: bool,
    /// "Allow automatic updates?" was answered; until then nothing is looked for
    pub updates_asked: bool,
    pub always_on_top: bool,

    // OBS overlay
    pub overlay_enabled: bool,
    /// The overlay looks exactly like the app (the open tab, the app's settings); off = its own look from the link.
    #[serde(default = "yes")]
    pub overlay_same: bool,
    /// Same-as-the-app look without the app's dark background (only the messages over the game).
    /// Overlay background: transparent by default (an OBS overlay goes over the game).
    /// New name, so everyone who had the old dark default gets transparent once.
    #[serde(default = "yes", rename = "overlay_clear")]
    pub overlay_transparent: bool,
    pub overlay_port: u16,
    /// -1 = chats of every tab, otherwise only the chats of this tab
    pub overlay_tab: i32,
    pub overlay_fade: u32,
    pub overlay_size: u8,
    pub overlay_font: u8,
    pub overlay_shadow: u8,
    pub overlay_tags: bool,
    pub overlay_badges: bool,
    pub overlay_hide_bots: bool,
    /// "auto" (DirectX/Vulkan through wgpu, OpenGL if that fails) or "opengl".
    pub renderer: String,

    /// Floppa Studio on the same PC: connect by itself with its link file (no password to copy) and tell it that
    /// StreamChat is connected. Does nothing without Floppa Studio. See studio.rs.
    #[serde(default = "yes")]
    pub studio_link: bool,
    // Instagram Live (Floppa Studio's vertical output, started through obs-websocket)
    #[serde(default = "ig_address")]
    pub ig_obs_address: String,
    /// Password of Floppa Studio's WebSocket server (Tools > WebSocket Server Settings); kept only in this file.
    #[serde(default)]
    pub ig_obs_password: String,
    /// Name of the Aitum output that streams the vertical canvas to Instagram.
    #[serde(default = "ig_output")]
    pub ig_output: String,
    /// Instagram access token from the user's own Meta app (App Dashboard, Generate token): reads the comments of
    /// their own lives. Refreshed by the app before it runs out; kept only in this file.
    #[serde(default)]
    pub ig_token: String,
    /// When that token was pasted or last refreshed (Unix seconds, 0 = unknown).
    #[serde(default)]
    pub ig_token_made: u64,
    /// "Log in with Kick" (kick_login.rs): Kick's tokens for sending messages; kept only in this file.
    #[serde(default)]
    pub kick_token: String,
    #[serde(default)]
    pub kick_refresh: String,
    #[serde(default)]
    pub kick_expires: u64,
    #[serde(default)]
    pub kick_login: String,
    /// timeouts and bans were allowed at the Kick login
    #[serde(default)]
    pub kick_mod: bool,
    /// "Log in with YouTube" (kick_login.rs, Provider::YouTube): Google tokens for sending to YouTube live chats.
    #[serde(default)]
    pub yt_token: String,
    #[serde(default)]
    pub yt_refresh: String,
    #[serde(default)]
    pub yt_expires: u64,
    #[serde(default)]
    pub yt_login: String,

    /// FloppaBot (bot.rs)
    #[serde(default)]
    pub bot: crate::bot::BotSettings,

    pub window_size: Option<[f32; 2]>,
    /// Windows: window rectangle in screen pixels [x, y, width, height].
    pub window_rect_px: Option<[i32; 4]>,
    pub window_pos: Option<[f32; 2]>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            // New users start with one empty tab and pick their own chats in the welcome window.
            tabs: vec![TabConfig::default()],
            first_start: false,
            settings_rev: SETTINGS_REV,
            selected_tab: 0,
            tab_sort: TabSort::Viewers,
            account: None,
            twitch_client_id: String::new(),
            euler_api_key: String::new(),
            tiktok_page: false,
            ig_joins: true,
            font_size: 14.0,
            ui_scale: 1.0,
            show_timestamps: true,
            timestamp_24h: true,
            timestamp_seconds: false,
            show_badges: true,
            show_platform_tags: true,
            platform_icons: true,
            alternate_rows: false,
            total_viewers: true,
            tray_icon: true,
            close_to_tray: false,
            twitch_style: true, // on for new users (owner, 2026-12-16); a settings file without the field keeps it off
            slow_background: true,
            separator_lines: false,
            animate_emotes: true,
            bold_usernames: true,
            readable_colors: true,
            compact_emotes: false,
            message_limit: 1000,
            pause_on_hover: false,
            load_recent_messages: true,
            show_deleted: true,
            highlight_own_name: true,
            highlight_words: Vec::new(),
            highlight_sound: true,
            flash_taskbar: true,
            notify_live: true,
            auto_update: true,
            updates_asked: false,
            always_on_top: false,
            overlay_enabled: true,
            overlay_same: true,
            overlay_transparent: true,
            overlay_port: crate::overlay::DEFAULT_PORT,
            overlay_tab: -1,
            overlay_fade: 30,
            overlay_size: 3,
            overlay_font: 11,
            overlay_shadow: 1,
            overlay_tags: true,
            overlay_badges: true,
            overlay_hide_bots: false,
            renderer: "auto".into(),
            studio_link: true,
            ig_obs_address: ig_address(),
            ig_obs_password: String::new(),
            ig_output: ig_output(),
            ig_token: String::new(),
            ig_token_made: 0,
            kick_token: String::new(),
            kick_refresh: String::new(),
            kick_expires: 0,
            kick_login: String::new(),
            kick_mod: false,
            yt_token: String::new(),
            yt_refresh: String::new(),
            yt_expires: 0,
            yt_login: String::new(),
            bot: Default::default(),
            window_size: None,
            window_rect_px: None,
            window_pos: None,
        }
    }
}

static DATA_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Android: the app's private storage (set at start); desktop systems use APPDATA / ~/.config.
pub fn set_data_dir(dir: PathBuf) {
    let _ = DATA_DIR.set(dir);
}

pub fn config_dir() -> PathBuf {
    if let Some(d) = DATA_DIR.get() {
        return d.join("FloppaStreamChat");
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("FloppaStreamChat")
}

pub fn cache_dir() -> PathBuf {
    if let Some(d) = DATA_DIR.get() {
        return d.join("FloppaStreamChat").join("images");
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("FloppaStreamChat").join("images")
}

/// Bump when `migrate` gets a new step.
const SETTINGS_REV: u32 = 1;

impl Settings {
    pub fn load() -> Self {
        let path = config_dir().join("settings.json");
        match std::fs::read_to_string(path) {
            Ok(s) => {
                let mut st: Settings = serde_json::from_str(&s).unwrap_or_default();
                st.migrate();
                st
            }
            Err(_) => Settings { first_start: true, ..Default::default() },
        }
    }

    /// One-time changes of defaults for existing users (each runs once; they can switch back).
    fn migrate(&mut self) {
        if self.settings_rev < 1 {
            // 0.5.4: square platform icons are the default now.
            self.platform_icons = true;
        }
        self.settings_rev = SETTINGS_REV;
    }

    pub fn save(&self) {
        let dir = config_dir();
        std::fs::create_dir_all(&dir).ok();
        if let Ok(s) = serde_json::to_string_pretty(self) {
            // Write to a temp file first so a crash never leaves a broken settings file.
            let tmp = dir.join("settings.json.tmp");
            if std::fs::write(&tmp, s).is_ok() {
                std::fs::rename(tmp, dir.join("settings.json")).ok();
            }
        }
    }
}

fn ig_address() -> String {
    crate::obsws::DEFAULT_ADDRESS.into()
}

fn ig_output() -> String {
    "Instagram".into()
}

fn yes() -> bool {
    true
}
