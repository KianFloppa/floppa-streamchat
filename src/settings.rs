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
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub tabs: Vec<TabConfig>,
    pub selected_tab: usize,
    pub account: Option<Account>,
    pub twitch_client_id: String,
    /// Free key from eulerstream.com, needed to read TikTok LIVE chat.
    pub euler_api_key: String,

    // Appearance
    pub font_size: f32,
    pub ui_scale: f32,
    pub show_timestamps: bool,
    pub timestamp_24h: bool,
    pub timestamp_seconds: bool,
    pub show_badges: bool,
    pub show_platform_tags: bool,
    pub alternate_rows: bool,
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
    pub always_on_top: bool,
    /// "auto" (DirectX/Vulkan through wgpu, OpenGL if that fails) or "opengl".
    pub renderer: String,

    pub window_size: Option<[f32; 2]>,
    /// Windows: window rectangle in screen pixels [x, y, width, height].
    pub window_rect_px: Option<[i32; 4]>,
    pub window_pos: Option<[f32; 2]>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            tabs: vec![TabConfig {
                title: String::new(),
                splits: vec![SplitConfig { sources: vec![Source::twitch("kianfloppa"), Source::youtube("@KianFloppa")], weight: 1.0 }],
            }],
            selected_tab: 0,
            account: None,
            twitch_client_id: String::new(),
            euler_api_key: String::new(),
            font_size: 14.0,
            ui_scale: 1.0,
            show_timestamps: true,
            timestamp_24h: true,
            timestamp_seconds: false,
            show_badges: true,
            show_platform_tags: true,
            alternate_rows: false,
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
            always_on_top: false,
            renderer: "auto".into(),
            window_size: None,
            window_rect_px: None,
            window_pos: None,
        }
    }
}

pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("FloppaStreamChat")
}

pub fn cache_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("FloppaStreamChat").join("images")
}

impl Settings {
    pub fn load() -> Self {
        let path = config_dir().join("settings.json");
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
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
