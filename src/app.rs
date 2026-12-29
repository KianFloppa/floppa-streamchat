//! Main window: tabs, splits, dialogs and the event pump.

use crate::images::Images;
use crate::layout::{Entry, PaintOpts, Style, THEME};
use crate::model::{Event, Fix, Highlight, MessageRef, Platform, Source};
use crate::settings::{Settings, SplitConfig, TabConfig, TabSort};
use crate::split::{Shared, Split, SplitAction};
use crate::store::Store;
use crate::twitch::{api, auth, Twitch};
use crate::update::UpdateInfo;
use crate::youtube::YouTube;
use crate::kick::Kick;
use crate::tiktok::TikTok;
use egui::{pos2, vec2, Color32, Key, Modifiers, Rect, Sense, Stroke, Ui};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

struct Tab {
    title: String,
    splits: Vec<Split>,
    unread: bool,
    mention: bool,
    /// last change of the title or the chats (unix seconds), and what the tab looked like then
    edited: u64,
    sig: u64,
}

impl Tab {
    fn new(title: String, splits: Vec<Split>, edited: u64) -> Tab {
        let mut t = Tab { title, splits, unread: false, mention: false, edited, sig: 0 };
        t.sig = t.signature();
        t
    }
    /// the title and the chats (not the split sizes): when this changes, the tab counts as edited
    fn signature(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.title.hash(&mut h);
        for s in &self.splits {
            s.sources.hash(&mut h);
        }
        h.finish()
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

enum DialogTarget {
    NewTab,
    NewSplit(usize),
    Edit(usize, usize),
}

struct SourceDialog {
    target: DialogTarget,
    twitch: String,
    youtube: String,
    kick: String,
    tiktok: String,
    instagram: String,
    focus: bool,
    /// First start: show the welcome text.
    welcome: bool,
    /// The Euler Stream key box was shown in this dialog (it stays while the key is typed or pasted).
    key_box: bool,
}

struct UserCard {
    msg: MessageRef,
    entries: Vec<Entry>,
    tab: usize,
    split: usize,
    /// Twitch profile, filled in by a background request.
    profile: Arc<std::sync::Mutex<Option<crate::twitch::api::Profile>>>,
}

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Accounts,
    Appearance,
    Highlights,
    Behavior,
    Overlay,
    Instagram,
    Bot,
    About,
}

pub struct App {
    ctx: egui::Context,
    settings: Settings,
    store: Arc<Store>,
    images: Arc<Images>,
    twitch: Twitch,
    /// the background check may look for updates
    may_update: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// One reader thread per YouTube / Kick / TikTok chat; dropping it stops the thread.
    readers: HashMap<Source, Box<dyn std::any::Any>>,
    /// Euler key the running TikTok readers use; a changed key restarts them.
    applied_euler_key: String,
    /// Instagram token the running Instagram reader uses; a token pasted by hand restarts it.
    applied_ig_token: String,
    /// "Log in with Instagram" in the browser (ig_login.rs)
    ig_login: std::sync::Arc<std::sync::Mutex<crate::ig_login::Login>>,
    /// "Log in with Kick" in the browser (kick_login.rs)
    kick_login: std::sync::Arc<std::sync::Mutex<crate::kick_login::Login>>,
    /// "Log in with YouTube" in the browser (kick_login.rs, Provider::YouTube)
    yt_login: std::sync::Arc<std::sync::Mutex<crate::kick_login::Login>>,
    /// FloppaBot, what it knows about the stream (asked in the background) and when that was asked
    bot: crate::bot::Bot,
    bot_stream: Arc<std::sync::Mutex<Option<crate::bot::Stream>>>,
    bot_asked: Option<std::time::Instant>,
    overlay: crate::overlay::Overlay,
    overlay_error: Option<String>,
    scope_hint_shown: bool,
    /// Activity feed: subs, gifts, bits, raids, follows, redemptions (newest last).
    activity: std::collections::VecDeque<Arc<crate::model::Message>>,
    activity_open: bool,
    /// Channel points window of your own channel.
    rewards: Option<RewardsWin>,
    update_checking: bool,
    tray: Option<crate::tray::Tray>,
    quitting: bool,
    /// The running update check came from the tray: answer there, not with a toast.
    tray_check: bool,
    /// Twitch channels for EventSub (where you moderate or stream).
    es_channels: crate::twitch::eventsub::Channels,
    es_last: f64,
    /// What the overlay was last told: the shown tab and its chats, and the look (same-as-the-app overlay)
    overlay_key: String,
    overlay_style: String,
    joined: HashSet<String>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    tabs: Vec<Tab>,
    selected: usize,
    focused: usize,
    next_id: u64,
    style_gen: u64,
    colors: HashMap<String, Color32>,
    statuses: HashMap<Source, (String, bool)>,
    viewers: HashMap<Source, u64>,
    /// chats that are not connected and need the user (shown above the chat with a button that fixes it)
    attention: HashMap<Source, (String, Fix)>,
    attention_told: HashSet<Source>,
    mod_channels: HashSet<String>,
    live: HashMap<String, (String, u64, String)>,
    dialog: Option<SourceDialog>,
    usercard: Option<UserCard>,
    settings_open: bool,
    /// TikTok chat read from TikTok's own LIVE page (option 2, Windows)
    #[cfg(windows)]
    tiktok_pages: crate::tiktok_page::Pages,
    /// Chrome connector for Instagram Live (connector.rs): when it was last heard, ids already shown
    ig_connector_heard: Option<std::time::Instant>,
    /// the version the running Chrome extension reports
    ig_connector_version: String,
    /// the Instagram chat the connector's viewers belong to, while it sends (None: silent, viewers dropped)
    ig_connector_live: Option<Source>,
    ig_connector_seen: std::collections::HashSet<String>,
    page: Page,
    /// Floppa Studio on the same PC: connects by itself and says hello (studio.rs)
    studio: Arc<crate::studio::Link>,
    toast: Option<(String, f64)>,
    update: Option<UpdateInfo>,
    updating: bool,
    /// Version that is downloaded and checked, ready for an instant restart.
    update_ready: Option<String>,
    update_preparing: bool,
    cjk: bool,
    save_at: Option<f64>,
    login_busy: bool,
    token_input: String,
    new_word: String,
    rename: Option<(usize, String)>,
    /// the order the tabs are shown in (indexes into tabs), see TabSort
    tab_order: Vec<usize>,
    tab_drag: Option<usize>,
    last_live_poll: f64,
    last_style: Option<Style>,
    picker: Option<Picker>,
    /// Last known live state per chat, to notify when one goes live.
    was_live: HashMap<Source, bool>,
    wheel_zoom: f32,
    /// Pixels per point the cached message text was shaped for.
    last_ppp: f32,
    /// Windows: native window handle, set on the first frame.
    hwnd: Option<isize>,
    frames_drawn: u64,
    last_visible_check: f64,
    /// Windows: the place the window must end up at start, and until when (app time) it is set again if something
    /// (winit's resize after a monitor scaling change) moves it. Nothing is saved meanwhile.
    #[cfg(windows)]
    start_rect: Option<([i32; 4], f64)>,
}

struct Picker {
    tab: usize,
    split: usize,
    channel: String,
    filter: String,
    sections: Vec<(String, Vec<crate::model::Emote>)>,
    focus: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, settings: Settings) -> Self {
        let ctx = cc.egui_ctx.clone();
        crate::fonts::setup(&ctx, false);
        setup_visuals(&ctx);
        ctx.set_zoom_factor(settings.ui_scale.clamp(0.5, 3.0));
        let ppp = ctx.native_pixels_per_point().unwrap_or(1.0) * settings.ui_scale;
        crate::log::log(format!(
            "window ready: renderer {}, pixels per point {:.2}",
            if cc.wgpu_render_state.is_some() { "wgpu" } else if cc.gl.is_some() { "opengl" } else { "processor" },
            ctx.native_pixels_per_point().unwrap_or(0.0)
        ));
        crate::net::set_hidpi(ppp > 1.3);
        let (tx, rx) = channel();
        let store = Arc::new(Store::default());
        *store.account.write().unwrap() = settings.account.clone();
        store.load_history.store(settings.load_recent_messages, std::sync::atomic::Ordering::Relaxed);
        api::builtin_badges(&store);
        {
            let store = store.clone();
            let ctx = ctx.clone();
            let tx = tx.clone();
            std::thread::spawn(move || {
                api::load_user_emotes(&store);
                api::load_global_emotes(&store);
                api::load_global_badges(&store);
                let _ = tx.send(Event::BadgesLoaded);
                ctx.request_repaint();
            });
        }
        let images = Images::new(&ctx, crate::settings::cache_dir());
        let twitch = Twitch::start(store.clone(), tx.clone(), ctx.clone());
        let may_update = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        crate::update::start_checker(tx.clone(), ctx.clone(), may_update.clone());
        let mut app = App {
            ctx: ctx.clone(),
            store,
            images,
            twitch,
            may_update,
            readers: HashMap::new(),
            applied_euler_key: settings.euler_api_key.clone(),
            applied_ig_token: settings.ig_token.clone(),
            ig_login: Default::default(),
            kick_login: Default::default(),
            yt_login: Default::default(),
            bot: Default::default(),
            bot_stream: Default::default(),
            bot_asked: None,
            overlay: crate::overlay::Overlay::default(),
            overlay_error: None,
            scope_hint_shown: false,
            activity: Default::default(),
            activity_open: false,
            rewards: None,
            update_checking: false,
            tray: None,
            quitting: false,
            tray_check: false,
            es_channels: Default::default(),
            es_last: 0.0,
            overlay_key: String::new(),
            overlay_style: String::new(),
            joined: HashSet::new(),
            tx,
            rx,
            tabs: Vec::new(),
            selected: settings.selected_tab,
            focused: 0,
            next_id: 1,
            style_gen: 1,
            colors: HashMap::new(),
            statuses: HashMap::new(),
            viewers: HashMap::new(),
            attention: HashMap::new(),
            attention_told: HashSet::new(),
            mod_channels: HashSet::new(),
            live: HashMap::new(),
            dialog: None,
            usercard: None,
            // screenshot tests: open Settings right away
            settings_open: std::env::var_os("FLOPPA_TEST_SETTINGS").is_some(),
            #[cfg(windows)]
            tiktok_pages: crate::tiktok_page::Pages::new(),
            ig_connector_heard: None,
            ig_connector_version: String::new(),
            ig_connector_live: None,
            ig_connector_seen: Default::default(),
            page: Page::Accounts,
            studio: crate::studio::Link::new(
                settings.studio_link,
                crate::studio::Target { address: settings.ig_obs_address.clone(), password: settings.ig_obs_password.clone() },
            ),
            toast: None,
            // FLOPPA_TEST_UPDATE=1 shows the update bar without a real update (for testing the layout)
            update: std::env::var_os("FLOPPA_TEST_UPDATE").map(|_| UpdateInfo {
                version: "9.9.9".into(),
                sha256: String::new(),
                file: String::new(),
                notes: "Kick and TikTok LIVE chat: add them to any split next to Twitch and YouTube. A long note to test cutting off.".into(),
                linux: None,
                android: None,
            }),
            updating: false,
            update_ready: None,
            update_preparing: false,
            cjk: false,
            save_at: None,
            login_busy: false,
            token_input: String::new(),
            new_word: String::new(),
            rename: None,
            tab_order: Vec::new(),
            tab_drag: None,
            last_live_poll: -1000.0,
            last_style: None,
            picker: None,
            was_live: HashMap::new(),
            wheel_zoom: 0.0,
            last_ppp: 0.0,
            hwnd: None,
            frames_drawn: 0,
            last_visible_check: 0.0,
            #[cfg(windows)]
            start_rect: None,
            settings,
        };
        let tabs = app.settings.tabs.clone();
        for t in tabs {
            let splits = t
                .splits
                .into_iter()
                .map(|s| {
                    let mut sp = app.new_split(s.sources);
                    sp.weight = if s.weight.is_finite() && s.weight > 0.05 { s.weight } else { 1.0 };
                    sp
                })
                .collect();
            app.tabs.push(Tab::new(t.title, splits, t.edited));
        }
        if app.tabs.is_empty() {
            app.tabs.push(Tab::new(String::new(), Vec::new(), unix_now()));
        }
        app.selected = app.selected.min(app.tabs.len() - 1);
        app.update_highlights();
        app.sync_sources();
        crate::twitch::eventsub::start(app.store.clone(), app.es_channels.clone(), app.tx.clone(), app.ctx.clone());
        // Floppa Studio on the same PC (separate app): leave our path for its "Open Floppa StreamChat", connect by itself
        #[cfg(not(target_os = "android"))]
        {
            crate::studio::write_app_path();
            crate::studio::start(app.studio.clone(), app.ctx.clone());
            // the Chrome connector for Instagram Live (viewers, joins, comments; connector.rs)
            crate::connector::start(app.tx.clone(), app.ctx.clone());
        }
        if app.settings.first_start {
            app.open_dialog(DialogTarget::NewSplit(0));
            if let Some(d) = &mut app.dialog {
                d.welcome = true;
            }
        }
        if std::env::args().any(|a| a == "--after-update") {
            app.toast(&ctx, format!("Updated to {}. {}", crate::update::VERSION, crate::update::WHATS_NEW.trim()));
        }
        if app.settings.always_on_top {
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
        }
        app
    }

    fn new_split(&mut self, sources: Vec<Source>) -> Split {
        self.next_id += 1;
        let mut split = Split::new(self.next_id, sources);
        self.prefill(&mut split);
        split
    }

    /// Give a new or changed split the messages other splits already have for its chats.
    fn prefill(&self, split: &mut Split) {
        let mut msgs: Vec<MessageRef> = Vec::new();
        for t in &self.tabs {
            for s in &t.splits {
                msgs.extend(s.entries.iter().filter(|e| split.has(&e.msg.source)).map(|e| e.msg.clone()));
            }
        }
        if !msgs.is_empty() {
            split.merge(&msgs, self.settings.message_limit);
        }
    }

    fn update_highlights(&mut self) {
        let mut words: Vec<String> = self.settings.highlight_words.iter().map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect();
        if self.settings.highlight_own_name {
            if let Some(a) = &self.settings.account {
                words.push(a.login.to_lowercase());
            }
        }
        *self.store.highlight_words.write().unwrap() = words;
    }

    /// Join / leave chats so they match the open splits.
    fn sync_sources(&mut self) {
        let mut want: HashSet<Source> = HashSet::new();
        for t in &self.tabs {
            for s in &t.splits {
                want.extend(s.sources.iter().cloned());
            }
        }
        let tw: HashSet<String> = want.iter().filter(|s| s.platform == Platform::Twitch).map(|s| s.name.clone()).collect();
        for ch in tw.difference(&self.joined) {
            self.twitch.join(ch);
        }
        for ch in self.joined.difference(&tw) {
            self.twitch.part(ch);
        }
        self.joined = tw;
        self.readers.retain(|s, _| want.contains(s));
        self.attention.retain(|s, _| want.contains(s));
        let ctx = self.images_ctx();
        for s in want.into_iter().filter(|s| s.platform != Platform::Twitch) {
            if self.readers.contains_key(&s) {
                continue;
            }
            let (store, tx, ctx) = (self.store.clone(), self.tx.clone(), ctx.clone());
            let reader: Box<dyn std::any::Any> = match s.platform {
                Platform::YouTube => Box::new(YouTube::start(s.clone(), store, tx, ctx)),
                Platform::Kick => Box::new(Kick::start(s.clone(), store, tx, ctx)),
                // option 2 (Windows): TikTok's own page reads the chat, see tiktok_page.rs (opened from ui())
                Platform::TikTok if cfg!(windows) && self.settings.tiktok_page => continue,
                Platform::TikTok => Box::new(TikTok::start(s.clone(), self.settings.euler_api_key.clone(), store, tx, ctx)),
                Platform::Instagram => {
                    let age = if self.settings.ig_token_made == 0 { 0 } else { now_secs().saturating_sub(self.settings.ig_token_made) };
                    Box::new(crate::instagram::Instagram::start(s.clone(), self.settings.ig_token.clone(), age, store, tx, ctx))
                }
                Platform::Twitch => continue,
            };
            self.readers.insert(s, reader);
        }
        self.mark_dirty();
    }

    fn images_ctx(&self) -> egui::Context {
        self.ctx.clone()
    }

    fn mark_dirty(&mut self) {
        self.save_at = Some(0.0);
    }

    fn save_now(&mut self, ctx: &egui::Context) {
        for t in &mut self.tabs {
            let sig = t.signature();
            if sig != t.sig {
                t.sig = sig;
                t.edited = unix_now();
            }
        }
        self.settings.tabs = self
            .tabs
            .iter()
            .map(|t| TabConfig {
                title: t.title.clone(),
                splits: t.splits.iter().map(|s| SplitConfig { sources: s.sources.clone(), weight: s.weight }).collect(),
                edited: t.edited,
            })
            .collect();
        self.settings.selected_tab = self.selected;
        let zoom = ctx.zoom_factor();
        self.settings.ui_scale = zoom;
        // The viewport reports sizes in zoomed points; the window is created in unzoomed ones.
        if let Some(r) = ctx.input(|i| i.viewport().inner_rect) {
            self.settings.window_size = Some([r.width() * zoom, r.height() * zoom]);
        }
        if let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
            self.settings.window_pos = Some([r.left() * zoom, r.top() * zoom]);
        }
        #[cfg(windows)]
        if let Some(r) = self.hwnd.and_then(crate::platform::win::rect).filter(|_| self.start_rect.is_none()) {
            self.settings.window_rect_px = Some(r);
        }
        self.settings.save();
    }

    fn style(&self, multi: bool) -> Style {
        let s = &self.settings;
        Style {
            font_size: s.font_size,
            show_timestamps: s.show_timestamps,
            ts_24h: s.timestamp_24h,
            ts_seconds: s.timestamp_seconds,
            show_badges: s.show_badges,
            show_platform: s.show_platform_tags && multi,
            platform_icons: s.platform_icons,
            bold_names: s.bold_usernames,
            readable_colors: s.readable_colors,
            compact_emotes: s.compact_emotes,
            animate: s.animate_emotes,
        }
    }

    /// TikTok switched between the Euler key and TikTok's own page: the old way is closed completely (its reader
    /// thread stops; the hidden page and its WebView2 are closed on the next frame, so nothing keeps running in the
    /// background), its old status and viewers are dropped, and every TikTok chat says what happened.
    fn tiktok_switched(&mut self) {
        self.readers.retain(|s, _| s.platform != Platform::TikTok);
        self.attention.retain(|s, _| s.platform != Platform::TikTok);
        self.statuses.retain(|s, _| s.platform != Platform::TikTok);
        self.viewers.retain(|s, _| s.platform != Platform::TikTok);
        let page = cfg!(windows) && self.settings.tiktok_page;
        let mut done: Vec<Source> = Vec::new();
        for t in &self.tabs {
            for sp in &t.splits {
                for s in sp.sources.iter().filter(|s| s.platform == Platform::TikTok) {
                    if !done.contains(s) {
                        done.push(s.clone());
                    }
                }
            }
        }
        for s in done {
            let text = if page {
                format!("TikTok @{}: switched to TikTok's own page (no key). The Euler Stream connection is closed.", s.name)
            } else {
                format!("TikTok @{}: switched to your Euler Stream key. TikTok's page is closed.", s.name)
            };
            let _ = self.tx.send(Event::Message(Arc::new(crate::model::Message::system(s, text))));
        }
        self.sync_sources();
        self.settings.save();
    }

    /// The button next to a "not connected" notice.
    fn fix(&mut self, ctx: &egui::Context, source: &Source, fix: Fix) {
        match fix {
            Fix::UseTikTokPage => {
                self.settings.tiktok_page = true;
                self.tiktok_switched();
                self.toast(ctx, format!("Connecting TikTok {} through TikTok's own page (in the background)...", source.label()));
            }
            Fix::ShowTikTokPage => {
                #[cfg(windows)]
                self.tiktok_pages.show_source(source);
            }

            Fix::OpenAccounts => {
                self.page = Page::Accounts;
                self.settings_open = true;
            }
            Fix::OpenLive => {
                self.page = Page::Instagram;
                self.settings_open = true;
            }
        }
    }

    fn toast(&mut self, ctx: &egui::Context, text: impl Into<String>) {
        self.toast = Some((text.into(), ctx.input(|i| i.time) + 5.0));
    }

    // ------------------------------------------------------------ FloppaBot

    fn bot_hears(&mut self, ctx: &egui::Context, m: &crate::model::Message) {
        if !self.settings.bot.on || m.kind == crate::model::Kind::System || (chrono::Local::now() - m.time).num_seconds() > 30 {
            return;
        }
        if m.system_text.is_some() && !matches!(m.highlight, Highlight::None | Highlight::Mention | Highlight::FirstMessage) {
            self.bot_event(m);
        }
        let user = m.display_name.split(" (").next().unwrap_or("");
        let line = crate::bot::Line { source: &m.source, id: &m.server_id, user: if user.is_empty() { &m.user_login } else { user }, user_id: &m.user_id, text: &m.text, rank: crate::bot::rank(m) };
        let what = self.bot.hear(&mut self.settings.bot, &line, std::time::Instant::now());
        self.bot_do(ctx, what);
    }

    fn bot_event(&mut self, m: &crate::model::Message) {
        if (chrono::Local::now() - m.time).num_seconds() > 30 || matches!(m.action, Some(crate::model::MsgAction::Automod { .. })) || m.system_text.as_deref().is_none_or(|t| t.starts_with("Restricted user")) {
            return;
        }
        let name = if m.display_name.is_empty() { &m.user_login } else { &m.display_name };
        self.bot.event(&self.settings.bot, &m.source, event_kind(m), name, std::time::Instant::now());
    }

    fn bot_tick(&mut self, ctx: &egui::Context) {
        use std::time::{Duration, Instant};
        if !self.settings.bot.on {
            return;
        }
        // title, game and start of the stream: from the ticked Twitch channel, once a minute
        let twitch = self.settings.bot.chats.iter().find(|c| c.platform == Platform::Twitch).map(|c| c.name.clone());
        if let Some(login) = twitch.filter(|_| self.settings.account.is_some() && self.bot_asked.is_none_or(|t| t.elapsed() > Duration::from_secs(60))) {
            self.bot_asked = Some(Instant::now());
            let (store, slot) = (self.store.clone(), self.bot_stream.clone());
            std::thread::spawn(move || {
                if let Ok(v) = api::helix_call(&store, "GET", &format!("streams?user_login={}", crate::net::urlenc(&login)), None) {
                    let s = &v["data"][0];
                    let t = |k: &str| s[k].as_str().unwrap_or("").to_string();
                    *slot.lock().unwrap() = Some(crate::bot::Stream { title: t("title"), game: t("game_name"), since: chrono::DateTime::parse_from_rfc3339(&t("started_at")).ok().map(|d| d.to_utc()) });
                }
            });
        }
        if let Some(s) = self.bot_stream.lock().unwrap().take() {
            self.bot.stream = s;
        }
        let live: Vec<Source> = self.settings.bot.chats.iter().filter(|c| match c.platform {
            Platform::Twitch => self.bot.stream.since.is_some(),
            _ => self.statuses.get(*c).is_some_and(|s| s.1),
        }).cloned().collect();
        let what = self.bot.tick(&self.settings.bot, &live, &chrono::Local::now().format("%F").to_string(), Instant::now());
        self.bot_do(ctx, what);
        let next = if self.bot.waiting() { 1 } else { 15 };
        ctx.request_repaint_after(Duration::from_secs(next));
    }

    /// Does what the bot decided
    fn bot_do(&mut self, ctx: &egui::Context, what: Vec<crate::bot::Do>) {
        use crate::bot::Do;
        for d in what {
            match d {
                Do::Save => self.mark_dirty(),
                Do::Say(to, text) => match to.platform {
                    Platform::Twitch if self.settings.account.is_some() => self.twitch.send(&to.name, &text, None),
                    Platform::Kick | Platform::YouTube => {
                        let kick = to.platform == Platform::Kick;
                        if if kick { self.settings.kick_token.is_empty() } else { self.settings.yt_token.is_empty() } {
                            continue;
                        }
                        let video = self.store.yt_live_video.read().unwrap().get(&to.name).cloned();
                        let (creds, tx) = (if kick { self.kick_creds() } else { self.yt_creds() }, self.tx.clone());
                        std::thread::spawn(move || {
                            let r = if kick { crate::kick_login::send(&creds, &to.name, &text, None) } else if let Some(v) = video { crate::kick_login::send_youtube(&creds, &v, &text) } else { return };
                            match r {
                                Ok(Some(f)) => { let _ = tx.send(if kick { Event::KickCreds(f) } else { Event::YtCreds(f) }); }
                                Ok(None) => {}
                                Err(e) => crate::log::log(format!("FloppaBot, {}: {e}", to.platform.name())),
                            }
                        });
                    }
                    _ => {}
                },
                Do::Remove { source, message, user, timeout } => match source.platform {
                    Platform::Twitch => {
                        let Some(room) = self.store.room_ids.read().unwrap().get(&source.name).cloned() else { continue };
                        let store = self.store.clone();
                        std::thread::spawn(move || {
                            let r = if timeout > 0 { api::ban(&store, &room, &user, Some(timeout)) } else { api::delete_message(&store, &room, &message) };
                            if let Err(e) = r {
                                crate::log::log(format!("FloppaBot, Twitch: {e}"));
                            }
                        });
                    }
                    Platform::Kick if self.settings.kick_mod => {
                        let id = user.parse::<u64>().unwrap_or(0);
                        self.kick_mod(ctx, "", move |c| {
                            if timeout > 0 && id > 0 { crate::kick_login::moderate(c, &source.name, id, &crate::kick_login::Mod::Timeout(timeout)) } else { crate::kick_login::delete_message(c, &message) }
                        });
                    }
                    _ => {}
                },
            }
        }
    }

    fn page_bot(&mut self, ui: &mut Ui) {
        // what has a fixed width fits next to its button, or the button goes on the next line
        let w = (ui.available_width() - 12.0).clamp(120.0, 380.0);
        let grey = |t: &str| egui::RichText::new(t).color(THEME.system).size(12.0);
        ui.checkbox(&mut self.settings.bot.on, egui::RichText::new("FloppaBot on").strong());
        ui.label(grey("Answers commands and looks after your chat while this app is open. It writes with the accounts you're logged in with."));
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Works in these chats").strong());
        let mut all: Vec<Source> = self.settings.bot.chats.clone();
        for s in self.tabs.iter().flat_map(|t| t.splits.iter()).flat_map(|s| s.sources.iter()) {
            if matches!(s.platform, Platform::Twitch | Platform::Kick | Platform::YouTube) && !all.contains(s) {
                all.push(s.clone());
            }
        }
        all.sort_by_key(|s| (s.platform.tag(), s.name.clone()));
        if all.is_empty() {
            ui.label(grey("Add your own chat to a tab first."));
        }
        for s in &all {
            let mut on = self.settings.bot.chats.contains(s);
            let logged_in = match s.platform {
                Platform::Twitch => self.settings.account.is_some(),
                Platform::Kick => !self.settings.kick_token.is_empty(),
                _ => !self.settings.yt_token.is_empty(),
            };
            ui.horizontal_wrapped(|ui| {
                crate::split::platform_mark_ui(ui, &self.images, s.platform, 14.0, self.settings.platform_icons);
                if ui.checkbox(&mut on, s.label()).changed() {
                    if on { self.settings.bot.chats.push(s.clone()) } else { self.settings.bot.chats.retain(|c| c != s) }
                }
                if on && !logged_in {
                    ui.label(egui::RichText::new(format!("log in with {} first", s.platform.name())).size(12.0).color(Color32::from_rgb(0xFF, 0xB0, 0x40)));
                }
            });
        }
        ui.label(grey("Only tick your own chats, or ones where you're allowed to run a bot."));
        let b = &mut self.settings.bot;
        ui.add_space(10.0);
        ui.label(egui::RichText::new("Commands").strong());
        let mut gone = None;
        for (i, c) in b.commands.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label("!");
                ui.add(egui::TextEdit::singleline(&mut c.name).hint_text("discord").desired_width(75.0));
                ui.add(egui::TextEdit::singleline(&mut c.text).hint_text("what it answers").desired_width(w - 105.0));
                ui.checkbox(&mut c.mods_only, "Mods");
                if ui.small_button("Remove").clicked() {
                    gone = Some(i);
                }
            });
        }
        if let Some(i) = gone {
            b.commands.remove(i);
        }
        if ui.button("Add command").clicked() {
            b.commands.push(Default::default());
        }
        ui.label(grey("Can stand in a text: {user} {touser} {args} {count} {channel} {title} {game} {uptime}"));
        ui.checkbox(&mut b.built_in, "Ready-made commands");
        ui.label(grey("For all: !uptime !title !game !commands. For mods: !so name, !permit name, !addcom !name text, !editcom, !delcom. Title, game and uptime come from Twitch."));
        ui.add_space(10.0);
        ui.label(egui::RichText::new("Repeating messages").strong());
        let mut gone = None;
        for (i, r) in b.repeats.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut r.text).hint_text("Follow me on ...").desired_width(w - 12.0));
                ui.label("every");
                ui.add(egui::DragValue::new(&mut r.minutes).range(5..=240).suffix(" min"));
                if ui.small_button("Remove").clicked() {
                    gone = Some(i);
                }
            });
        }
        if let Some(i) = gone {
            b.repeats.remove(i);
        }
        if ui.button("Add message").clicked() {
            b.repeats.push(Default::default());
        }
        ui.label(grey("Only while you're live and somebody is chatting. Not on YouTube."));
        ui.add_space(10.0);
        ui.label(egui::RichText::new("Spam filter (Twitch and Kick)").strong());
        ui.checkbox(&mut b.no_links, "Remove links");
        ui.checkbox(&mut b.no_caps, "Remove messages in capital letters");
        let mut words = b.words.join(", ");
        ui.horizontal_wrapped(|ui| {
            ui.label("Blocked words");
            if ui.add(egui::TextEdit::singleline(&mut words).hint_text("word, another one").desired_width(w - 110.0)).changed() {
                b.words = words.split(',').map(|w| w.trim_start().to_string()).collect();
                if b.words.iter().all(|w| w.is_empty()) {
                    b.words.clear();
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Then");
            for (secs, label) in [(0, "only delete"), (60, "1 min timeout"), (600, "10 min timeout")] {
                ui.radio_value(&mut b.timeout, secs, label);
            }
        });
        ui.label(grey("Mods and VIPs can write everything."));
        let kick = b.chats.iter().any(|c| c.platform == Platform::Kick);
        if kick && !self.settings.kick_token.is_empty() && !self.settings.kick_mod {
            use crate::kick_login::{Login, Provider};
            let login = self.finished_login(Provider::Kick);
            if ui.add_enabled(!matches!(login, Login::Waiting), egui::Button::new("Allow timeouts and bans on Kick...")).clicked() {
                crate::kick_login::start(Provider::Kick, true, self.kick_login.clone(), ui.ctx().clone());
            }
            if let Login::Failed(e) = &login {
                ui.label(egui::RichText::new(e).size(11.5).color(Color32::from_rgb(0xFF, 0x80, 0x80)));
            }
        }
        let b = &mut self.settings.bot;
        ui.add_space(10.0);
        ui.label(egui::RichText::new("Thank you messages").strong());
        ui.checkbox(&mut b.thank_subs, "For subs and gifted subs");
        ui.checkbox(&mut b.thank_raids, "For raids, with their channel");
        ui.add_space(6.0);
        ui.label(grey(&format!("On YouTube the bot writes at most {} messages a day, because YouTube only allows few.", crate::bot::YOUTUBE_A_DAY)));
    }

    // ------------------------------------------------------------ events

    fn pump(&mut self, ctx: &egui::Context) {
        self.check_connector();
        if self.ig_connector_live.is_some() {
            // the 45 s silence check needs a frame now and then while nothing else happens
            ctx.request_repaint_after(std::time::Duration::from_secs(5));
        }
        let mut sound = false;
        let limit = self.settings.message_limit;
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                Event::Activity(m) => {
                    self.bot_event(&m);
                    self.send_alert(&m);
                    self.push_activity(m)
                }
                Event::Rewards(res) => {
                    if let Some(w) = &mut self.rewards {
                        w.loading = false;
                        match res {
                            Ok((list, queue)) => {
                                w.list = list;
                                w.queue = queue;
                                w.error = None;
                            }
                            Err(e) => w.error = Some(e),
                        }
                    }
                }
                Event::UpdateChecked => {
                    self.update_checking = false;
                    if std::mem::take(&mut self.tray_check) {
                        match &self.update {
                            // an update: bring the window up, the update bar has Restart now / Update now
                            Some(u) => {
                                if let Some(t) = &self.tray {
                                    t.set_tooltip(&format!("Floppa StreamChat: update {} ready", u.version));
                                }
                                crate::tray::show_window();
                            }
                            None => {
                                if let Some(t) = &self.tray {
                                    t.set_tooltip(&format!("Floppa StreamChat {}: you have the newest version", crate::update::VERSION));
                                }
                            }
                        }
                    }
                }
                Event::Message(m) => {
                    self.bot_hears(ctx, &m);
                    if m.system_text.is_some() && !matches!(m.highlight, crate::model::Highlight::None | crate::model::Highlight::Mention | crate::model::Highlight::FirstMessage) {
                        self.push_activity(m.clone());
                        if matches!(m.highlight, Highlight::Notice | Highlight::Paid(_)) {
                            self.send_alert(&m);
                        }
                    }
                    if self.settings.overlay_enabled && self.overlay_wants(&m.source) {
                        self.overlay.message(&m, &self.overlay_look());
                    }
                    if !m.user_login.is_empty() {
                        self.colors.insert(m.user_login.clone(), m.color);
                    }
                    if m.highlight == Highlight::Mention {
                        sound = true;
                    }
                    for (ti, t) in self.tabs.iter_mut().enumerate() {
                        let mut hit = false;
                        for s in t.splits.iter_mut().filter(|s| s.has(&m.source)) {
                            s.push(m.clone(), limit);
                            hit = true;
                        }
                        if hit && ti != self.selected {
                            t.unread = true;
                            if m.highlight == Highlight::Mention {
                                t.mention = true;
                            }
                        }
                    }
                }
                Event::History { source, msgs } => {
                    for t in &mut self.tabs {
                        for s in t.splits.iter_mut().filter(|s| s.has(&source)) {
                            s.merge(&msgs, limit);
                        }
                    }
                    for m in &msgs {
                        if !m.user_login.is_empty() {
                            self.colors.insert(m.user_login.clone(), m.color);
                        }
                    }
                }
                Event::ClearUser { ref source, ref text, ref user_id } => {
                    self.overlay.clear_user(source, user_id);
                    let msg: MessageRef = Arc::new(crate::model::Message::system(source.clone(), text.clone()));
                    for t in &mut self.tabs {
                        for s in &mut t.splits {
                            if s.apply(&ev) {
                                s.push(msg.clone(), limit);
                            }
                        }
                    }
                }
                Event::Delete { ref source, ref server_id } => {
                    self.overlay.delete(source, server_id);
                    for t in &mut self.tabs {
                        for s in &mut t.splits {
                            s.apply(&ev);
                        }
                    }
                }
                Event::ClearChat { source } => {
                    self.overlay.clear(&source);
                    let msg: MessageRef = Arc::new(crate::model::Message::system(source.clone(), "Chat has been cleared by a moderator."));
                    for t in &mut self.tabs {
                        for s in t.splits.iter_mut().filter(|s| s.has(&source)) {
                            s.push(msg.clone(), limit);
                        }
                    }
                }
                Event::Status { source, text, live } => {
                    if source.platform != Platform::Twitch && !text.starts_with("Checking") {
                        self.live_changed(ctx, &source, live);
                    }
                    if !live && source.platform != Platform::Twitch {
                        self.viewers.remove(&source);
                    }
                    self.statuses.insert(source, (text, live));
                }
                Event::UpdateReady(v) => {
                    self.update_preparing = false;
                    self.update_ready = Some(v);
                }
                Event::Attention { source, need } => match need {
                    Some((text, fix)) => {
                        // once per chat and run: a short note, the notice above the chat stays until it is fixed
                        if self.attention_told.insert(source.clone()) {
                            self.toast(ctx, format!("{} {} is not connected yet: see the note above the chat", source.platform.name(), source.label()));
                        }
                        self.attention.insert(source, (text, fix));
                    }
                    None => {
                        self.attention.remove(&source);
                    }
                },
                Event::IgConnector(v) => self.ig_connector(v),
                Event::KickCreds(c) => {
                    self.set_kick_creds(&c);
                    self.mark_dirty();
                }
                Event::YtCreds(c) => {
                    self.set_yt_creds(&c);
                    self.mark_dirty();
                }
                Event::Viewers { source, viewers } => match viewers {
                    Some(n) => {
                        self.viewers.insert(source, n);
                    }
                    None => {
                        self.viewers.remove(&source);
                    }
                },
                Event::UserState { channel, color, is_mod, .. } => {
                    if is_mod {
                        self.mod_channels.insert(channel);
                    } else {
                        self.mod_channels.remove(&channel);
                    }
                    if let (Some(c), Some(a)) = (color, &self.settings.account) {
                        self.colors.insert(a.login.clone(), c);
                    }
                }
                Event::RoomId { .. } => {}
                // measure again: placeholders ("SUB") become the channel's real badges
                Event::BadgesLoaded => self.style_gen += 2,
                Event::NeedCjkFont => {
                    if !self.cjk {
                        self.cjk = true;
                        crate::fonts::setup(ctx, true);
                        self.style_gen += 2;
                    }
                }
                Event::Login(res) => {
                    self.login_busy = false;
                    match res {
                        Ok(acc) => {
                            let name = acc.login.clone();
                            self.settings.account = Some(acc.clone());
                            *self.store.account.write().unwrap() = Some(acc);
                            self.update_highlights();
                            self.twitch.relogin();
                            let store = self.store.clone();
                            let c = ctx.clone();
                            let tx = self.tx.clone();
                            std::thread::spawn(move || {
                                api::load_global_badges(&store);
                                let _ = tx.send(Event::BadgesLoaded);
                                api::load_user_emotes(&store);
                                c.request_repaint();
                            });
                            self.token_input.clear();
                            self.mark_dirty();
                            self.toast(ctx, format!("Logged in as {name}"));
                        }
                        Err(e) => self.toast(ctx, format!("Login failed: {e}")),
                    }
                }
                Event::Toast(t) => {
                    if t.contains("log in again") {
                        self.settings.account = None;
                        self.mark_dirty();
                    }
                    self.toast(ctx, t);
                }
                Event::UpdateAvailable(info, at_start) => {
                    crate::log::log(format!("update {} available (at start: {at_start}, auto: {})", info.version, self.settings.auto_update));
                    if at_start && self.settings.auto_update && !self.updating && !cfg!(target_os = "android") {
                        self.updating = true;
                        self.save_now(ctx);
                        let tx = self.tx.clone();
                        std::thread::spawn(move || {
                            if let Err(e) = crate::update::apply(&info) {
                                crate::log::log(format!("update failed: {e}"));
                                let _ = tx.send(Event::Toast(format!("Update failed: {e}")));
                            }
                        });
                    } else {
                        // Download in the background right away, so "Restart now" is instant.
                        if !cfg!(target_os = "android") && self.update_ready.as_deref() != Some(info.version.as_str()) && !self.update_preparing {
                            self.update_preparing = true;
                            let (tx, i2, c) = (self.tx.clone(), info.clone(), ctx.clone());
                            std::thread::spawn(move || {
                                match crate::update::prepare(&i2) {
                                    Ok(()) => {
                                        let _ = tx.send(Event::UpdateReady(i2.version.clone()));
                                    }
                                    Err(e) => crate::log::log(format!("update download failed: {e}")),
                                }
                                c.request_repaint();
                            });
                        }
                        self.update = Some(info);
                    }
                }
                Event::InstagramToken(t) => {
                    // the reader keeps using its refreshed token: no restart, just save it
                    self.settings.ig_token = t.clone();
                    self.settings.ig_token_made = now_secs();
                    self.applied_ig_token = t;
                    self.mark_dirty();
                }
                Event::Live(map) => {
                    let joined: Vec<String> = self.joined.iter().cloned().collect();
                    for ch in joined {
                        self.live_changed(ctx, &Source::twitch(&ch), map.contains_key(&ch));
                    }
                    self.viewers.retain(|s, _| s.platform != Platform::Twitch);
                    for (ch, (_, n, _)) in &map {
                        self.viewers.insert(Source::twitch(ch), *n);
                    }
                    self.live = map;
                }
            }
        }
        if sound {
            let focused = ctx.input(|i| i.focused);
            if self.settings.highlight_sound {
                crate::platform::play_highlight_sound();
            }
            if self.settings.flash_taskbar && !focused {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
            }
        }
    }

    /// Notify (toast, sound, taskbar flash) when a chat goes live. The first state seen after start
    /// never notifies, so channels that are already live don't ping on every start.
    fn live_changed(&mut self, ctx: &egui::Context, source: &Source, live: bool) {
        let before = self.was_live.insert(source.clone(), live);
        if before == Some(false) && live && self.settings.notify_live {
            let platform = source.platform.name();
            self.toast(ctx, format!("{} is live on {platform}", source.label()));
            if self.settings.highlight_sound {
                crate::platform::play_highlight_sound();
            }
            if self.settings.flash_taskbar && !ctx.input(|i| i.focused) {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
            }
        }
    }

    /// Ctrl + mouse wheel zooms the whole window in 10 % steps, like Chatterino.
    fn wheel_zoom(&mut self, ctx: &egui::Context) {
        let mut steps = 0.0f32;
        ctx.input(|i| {
            for ev in &i.events {
                if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = ev {
                    if modifiers.command {
                        let d = match unit {
                            egui::MouseWheelUnit::Point => delta.y / 50.0,
                            egui::MouseWheelUnit::Line => delta.y,
                            egui::MouseWheelUnit::Page => delta.y * 3.0,
                        };
                        steps += d;
                    }
                }
            }
        });
        if steps == 0.0 {
            return;
        }
        self.wheel_zoom += steps;
        let whole = self.wheel_zoom.trunc();
        if whole == 0.0 {
            return;
        }
        self.wheel_zoom -= whole;
        self.set_zoom(ctx, ((ctx.zoom_factor() * 10.0).round() + whole) / 10.0);
    }

    fn set_zoom(&mut self, ctx: &egui::Context, z: f32) {
        let z = z.clamp(0.5, 3.0);
        ctx.set_zoom_factor(z);
        self.settings.ui_scale = z;
        self.toast(ctx, format!("Zoom {:.0} %", z * 100.0));
        self.mark_dirty();
    }

    fn poll_live(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if now - self.last_live_poll < 60.0 {
            return;
        }
        self.last_live_poll = now;
        let logins: Vec<String> = self.joined.iter().cloned().collect();
        if logins.is_empty() {
            return;
        }
        let (store, tx, c) = (self.store.clone(), self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Some(m) = api::live_streams(&store, &logins) {
                let _ = tx.send(Event::Live(m));
                c.request_repaint();
            }
        });
        ctx.request_repaint_after(std::time::Duration::from_secs(61));
    }

    // ------------------------------------------------------------ UI

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let cmd = Modifiers::COMMAND;
        if ctx.input_mut(|i| i.consume_key(cmd, Key::T)) {
            self.open_dialog(DialogTarget::NewTab);
        }
        if ctx.input_mut(|i| i.consume_key(cmd, Key::W)) {
            self.close_split(self.selected, self.focused);
        }
        if ctx.input_mut(|i| i.consume_key(cmd, Key::F)) {
            if let Some(s) = self.tabs.get_mut(self.selected).and_then(|t| t.splits.get_mut(self.focused)) {
                s.search = Some(String::new());
                s.focus_search = true;
            }
        }
        if ctx.input_mut(|i| i.consume_key(cmd, Key::Num0)) {
            self.set_zoom(ctx, 1.0);
        }
        if ctx.input_mut(|i| i.consume_key(cmd, Key::E)) {
            if self.picker.is_some() {
                self.picker = None;
            } else {
                self.open_picker(self.selected, self.focused);
            }
        }
        if ctx.input_mut(|i| i.consume_key(cmd, Key::P)) {
            self.settings_open = !self.settings_open;
        }
        // Ctrl+Tab and Ctrl+1..9 go by the order the tabs are shown in
        let order = self.shown_order();
        let pos = order.iter().position(|&i| i == self.selected).unwrap_or(0);
        if ctx.input_mut(|i| i.consume_key(cmd, Key::Tab)) {
            self.select_tab(order[(pos + 1) % order.len()]);
        }
        if ctx.input_mut(|i| i.consume_key(cmd | Modifiers::SHIFT, Key::Tab)) {
            self.select_tab(order[(pos + order.len() - 1) % order.len()]);
        }
        let nums = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        for (i, k) in nums.iter().enumerate() {
            if ctx.input_mut(|inp| inp.consume_key(cmd, *k)) && i < order.len() {
                self.select_tab(order[i]);
            }
        }
    }

    /// live viewers of all chats in a tab together (each chat counted once)
    fn tab_viewers(&self, t: &Tab) -> u64 {
        let mut seen = HashSet::new();
        t.splits.iter().flat_map(|s| s.sources.iter()).filter(|s| seen.insert(*s)).filter_map(|s| self.viewers.get(s)).sum()
    }

    /// the order the tabs are shown in, by the chosen sort; ties keep the custom order
    fn sorted_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.tabs.len()).collect();
        match self.settings.tab_sort {
            TabSort::Custom => {}
            TabSort::Viewers => {
                let v: Vec<u64> = self.tabs.iter().map(|t| self.tab_viewers(t)).collect();
                order.sort_by(|a, b| v[*b].cmp(&v[*a]));
            }
            TabSort::EditedNewest => order.sort_by(|a, b| self.tabs[*b].edited.cmp(&self.tabs[*a].edited)),
            TabSort::EditedOldest => order.sort_by(|a, b| self.tabs[*a].edited.cmp(&self.tabs[*b].edited)),
        }
        order
    }

    /// the last order drawn (so the keys match what's on screen), or a fresh one when the tabs changed
    fn shown_order(&self) -> Vec<usize> {
        if self.tab_order.len() == self.tabs.len() && self.tab_order.iter().all(|&i| i < self.tabs.len()) {
            self.tab_order.clone()
        } else {
            self.sorted_order()
        }
    }

    /// Puts the tabs into the order they're shown in and switches to the custom order (for dragging a tab).
    fn keep_shown_order(&mut self) {
        let order = self.shown_order();
        let mut old: Vec<Option<Tab>> = std::mem::take(&mut self.tabs).into_iter().map(Some).collect();
        self.selected = order.iter().position(|&i| i == self.selected).unwrap_or(0);
        self.tabs = order.iter().filter_map(|&i| old[i].take()).collect();
        self.tab_order = (0..self.tabs.len()).collect();
        self.settings.tab_sort = TabSort::Custom;
        self.rename = None;
        self.mark_dirty();
    }

    /// moves a tab in the custom order (dragging)
    fn move_tab(&mut self, from: usize, to: usize) {
        if from == to || from >= self.tabs.len() || to >= self.tabs.len() {
            return;
        }
        let sel = self.selected;
        let t = self.tabs.remove(from);
        self.tabs.insert(to, t);
        self.selected = if sel == from {
            to
        } else if from < sel && sel <= to {
            sel - 1
        } else if to <= sel && sel < from {
            sel + 1
        } else {
            sel
        };
        self.tab_order = (0..self.tabs.len()).collect();
        self.rename = None;
        self.mark_dirty();
    }

    fn select_tab(&mut self, i: usize) {
        self.selected = i;
        self.focused = 0;
        if let Some(t) = self.tabs.get_mut(i) {
            t.unread = false;
            t.mention = false;
        }
        self.mark_dirty();
    }

    fn open_dialog(&mut self, target: DialogTarget) {
        let edit = if let DialogTarget::Edit(t, s) = target { Some((t, s)) } else { None };
        let mut d = SourceDialog { target, twitch: String::new(), youtube: String::new(), kick: String::new(), tiktok: String::new(), instagram: String::new(), focus: true, welcome: false, key_box: false };
        if let Some((t, s)) = edit {
            if let Some(sp) = self.tabs.get(t).and_then(|t| t.splits.get(s)) {
                let list = |p: Platform| sp.sources.iter().filter(|s| s.platform == p).map(|s| s.name.clone()).collect::<Vec<_>>().join(", ");
                d.twitch = list(Platform::Twitch);
                d.youtube = list(Platform::YouTube);
                d.kick = list(Platform::Kick);
                d.tiktok = list(Platform::TikTok);
                d.instagram = list(Platform::Instagram);
            }
        }
        self.dialog = Some(d);
    }

    /// Moves the chats of the splits `from` into split `into` (one merged chat, ordered by time) and closes them.
    fn merge_splits(&mut self, t: usize, into: usize, from: &[usize]) {
        let Some(tab) = self.tabs.get_mut(t) else { return };
        let mut add: Vec<Source> = Vec::new();
        for &j in from {
            if let Some(sp) = tab.splits.get(j) {
                add.extend(sp.sources.iter().cloned());
            }
        }
        let Some(target) = tab.splits.get_mut(into) else { return };
        for s in add {
            if !target.sources.contains(&s) {
                target.sources.push(s);
            }
        }
        // the merged split keeps its messages and gets the other splits' ones, in time order (no doubles)
        let mut keep = tab.splits.remove(into);
        self.prefill(&mut keep);
        let tab = &mut self.tabs[t];
        let mut gone: Vec<usize> = from.iter().copied().filter(|&j| j != into).collect();
        gone.sort_unstable();
        // indexes after removing `into`
        let mut kept: Vec<Split> = Vec::new();
        for (k, sp) in std::mem::take(&mut tab.splits).into_iter().enumerate() {
            let orig = if k >= into { k + 1 } else { k };
            if !gone.contains(&orig) {
                kept.push(sp);
            }
        }
        let pos = into - gone.iter().filter(|&&j| j < into).count();
        kept.insert(pos.min(kept.len()), keep);
        tab.splits = kept;
        self.focused = pos;
        self.usercard = None;
        self.sync_sources();
        self.mark_dirty();
    }

    fn close_split(&mut self, t: usize, s: usize) {
        let Some(tab) = self.tabs.get_mut(t) else { return };
        if s < tab.splits.len() {
            tab.splits.remove(s);
        }
        if tab.splits.is_empty() && self.tabs.len() > 1 {
            self.tabs.remove(t);
            self.selected = self.selected.min(self.tabs.len() - 1);
        }
        self.focused = 0;
        self.usercard = None;
        self.sync_sources();
    }

    fn tab_title(t: &Tab) -> String {
        if !t.title.is_empty() {
            return t.title.clone();
        }
        if t.splits.is_empty() {
            return "New tab".into();
        }
        let mut names: Vec<String> = Vec::new();
        for n in t.splits.iter().map(|s| s.title()) {
            if !names.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
                names.push(n);
            }
        }
        names.join(", ")
    }

    fn tab_bar(&mut self, ui: &mut Ui) {
        let bar = ui.available_rect_before_wrap();
        ui.painter().rect_filled(bar, 0.0, Color32::from_rgb(0x0E, 0x0E, 0x0E));
        // while TikTok's page is shown, the bar is only about it (the tabs come back with Done)
        #[cfg(windows)]
        if self.tiktok_pages.is_shown() {
            ui.horizontal_centered(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let done = egui::Button::new(egui::RichText::new("Done").color(Color32::BLACK)).fill(Color32::from_rgb(0xF0, 0xA0, 0x20));
                    if ui.add(done).on_hover_text("Hide the TikTok page and go back to the chat").clicked() {
                        self.tiktok_pages.show(false);
                    }
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new("TikTok's page: log in or answer the check if it asks, then press Done")
                                .color(Color32::from_rgb(0xFF, 0xB0, 0x40)),
                        )
                        .truncate(),
                    );
                });
            });
            return;
        }
        let mut select = None;
        let mut close = None;
        let mut sort_pick = None;
        let mut drag: Option<(usize, usize)> = None;
        let mut drag_start = None;
        // the order is worked out again only while the mouse isn't on the bar, so a tab never moves under the cursor
        let hovering = ui.rect_contains_pointer(bar.with_max_y(bar.top() + 28.0)) || self.tab_drag.is_some();
        if !hovering || self.tab_order.len() != self.tabs.len() || self.tab_order.iter().any(|&i| i >= self.tabs.len()) {
            self.tab_order = self.sorted_order();
        }
        let order = self.tab_order.clone();
        let sort_now = self.settings.tab_sort;
        let pointer = ui.ctx().pointer_interact_pos();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (pos, &i) in order.iter().enumerate() {
                let t = &self.tabs[i];
                let mut title = Self::tab_title(t);
                if title.chars().count() > 32 {
                    title = title.chars().take(30).collect::<String>() + "...";
                }
                let selected = i == self.selected;
                let color = if t.mention {
                    Color32::from_rgb(0xFF, 0x60, 0x60)
                } else if selected || t.unread {
                    Color32::WHITE
                } else {
                    Color32::from_gray(140)
                };
                let galley = ui.ctx().fonts_mut(|f| f.layout_no_wrap(title, egui::FontId::proportional(13.0), color));
                let size = vec2(galley.size().x + 22.0, 28.0);
                let (r, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
                // drag a tab to put it somewhere else (this switches to the custom order)
                if resp.drag_started() {
                    drag_start = Some(i);
                }
                if let (Some(from), Some(p)) = (self.tab_drag, pointer) {
                    // past the middle of the other tab, so tabs of different widths don't swap back and forth
                    let past = if pos > from { p.x > r.center().x } else { p.x < r.center().x };
                    if from != i && past && r.x_range().contains(p.x) && resp.ctx.input(|inp| inp.pointer.primary_down()) {
                        drag = Some((from, pos));
                    }
                }
                let bg = if selected {
                    Color32::from_rgb(0x26, 0x26, 0x26)
                } else if resp.hovered() {
                    Color32::from_rgb(0x1C, 0x1C, 0x1C)
                } else {
                    Color32::TRANSPARENT
                };
                ui.painter().rect_filled(r, 0.0, bg);
                if selected {
                    ui.painter().rect_filled(Rect::from_min_size(r.left_top(), vec2(r.width(), 2.0)), 0.0, THEME.accent);
                }
                ui.painter().galley(r.center() - galley.size() / 2.0, galley, color);
                if resp.clicked() {
                    select = Some(i);
                }
                if resp.middle_clicked() {
                    close = Some(i);
                }
                if resp.double_clicked() {
                    self.rename = Some((i, t.title.clone()));
                }
                resp.context_menu(|ui| {
                    if ui.button("Rename tab").clicked() {
                        self.rename = Some((i, t.title.clone()));
                        ui.close();
                    }
                    if ui.button("Close tab").clicked() {
                        close = Some(i);
                        ui.close();
                    }
                    ui.separator();
                    ui.label(egui::RichText::new("Sort tabs").color(Color32::from_gray(150)));
                    for (s, label) in [
                        (TabSort::Viewers, "Most viewers first"),
                        (TabSort::Custom, "Custom order (drag the tabs)"),
                        (TabSort::EditedNewest, "Last edited first"),
                        (TabSort::EditedOldest, "First edited first"),
                    ] {
                        if ui.radio(sort_now == s, label).clicked() {
                            sort_pick = Some(s);
                            ui.close();
                        }
                    }
                });
            }
            let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, 0.0, Color32::from_rgb(0x1C, 0x1C, 0x1C));
            }
            let c = if resp.hovered() { Color32::WHITE } else { Color32::from_gray(150) };
            let ir = Rect::from_center_size(r.center(), vec2(10.0, 10.0));
            ui.painter().line_segment([pos2(ir.center().x, ir.top()), pos2(ir.center().x, ir.bottom())], (1.5, c));
            ui.painter().line_segment([pos2(ir.left(), ir.center().y), pos2(ir.right(), ir.center().y)], (1.5, c));
            if resp.on_hover_text("New tab (Ctrl+T)").clicked() {
                self.open_dialog(DialogTarget::NewTab);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (r, resp) = ui.allocate_exact_size(vec2(32.0, 28.0), Sense::click());
                if resp.hovered() || self.settings_open {
                    ui.painter().rect_filled(r, 0.0, Color32::from_rgb(0x1C, 0x1C, 0x1C));
                }
                let c = if resp.hovered() || self.settings_open { Color32::WHITE } else { Color32::from_gray(150) };
                paint_gear(ui.painter(), r.center(), 7.0, c, Color32::from_rgb(0x0E, 0x0E, 0x0E));
                let tip = match &self.settings.account {
                    Some(a) => format!("Settings (Ctrl+P)\nLogged in as {}", a.login),
                    None => "Settings (Ctrl+P)".to_string(),
                };
                if resp.on_hover_text(tip).clicked() {
                    self.settings_open = !self.settings_open;
                }
                // the version, always in sight next to the gear (when the tabs leave room); click: what is new
                let ver = format!("v{}", crate::update::VERSION);
                let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(ver.clone(), egui::FontId::proportional(11.5), Color32::from_gray(120)));
                if ui.available_width() > g.size().x + 12.0 {
                    let (vr, vresp) = ui.allocate_exact_size(vec2(g.size().x + 8.0, 28.0), Sense::click());
                    let c = if vresp.hovered() { Color32::WHITE } else { Color32::from_gray(120) };
                    ui.painter().text(vr.center(), egui::Align2::CENTER_CENTER, ver, egui::FontId::proportional(11.5), c);
                    if vresp.on_hover_text(format!("Floppa StreamChat {}\nClick: what is new", crate::update::VERSION)).clicked() {
                        let _ = crate::platform::open_url(format!("{}/patch-notes/", crate::update::BASE));
                    }
                }
            });
        });
        if let Some(s) = sort_pick {
            self.settings.tab_sort = s;
            self.tab_order = self.sorted_order();
            self.mark_dirty();
        }
        if let Some(i) = drag_start {
            if self.settings.tab_sort != TabSort::Custom {
                // keep what's on screen as the starting point of the custom order
                let pos = order.iter().position(|&x| x == i).unwrap_or(i);
                self.keep_shown_order();
                self.tab_drag = Some(pos);
            } else {
                self.tab_drag = Some(i);
            }
        }
        if let Some((from, to)) = drag {
            self.move_tab(from, to);
            self.tab_drag = Some(to);
        }
        if self.tab_drag.is_some() && !ui.ctx().input(|i| i.pointer.primary_down()) {
            self.tab_drag = None;
        }
        if let Some(i) = select {
            self.select_tab(i);
        }
        if let Some(i) = close {
            if self.tabs.len() > 1 {
                self.tabs.remove(i);
                self.selected = self.selected.min(self.tabs.len() - 1);
                self.usercard = None;
                self.sync_sources();
            } else {
                self.tabs[0].splits.clear();
                self.sync_sources();
            }
        }
    }

    fn update_bar(&mut self, ui: &mut Ui) {
        let Some(info) = self.update.clone() else { return };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let p = ui.painter_at(r);
        p.rect_filled(r, 0.0, Color32::from_rgb(0x2B, 0x1F, 0x45));
        p.rect_filled(Rect::from_min_size(r.left_bottom() - vec2(0.0, 1.0), vec2(r.width(), 1.0)), 0.0, THEME.accent);
        // buttons from the right, so they never get pushed out of the window
        let mut x = r.right() - 6.0;
        let mut clicked = None;
        let ready = self.update_ready.as_deref() == Some(info.version.as_str());
        let now_label = if self.updating {
            "Updating..."
        } else if ready {
            "Restart now"
        } else if self.update_preparing {
            "Downloading..."
        } else {
            "Update now"
        };
        for (id, label) in [("later", "Later"), ("now", now_label)] {
            let g = ui.ctx().fonts_mut(|f| f.layout_no_wrap(label.into(), egui::FontId::proportional(12.0), Color32::WHITE));
            let br = Rect::from_min_size(pos2(x - g.size().x - 16.0, r.top() + 4.0), vec2(g.size().x + 16.0, 18.0));
            let resp = ui.interact(br, ui.id().with(("upd", id)), Sense::click());
            let bg = if id == "now" { THEME.accent } else if resp.hovered() { Color32::from_gray(70) } else { Color32::from_gray(50) };
            p.rect_filled(br, 3.0, if resp.hovered() && id == "now" { THEME.accent.gamma_multiply(1.2) } else { bg });
            p.galley(br.center() - g.size() / 2.0, g, Color32::WHITE);
            if resp.clicked() {
                clicked = Some(id);
            }
            x = br.left() - 6.0;
        }
        let text = if ready || cfg!(target_os = "android") {
            format!("Update {} ready (you have {})", info.version, crate::update::VERSION)
        } else {
            format!("Update {} found (you have {})", info.version, crate::update::VERSION)
        };
        let mut job = egui::text::LayoutJob::simple_singleline(text, egui::FontId::proportional(12.5), Color32::WHITE);
        job.wrap = egui::text::TextWrapping::truncate_at_width((x - r.left() - 16.0).max(10.0));
        let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
        let tr = Rect::from_min_size(pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0), g.size());
        p.galley(tr.min, g, Color32::WHITE);
        ui.interact(tr, ui.id().with("upd_text"), Sense::hover()).on_hover_text(&info.notes);
        match clicked {
            Some("now") if !self.updating && ready => {
                // Already downloaded and checked: swap the files and restart, no waiting.
                self.save_now(ui.ctx());
                if let Err(e) = crate::update::install(&info) {
                    crate::log::log(format!("instant update failed: {e}"));
                    self.update_ready = None;
                    let c = ui.ctx().clone();
                    self.toast(&c, format!("Update failed: {e}"));
                }
            }
            Some("now") if !self.updating => {
                // Android only opens the download, so the button stays usable.
                self.updating = !cfg!(target_os = "android");
                self.save_now(ui.ctx());
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    if let Err(e) = crate::update::apply(&info) {
                        let _ = tx.send(Event::Toast(format!("Update failed: {e}")));
                    }
                });
            }
            Some("later") => self.update = None,
            _ => {}
        }
    }

    fn splits_ui(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        let t = self.selected;
        let n = self.tabs.get(t).map(|t| t.splits.len()).unwrap_or(0);
        if n == 0 {
            let r = ui.interact(area, egui::Id::unique("empty"), Sense::click());
            ui.painter().text(area.center(), egui::Align2::CENTER_CENTER, "Click to add a channel", egui::FontId::proportional(16.0), THEME.system);
            if r.clicked() {
                self.open_dialog(DialogTarget::NewSplit(t));
            }
            return;
        }
        // Zooming rebuilds egui's font atlas: text shaped before is no longer valid, so measure again.
        let ppp = ui.ctx().pixels_per_point();
        if (ppp - self.last_ppp).abs() > 0.001 {
            if self.last_ppp > 0.0 {
                self.style_gen += 2;
            }
            self.last_ppp = ppp;
        }
        let style_multi = self.style(true);
        let style_single = self.style(false);
        if self.last_style.as_ref() != Some(&style_multi) {
            if self.last_style.is_some() {
                self.style_gen += 2;
            }
            self.last_style = Some(style_multi.clone());
        }
        let store = self.store.clone();
        let emote_names = move |ch: &str| store.emote_names(ch);
        let mods = self.mod_channels.clone();
        let mod_in = move |ch: &str| mods.contains(ch);
        let my_login = self.settings.account.as_ref().map(|a| a.login.clone()).unwrap_or_default();
        let total: f32 = self.tabs[t].splits.iter().map(|s| s.weight).sum::<f32>().max(0.01);
        let mut all_actions = Vec::new();
        let mut x = area.left();
        let mut edges = Vec::new();
        for i in 0..n {
            let w = area.width() * self.tabs[t].splits[i].weight / total;
            let rect = Rect::from_min_size(pos2(x, area.top()), vec2(w, area.height()));
            x += w;
            let rect = if i + 1 < n { rect.with_max_x(rect.right() - 1.0) } else { rect };
            let multi = self.tabs[t].splits[i].sources.len() > 1;
            let sh = Shared {
                images: &self.images,
                style: if multi { &style_multi } else { &style_single },
                style_gen: self.style_gen + multi as u64,
                colors: &self.colors,
                statuses: &self.statuses,
                live: &self.live,
                viewers: &self.viewers,
                total_viewers: self.settings.total_viewers,
                emote_names: &emote_names,
                alternate: self.settings.alternate_rows,
                separator: self.settings.separator_lines,
                pause_on_hover: self.settings.pause_on_hover,
                logged_in: self.settings.account.is_some(),
                kick_logged_in: !self.settings.kick_token.is_empty(),
                kick_mod: self.settings.kick_mod,
                yt_logged_in: !self.settings.yt_token.is_empty(),
                mod_in: &mod_in,
                my_login: &my_login,
                focused: n > 1 && i == self.focused,
                attention: &self.attention,
                resolved: &self.store.resolved_redemptions,
                has_left: i > 0,
                has_right: i + 1 < n,
            };
            let actions = self.tabs[t].splits[i].show(ui, rect, &sh);
            all_actions.extend(actions.into_iter().map(|a| (i, a)));
            if i + 1 < n {
                ui.painter().vline(rect.right() + 0.5, area.y_range(), Stroke::new(1.0, Color32::from_rgb(0x2C, 0x2C, 0x2C)));
                edges.push(rect.right() + 0.5);
            }
        }
        // Drag the line between two splits to resize them; double-click to make all equal.
        let min_w = 160.0;
        for (i, ex) in edges.into_iter().enumerate() {
            let hr = Rect::from_min_max(pos2(ex - 3.0, area.top() + 28.0), pos2(ex + 3.0, area.bottom()));
            let r = ui.interact(hr, egui::Id::unique(("split-edge", t, i)), Sense::click_and_drag());
            if r.hovered() || r.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                ui.painter().vline(ex, area.y_range(), Stroke::new(2.0, THEME.accent));
            }
            if r.double_clicked() {
                for s in &mut self.tabs[t].splits {
                    s.weight = 1.0;
                }
                self.mark_dirty();
            } else if r.dragged() {
                let dx = r.drag_delta().x;
                let (a, b) = (self.tabs[t].splits[i].weight, self.tabs[t].splits[i + 1].weight);
                let dw = dx / area.width() * total;
                let min = min_w / area.width() * total;
                if a + dw >= min && b - dw >= min {
                    self.tabs[t].splits[i].weight = a + dw;
                    self.tabs[t].splits[i + 1].weight = b - dw;
                }
            }
            if r.drag_stopped() {
                self.mark_dirty();
            }
        }
        ui.allocate_rect(area, Sense::hover());
        for (i, a) in all_actions {
            self.split_action(ui.ctx(), t, i, a);
        }
    }

    fn split_action(&mut self, ctx: &egui::Context, t: usize, i: usize, a: SplitAction) {
        match a {
            SplitAction::Focus => self.focused = i,
            SplitAction::Close => self.close_split(t, i),
            SplitAction::AddSplit => self.open_dialog(DialogTarget::NewSplit(t)),
            SplitAction::Edit => self.open_dialog(DialogTarget::Edit(t, i)),
            SplitAction::MoveLeft => {
                if i > 0 {
                    self.tabs[t].splits.swap(i, i - 1);
                    self.focused = i - 1;
                    self.mark_dirty();
                }
            }
            SplitAction::MoveRight => {
                if i + 1 < self.tabs[t].splits.len() {
                    self.tabs[t].splits.swap(i, i + 1);
                    self.focused = i + 1;
                    self.mark_dirty();
                }
            }
            SplitAction::MergeLeft => {
                if i > 0 {
                    self.merge_splits(t, i - 1, &[i]);
                }
            }
            SplitAction::MergeRight => {
                if i + 1 < self.tabs[t].splits.len() {
                    self.merge_splits(t, i + 1, &[i]);
                }
            }
            SplitAction::MergeAll => {
                let others: Vec<usize> = (0..self.tabs[t].splits.len()).filter(|&j| j != i).collect();
                if !others.is_empty() {
                    self.merge_splits(t, i, &others);
                }
            }
            SplitAction::UserCard(m) => self.open_usercard(m, t, i),
            SplitAction::UserCardByName(login) => {
                let found = self.tabs[t].splits[i].entries.iter().rev().find(|e| e.msg.user_login == login).map(|e| e.msg.clone());
                match found {
                    Some(m) => self.open_usercard(m, t, i),
                    None => {
                        if self.tabs[t].splits[i].twitch_channel().is_some() {
                            let _ = crate::platform::open_url(format!("https://www.twitch.tv/{login}"));
                        }
                    }
                }
            }
            SplitAction::Send { platform: Platform::Kick, channel, text, reply_to } => {
                let (creds, tx, c) = (self.kick_creds(), self.tx.clone(), ctx.clone());
                std::thread::spawn(move || {
                    match crate::kick_login::send(&creds, &channel, &text, reply_to.as_deref()) {
                        Ok(Some(fresh)) => {
                            let _ = tx.send(Event::KickCreds(fresh));
                        }
                        Ok(None) => {}
                        Err(e) => {
                            crate::log::log(format!("kick {channel}: sending failed: {e}"));
                            let _ = tx.send(Event::Toast(e));
                        }
                    }
                    c.request_repaint();
                });
            }
            SplitAction::Send { platform: Platform::YouTube, channel, text, .. } => {
                let video = self.store.yt_live_video.read().unwrap().get(&channel).cloned();
                let (creds, tx, c) = (self.yt_creds(), self.tx.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let Some(video) = video else {
                        let _ = tx.send(Event::Toast("This YouTube channel isn't live right now".into()));
                        return;
                    };
                    match crate::kick_login::send_youtube(&creds, &video, &text) {
                        Ok(Some(fresh)) => {
                            let _ = tx.send(Event::YtCreds(fresh));
                        }
                        Ok(None) => {}
                        Err(e) => {
                            let _ = tx.send(Event::Toast(e));
                        }
                    }
                    c.request_repaint();
                });
            }
            SplitAction::Send { channel, text, reply_to, .. } => match api::parse_command(&text) {
                // Mod commands go through Twitch's API (Twitch chat no longer runs typed commands).
                Some(Ok(cmd)) => self.mod_cmd(&channel, cmd),
                Some(Err(e)) => self.toast(ctx, e),
                None => self.twitch.send(&channel, &text, reply_to),
            },
            SplitAction::Mod { channel, cmd } => self.mod_cmd(&channel, cmd),
            SplitAction::Activity => self.activity_open = true,
            SplitAction::Rewards(channel) => self.open_rewards(channel),
            SplitAction::Delete(m) if m.source.platform == Platform::Kick => {
                let id = m.server_id.clone();
                self.kick_mod(ctx, "Message deleted", move |c| crate::kick_login::delete_message(c, &id));
            }
            SplitAction::Delete(m) => {
                let room = self.store.room_ids.read().unwrap().get(&m.source.name).cloned();
                if let Some(room) = room {
                    let (store, tx, id) = (self.store.clone(), self.tx.clone(), m.server_id.clone());
                    std::thread::spawn(move || {
                        if let Err(e) = api::delete_message(&store, &room, &id) {
                            let _ = tx.send(Event::Toast(format!("Could not delete: {e}")));
                        }
                    });
                }
            }
            SplitAction::Toast(s) => self.toast(ctx, s),
            SplitAction::Fix(source, fix) => self.fix(ctx, &source, fix),
            SplitAction::ReloadEmotes => {
                if let Some(ch) = self.tabs[t].splits[i].twitch_channel().map(String::from) {
                    let room = self.store.room_ids.read().unwrap().get(&ch).cloned();
                    if let Some(room) = room {
                        let (store, tx, c) = (self.store.clone(), self.tx.clone(), ctx.clone());
                        std::thread::spawn(move || {
                            api::load_channel_emotes(&store, &ch, &room);
                            api::load_channel_badges(&store, &ch, &room);
                            let n = store.channel_emotes.read().unwrap().get(&ch).map(|m| m.len()).unwrap_or(0);
                            let _ = tx.send(Event::Toast(format!("Reloaded {n} emotes for #{ch}")));
                            c.request_repaint();
                        });
                    }
                }
            }
            SplitAction::EmotePicker => {
                if self.picker.as_ref().is_some_and(|p| p.tab == t && p.split == i) {
                    self.picker = None;
                } else {
                    self.open_picker(t, i);
                }
            }
        }
    }

    fn open_picker(&mut self, tab: usize, split: usize) {
        let Some(ch) = self.tabs.get(tab).and_then(|t| t.splits.get(split)).and_then(|s| s.twitch_channel()).map(String::from) else { return };
        let sections = self.store.emote_sections(&ch);
        self.picker = Some(Picker { tab, split, channel: ch, filter: String::new(), sections, focus: true });
    }

    fn picker_ui(&mut self, ctx: &egui::Context) {
        let Some(p) = &mut self.picker else { return };
        let mut open = true;
        let mut chosen: Option<String> = None;
        let images = self.images.clone();
        egui::Window::new(format!("Emotes for #{}", p.channel))
            .id(egui::Id::unique("emote-picker"))
            .open(&mut open)
            .default_size([360.0, 420.0])
            .collapsible(false)
            .show(ctx, |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut p.filter).hint_text("Search emotes").desired_width(f32::INFINITY));
                if p.focus {
                    r.request_focus();
                    p.focus = false;
                }
                let q = p.filter.to_lowercase();
                let cell = 36.0;
                let time = ui.input(|i| i.time);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let per_row = ((ui.available_width() / cell).floor() as usize).max(1);
                    for (title, list) in &p.sections {
                        let items: Vec<&crate::model::Emote> = list.iter().filter(|e| q.is_empty() || e.name.to_lowercase().contains(&q)).collect();
                        if items.is_empty() {
                            continue;
                        }
                        ui.label(egui::RichText::new(format!("{title} ({})", items.len())).color(THEME.system).size(12.0));
                        for row in items.chunks(per_row) {
                            let (rr, _) = ui.allocate_exact_size(vec2(cell * per_row as f32, cell), Sense::hover());
                            if !ui.is_rect_visible(rr) {
                                continue; // only load emotes that are on screen
                            }
                            for (k, em) in row.iter().enumerate() {
                                let r = Rect::from_min_size(pos2(rr.left() + k as f32 * cell, rr.top()), vec2(cell, cell));
                                let resp = ui.interact(r, ui.id().with((title.as_str(), em.name.as_str())), Sense::click());
                                if resp.hovered() {
                                    ui.painter().rect_filled(r, 4.0, Color32::from_rgb(0x33, 0x33, 0x33));
                                }
                                if let crate::images::Status::Ready(f) = images.get(&em.url) {
                                    let s = f.size_px;
                                    let k = ((cell - 6.0) / s.x.max(s.y)).min(1.0 / em.scale.max(1.0) * 2.0);
                                    let ir = Rect::from_center_size(r.center(), s * k);
                                    let (tex, next) = if self.settings.animate_emotes && resp.hovered() { f.frame_at(time) } else { (&f.frames[0], None) };
                                    ui.painter().image(tex.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                    if let Some(d) = next {
                                        ui.ctx().request_repaint_after(d);
                                    }
                                }
                                if resp.clone().on_hover_text(format!("{}\n{}", em.name, em.provider)).clicked() {
                                    chosen = Some(em.name.clone());
                                }
                            }
                        }
                        ui.add_space(6.0);
                    }
                });
            });
        let (tab, split) = (p.tab, p.split);
        if let Some(name) = chosen {
            if let Some(s) = self.tabs.get_mut(tab).and_then(|t| t.splits.get_mut(split)) {
                if !s.input.is_empty() && !s.input.ends_with(' ') {
                    s.input.push(' ');
                }
                s.input.push_str(&name);
                s.input.push(' ');
                s.focus_input = true;
            }
        }
        if !open || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.picker = None;
        }
    }

    fn open_usercard(&mut self, msg: MessageRef, tab: usize, split: usize) {
        let entries = self.tabs[tab].splits[split]
            .entries
            .iter()
            .filter(|e| e.msg.source == msg.source && ((!msg.user_id.is_empty() && e.msg.user_id == msg.user_id) || e.msg.user_login == msg.user_login))
            .map(|e| Entry::new(e.msg.clone()))
            .collect();
        let profile = Arc::new(std::sync::Mutex::new(None));
        if msg.source.platform == Platform::Twitch {
            let (p, store, id, login, c) = (profile.clone(), self.store.clone(), msg.user_id.clone(), msg.user_login.clone(), self.ctx.clone());
            std::thread::spawn(move || {
                if let Some(info) = crate::twitch::api::profile(&store, &id, &login) {
                    *p.lock().unwrap() = Some(info);
                    c.request_repaint();
                }
            });
        }
        self.usercard = Some(UserCard { msg, entries, tab, split, profile });
    }

    /// Run a moderator / streamer action in the background; the result shows as a toast.
    fn mod_cmd(&mut self, channel: &str, cmd: api::ModCmd) {
        let Some(room) = self.store.room_ids.read().unwrap().get(channel).cloned() else {
            self.toast(&self.ctx.clone(), format!("#{channel} isn't connected yet"));
            return;
        };
        let (store, tx, c) = (self.store.clone(), self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let text = match api::moderate(&store, &room, cmd) {
                Ok(t) => t,
                Err(e) if e.contains("scope") || e.contains("Missing") => {
                    format!("{e}. Log out and log in once in Settings, Accounts to allow this.")
                }
                Err(e) => e,
            };
            let _ = tx.send(Event::Toast(text));
            c.request_repaint();
        });
    }

    fn page_about(&mut self, ui: &mut Ui) {
        ui.heading("Floppa StreamChat");
        ui.label(format!("Version {}", crate::update::VERSION));
        ui.label("Twitch, YouTube, Kick, TikTok and Instagram chat in one window, written in Rust.");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let ready = self.update.as_ref().is_some_and(|u| self.update_ready.as_deref() == Some(u.version.as_str()));
            if let Some(u) = self.update.clone() {
                ui.label(egui::RichText::new(format!("Version {} is {}", u.version, if ready { "ready" } else { "available" })).strong());
                let label = if ready { "Restart now" } else if self.update_preparing { "Downloading..." } else { "Update now" };
                if ui.button(label).clicked() && !self.update_preparing {
                    self.save_now(ui.ctx());
                    let res = if ready { crate::update::install(&u) } else { crate::update::apply(&u) };
                    if let Err(e) = res {
                        let c = ui.ctx().clone();
                        self.toast(&c, format!("Update failed: {e}"));
                    }
                }
            } else if ui.button(if self.update_checking { "Checking..." } else { "Check for updates" }).clicked() && !self.update_checking {
                self.check_updates_now();
            }
        });
        ui.add_space(6.0);
        if ui.link("Source code and docs on GitHub").clicked() {
            let _ = crate::platform::open_url("https://github.com/KianFloppa/floppa-streamchat");
        }
        if ui.link("Patch notes").clicked() {
            let _ = crate::platform::open_url("https://floppastreamchat.pages.dev/patch-notes/");
        }
        if ui.link("What the platforms don't allow (limitations)").clicked() {
            let _ = crate::platform::open_url("https://floppastreamchat.pages.dev/limitations/");
        }
        #[cfg(not(target_os = "android"))]
        if let Some(exe) = crate::studio::installed_exe() {
            if ui.link("Open Floppa Studio").clicked() {
                if let Err(e) = crate::studio::open_app(&exe) {
                    let c = ui.ctx().clone();
                    self.toast(&c, e);
                }
            }
        } else if ui.link("Get Floppa Studio, the streaming app that works together with this one").clicked() {
            let _ = crate::platform::open_url(crate::studio::SITE);
        }
        // moved here from the Instagram page (2026-12-16): Floppa Studio's bottom bar then shows "StreamChat: connected"
        #[cfg(not(target_os = "android"))]
        if ui
            .checkbox(&mut self.settings.studio_link, "Connect to Floppa Studio on this PC by itself")
            .on_hover_text("Floppa Studio's bottom bar then shows \"StreamChat: connected\". Nothing to set up.")
            .changed()
        {
            self.studio.on.store(self.settings.studio_link, std::sync::atomic::Ordering::Relaxed);
            self.mark_dirty();
        }
        if ui.link("Open log file").clicked() {
            let _ = crate::platform::open_url(crate::log::path());
        }
        if ui.link("Open settings folder").clicked() {
            let _ = crate::platform::open_url(crate::settings::config_dir());
        }
    }

    /// The first start: may the app update itself? Until it is answered nothing is looked for. Android asks before every install itself.
    fn ask_updates(&mut self, ctx: &egui::Context) {
        let s = &self.settings;
        self.may_update.store(s.auto_update && (s.updates_asked || cfg!(target_os = "android")), std::sync::atomic::Ordering::Relaxed);
        if s.updates_asked || !s.auto_update || self.dialog.is_some() || cfg!(target_os = "android") {
            return;
        }
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("ask-updates")).show(ctx, |ui| {
            ui.set_width(430.0);
            ui.label(egui::RichText::new("Allow automatic updates?").size(18.0).strong());
            ui.add_space(6.0);
            ui.label("Yes: Floppa StreamChat looks for a new version at the start and every 30 minutes. It installs only when the app starts, never while you play or stream.");
            ui.add_space(4.0);
            ui.label("No: it never looks. You click Check for updates on the About page and decide.");
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Every update is checked before it replaces anything. You can change this any time in the settings, Behavior.").color(THEME.system).size(12.0));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button(egui::RichText::new("Yes, update automatically").strong()).clicked() {
                    answer = Some(true);
                }
                if ui.button("No, I update myself").clicked() {
                    answer = Some(false);
                }
            });
        });
        if let Some(yes) = answer {
            self.settings.auto_update = yes;
            self.settings.updates_asked = true;
            self.mark_dirty();
        }
    }

    /// Manual update check (About page, tray menu). Up to date or not reachable: the corner overlay (toast.rs, no
    /// focus, a sound) and the small popup in the chat too, in case the overlay is on another screen. An update: the
    /// update bar as before, with the update sound.
    fn check_updates_now(&mut self) {
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        let (tx, c) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            match crate::update::check() {
                Ok(Some(info)) => {
                    crate::toast::sound(crate::toast::Kind::Update);
                    let _ = tx.send(Event::UpdateAvailable(info, false));
                }
                Ok(None) => {
                    let text = format!("You have the newest version ({})", crate::update::VERSION);
                    crate::toast::show("Floppa StreamChat is up to date", &format!("{text}."), crate::toast::Kind::UpToDate);
                    let _ = tx.send(Event::Toast(text));
                }
                Err(e) => {
                    crate::toast::show("Couldn't check for updates", "floppastreamchat.pages.dev didn't answer. Try again later.", crate::toast::Kind::Failed);
                    let _ = tx.send(Event::Toast(format!("Could not check for updates: {e}")));
                }
            }
            let _ = tx.send(Event::UpdateChecked);
            c.request_repaint();
        });
    }

    fn open_rewards(&mut self, channel: String) {
        let Some(room) = self.store.room_ids.read().unwrap().get(&channel).cloned() else {
            self.toast(&self.ctx.clone(), format!("#{channel} isn't connected yet"));
            return;
        };
        self.rewards = Some(RewardsWin { channel, room, loading: true, ..Default::default() });
        self.rewards_reload();
    }

    fn rewards_reload(&mut self) {
        let Some(w) = &mut self.rewards else { return };
        w.loading = true;
        let (store, tx, c, room) = (self.store.clone(), self.tx.clone(), self.ctx.clone(), w.room.clone());
        std::thread::spawn(move || {
            let res = crate::twitch::rewards::load(&store, &room).map(|list| {
                let queue = crate::twitch::rewards::queue(&store, &room, &list);
                (list, queue)
            });
            let _ = tx.send(Event::Rewards(res));
            c.request_repaint();
        });
    }

    /// Run a channel points change in the background, show the result, then reload the window.
    fn rewards_run(&mut self, f: impl FnOnce(&crate::store::Store, &str) -> Result<String, String> + Send + 'static) {
        let Some(w) = &mut self.rewards else { return };
        w.loading = true;
        let (store, tx, c, room) = (self.store.clone(), self.tx.clone(), self.ctx.clone(), w.room.clone());
        std::thread::spawn(move || {
            let text = f(&store, &room).unwrap_or_else(|e| e);
            let res = crate::twitch::rewards::load(&store, &room).map(|list| {
                let queue = crate::twitch::rewards::queue(&store, &room, &list);
                (list, queue)
            });
            let _ = tx.send(Event::Toast(text));
            let _ = tx.send(Event::Rewards(res));
            c.request_repaint();
        });
    }

    fn rewards_ui(&mut self, ctx: &egui::Context) {
        let Some(mut win) = self.rewards.take() else { return };
        let mut acts: Vec<RewardAct> = Vec::new();
        let mut close = false;
        if cfg!(target_os = "android") {
            let mut open = true;
            egui::Window::new("Channel points").open(&mut open).default_size([420.0, 560.0]).show(ctx, |ui| rewards_body(ui, &mut win, &mut acts));
            close = !open;
        } else {
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("channel-points"),
                egui::ViewportBuilder::default().with_title(format!("Channel points of #{} - Floppa StreamChat", win.channel)).with_inner_size([460.0, 620.0]),
                |ctx, _class| {
                    egui::CentralPanel::default().frame(egui::Frame::new().fill(THEME.bg).inner_margin(10)).show(ctx, |ui| rewards_body(ui, &mut win, &mut acts));
                    if ctx.input(|i| i.viewport().close_requested()) {
                        close = true;
                    }
                },
            );
        }
        if close {
            return;
        }
        self.rewards = Some(win);
        use crate::twitch::rewards as rw;
        for a in acts {
            match a {
                RewardAct::Reload => self.rewards_reload(),
                RewardAct::Create(form) => self.rewards_run(move |s, room| rw::create(s, room, &form)),
                RewardAct::Save(id, form) => self.rewards_run(move |s, room| {
                    let body = form.body()?;
                    rw::update(s, room, &id, body).map(|_| format!("Reward \"{}\" saved", form.title.trim()))
                }),
                RewardAct::Set(id, key, on, label) => self.rewards_run(move |s, room| rw::update(s, room, &id, serde_json::json!({ key: on })).map(|_| label)),
                RewardAct::Delete(id, title) => self.rewards_run(move |s, room| rw::delete(s, room, &id).map(|_| format!("Reward \"{title}\" deleted"))),
                RewardAct::Resolve(reward_id, id, fulfil) => self.rewards_run(move |s, room| {
                    crate::twitch::api::moderate(s, room, crate::twitch::api::ModCmd::Redemption { reward_id, id, fulfil })
                }),
                RewardAct::OpenDashboard => {
                    let login = self.settings.account.as_ref().map(|a| a.login.clone()).unwrap_or_default();
                    let _ = crate::platform::open_url(format!("https://dashboard.twitch.tv/u/{login}/viewer-rewards/channel-points/rewards"));
                }
                RewardAct::OpenLimits => {
                    let _ = crate::platform::open_url("https://floppastreamchat.pages.dev/limitations/");
                }
            }
        }
    }

    /// An alert of one of your own channels (subs, gifts, raids, bits, follows, Super Chats, TikTok gifts) to Floppa
    /// Studio's native "Stream alerts" source (connector.rs, GET /alerts). Your own channels: the ones named like your
    /// Twitch login (the "YOUR CHANNEL" group, e.g. kianfloppa on Twitch, YouTube, Kick, TikTok, Instagram).
    fn send_alert(&self, m: &crate::model::Message) {
        if cfg!(target_os = "android") || crate::connector::alert_listeners() == 0 {
            return;
        }
        if matches!(m.action, Some(crate::model::MsgAction::Automod { .. })) {
            return;
        }
        let Some(me) = self.settings.account.as_ref().map(|a| a.login.to_lowercase()) else { return };
        if m.source.label().trim_start_matches('@').to_lowercase() != me {
            return;
        }
        let title = m.system_text.clone().unwrap_or_default();
        if title.is_empty() || title.starts_with("Restricted user") {
            return;
        }
        let kind = event_kind(m);
        let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        let name = if m.display_name.is_empty() { m.user_login.clone() } else { m.display_name.clone() };
        let json = serde_json::json!({
            "kind": kind,
            "platform": m.source.platform.tag(),
            "color": hex(m.source.platform.color()),
            // the platform's icon instead of the text tag (Settings, Appearance, "Platform icons")
            "icon": if self.settings.platform_icons { Some(m.source.platform.icon_url()) } else { None },
            "name": name,
            "title": title,
            "text": m.text,
        });
        crate::connector::alert(json.to_string());
    }

    /// A made-up alert, to set up the alerts source in Floppa Studio.
    fn test_alert(&self) {
        let json = serde_json::json!({
            "kind": "sub", "platform": "TW", "color": "#9146ff", "name": "FloppaFan",
            "icon": if self.settings.platform_icons { Some(crate::model::Platform::Twitch.icon_url()) } else { None },
            "title": "FloppaFan subscribed at Tier 1. They've subscribed for 3 months!", "text": "Test alert from Floppa StreamChat",
        });
        crate::connector::alert(json.to_string());
    }

    /// Settings, OBS overlay: alerts for Floppa Studio's native "Stream alerts" source
    fn alerts_section(&mut self, ui: &mut Ui) {
        if cfg!(target_os = "android") {
            return;
        }
        ui.heading("Alerts for Floppa Studio");
        ui.label(
            egui::RichText::new("Subs, gifts, raids, bits, follows, Super Chats and TikTok gifts of your own channels (the ones named like your Twitch login) go to Floppa Studio's source \"Stream alerts (native)\". No browser source needed.")
                .size(11.5)
                .color(THEME.system),
        );
        let n = crate::connector::alert_listeners();
        ui.horizontal_wrapped(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, if n > 0 { Color32::from_rgb(0x60, 0xD0, 0x80) } else { THEME.system });
            ui.label(egui::RichText::new(if n > 0 { "Floppa Studio is listening" } else { "No alerts source in Floppa Studio yet" }).size(12.0));
            if ui.add_enabled(n > 0, egui::Button::new("Send a test alert")).clicked() {
                self.test_alert();
            }
        });
        if self.settings.account.is_none() {
            ui.label(egui::RichText::new("Log in with Twitch (Settings, Accounts) so the app knows which channels are yours.").size(11.5).color(Color32::from_rgb(0xF0, 0xA0, 0x20)));
        }
        ui.add_space(14.0);
    }

    fn push_activity(&mut self, m: Arc<crate::model::Message>) {
        // AutoMod and restricted-user notes are moderation, not activity.
        if matches!(m.action, Some(crate::model::MsgAction::Automod { .. })) || m.system_text.as_deref().is_some_and(|t| t.starts_with("Restricted user")) {
            return;
        }
        self.activity.push_back(m);
        while self.activity.len() > 500 {
            self.activity.pop_front();
        }
    }

    /// Activity feed in its own window (inside the main window where extra windows aren't possible).
    fn activity_ui(&mut self, ctx: &egui::Context) {
        if !self.activity_open {
            return;
        }
        let items: Vec<Arc<crate::model::Message>> = self.activity.iter().rev().cloned().collect();
        let mut close = false;
        let body = |ui: &mut Ui| {
            ui.label(egui::RichText::new("Newest first. Follows need you to be a moderator of the channel or its streamer.").small().color(THEME.system));
            ui.separator();
            if items.is_empty() {
                ui.label(egui::RichText::new("Nothing yet: subs, gifts, bits, raids, follows and redemptions show up here.").color(THEME.system));
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for m in &items {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(m.time.format("%H:%M").to_string()).small().color(THEME.system));
                        crate::split::platform_mark_ui(ui, &self.images, m.source.platform, 14.0, self.settings.platform_icons);
                        ui.label(egui::RichText::new(format!("#{}", m.source.name)).small().color(THEME.system));
                        if let crate::model::Highlight::Paid(c) = m.highlight {
                            let (r, _) = ui.allocate_exact_size(vec2(4.0, 14.0), Sense::hover());
                            ui.painter().rect_filled(r, 1.0, c.gamma_multiply(2.5));
                        }
                        ui.label(egui::RichText::new(m.system_text.as_deref().unwrap_or("")).strong().color(THEME.text));
                        if !m.text.is_empty() {
                            ui.label(egui::RichText::new(&m.text).color(THEME.text));
                        }
                    });
                    ui.add_space(2.0);
                }
            });
        };
        if cfg!(target_os = "android") {
            egui::Window::new("Activity feed").open(&mut self.activity_open).default_size([360.0, 480.0]).show(ctx, body);
            return;
        }
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("activity-feed"),
            egui::ViewportBuilder::default().with_title("Activity feed - Floppa StreamChat").with_inner_size([380.0, 520.0]),
            |ctx, _class| {
                egui::CentralPanel::default().frame(egui::Frame::new().fill(THEME.bg).inner_margin(8)).show(ctx, body);
                if ctx.input(|i| i.viewport().close_requested()) {
                    close = true;
                }
            },
        );
        if close {
            self.activity_open = false;
        }
    }

    fn usercard_ui(&mut self, ctx: &egui::Context) {
        let style = self.style(false);
        // timeouts and bans on Kick: allowed at the login, or a button that asks for it
        let kick = !self.settings.kick_token.is_empty() && self.usercard.as_ref().is_some_and(|c| c.msg.source.platform == Platform::Kick && !c.msg.user_id.is_empty());
        let kick_login = if kick { self.finished_login(crate::kick_login::Provider::Kick) } else { Default::default() };
        let kick_ok = kick && self.settings.kick_mod;
        let kick_me = self.settings.kick_login.to_lowercase();
        let (mut kick_do, mut kick_allow): (Option<crate::kick_login::Mod>, bool) = (None, false);
        let Some(card) = &mut self.usercard else { return };
        let mut open = true;
        let msg = card.msg.clone();
        let name = msg.display_name.clone();
        let mut actions: Vec<SplitAction> = Vec::new();
        let mut moderation: Option<Option<u32>> = None;
        let mut unban = false;
        let mut extra: Option<api::ModCmd> = None;
        let is_mod = msg.source.platform == Platform::Twitch && self.mod_channels.contains(&msg.source.name);
        let is_owner = msg.source.platform == Platform::Twitch
            && self.settings.account.as_ref().is_some_and(|a| self.store.room_ids.read().unwrap().get(&msg.source.name) == Some(&a.user_id));
        // nobody can time out, ban, warn or mod themselves or the channel's owner: no buttons for that
        let my_id = self.settings.account.as_ref().map(|a| a.user_id.clone());
        let my_login = self.settings.account.as_ref().map(|a| a.login.to_lowercase());
        let target_is_me = msg.source.platform == Platform::Twitch
            && ((!msg.user_id.is_empty() && my_id.as_deref() == Some(msg.user_id.as_str()))
                || my_login.as_deref() == Some(msg.user_login.to_lowercase().as_str()));
        let target_is_owner = msg.source.platform == Platform::Twitch
            && !msg.user_id.is_empty()
            && self.store.room_ids.read().unwrap().get(&msg.source.name) == Some(&msg.user_id);
        let style_gen = self.style_gen + 1000;
        let profile = card.profile.lock().unwrap().clone();
        let avatar = profile.as_ref().and_then(|p| p.avatar.clone()).and_then(|u| match self.images.get(&u) {
            crate::images::Status::Ready(f) => Some(f),
            _ => None,
        });
        egui::Window::new(egui::RichText::new(&name).strong())
            .id(egui::Id::unique("usercard"))
            .open(&mut open)
            .default_size([380.0, 420.0])
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(f) = &avatar {
                        let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
                        egui::Image::new((f.frames[0].id(), r.size())).corner_radius(28).paint_at(ui, r);
                    }
                    ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                    let c = crate::model::readable(msg.color, THEME.bg);
                    ui.label(egui::RichText::new(&name).color(c).size(18.0).strong());
                    crate::split::platform_mark_ui(ui, &self.images, msg.source.platform, 18.0, self.settings.platform_icons);
                });
                if let Some(p) = &profile {
                    if let Some(n) = p.followers {
                        ui.label(egui::RichText::new(format!("{n} followers")).color(THEME.text).size(13.0));
                    }
                    if let Some(d) = &p.created {
                        ui.label(egui::RichText::new(format!("Joined Twitch on {d}")).color(THEME.system).size(12.0));
                    }
                }
                if !msg.user_id.is_empty() {
                    ui.label(egui::RichText::new(format!("ID: {}", msg.user_id)).color(THEME.system).size(11.0));
                }
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    let plain = name.split(" (").next().unwrap_or("").to_string();
                    if ui.button("Open channel").clicked() {
                        let url = match msg.source.platform {
                            Platform::Twitch => format!("https://www.twitch.tv/{}", msg.user_login),
                            Platform::YouTube => format!("https://www.youtube.com/channel/{}", msg.user_id),
                            Platform::Kick => format!("https://kick.com/{}", msg.user_login),
                            Platform::TikTok => format!("https://www.tiktok.com/@{}", msg.user_login),
                            Platform::Instagram => format!("https://www.instagram.com/{}/", msg.user_login),
                        };
                        let _ = crate::platform::open_url(url);
                    }
                    if ui.button("Copy name").clicked() {
                        ui.ctx().copy_text(plain.clone());
                    }
                    if msg.source.platform == Platform::Twitch && ui.button("Mention").clicked() {
                        actions.push(SplitAction::Focus);
                        let s = &mut card_split_input(&mut self.tabs, card.tab, card.split);
                        if let Some(input) = s {
                            input.push_str(&format!("@{plain} "));
                        }
                    }
                });
                let login = msg.user_login.to_lowercase();
                if kick && login != msg.source.name.to_lowercase() && login != kick_me && name.to_lowercase() != kick_me {
                    use crate::kick_login::{Login, Mod};
                    ui.horizontal_wrapped(|ui| {
                        if kick_ok {
                            ui.label(egui::RichText::new("Moderate:").color(THEME.system));
                            for (label, secs) in [("1m", 60), ("10m", 600), ("1h", 3600), ("1d", 86400)] {
                                if ui.button(format!("Timeout {label}")).clicked() {
                                    kick_do = Some(Mod::Timeout(secs));
                                }
                            }
                            if ui.button(egui::RichText::new("Ban").color(Color32::from_rgb(0xFF, 0x70, 0x70))).clicked() {
                                kick_do = Some(Mod::Ban);
                            }
                            if ui.button("Unban").clicked() {
                                kick_do = Some(Mod::Unban);
                            }
                        } else if matches!(kick_login, Login::Waiting) {
                            ui.spinner();
                            ui.label(egui::RichText::new("Finish the login in your browser").color(THEME.system));
                        } else {
                            kick_allow = ui.button("Allow timeouts and bans...").on_hover_text("Opens Kick's login once more. It works in your own channel and where you are a moderator.").clicked();
                            if let Login::Failed(e) = &kick_login {
                                ui.label(egui::RichText::new(e).size(11.5).color(Color32::from_rgb(0xFF, 0x80, 0x80)));
                            }
                        }
                    });
                }
                if target_is_me && (is_mod || is_owner) {
                    ui.label(egui::RichText::new(if is_owner { "This is you, the owner of this channel." } else { "This is you." }).color(THEME.system));
                } else if target_is_owner && is_mod {
                    ui.label(egui::RichText::new("The owner of this channel: can't be moderated.").color(THEME.system));
                } else if is_mod {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new("Moderate:").color(THEME.system));
                        for (label, secs) in [("1m", 60), ("10m", 600), ("1h", 3600), ("1d", 86400)] {
                            if ui.button(format!("Timeout {label}")).clicked() {
                                moderation = Some(Some(secs));
                            }
                        }
                        if ui.button(egui::RichText::new("Ban").color(Color32::from_rgb(0xFF, 0x70, 0x70))).clicked() {
                            moderation = Some(None);
                        }
                        if ui.button("Unban").clicked() {
                            unban = true;
                        }
                        if ui.button("Warn").on_hover_text("Twitch shows them a warning they must accept before chatting again").clicked() {
                            extra = Some(api::ModCmd::Warn { user: msg.user_id.clone(), reason: String::new() });
                        }
                        if ui.button("Shoutout").clicked() {
                            extra = Some(api::ModCmd::Shoutout { user: msg.user_id.clone() });
                        }
                    });
                }
                if is_owner && !target_is_me {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new("Your channel:").color(THEME.system));
                        for (label, cmd) in [
                            ("Make mod", api::ModCmd::AddMod { user: msg.user_id.clone() }),
                            ("Remove mod", api::ModCmd::RemoveMod { user: msg.user_id.clone() }),
                            ("Make VIP", api::ModCmd::AddVip { user: msg.user_id.clone() }),
                            ("Remove VIP", api::ModCmd::RemoveVip { user: msg.user_id.clone() }),
                        ] {
                            if ui.button(label).clicked() {
                                extra = Some(cmd);
                            }
                        }
                    });
                }
                ui.separator();
                ui.label(egui::RichText::new(format!("Messages in this split: {}", card.entries.len())).color(THEME.system).size(11.0));
                let width = ui.available_width();
                egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    let time = ui.input(|i| i.time);
                    for e in card.entries.iter_mut() {
                        e.ensure(ui.ctx(), &style, style_gen, width, &self.images, &self.colors);
                        let (r, _) = ui.allocate_exact_size(vec2(width, e.height), Sense::hover());
                        if ui.is_rect_visible(r) {
                            if e.resolve(&self.images) {
                                ui.ctx().request_repaint();
                            }
                            let opts = PaintOpts { alternate: false, separator: true, animate: style.animate, hover_piece: None, selected: false };
                            e.paint(ui.painter(), r.min, width, &opts, time);
                        }
                    }
                });
            });
        let (tab, split) = (card.tab, card.split);
        if !open {
            self.usercard = None;
        }
        for a in actions {
            if let SplitAction::Focus = a {
                self.focused = split;
                if let Some(s) = self.tabs.get_mut(tab).and_then(|t| t.splits.get_mut(split)) {
                    s.focus_input = true;
                }
            }
        }
        if let Some(cmd) = extra {
            self.mod_cmd(&msg.source.name, cmd);
        }
        if kick_allow {
            crate::kick_login::start(crate::kick_login::Provider::Kick, true, self.kick_login.clone(), ctx.clone());
        }
        if let (Some(what), Ok(user)) = (kick_do, msg.user_id.parse::<u64>()) {
            let slug = msg.source.name.clone();
            self.kick_mod(ctx, "Done", move |c| crate::kick_login::moderate(c, &slug, user, &what));
        }
        if moderation.is_some() || unban {
            let room = self.store.room_ids.read().unwrap().get(&msg.source.name).cloned();
            let (store, tx, uid, c) = (self.store.clone(), self.tx.clone(), msg.user_id.clone(), ctx.clone());
            if let Some(room) = room {
                std::thread::spawn(move || {
                    let res = if unban { api::unban(&store, &room, &uid) } else { api::ban(&store, &room, &uid, moderation.flatten()) };
                    let text = match res {
                        Ok(()) => "Done".to_string(),
                        Err(e) => format!("Moderation failed: {e}"),
                    };
                    let _ = tx.send(Event::Toast(text));
                    c.request_repaint();
                });
            }
        }
    }

    fn dialog_ui(&mut self, ctx: &egui::Context) {
        /// Euler Stream: the dashboard shows the API key after logging in; new users sign up first (checked 2026-12-14)
        const EULER_KEY_PAGE: &str = "https://www.eulerstream.com/dashboard";
        const EULER_SIGN_UP: &str = "https://www.eulerstream.com/register";
        let Some(d) = &mut self.dialog else { return };
        let mut open = true;
        let mut ok = false;
        let title = match d.target {
            _ if d.welcome => "Welcome to Floppa StreamChat",
            DialogTarget::Edit(..) => "Add or change chats",
            _ => "Add channels",
        };
        // never bigger than the window: a small window (or a phone) scrolls the fields, the title and OK stay visible
        let screen = ctx.content_rect();
        let w = (screen.width() - 40.0).clamp(220.0, 380.0);
        let fields_h = (screen.height() - 150.0).max(120.0);
        let mut key_changed = false;
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .min_width(w)
            .max_width(w)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(fields_h).auto_shrink([false, true]).show(ui, |ui| {
                    if d.welcome {
                        ui.label(egui::RichText::new("Which chats do you want to read? Enter your own channel, or any streamer you watch.").strong());
                        ui.add_space(2.0);
                    }
                    ui.label("Fill in any of the chats below. Everything you add is merged into one chat.");
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("Twitch channel").strong());
                    let r = ui.add(egui::TextEdit::singleline(&mut d.twitch).hint_text("e.g. kianfloppa").desired_width(f32::INFINITY));
                    if d.focus {
                        r.request_focus();
                        d.focus = false;
                    }
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("YouTube channel or live video").strong());
                    ui.add(egui::TextEdit::singleline(&mut d.youtube).hint_text("e.g. @KianFloppa or a video link").desired_width(f32::INFINITY));
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("Kick channel").strong());
                    ui.add(egui::TextEdit::singleline(&mut d.kick).hint_text("e.g. kianfloppa").desired_width(f32::INFINITY));
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("TikTok LIVE user").strong());
                    ui.add(egui::TextEdit::singleline(&mut d.tiktok).hint_text("e.g. @kianfloppa").desired_width(f32::INFINITY));
                    // TikTok needs the user's own free Euler Stream key: get it and paste it right here
                    if !d.tiktok.trim().is_empty() && !(cfg!(windows) && self.settings.tiktok_page) && (d.key_box || self.settings.euler_api_key.trim().is_empty()) {
                        d.key_box = true;
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new("TikTok chat needs your free Euler Stream key. Get it, then paste it here:")
                                .size(11.0)
                                .color(Color32::from_rgb(0xFF, 0xB0, 0x40)),
                        );
                        ui.horizontal_wrapped(|ui| {
                            if ui.link("Get my free key").on_hover_text("eulerstream.com, your dashboard (log in first)").clicked() {
                                let _ = crate::platform::open_url(EULER_KEY_PAGE);
                            }
                            ui.label(egui::RichText::new("No account yet?").size(11.0).color(THEME.system));
                            if ui.link("Sign up free").clicked() {
                                let _ = crate::platform::open_url(EULER_SIGN_UP);
                            }
                        });
                        ui.horizontal(|ui| {
                            let paste_w = 64.0;
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut self.settings.euler_api_key)
                                    .password(true)
                                    .hint_text("Euler Stream API key")
                                    .desired_width((ui.available_width() - paste_w).max(80.0)),
                            );
                            key_changed |= r.changed();
                            #[cfg(not(target_os = "android"))]
                            if ui.button("Paste").on_hover_text("Paste the key you copied").clicked() {
                                if let Some(t) = arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok()) {
                                    self.settings.euler_api_key = t.trim().to_string();
                                    key_changed = true;
                                }
                            }
                        });
                        if !self.settings.euler_api_key.trim().is_empty() {
                            ui.label(egui::RichText::new("Key saved on this device. It is also in Settings, Accounts.").size(11.0).color(THEME.system));
                        }
                        #[cfg(windows)]
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("No key? A second way without one:").size(11.0).color(THEME.system));
                            if ui.link("read TikTok's own LIVE page").on_hover_text("Settings, TikTok & Instagram, option 2").clicked() {
                                self.settings.tiktok_page = true;
                                key_changed = true;
                            }
                        });
                    }
                    #[cfg(not(target_os = "android"))]
                    {
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new("Instagram Live (your own account)").strong());
                        ui.add(egui::TextEdit::singleline(&mut d.instagram).hint_text("e.g. @kianfloppa").desired_width(f32::INFINITY));
                        if !d.instagram.trim().is_empty() && self.settings.ig_token.trim().is_empty() {
                            ui.label(
                                egui::RichText::new("Instagram comments need the access token from your own Meta app: Settings, TikTok & Instagram.")
                                    .size(11.0)
                                    .color(Color32::from_rgb(0xFF, 0xB0, 0x40)),
                            );
                        }
                    }
                    ui.label(
                        egui::RichText::new("YouTube and TikTok chats connect by themselves when the stream starts. Separate several channels with commas.")
                            .size(11.0)
                            .color(THEME.system),
                    );
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("  OK  ").clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                        ok = true;
                    }
                    if d.welcome {
                        ui.add_space(8.0);
                        if ui.link("Just looking? Try it with KianFloppa's chat").on_hover_text("The developer's own Twitch and YouTube chat").clicked() {
                            d.twitch = "kianfloppa".into();
                            d.youtube = "@KianFloppa".into();
                            ok = true;
                        }
                    }
                });
            });
        if key_changed || (ok && self.settings.euler_api_key != self.applied_euler_key) {
            // a new key: TikTok readers start again with it (like Settings, TikTok & Instagram)
            self.settings.euler_api_key = self.settings.euler_api_key.trim().to_string();
            if ok || key_changed && self.settings.euler_api_key.len() >= 16 {
                if self.settings.euler_api_key != self.applied_euler_key {
                    self.applied_euler_key = self.settings.euler_api_key.clone();
                    self.readers.retain(|s, _| s.platform != Platform::TikTok);
                }
            }
            self.settings.save();
            if cfg!(windows) && self.settings.tiktok_page {
                // option 2 chosen in this window: the Euler readers make way for the TikTok page
                self.readers.retain(|s, _| s.platform != Platform::TikTok);
                self.sync_sources();
            }
        }
        let Some(d) = &mut self.dialog else { return };
        if ok {
            let mut sources: Vec<Source> = Vec::new();
            for t in d.twitch.split([',', ' ']).filter(|s| !s.trim().is_empty()) {
                let t = t.trim().trim_start_matches("https://").trim_start_matches("www.").trim_start_matches("twitch.tv/");
                sources.push(Source::twitch(t));
            }
            for y in d.youtube.split(',').filter(|s| !s.trim().is_empty()) {
                sources.push(Source::youtube(y));
            }
            for k in d.kick.split([',', ' ']).filter(|s| !s.trim().is_empty()) {
                sources.push(Source::kick(k));
            }
            for t in d.tiktok.split([',', ' ']).filter(|s| !s.trim().is_empty()) {
                sources.push(Source::tiktok(t));
            }
            for i in d.instagram.split([',', ' ']).filter(|s| !s.trim().is_empty()) {
                sources.push(Source::instagram(i));
            }
            sources.retain(|s| !s.name.is_empty());
            sources.dedup();
            if !sources.is_empty() {
                match d.target {
                    DialogTarget::NewTab => {
                        let s = self.new_split(sources);
                        self.tabs.push(Tab::new(String::new(), vec![s], unix_now()));
                        self.selected = self.tabs.len() - 1;
                        self.focused = 0;
                    }
                    DialogTarget::NewSplit(t) => {
                        let s = self.new_split(sources);
                        if let Some(tab) = self.tabs.get_mut(t) {
                            tab.splits.push(s);
                            self.focused = tab.splits.len() - 1;
                        }
                    }
                    DialogTarget::Edit(t, i) => {
                        if let Some(sp) = self.tabs.get_mut(t).and_then(|t| t.splits.get_mut(i)) {
                            if sp.sources != sources {
                                sp.sources = sources;
                                sp.entries.clear();
                                sp.offset = 0.0;
                            }
                        }
                        if let Some(mut sp) = self.tabs.get_mut(t).filter(|tab| i < tab.splits.len()).map(|tab| tab.splits.remove(i)) {
                            if sp.entries.is_empty() {
                                self.prefill(&mut sp);
                            }
                            self.tabs[t].splits.insert(i, sp);
                        }
                    }
                }
                self.sync_sources();
            }
            self.dialog = None;
        } else if !open || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.dialog = None;
        }
    }

    fn rename_ui(&mut self, ctx: &egui::Context) {
        let Some((i, name)) = &mut self.rename else { return };
        let mut done = false;
        egui::Window::new("Rename tab").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            let r = ui.add(egui::TextEdit::singleline(name).hint_text("Empty = channel names"));
            r.request_focus();
            if ui.button("OK").clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                done = true;
            }
        });
        if done {
            let (i, name) = (*i, name.clone());
            if let Some(t) = self.tabs.get_mut(i) {
                t.title = name;
            }
            self.rename = None;
            self.mark_dirty();
        } else if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.rename = None;
        }
    }

    fn settings_ui(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        let before = serde_json::to_string(&self.settings).unwrap_or_default();
        egui::Window::new("Settings")
            .open(&mut open)
            .default_size([620.0, 440.0])
            .collapsible(false)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(120.0);
                        for (p, label) in [
                            (Page::Accounts, "Accounts"),
                            (Page::Appearance, "Appearance"),
                            (Page::Highlights, "Highlights"),
                            (Page::Behavior, "Behavior"),
                            (Page::Overlay, "OBS overlay"),
                            (Page::Instagram, "TikTok & Instagram"),
                            (Page::Bot, "FloppaBot"),
                            (Page::About, "About"),
                        ] {
                            if p == Page::Overlay && cfg!(target_os = "android") {
                                continue;
                            }
                            if ui.selectable_label(self.page == p, label).clicked() {
                                self.page = p;
                            }
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_max_width(ui.available_width().min(470.0));
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.page {
                            Page::Accounts => self.page_accounts(ui),
                            Page::Appearance => self.page_appearance(ui),
                            Page::Highlights => self.page_highlights(ui),
                            Page::Behavior => self.page_behavior(ui),
                            Page::Overlay => self.page_overlay(ui),
                            Page::Instagram => self.page_instagram(ui),
                            Page::Bot => self.page_bot(ui),
                            Page::About => self.page_about(ui),
                        });
                    });
                });
            });
        self.settings_open = open;
        if serde_json::to_string(&self.settings).unwrap_or_default() != before {
            self.update_highlights();
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.settings.always_on_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            }));
            self.mark_dirty();
        }
    }

    /// Start the overlay server when it is switched on (port errors are shown on its page).
    fn ensure_overlay(&mut self) {
        if self.settings.overlay_enabled && !cfg!(target_os = "android") && self.overlay.port().is_none() && self.overlay_error.is_none() {
            self.overlay_error = self.overlay.start(self.settings.overlay_port).err();
            if let Some(e) = &self.overlay_error {
                crate::log::log(format!("overlay: {e}"));
            }
        }
    }

    fn overlay_look(&self) -> crate::overlay::Look<'_> {
        let s = &self.settings;
        crate::overlay::Look {
            ts_format: match (s.timestamp_24h, s.timestamp_seconds) {
                (true, false) => "%H:%M",
                (true, true) => "%H:%M:%S",
                (false, false) => "%-I:%M",
                (false, true) => "%-I:%M:%S",
            },
            readable: s.readable_colors,
            colors: &self.colors,
            icons: s.platform_icons,
        }
    }

    /// Same-as-the-app overlay: sends the app's look when it changes, and the open tab's messages when another
    /// tab is opened or its chats change. Runs every frame; only sends when something changed.
    fn sync_overlay(&mut self, ctx: &egui::Context) {
        if !self.settings.overlay_enabled || self.overlay.port().is_none() {
            return;
        }
        let s = &self.settings;
        let t = self.selected.min(self.tabs.len().saturating_sub(1));
        let mut sources: Vec<&Source> = Vec::new();
        if let Some(tab) = self.tabs.get(t) {
            for sp in &tab.splits {
                for src in &sp.sources {
                    if !sources.contains(&src) {
                        sources.push(src);
                    }
                }
            }
        }
        let style = if s.overlay_same {
            let ppp = ctx.pixels_per_point();
            let row = ctx.fonts_mut(|f| f.row_height(&egui::FontId::proportional(s.font_size)));
            let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
            serde_json::json!({"style": {
                "mode": "app", "ppp": ppp, "font": s.font_size * ppp, "row": row * ppp,
                "small": (s.font_size - 2.0).max(9.0) * ppp, "tagFont": (s.font_size - 4.0).max(8.0) * ppp,
                "ts": s.show_timestamps, "badges": s.show_badges, "tags": s.show_platform_tags && sources.len() > 1,
                "bold": s.bold_usernames, "alt": s.alternate_rows, "sep": s.separator_lines, "deleted": s.show_deleted,
                "compact": s.compact_emotes, "transparent": s.overlay_transparent,
                "bg": hex(THEME.bg), "bgAlt": hex(THEME.bg_alt), "text": hex(THEME.text), "system": hex(THEME.system),
                "link": hex(THEME.link), "sepColor": hex(THEME.separator),
            }})
            .to_string()
        } else {
            serde_json::json!({"style": {"mode": "own"}}).to_string()
        };
        if style != self.overlay_style {
            self.overlay.set_style(style.clone());
            self.overlay_style = style;
        }
        if !s.overlay_same {
            self.overlay_key.clear();
            return;
        }
        let key = format!("{t}|{:?}", sources);
        if key == self.overlay_key {
            return;
        }
        self.overlay_key = key;
        // the open tab's messages in time order (a message in two splits of the tab only once)
        let mut msgs: Vec<MessageRef> = Vec::new();
        if let Some(tab) = self.tabs.get(t) {
            for sp in &tab.splits {
                msgs.extend(sp.entries.iter().map(|e| e.msg.clone()));
            }
        }
        msgs.sort_by_key(|m| m.time);
        msgs.dedup_by(|a, b| Arc::ptr_eq(a, b));
        let refs: Vec<&crate::model::Message> = msgs.iter().map(|m| &**m).collect();
        self.overlay.reset(&refs, &self.overlay_look());
    }

    fn overlay_wants(&self, source: &Source) -> bool {
        if self.settings.overlay_same {
            return self.tabs.get(self.selected).is_some_and(|t| t.splits.iter().any(|s| s.has(source)));
        }
        match usize::try_from(self.settings.overlay_tab) {
            Ok(i) => self.tabs.get(i).is_some_and(|t| t.splits.iter().any(|s| s.has(source))),
            Err(_) => true,
        }
    }

    fn overlay_url(&self, demo: bool) -> String {
        let s = &self.settings;
        let port = self.overlay.port().unwrap_or(s.overlay_port);
        if s.overlay_same {
            // the look comes from the app itself, so this link never changes
            let _ = demo; // the preview shows the real chat with its history
            return format!("http://localhost:{port}/");
        }
        let mut url = format!("http://localhost:{port}/?fade={}&size={}&font={}&shadow={}", s.overlay_fade, s.overlay_size, s.overlay_font, s.overlay_shadow);
        if !s.overlay_tags {
            url.push_str("&tags=0");
        }
        if !s.overlay_badges {
            url.push_str("&badges=0");
        }
        if s.overlay_hide_bots {
            url.push_str("&bots=0");
        }
        if demo {
            url.push_str("&demo=1");
        }
        url
    }

    /// Instagram Live: Floppa Studio streams its vertical canvas to Instagram through an Aitum output; Instagram gives
    /// a new key every time, so this page sets it and starts the output in one click (obs-websocket, `set_output_target`).
    /// The connector sends at least every 30 s while a live runs; silent for 45 s means the live ended or the Chrome
    /// tab is closed: its viewer count goes away and the chat says so.
    fn check_connector(&mut self) {
        let silent = self.ig_connector_heard.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(45));
        if silent {
            if let Some(source) = self.ig_connector_live.take() {
                self.viewers.remove(&source);
                let _ = self.tx.send(Event::Message(Arc::new(crate::model::Message::system(
                    source,
                    "Instagram viewers and joins stopped: the live ended or its Chrome tab is closed (Chrome connector)".to_string(),
                ))));
            }
        }
    }

    /// What the Chrome connector read from Instagram's live page: viewers for the Instagram chat, joins as quiet
    /// lines, and comments when Meta's API isn't connected (otherwise those come from instagram.rs already).
    fn ig_connector(&mut self, v: serde_json::Value) {
        self.ig_connector_heard = Some(std::time::Instant::now());
        if let Some(ver) = v["v"].as_str() {
            self.ig_connector_version = ver.chars().take(20).collect();
        }
        let mut sources: Vec<Source> = Vec::new();
        for t in &self.tabs {
            for sp in &t.splits {
                for s in sp.sources.iter().filter(|s| s.platform == Platform::Instagram) {
                    if !sources.contains(s) {
                        sources.push(s.clone());
                    }
                }
            }
        }
        let Some(source) = sources.first().cloned() else { return };
        if self.ig_connector_seen.len() > 5000 {
            self.ig_connector_seen.clear();
        }
        let ended = matches!(v["status"].as_str(), Some("stopped" | "post_live" | "interrupted"));
        // with Meta's API connected, its live check counts: a live it says is over gets no viewers from a page
        // that is still open
        // (not when Meta only "looks ended" because nothing happened for 20 min: a quiet live the page still shows is live)
        let api_offline = !self.settings.ig_token.trim().is_empty()
            && self.statuses.get(&source).is_some_and(|st| !st.1 && !st.0.starts_with("Checking") && !st.0.contains("still listed"));
        if ended || api_offline {
            self.viewers.remove(&source);
            if ended && self.ig_connector_live.take().is_some() {
                let _ = self.tx.send(Event::Message(Arc::new(crate::model::Message::system(source.clone(), "Instagram live ended (Chrome connector)".to_string()))));
            }
        } else if let Some(n) = v["viewers"].as_u64() {
            self.viewers.insert(source.clone(), n);
            if self.ig_connector_live.is_none() {
                let _ = self.tx.send(Event::Message(Arc::new(crate::model::Message::system(source.clone(), "Instagram viewers and joins connected (Chrome connector)".to_string()))));
            }
            self.ig_connector_live = Some(source.clone());
        }
        let mut add = |app: &mut Self, m: crate::model::Message| {
            let _ = app.tx.send(Event::Message(Arc::new(m)));
        };
        if self.settings.ig_joins {
            for j in v["joins"].as_array().into_iter().flatten() {
                let id = j["id"].as_str().unwrap_or("");
                if id.is_empty() || !self.ig_connector_seen.insert(format!("j{id}")) {
                    continue;
                }
                let name = j["name"].as_str().unwrap_or("").trim();
                let text = j["text"].as_str().unwrap_or("").trim();
                let line = if text.is_empty() {
                    format!("{name} joined")
                } else if name.is_empty() || text.to_lowercase().contains(&name.to_lowercase()) {
                    text.to_string()
                } else {
                    format!("{name} {text}")
                };
                if line.is_empty() {
                    continue;
                }
                let mut m = crate::model::Message::new(source.clone());
                m.user_login = name.to_string();
                m.color = crate::model::default_color(name);
                m.system_text = Some(line);
                add(self, m);
            }
        }
        // comments only when Meta's API isn't connected: with it, instagram.rs shows them already
        if self.settings.ig_token.trim().is_empty() {
            for c in v["comments"].as_array().into_iter().flatten() {
                let id = c["id"].as_str().unwrap_or("");
                if id.is_empty() || !self.ig_connector_seen.insert(format!("c{id}")) {
                    continue;
                }
                let api_like = serde_json::json!({"id": id, "text": c["text"], "username": c["name"]});
                if let Some(m) = crate::instagram::comment_message(&source, &self.store, &api_like) {
                    add(self, m);
                }
            }
        }
    }

    /// Settings, TikTok & Instagram: the Chrome connector (viewers, joins, comments without another login)
    fn connector_section(&mut self, ui: &mut Ui) {
        if cfg!(target_os = "android") {
            return;
        }
        ui.add_space(10.0);
        ui.label(egui::RichText::new("Viewers and joins").strong().size(15.0));
        ui.label(
            egui::RichText::new("Meta's API only gives the comments. The free Floppa StreamChat Connector for Chrome reads the viewer count and who joined from your live in your own Chrome, where you are logged in already. No extra login.")
                .size(11.5)
                .color(THEME.system),
        );
        let heard = self.ig_connector_heard.map(|t| t.elapsed().as_secs());
        let working = heard.is_some_and(|s| s < 45);
        // the extension (1.0.3+) says hello every minute while Chrome runs
        let hello = crate::connector::hello().filter(|(secs, _)| *secs < 150);
        let in_chrome = hello.is_some() || working;
        let have = hello.as_ref().map(|h| h.1.clone()).filter(|v| !v.is_empty()).unwrap_or_else(|| self.ig_connector_version.clone());
        let bundled = crate::connector::bundled_version();
        let dir = crate::connector::folder();
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(5));
        let orange = Color32::from_rgb(0xF0, 0xA0, 0x20);
        let (dot, text) = if working {
            (Color32::from_rgb(0x60, 0xD0, 0x80), format!("Working: reading your live (connector {have})"))
        } else if in_chrome {
            (
                Color32::from_rgb(0x60, 0xD0, 0x80),
                format!("Installed in Chrome (version {have}). It sends while your live is open in Chrome (Live Producer or instagram.com/yourname/live)."),
            )
        } else if !have.is_empty() {
            (orange, format!("An older connector ({have}) is in Chrome. Load the new one once (steps below); after that it updates itself."))
        } else {
            (THEME.system, "Not found in Chrome. Chrome has to be running; if it is, install the connector (steps below).".to_string())
        };
        ui.horizontal_wrapped(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, dot);
            ui.label(egui::RichText::new(text).size(12.0));
        });
        if in_chrome && crate::connector::is_older(&have, &bundled) {
            ui.label(
                egui::RichText::new(format!(
                    "Connector {bundled} is ready in its folder. It switches to it by itself within a minute when no Instagram tab is open."
                ))
                .size(11.5)
                .color(orange),
            );
        }
        ui.label(egui::RichText::new(format!("Folder: {} (version {bundled}, kept up to date by this app)", dir.display())).size(11.0).color(THEME.system));
        if !in_chrome {
            ui.label(egui::RichText::new("Install it once (about a minute; Chrome doesn't let apps do this step for you):").size(12.0));
            ui.label(egui::RichText::new("1. Click Install in Chrome: Chrome opens chrome://extensions, the folder opens and its path is copied.").size(11.5).color(THEME.system));
            ui.label(egui::RichText::new("2. Switch on Developer mode (top right). If an older Floppa StreamChat Connector is listed, remove it.").size(11.5).color(THEME.system));
            ui.label(egui::RichText::new("3. Click Load unpacked, paste the path (Ctrl+V) and choose Select Folder. Done: it updates itself from now on.").size(11.5).color(THEME.system));
        }
        ui.horizontal_wrapped(|ui| {
            let label = if in_chrome { "Open the connector folder" } else { "Install in Chrome" };
            if ui.button(label).on_hover_text("Puts the connector into its folder, opens it and copies its path").clicked() {
                match crate::connector::install() {
                    Ok(_) => {
                        ui.ctx().copy_text(dir.display().to_string());
                        let _ = crate::platform::open_url(&dir);
                        let ctx = ui.ctx().clone();
                        if !in_chrome && crate::connector::open_chrome_extensions() {
                            self.toast(&ctx, "Chrome shows its extensions: Developer mode on, Load unpacked, Ctrl+V, Select Folder.".to_string());
                        } else if !in_chrome {
                            self.toast(&ctx, "Folder opened, its path is copied. In Chrome: chrome://extensions, Load unpacked, Ctrl+V.".to_string());
                        }
                    }
                    Err(e) => {
                        let ctx = ui.ctx().clone();
                        self.toast(&ctx, format!("Could not write the connector folder ({e})"));
                    }
                }
            }
            if ui.button("Help").clicked() {
                let _ = crate::platform::open_url("https://floppastreamchat.pages.dev/help/#connector");
            }
            if ui.checkbox(&mut self.settings.ig_joins, "Show who joined in the chat").changed() {
                self.mark_dirty();
            }
        });
        ui.add_space(6.0);
    }

    fn page_instagram(&mut self, ui: &mut Ui) {
        // Only the comments (Kian, 2026-12-16): going live happens in Floppa Studio (its Instagram output takes the
        // stream key), so this page has no Go live, no WebSocket address and no setup any more.
        let note = |ui: &mut Ui, t: &str| {
            ui.label(egui::RichText::new(t).size(11.5).color(THEME.system));
        };
        let green = Color32::from_rgb(0x60, 0xD0, 0x80);
        self.tiktok_settings(ui);
        if cfg!(target_os = "android") {
            return;
        }
        ui.add_space(14.0);
        ui.separator();
        ui.heading("Instagram Live");
        ui.label(egui::RichText::new("Comments").strong().size(15.0));
        let has_token = !self.settings.ig_token.trim().is_empty();
        ui.horizontal_wrapped(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, if has_token { green } else { THEME.system });
            ui.label(egui::RichText::new(if has_token {
                "Connected. Add your Instagram account as a chat (the + of a tab)."
            } else {
                "Not connected"
            }).size(12.0));
        });
        ui.add_space(6.0);
        if crate::ig_login::available() {
            // a finished browser login: take the token like a pasted one
            let login = self.ig_login.lock().map(|l| l.clone()).unwrap_or_default();
            if let crate::ig_login::Login::Done(t) = &login {
                self.settings.ig_token = t.clone();
                self.applied_ig_token = t.clone();
                self.settings.ig_token_made = now_secs();
                self.readers.retain(|s, _| s.platform != Platform::Instagram);
                self.attention.retain(|s, _| s.platform != Platform::Instagram);
                self.sync_sources();
                self.mark_dirty();
                if let Ok(mut l) = self.ig_login.lock() {
                    *l = crate::ig_login::Login::Idle;
                }
            }
            ui.horizontal(|ui| {
                let waiting = matches!(login, crate::ig_login::Login::Waiting);
                let label = if has_token { "Log in with Instagram again" } else { "Log in with Instagram" };
                if ui.add_enabled(!waiting, egui::Button::new(label)).clicked() {
                    crate::ig_login::start(self.ig_login.clone(), ui.ctx().clone());
                }
                if waiting {
                    ui.spinner();
                    ui.label(egui::RichText::new("Finish the login in your browser").size(11.5).color(THEME.system));
                }
            });
            if let crate::ig_login::Login::Failed(e) = &login {
                ui.label(egui::RichText::new(e).size(11.5).color(Color32::from_rgb(0xFF, 0x80, 0x80)));
            }
            if !has_token {
                ui.label(
                    egui::RichText::new("Logs in through Facebook. Your Instagram has to be a creator or business account linked to a Facebook Page; tick that Page in the login.")
                        .size(11.5)
                        .color(THEME.system),
                );
            }
            ui.add_space(6.0);
        }
        self.connector_section(ui);
        egui::CollapsingHeader::new(if crate::ig_login::available() { "Or connect with a token" } else { "Connect" })
            .id_salt("ig_token_box")
            .default_open(!has_token && !crate::ig_login::available())
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("1.");
                    if ui.button("Create a Meta app").on_hover_text("Opens developers.facebook.com in your browser. Use case: \
                        Manage messaging and content on Instagram. Any name works.").clicked() {
                        let _ = crate::platform::open_url("https://developers.facebook.com/apps/creation/");
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("2.");
                    if ui.button("Open your apps").on_hover_text("In your new app: Instagram, API setup with Instagram \
                        business login, Add account, then Generate token.").clicked() {
                        let _ = crate::platform::open_url("https://developers.facebook.com/apps/");
                    }
                    note(ui, "Instagram, API setup, Add account, Generate token");
                });
                ui.horizontal(|ui| {
                    ui.label("3.");
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.settings.ig_token)
                            .password(true)
                            .hint_text("Paste the token")
                            .desired_width((ui.available_width() - 64.0).max(80.0)),
                    );
                    let mut token_changed = r.lost_focus();
                    #[cfg(not(target_os = "android"))]
                    if ui.button("Paste").clicked() {
                        if let Some(t) = arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok()) {
                            self.settings.ig_token = t.trim().to_string();
                            token_changed = true;
                        }
                    }
                    if token_changed && self.settings.ig_token.trim() != self.applied_ig_token.trim() {
                        self.settings.ig_token = self.settings.ig_token.trim().to_string();
                        self.applied_ig_token = self.settings.ig_token.clone();
                        self.settings.ig_token_made = now_secs();
                        // restart Instagram readers with the new token
                        self.readers.retain(|s, _| s.platform != Platform::Instagram);
                        self.attention.retain(|s, _| s.platform != Platform::Instagram);
                        self.sync_sources();
                        self.mark_dirty();
                    }
                });
                note(ui, "Needs an Instagram professional account (Business or Creator). Saved on this PC only; the app \
                          renews it by itself.");
            });
        ui.add_space(12.0);
        note(ui, "Going live: put the stream key from Instagram's Live Producer into Floppa Studio's Instagram output. \
                  With a persistent key (Manage Persistent Key in Live Producer) you do that only once.");
    }

    fn page_overlay(&mut self, ui: &mut Ui) {
        self.alerts_section(ui);
        ui.heading("Chat overlay for OBS");
        ui.label(egui::RichText::new(
            "Shows your chat on stream. In OBS add a Browser source, paste the link below as its URL, and set the size (for example 600 x 1000).",
        )
        .color(THEME.system));
        ui.label(
            egui::RichText::new("In Floppa Studio (0.7.3 or newer) the source \"StreamChat chat (native)\" shows the same chat with emotes and badges without a browser source; it needs \"Overlay on\" here.")
                .size(11.5)
                .color(THEME.system),
        );
        ui.add_space(6.0);
        ui.checkbox(&mut self.settings.overlay_enabled, "Overlay on");
        self.ensure_overlay();
        if let Some(e) = &self.overlay_error {
            ui.label(egui::RichText::new(format!("Could not start the overlay ({e}). Another program uses this port; pick another one below and restart the app.")).color(Color32::from_rgb(0xFF, 0x80, 0x80)));
        } else if self.settings.overlay_enabled {
            let n = self.overlay.viewers();
            ui.label(egui::RichText::new(format!("Running. {n} overlay page{} connected.", if n == 1 { "" } else { "s" })).color(THEME.system));
        }
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Look").strong());
        let before = self.settings.overlay_same;
        ui.radio_value(&mut self.settings.overlay_same, true, "Same as the app (recommended)");
        ui.label(
            egui::RichText::new(
                "The overlay shows exactly what this window shows: the tab you have open (all its chats in one list, in time order), \
                 with the same font size, timestamps, badges, platform tags, name colors, highlights, rows and deleted messages. \
                 Change a setting here or open another tab and the overlay follows right away. The link never changes.",
            )
            .size(11.0)
            .color(THEME.system),
        );
        ui.radio_value(&mut self.settings.overlay_same, false, "Own look (like ChatIS): size, font, shadow and fade set in the link");
        if before != self.settings.overlay_same {
            self.mark_dirty();
        }
        if self.settings.overlay_same {
            ui.checkbox(&mut self.settings.overlay_transparent, "Transparent background (only the messages, over your game)");
        }
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Link for the OBS browser source").strong());
        let url = self.overlay_url(false);
        ui.horizontal(|ui| {
            let mut shown = url.clone();
            ui.add(egui::TextEdit::singleline(&mut shown).desired_width(330.0));
            if ui.button("Copy").clicked() {
                ui.ctx().copy_text(url.clone());
                let c = ui.ctx().clone();
                self.toast(&c, "Overlay link copied");
            }
        });
        if ui.button("Open preview in browser").clicked() {
            let _ = crate::platform::open_url(self.overlay_url(true));
        }
        ui.label(
            egui::RichText::new(
                "One connection for both: the app reads every chat once (TikTok's page too) and shows it here and in OBS at the same time, \
                 so the overlay adds no extra connections. Keep the app running while you stream; YouTube, Kick and TikTok reach the overlay through it.",
            )
            .size(11.0)
            .color(THEME.system),
        );
        if self.settings.overlay_same {
            ui.add_space(8.0);
            let s = &mut self.settings;
            ui.horizontal(|ui| {
                ui.label("Port");
                ui.add(egui::DragValue::new(&mut s.overlay_port).range(1024..=65535));
                ui.label(egui::RichText::new("(after a change: restart the app)").size(11.0).color(THEME.system));
            });
            return;
        }
        ui.add_space(10.0);
        ui.label(egui::RichText::new("Own look").strong());
        let s = &mut self.settings;
        let tab_names: Vec<String> = self.tabs.iter().map(Self::tab_title).collect();
        let current = usize::try_from(s.overlay_tab).ok().and_then(|i| tab_names.get(i).cloned()).unwrap_or_else(|| "All tabs".into());
        egui::ComboBox::from_label("Chats shown").selected_text(current).show_ui(ui, |ui| {
            ui.selectable_value(&mut s.overlay_tab, -1, "All tabs");
            for (i, n) in tab_names.iter().enumerate() {
                ui.selectable_value(&mut s.overlay_tab, i as i32, format!("Tab: {n}"));
            }
        });
        ui.add(egui::Slider::new(&mut s.overlay_fade, 0..=300).text("Fade out after seconds (0 = never)"));
        egui::ComboBox::from_label("Size").selected_text(["Small", "Medium", "Large"][(s.overlay_size.clamp(1, 3) - 1) as usize]).show_ui(ui, |ui| {
            ui.selectable_value(&mut s.overlay_size, 1, "Small");
            ui.selectable_value(&mut s.overlay_size, 2, "Medium");
            ui.selectable_value(&mut s.overlay_size, 3, "Large");
        });
        const FONTS: [&str; 12] = [
            "Baloo Tammudu", "Segoe UI", "Roboto", "Lato", "Noto Sans", "Source Code Pro", "Impact", "Comfortaa", "Dancing Script", "Indie Flower", "Open Sans", "Alsina",
        ];
        let fname = FONTS.get((s.overlay_font as usize).wrapping_sub(1)).copied().unwrap_or("Default");
        egui::ComboBox::from_label("Font").selected_text(fname).show_ui(ui, |ui| {
            for (i, f) in FONTS.iter().enumerate() {
                ui.selectable_value(&mut s.overlay_font, i as u8 + 1, *f);
            }
        });
        egui::ComboBox::from_label("Shadow").selected_text(["None", "Small", "Medium", "Large"][s.overlay_shadow.min(3) as usize]).show_ui(ui, |ui| {
            for (i, n) in ["None", "Small", "Medium", "Large"].iter().enumerate() {
                ui.selectable_value(&mut s.overlay_shadow, i as u8, *n);
            }
        });
        ui.checkbox(&mut s.overlay_tags, "Show platform tags (TW, YT, KK, TT)");
        ui.checkbox(&mut s.overlay_badges, "Show badges");
        ui.checkbox(&mut s.overlay_hide_bots, "Hide common bots (Nightbot, StreamElements, ...)");
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Changing the look changes the link: copy it again and paste it into OBS. The same link options as ChatIS work (fade, size, font, shadow).").size(11.0).color(THEME.system));
        ui.horizontal(|ui| {
            ui.label("Port");
            ui.add(egui::DragValue::new(&mut s.overlay_port).range(1024..=65535));
            ui.label(egui::RichText::new("(after a change: restart the app)").size(11.0).color(THEME.system));
        });
    }

    /// Settings, Accounts: one card per platform, all in the same layout (icon, name, status, button).
    fn page_accounts(&mut self, ui: &mut Ui) {
        ui.label(egui::RichText::new("Reading chat never needs a login. Log in on a platform to send messages there; in a split with several of them, the Send to button in front of the message box picks where a message goes (or all at once).").color(THEME.system).size(12.0));
        ui.add_space(8.0);
        // Twitch
        let tw_status = match &self.settings.account {
            Some(a) => format!("Logged in as {}. Send, reply and moderate.", a.login),
            None => "Not logged in. Reading works anyway.".to_string(),
        };
        let tw_on = self.settings.account.is_some();
        self.account_card(ui, Platform::Twitch, &tw_status, tw_on, |app, ui| {
            if let Some(acc) = &app.settings.account {
                if !crate::twitch::auth::missing_scopes(acc).is_empty() {
                    ui.label(
                        egui::RichText::new("Log out and log in once more: Twitch then allows your sub emotes and the new moderator and streamer tools.")
                            .color(Color32::from_rgb(0xFF, 0xB0, 0x40))
                            .size(12.0),
                    );
                }
            }
            app.twitch_account(ui);
        });
        // Kick
        let kk_on = !self.settings.kick_token.is_empty();
        let kk_status = if kk_on {
            format!("Logged in as {}. Send messages to Kick chats.", if self.settings.kick_login.is_empty() { "your Kick account" } else { &self.settings.kick_login })
        } else {
            "Not logged in. Reading works anyway.".to_string()
        };
        self.account_card(ui, Platform::Kick, &kk_status, kk_on, |app, ui| app.oauth_account(ui, crate::kick_login::Provider::Kick));
        // YouTube
        let yt_on = !self.settings.yt_token.is_empty();
        let yt_status = if yt_on {
            format!("Logged in as {}. Send messages to YouTube live chats.", if self.settings.yt_login.is_empty() { "your YouTube channel" } else { &self.settings.yt_login })
        } else {
            "Not logged in. Reading works anyway.".to_string()
        };
        self.account_card(ui, Platform::YouTube, &yt_status, yt_on, |app, ui| app.oauth_account(ui, crate::kick_login::Provider::YouTube));
        // TikTok and Instagram: read only, set up on their own page
        let tt_on = !self.settings.euler_api_key.trim().is_empty() || self.settings.tiktok_page;
        let tt_status = if tt_on { "Read only. Set up." } else { "Read only. Needs a short setup to read TikTok LIVE chat." };
        self.account_card(ui, Platform::TikTok, tt_status, tt_on, |app, ui| {
            if ui.button("Open TikTok setup").clicked() {
                app.page = Page::Instagram;
            }
        });
        let ig_on = !self.settings.ig_token.trim().is_empty();
        let ig_status = if ig_on { "Read only. Comments of your lives are connected." } else { "Read only. Not connected yet." };
        self.account_card(ui, Platform::Instagram, ig_status, ig_on, |app, ui| {
            if ui.button("Open Instagram setup").clicked() {
                app.page = Page::Instagram;
            }
        });
    }

    /// One platform card on the Accounts page: icon, name, a status line (green dot when connected) and its controls.
    fn account_card(&mut self, ui: &mut Ui, platform: Platform, status: &str, on: bool, body: impl FnOnce(&mut Self, &mut Ui)) {
        // the frame's margin and border come on top of the content width
        ui.set_max_width(ui.available_width());
        egui::Frame::new()
            .fill(Color32::from_rgb(0x1E, 0x1E, 0x1E))
            .stroke(egui::Stroke::new(1.0, Color32::from_gray(48)))
            .corner_radius(6)
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width((ui.available_width() - 2.0).max(200.0));
                ui.horizontal(|ui| {
                    crate::split::platform_mark_ui(ui, &self.images, platform, 20.0, true);
                    ui.label(egui::RichText::new(platform.name()).strong().size(15.0));
                    let dot = if on { Color32::from_rgb(0x3C, 0xC8, 0x5A) } else { Color32::from_gray(90) };
                    let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.0, dot);
                });
                ui.label(egui::RichText::new(status).color(THEME.system).size(12.5));
                ui.add_space(4.0);
                body(self, ui);
            });
        ui.add_space(8.0);
    }

    /// Twitch login and logout (inside the Twitch card).
    fn twitch_account(&mut self, ui: &mut Ui) {
        if self.settings.account.is_some() {
            if ui.button("Log out").clicked() {
                self.settings.account = None;
                *self.store.account.write().unwrap() = None;
                self.twitch.relogin();
                self.mod_channels.clear();
                self.live.clear();
            }
        } else {
            let builtin = !auth::BUILTIN_CLIENT_ID.is_empty();
            ui.horizontal(|ui| {
                let cid = auth::client_id(&self.settings.twitch_client_id);
                if ui.add_enabled(!self.login_busy && cid.is_some(), egui::Button::new("Log in with Twitch")).clicked() {
                    if let Some(cid) = cid {
                        self.login_busy = true;
                        auth::start_browser_login(cid, self.tx.clone(), ui.ctx().clone());
                    }
                }
                if self.login_busy {
                    ui.spinner();
                    ui.label("Waiting for the browser...");
                }
            });
            let header = if builtin { "Other ways to log in" } else { "Client ID of your Twitch application" };
            egui::CollapsingHeader::new(header).id_salt("twitch-other-login").default_open(!builtin).show(ui, |ui| {
                let w = (ui.available_width() - 90.0).max(120.0);
                ui.label(egui::RichText::new(format!(
                    "Your own Twitch application: register one on dev.twitch.tv with the OAuth redirect URL {} (category Chat Bot, client type Public) and paste its Client ID here.",
                    auth::REDIRECT_URI
                ))
                .color(THEME.system)
                .size(12.0));
                ui.horizontal(|ui| {
                    ui.label("Client ID");
                    ui.add(egui::TextEdit::singleline(&mut self.settings.twitch_client_id).desired_width(w));
                });
                if ui.link("Open dev.twitch.tv").clicked() {
                    let _ = crate::platform::open_url("https://dev.twitch.tv/console/apps/create");
                }
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Or paste an OAuth token").strong());
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.token_input).password(true).hint_text("oauth:...").desired_width(w));
                    if ui.add_enabled(!self.token_input.trim().is_empty() && !self.login_busy, egui::Button::new("Use token")).clicked() {
                        self.login_busy = true;
                        let (tok, tx, c) = (self.token_input.clone(), self.tx.clone(), ui.ctx().clone());
                        std::thread::spawn(move || {
                            let _ = tx.send(Event::Login(auth::validate(&tok)));
                            c.request_repaint();
                        });
                    }
                });
            });
        }
    }

    fn kick_creds(&self) -> crate::kick_login::Creds {
        crate::kick_login::Creds {
            token: self.settings.kick_token.clone(),
            refresh: self.settings.kick_refresh.clone(),
            expires: self.settings.kick_expires,
            login: self.settings.kick_login.clone(),
            moderate: self.settings.kick_mod,
        }
    }

    fn set_kick_creds(&mut self, c: &crate::kick_login::Creds) {
        self.settings.kick_token = c.token.clone();
        self.settings.kick_refresh = c.refresh.clone();
        self.settings.kick_expires = c.expires;
        self.settings.kick_login = c.login.clone();
        self.settings.kick_mod = c.moderate;
    }

    fn yt_creds(&self) -> crate::kick_login::Creds {
        crate::kick_login::Creds {
            token: self.settings.yt_token.clone(),
            refresh: self.settings.yt_refresh.clone(),
            expires: self.settings.yt_expires,
            login: self.settings.yt_login.clone(),
            moderate: false,
        }
    }

    fn set_yt_creds(&mut self, c: &crate::kick_login::Creds) {
        self.settings.yt_token = c.token.clone();
        self.settings.yt_refresh = c.refresh.clone();
        self.settings.yt_expires = c.expires;
        self.settings.yt_login = c.login.clone();
    }

    /// Takes over a login that the browser has finished; says where it stands
    fn finished_login(&mut self, p: crate::kick_login::Provider) -> crate::kick_login::Login {
        use crate::kick_login::{Login, Provider};
        let slot = if p == Provider::Kick { self.kick_login.clone() } else { self.yt_login.clone() };
        let login = slot.lock().map(|l| l.clone()).unwrap_or_default();
        if let Login::Done(c) = &login {
            if p == Provider::Kick { self.set_kick_creds(c) } else { self.set_yt_creds(c) }
            self.mark_dirty();
            if let Ok(mut l) = slot.lock() {
                *l = Login::Idle;
            }
        }
        login
    }

    /// A Kick moderation request in the background; new tokens and the answer come back as events
    fn kick_mod(&self, ctx: &egui::Context, done: &'static str, work: impl FnOnce(&crate::kick_login::Creds) -> Result<Option<crate::kick_login::Creds>, String> + Send + 'static) {
        let (creds, tx, c) = (self.kick_creds(), self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let text = match work(&creds) {
                Ok(fresh) => {
                    if let Some(f) = fresh {
                        let _ = tx.send(Event::KickCreds(f));
                    }
                    done.to_string()
                }
                Err(e) => e,
            };
            if done.is_empty() {
                if !text.is_empty() {
                    crate::log::log(format!("FloppaBot, Kick: {text}"));
                }
            } else {
                let _ = tx.send(Event::Toast(text));
            }
            c.request_repaint();
        });
    }

    /// Log in / log out buttons for Kick and YouTube (inside their cards).
    fn oauth_account(&mut self, ui: &mut Ui, p: crate::kick_login::Provider) {
        use crate::kick_login::{Login, Provider};
        let slot = if p == Provider::Kick { self.kick_login.clone() } else { self.yt_login.clone() };
        let login = self.finished_login(p);
        let logged_in = if p == Provider::Kick { !self.settings.kick_token.is_empty() } else { !self.settings.yt_token.is_empty() };
        if logged_in {
            if ui.button("Log out").clicked() {
                if p == Provider::Kick { self.set_kick_creds(&Default::default()) } else { self.set_yt_creds(&Default::default()) }
                self.mark_dirty();
            }
            return;
        }
        ui.horizontal(|ui| {
            let waiting = matches!(login, Login::Waiting);
            if ui.add_enabled(!waiting, egui::Button::new(format!("Log in with {}", p.name()))).clicked() {
                crate::kick_login::start(p, false, slot.clone(), ui.ctx().clone());
            }
            if waiting {
                ui.spinner();
                ui.label(egui::RichText::new("Finish the login in your browser").size(11.5).color(THEME.system));
            }
        });
        if let Login::Failed(e) = &login {
            ui.label(egui::RichText::new(e).size(11.5).color(Color32::from_rgb(0xFF, 0x80, 0x80)));
        }
    }

    /// Settings, TikTok & Instagram: reading TikTok LIVE chat (Euler key or TikTok's own page)
    fn tiktok_settings(&mut self, ui: &mut Ui) {
        ui.heading("TikTok LIVE");
        ui.label(egui::RichText::new("Add your TikTok channel to a split like any other channel. TikTok has no public chat access, so reading its chat needs one of these:").color(THEME.system));
        #[cfg(windows)]
        {
            let before = self.settings.tiktok_page;
            ui.radio_value(&mut self.settings.tiktok_page, false, "1. Euler Stream key (recommended): reliable, needs a free account at eulerstream.com");
            ui.radio_value(&mut self.settings.tiktok_page, true, "2. TikTok's own LIVE page (no key): the app opens the page hidden and reads the chat from it");
            if before != self.settings.tiktok_page {
                self.tiktok_switched();
            }
            if self.settings.tiktok_page {
                ui.label(
                    egui::RichText::new("Option 2 uses a little more memory, only shows names and messages (no badges or gift values) and can stop working when TikTok changes its page. If it asks you to log in, show the page and log in once.")
                        .size(11.0)
                        .color(THEME.system),
                );
                if ui.button("Show the TikTok page (to log in)").clicked() {
                    self.tiktok_pages.show(true);
                    self.settings_open = false;
                }
                ui.add_space(10.0);
            }
        }
        ui.label(egui::RichText::new(
            "Option 1: Euler Stream, a TikTok LIVE service with a free plan. Create a free account, copy your API key and paste it here. The key stays on this PC.",
        )
        .color(THEME.system));
        ui.horizontal(|ui| {
            ui.label("Euler Stream API key");
            let r = ui.add(egui::TextEdit::singleline(&mut self.settings.euler_api_key).password(true).desired_width(240.0));
            if r.lost_focus() && self.settings.euler_api_key != self.applied_euler_key {
                self.applied_euler_key = self.settings.euler_api_key.clone();
                self.readers.retain(|s, _| s.platform != Platform::TikTok);
                self.sync_sources();
            }
        });
        if ui.link("Open eulerstream.com").clicked() {
            let _ = crate::platform::open_url("https://www.eulerstream.com/");
        }
    }

    fn page_appearance(&mut self, ui: &mut Ui) {
        let zoom_req = self.zoom_buttons(ui);
        if let Some(z) = zoom_req {
            let ctx = ui.ctx().clone();
            self.set_zoom(&ctx, z);
        }
        let s = &mut self.settings;
        ui.heading("Messages");
        ui.add(egui::Slider::new(&mut s.font_size, 10.0..=24.0).step_by(0.5).text("Font size"));
        ui.checkbox(&mut s.show_timestamps, "Show timestamps");
        ui.indent("ts", |ui| {
            ui.add_enabled(s.show_timestamps, egui::Checkbox::new(&mut s.timestamp_24h, "24-hour clock"));
            ui.add_enabled(s.show_timestamps, egui::Checkbox::new(&mut s.timestamp_seconds, "Show seconds"));
        });
        ui.checkbox(&mut s.show_badges, "Show badges");
        ui.checkbox(&mut s.show_platform_tags, "Show TW / YT tags in merged chats");
        ui.checkbox(&mut s.platform_icons, "Platform icons (off: TW / YT / TT text tags), in the chat, the chat headers, the overlay and Floppa Studio's native chat");
        ui.checkbox(&mut s.bold_usernames, "Bold usernames");
        ui.checkbox(&mut s.readable_colors, "Make dark name colors readable");
        ui.checkbox(&mut s.alternate_rows, "Alternate message backgrounds");
        ui.checkbox(&mut s.total_viewers, "Add up the viewers of all platforms in a split (one total)");
        ui.checkbox(&mut s.twitch_style, "Twitch style: cheer images, gift bombs as one line, colored sub, bits and raid notices");
        ui.checkbox(&mut s.slow_background, "Slower emote animations while the window is in the background (less GPU use while gaming)");
        ui.checkbox(&mut s.separator_lines, "Lines between messages");
        ui.heading("Emotes");
        ui.checkbox(&mut s.animate_emotes, "Animate emotes");
        ui.checkbox(&mut s.compact_emotes, "Limit emote height (compact lines)");
        ui.label(egui::RichText::new("Twitch, BetterTTV, FrankerFaceZ and 7TV emotes are all supported. Emoji are shown as Twemoji images.").color(THEME.system).size(12.0));
        ui.heading("Window");
        if cfg!(any(windows, target_os = "linux")) {
            ui.checkbox(&mut s.tray_icon, "Icon in the tray (Show, Check for updates, Quit); after a restart");
            ui.add_enabled(s.tray_icon, egui::Checkbox::new(&mut s.close_to_tray, "Closing the window keeps the app running in the tray"));
        }
        ui.checkbox(&mut s.always_on_top, "Always on top");
        ui.horizontal(|ui| {
            ui.label("Renderer");
            const AUTO: &str = if cfg!(target_os = "linux") { "Without the graphics card (recommended)" } else { "DirectX / Vulkan (recommended)" };
            egui::ComboBox::from_id_salt("renderer")
                .selected_text(if s.renderer == "opengl" { "OpenGL" } else { AUTO })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut s.renderer, "auto".to_string(), AUTO);
                    ui.selectable_value(&mut s.renderer, "opengl".to_string(), "OpenGL");
                });
        });
        ui.label(egui::RichText::new("Takes effect after a restart. Only change it if the window looks wrong.").color(THEME.system).size(12.0));
    }

    fn zoom_buttons(&mut self, ui: &mut Ui) -> Option<f32> {
        // Buttons instead of a slider: a slider zooms the window it sits in and runs away from the mouse.
        let zoom = ui.ctx().zoom_factor();
        let mut new_zoom = None;
        ui.horizontal(|ui| {
            ui.label("Zoom");
            if ui.add_enabled(zoom > 0.55, egui::Button::new("  -  ")).clicked() {
                new_zoom = Some(((zoom * 10.0).round() - 1.0) / 10.0);
            }
            ui.label(egui::RichText::new(format!("{:.0} %", zoom * 100.0)).monospace());
            if ui.add_enabled(zoom < 2.95, egui::Button::new("  +  ")).clicked() {
                new_zoom = Some(((zoom * 10.0).round() + 1.0) / 10.0);
            }
            if ui.add_enabled((zoom - 1.0).abs() > 0.01, egui::Button::new("Reset")).clicked() {
                new_zoom = Some(1.0);
            }
            ui.label(egui::RichText::new("or Ctrl + mouse wheel").color(THEME.system).size(12.0));
        });
        new_zoom
    }

    fn page_highlights(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        ui.checkbox(&mut s.highlight_own_name, "Highlight messages that mention my Twitch name");
        ui.checkbox(&mut s.highlight_sound, "Play a sound on highlights");
        ui.checkbox(&mut s.flash_taskbar, "Flash the taskbar on highlights");
        ui.checkbox(&mut s.notify_live, "Tell me when a channel in my splits goes live");
        ui.label(egui::RichText::new("YouTube channels always; Twitch channels while you're logged in.").color(THEME.system).size(12.0));
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Extra highlight words (whole words, any case, both platforms)").strong());
        let mut remove = None;
        for (i, w) in s.highlight_words.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(w);
                if ui.small_button("Remove").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            s.highlight_words.remove(i);
        }
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.new_word).hint_text("word or name").desired_width(200.0));
            if (ui.button("Add").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))) && !self.new_word.trim().is_empty() {
                s.highlight_words.push(self.new_word.trim().to_string());
                self.new_word.clear();
            }
        });
    }

    fn page_behavior(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        ui.add(egui::Slider::new(&mut s.message_limit, 200..=5000).step_by(100.0).text("Messages kept per split"));
        ui.checkbox(&mut s.pause_on_hover, "Pause chat while the mouse is over it");
        if ui.checkbox(&mut s.load_recent_messages, "Load recent Twitch messages when opening a channel").changed() {
            self.store.load_history.store(s.load_recent_messages, std::sync::atomic::Ordering::Relaxed);
        }
        if ui.checkbox(&mut s.auto_update, "Update automatically").changed() {
            s.updates_asked = true;
        }
        ui.label(egui::RichText::new("Looks at the start and every 30 minutes, and installs at the start. While the app is running it never restarts by itself. Off: it never looks.").color(THEME.system).size(12.0));
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Shortcuts").strong());
        for (k, v) in [
            ("Ctrl+T", "New tab"),
            ("Ctrl+W", "Close split"),
            ("Ctrl+F", "Search in split"),
            ("Ctrl+P", "Settings"),
            ("Ctrl+E", "Emote picker"),
            ("Ctrl+Tab", "Next tab"),
            ("Ctrl+1..9", "Go to tab"),
            ("Ctrl + mouse wheel", "Zoom (also Ctrl + / -, Ctrl+0 resets)"),
            ("Drag the line between splits", "Resize them (double-click: equal widths)"),
            ("Double-click a tab", "Rename it"),
            ("Tab", "Complete names and emotes"),
            ("Up / Down", "Message history"),
        ] {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(k).monospace());
                ui.label(v);
            });
        }
    }
}

fn card_split_input<'a>(tabs: &'a mut [Tab], t: usize, s: usize) -> Option<&'a mut String> {
    tabs.get_mut(t)?.splits.get_mut(s).map(|s| &mut s.input)
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}


fn setup_visuals(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = THEME.bg;
    v.window_fill = Color32::from_rgb(0x1C, 0x1C, 0x1C);
    v.extreme_bg_color = Color32::from_rgb(0x22, 0x22, 0x22);
    v.selection.bg_fill = Color32::from_rgb(0x00, 0x6F, 0x9A);
    v.hyperlink_color = THEME.link;
    v.window_corner_radius = egui::CornerRadius::same(4);
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = vec2(6.0, 5.0);
        s.interaction.tooltip_delay = 0.15;
        // No fade animations: snappier, and no extra repaints while chat scrolls under the mouse.
        s.animation_time = 0.0;
    });
}

thread_local! {
    static DEBUG_CAUSES: std::cell::RefCell<HashMap<String, u64>> = std::cell::RefCell::new(HashMap::new());
    static DEBUG_FRAMES: std::cell::Cell<(u64, f64)> = const { std::cell::Cell::new((0, 0.0)) };
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ensure_overlay();
        // Tray: Quit and Check for updates from its menu; closing can keep the app in the tray.
        if crate::tray::take_quit() {
            self.quitting = true;
            self.save_now(ctx);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if crate::tray::take_check() {
            self.tray_check = true;
            self.check_updates_now();
        }
        if self.tray.is_some() && self.settings.close_to_tray && !self.quitting && ctx.input(|i| i.viewport().close_requested()) && crate::tray::can_hide() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.save_now(ctx);
            crate::tray::hide_window();
        }
        self.store.twitch_style.store(self.settings.twitch_style, std::sync::atomic::Ordering::Relaxed);
        // EventSub channels: every joined Twitch channel where you are a moderator or the streamer.
        let now = ctx.input(|i| i.time);
        if now - self.es_last > 2.0 {
            self.es_last = now;
            if let Some(me) = self.settings.account.as_ref().map(|a| a.user_id.clone()) {
                let rooms = self.store.room_ids.read().unwrap().clone();
                let mut list: Vec<crate::twitch::eventsub::EsChannel> = Vec::new();
                for t in &self.tabs {
                    for sp in &t.splits {
                        for s in sp.sources.iter().filter(|s| s.platform == Platform::Twitch) {
                            let Some(room) = rooms.get(&s.name) else { continue };
                            let owner = room == &me;
                            if (owner || self.mod_channels.contains(&s.name)) && !list.iter().any(|c| &c.room_id == room) {
                                list.push(crate::twitch::eventsub::EsChannel { login: s.name.clone(), room_id: room.clone(), owner });
                            }
                        }
                    }
                }
                let mut cur = self.es_channels.write().unwrap();
                if *cur != list {
                    *cur = list;
                }
            }
        }
        if !self.scope_hint_shown {
            self.scope_hint_shown = true;
            if self.settings.account.as_ref().is_some_and(|a| !crate::twitch::auth::missing_scopes(a).is_empty()) {
                self.toast(ctx, "New: your sub emotes and moderator tools. Log out and log in once in Settings, Accounts to allow them.");
            }
        }
        crate::images::set_background(self.settings.slow_background && !ctx.input(|i| i.focused));
        if std::env::var_os("FLOPPA_DEBUG").is_some() {
            DEBUG_FRAMES.with(|f| {
                let (n, t) = f.get();
                let now = ctx.input(|i| i.time);
                for c in ctx.repaint_causes() {
                    DEBUG_CAUSES.with(|m| *m.borrow_mut().entry(format!("{c}")).or_insert(0) += 1);
                }
                if now - t >= 5.0 {
                    eprintln!("fps {:.1}", n as f64 / (now - t));
                    DEBUG_CAUSES.with(|m| {
                        let mut v: Vec<_> = m.borrow().iter().map(|(k, v)| (*v, k.clone())).collect();
                        v.sort();
                        for (n, k) in v.iter().rev().take(5) {
                            eprintln!("   {n} {k}");
                        }
                        m.borrow_mut().clear();
                    });
                    f.set((0, now));
                } else {
                    f.set((n + 1, t));
                }
            });
        }
        self.pump(ctx);
        self.bot_tick(ctx);
        self.sync_overlay(ctx);
        self.wheel_zoom(ctx);
        self.poll_live(ctx);
        self.shortcuts(ctx);
        self.images.evict_unused();
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.frames_drawn += 1;
        self.ask_updates(&ctx);
        #[cfg(target_os = "linux")]
        if self.frames_drawn == 1 && self.settings.tray_icon {
            self.tray = crate::tray::create(ctx.clone(), 0);
        }
        #[cfg(windows)]
        {
            if self.hwnd.is_none() {
                self.hwnd = crate::platform::win::hwnd(_frame);
                if let (Some(h), true) = (self.hwnd, self.settings.tray_icon) {
                    self.tray = crate::tray::create(ctx.clone(), h);
                }
                if let Some(h) = self.hwnd {
                    if let Some((r, centred)) = crate::platform::win::start_place(h, self.settings.window_rect_px) {
                        if centred {
                            crate::log::log("window was not on any screen: centred on the main screen");
                        }
                        crate::platform::win::set_rect(h, r);
                        self.start_rect = Some((r, ctx.input(|i| i.time) + 2.0));
                    }
                }
            }
            // For 2 seconds after start the window is put back on its place if it moved by itself (a monitor with
            // other scaling: winit resizes the window after the move). A held mouse button means the user moves it.
            if let (Some(h), Some((r, until))) = (self.hwnd, self.start_rect) {
                let now = ctx.input(|i| i.time);
                if now > until || crate::platform::win::mouse_down() {
                    self.start_rect = None;
                } else {
                    if crate::platform::win::rect(h).is_some_and(|cur| cur != r) {
                        crate::platform::win::set_rect(h, r);
                    }
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
            }
            // the shown TikTok page is a real window over the app: it goes away when a window of the app opens
            // (Change channels, Settings, a user card), so it can't cover it or take its typing
            if self.tiktok_pages.is_shown() && (self.dialog.is_some() || self.settings_open || self.usercard.is_some() || self.rename.is_some()) {
                self.tiktok_pages.show(false);
            }

            // TikTok chat from TikTok's own LIVE page (option 2): one hidden page per TikTok chat
            if let Some(h) = self.hwnd {
                let want: Vec<Source> = if self.settings.tiktok_page {
                    let mut v: Vec<Source> = Vec::new();
                    for t in &self.tabs {
                        for sp in &t.splits {
                            for s in sp.sources.iter().filter(|s| s.platform == Platform::TikTok) {
                                if !v.contains(s) {
                                    v.push(s.clone());
                                }
                            }
                        }
                    }
                    v
                } else {
                    Vec::new()
                };
                let ppp = ctx.pixels_per_point();
                let screen = ctx.content_rect();
                let top = 28.0 * ppp;
                let area = (0, top as i32, (screen.width() * ppp) as u32, ((screen.height() * ppp) - top).max(0.0) as u32);
                self.tiktok_pages.sync(h, &want, area, &ctx, &self.tx);
                self.tiktok_pages.drain(&self.store, &self.tx, &ctx);
                if !want.is_empty() {
                    // the pages are asked for new lines every 1.5 s, which needs a frame that often
                    ctx.request_repaint_after(std::time::Duration::from_millis(1500));
                }
            }
            // Size and place are saved soon after every move or resize (not only on a clean exit), so an update,
            // a shutdown or a crash never loses them (Kian 2026-12-14). Minimized and maximized are not saved.
            if let Some(r) = self.hwnd.and_then(crate::platform::win::rect).filter(|_| self.start_rect.is_none()) {
                if self.settings.window_rect_px != Some(r) && self.frames_drawn > 10 {
                    self.settings.window_rect_px = Some(r);
                    self.mark_dirty();
                }
            }
            // Monitors can be unplugged or rearranged while the app runs.
            let now = ctx.input(|i| i.time);
            if now - self.last_visible_check > 5.0 {
                self.last_visible_check = now;
                if let Some(h) = self.hwnd {
                    if crate::platform::win::keep_visible(h) {
                        crate::log::log("window left every screen: centred on the main screen");
                    }
                }
            }
        }
        // Phones: keep the tab bar, chat input and buttons away from the rounded screen corners.
        let side = if cfg!(target_os = "android") { 10 } else { 0 };
        let bottom = if cfg!(target_os = "android") { 14 } else { 0 };
        egui::Panel::top("tabs")
            .exact_size(28.0)
            .frame(egui::Frame::new().fill(Color32::from_rgb(0x0E, 0x0E, 0x0E)).inner_margin(egui::Margin::symmetric(side, 0)))
            .show(ui, |ui| self.tab_bar(ui));
        if self.update.is_some() {
            egui::Panel::top("update").exact_size(26.0).frame(egui::Frame::new()).show(ui, |ui| self.update_bar(ui));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(THEME.bg).inner_margin(egui::Margin { left: side, right: side, top: 0, bottom }))
            .show(ui, |ui| self.splits_ui(ui));
        self.dialog_ui(&ctx);
        self.usercard_ui(&ctx);
        self.activity_ui(&ctx);
        self.rewards_ui(&ctx);
        self.picker_ui(&ctx);
        self.settings_ui(&ctx);
        self.rename_ui(&ctx);
        let now = ctx.input(|i| i.time);
        if let Some((text, until)) = &self.toast {
            if now < *until {
                let screen = ctx.content_rect();
                egui::Area::new(egui::Id::unique("toast"))
                    .fixed_pos(pos2(screen.center().x, screen.bottom() - 60.0))
                    .pivot(egui::Align2::CENTER_BOTTOM)
                    .show(&ctx, |ui| {
                        egui::Frame::new()
                            .fill(Color32::from_rgb(0x2A, 0x2A, 0x2A))
                            .corner_radius(4)
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| ui.label(egui::RichText::new(text.as_str()).color(Color32::WHITE)));
                    });
                ctx.request_repaint_after(std::time::Duration::from_secs_f64((*until - now).max(0.05)));
            } else {
                self.toast = None;
            }
        }
        if let Some(t) = self.save_at {
            if t == 0.0 {
                self.save_at = Some(now + 1.5);
                ctx.request_repaint_after(std::time::Duration::from_millis(1600));
            } else if now >= t {
                self.save_at = None;
                self.save_now(&ctx);
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let ctx = self.images_ctx();
        self.save_now(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // Opaque: a see-through background can make Windows show the window white in previews.
        THEME.bg.to_normalized_gamma_f32()
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

/// Gear icon drawn with shapes (no font glyphs): 8 teeth, a ring and a hole.
fn paint_gear(p: &egui::Painter, c: egui::Pos2, r: f32, color: Color32, bg: Color32) {
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0;
        let d = vec2(a.cos(), a.sin());
        p.line_segment([c + d * (r * 0.55), c + d * (r * 1.12)], egui::Stroke::new(r * 0.42, color));
    }
    p.circle_filled(c, r * 0.82, color);
    p.circle_filled(c, r * 0.36, bg);
}

/// Channel points window of your own channel.
#[derive(Default)]
struct RewardsWin {
    channel: String,
    room: String,
    list: Vec<crate::twitch::rewards::Reward>,
    queue: Vec<crate::twitch::rewards::Redemption>,
    loading: bool,
    error: Option<String>,
    /// The open form: None = closed, Some(None) = new reward, Some(Some(id)) = editing that reward.
    form_for: Option<Option<String>>,
    form: crate::twitch::rewards::RewardForm,
    form_error: Option<String>,
    /// Reward id whose Delete was clicked once (a second click deletes).
    confirm_delete: Option<String>,
}

enum RewardAct {
    Reload,
    Create(crate::twitch::rewards::RewardForm),
    Save(String, crate::twitch::rewards::RewardForm),
    /// Reward id, field ("is_paused" / "is_enabled"), value, result text.
    Set(String, &'static str, bool, String),
    Delete(String, String),
    /// Reward id, redemption id, complete (true) or refund (false).
    Resolve(String, String, bool),
    OpenDashboard,
    OpenLimits,
}

fn rewards_body(ui: &mut Ui, w: &mut RewardsWin, acts: &mut Vec<RewardAct>) {
    use crate::twitch::eventsub::fmt_points;
    use crate::twitch::rewards::RewardForm;
    let small = |t: &str| egui::RichText::new(t.to_string()).small().color(THEME.system);
    ui.horizontal(|ui| {
        ui.heading(egui::RichText::new(format!("#{}", w.channel)).color(THEME.text));
        ui.label(egui::RichText::new("YOUR CHANNEL").small().strong().color(THEME.accent));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(!w.loading, egui::Button::new(if w.loading { "Loading..." } else { "Refresh" })).clicked() {
                acts.push(RewardAct::Reload);
            }
            if w.form_for.is_none() && ui.button("New reward").clicked() {
                w.form_for = Some(None);
                w.form = RewardForm::default();
                w.form_error = None;
            }
        });
    });
    if let Some(e) = &w.error {
        ui.label(egui::RichText::new(e).color(Color32::from_rgb(0xF0, 0x80, 0x60)));
    }
    ui.separator();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        // ---- form (new reward or edit)
        if let Some(target) = w.form_for.clone() {
            egui::Frame::new().fill(Color32::from_rgb(0x24, 0x24, 0x28)).corner_radius(4).inner_margin(8).show(ui, |ui| {
                ui.label(egui::RichText::new(if target.is_some() { "Edit reward" } else { "New reward" }).strong().color(THEME.text));
                let f = &mut w.form;
                egui::Grid::new("reward-form").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label("Title");
                    ui.add(egui::TextEdit::singleline(&mut f.title).char_limit(45).hint_text("Hydrate!").desired_width(240.0));
                    ui.end_row();
                    ui.label("Cost (points)");
                    ui.add(egui::TextEdit::singleline(&mut f.cost).desired_width(100.0));
                    ui.end_row();
                    ui.label("Text for viewers");
                    ui.add(egui::TextEdit::singleline(&mut f.prompt).char_limit(200).hint_text("optional").desired_width(240.0));
                    ui.end_row();
                    ui.label("Cooldown (minutes)");
                    ui.add(egui::TextEdit::singleline(&mut f.cooldown_min).hint_text("none").desired_width(100.0));
                    ui.end_row();
                    ui.label("Max per stream");
                    ui.add(egui::TextEdit::singleline(&mut f.max_per_stream).hint_text("no limit").desired_width(100.0));
                    ui.end_row();
                    ui.label("Color");
                    ui.color_edit_button_srgb(&mut f.color);
                    ui.end_row();
                });
                ui.checkbox(&mut f.input, "Viewers type a text when they redeem it");
                ui.checkbox(&mut f.skip_queue, "Done automatically (skips your queue)");
                if let Some(e) = &w.form_error {
                    ui.label(egui::RichText::new(e).color(Color32::from_rgb(0xF0, 0x80, 0x60)));
                }
                ui.horizontal(|ui| {
                    if ui.button(if target.is_some() { "Save" } else { "Create" }).clicked() {
                        match f.body() {
                            Err(e) => w.form_error = Some(e),
                            Ok(_) => {
                                acts.push(match &target {
                                    Some(id) => RewardAct::Save(id.clone(), f.clone()),
                                    None => RewardAct::Create(f.clone()),
                                });
                                w.form_for = None;
                            }
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        w.form_for = None;
                    }
                });
            });
            ui.add_space(8.0);
        }

        // ---- waiting redemptions
        ui.label(egui::RichText::new(format!("Waiting redemptions ({})", w.queue.len())).strong().color(THEME.text));
        if w.queue.is_empty() {
            ui.label(small("None waiting. Only rewards made here can be completed or refunded in this app (a Twitch rule)."));
        }
        for q in w.queue.clone() {
            egui::Frame::new().fill(Color32::from_rgb(0x22, 0x22, 0x22)).corner_radius(3).inner_margin(6).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(small(&q.time));
                    ui.label(egui::RichText::new(&q.user).strong().color(THEME.text));
                    ui.label(egui::RichText::new(format!("{} - {} points", q.reward_title, fmt_points(q.cost))).color(THEME.text));
                    if !q.input.is_empty() {
                        ui.label(egui::RichText::new(format!("\"{}\"", q.input)).italics().color(THEME.text));
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Complete").clicked() {
                        acts.push(RewardAct::Resolve(q.reward_id.clone(), q.id.clone(), true));
                    }
                    if ui.button("Refund").on_hover_text("Gives the points back").clicked() {
                        acts.push(RewardAct::Resolve(q.reward_id.clone(), q.id.clone(), false));
                    }
                });
            });
        }
        ui.add_space(10.0);

        // ---- rewards
        let (mine, theirs): (Vec<_>, Vec<_>) = w.list.iter().cloned().partition(|r| r.manageable);
        ui.label(egui::RichText::new(format!("Rewards made here ({})", mine.len())).strong().color(THEME.text));
        if mine.is_empty() && !w.loading {
            ui.label(small("None yet. Click New reward: rewards made here can be paused, edited, completed and refunded from this app."));
        }
        for r in &mine {
            reward_row(ui, r, w, acts, true);
        }
        ui.add_space(10.0);
        ui.label(egui::RichText::new(format!("Rewards made on Twitch ({})", theirs.len())).strong().color(THEME.text));
        ui.label(small("Twitch lets only the app that made a reward change it. These still show up in chat with their name, cost and color."));
        for r in &theirs {
            reward_row(ui, r, w, acts, false);
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui.link("Edit these on Twitch").clicked() {
                acts.push(RewardAct::OpenDashboard);
            }
            ui.label(small("   "));
            if ui.link("What Twitch doesn't allow apps to do").clicked() {
                acts.push(RewardAct::OpenLimits);
            }
        });
    });
}

fn reward_row(ui: &mut Ui, r: &crate::twitch::rewards::Reward, w: &mut RewardsWin, acts: &mut Vec<RewardAct>, manageable: bool) {
    use crate::twitch::eventsub::fmt_points;
    egui::Frame::new().fill(Color32::from_rgb(0x22, 0x22, 0x22)).corner_radius(3).inner_margin(6).show(ui, |ui| {
        ui.horizontal(|ui| {
            let (sw, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            ui.painter().rect_filled(sw, 3.0, r.color);
            ui.label(egui::RichText::new(&r.title).strong().color(if r.enabled { THEME.text } else { THEME.system }));
            ui.label(egui::RichText::new(format!("{} points", fmt_points(r.cost))).color(THEME.system));
            let mut state = Vec::new();
            if !r.enabled {
                state.push("off");
            }
            if r.paused {
                state.push("paused");
            }
            if r.input {
                state.push("with text");
            }
            if r.cooldown > 0 {
                state.push("cooldown");
            }
            if !state.is_empty() {
                ui.label(egui::RichText::new(state.join(", ")).small().color(THEME.system));
            }
        });
        if !r.prompt.is_empty() {
            ui.label(egui::RichText::new(&r.prompt).small().color(THEME.system));
        }
        if manageable {
            ui.horizontal(|ui| {
                let pause = if r.paused { ("Resume", false, "Reward resumed") } else { ("Pause", true, "Reward paused") };
                if ui.button(pause.0).clicked() {
                    acts.push(RewardAct::Set(r.id.clone(), "is_paused", pause.1, pause.2.into()));
                }
                let en = if r.enabled { ("Turn off", false, "Reward turned off") } else { ("Turn on", true, "Reward turned on") };
                if ui.button(en.0).on_hover_text("Off: viewers don't see it at all").clicked() {
                    acts.push(RewardAct::Set(r.id.clone(), "is_enabled", en.1, en.2.into()));
                }
                if ui.button("Edit").clicked() {
                    w.form_for = Some(Some(r.id.clone()));
                    w.form = crate::twitch::rewards::RewardForm::from_reward(r);
                    w.form_error = None;
                }
                let sure = w.confirm_delete.as_deref() == Some(r.id.as_str());
                if ui.button(if sure { "Click again to delete" } else { "Delete" }).clicked() {
                    if sure {
                        acts.push(RewardAct::Delete(r.id.clone(), r.title.clone()));
                        w.confirm_delete = None;
                    } else {
                        w.confirm_delete = Some(r.id.clone());
                    }
                }
            });
        }
    });
}

/// What a sub, raid, gift ... is, from its text
fn event_kind(m: &crate::model::Message) -> &'static str {
    let l = m.system_text.as_deref().unwrap_or("").to_lowercase();
    if l.contains("raid") {
        "raid"
    } else if l.contains("gift") {
        "gift"
    } else if l.contains("cheer") || l.contains(" bits") {
        "bits"
    } else if l.contains("super chat") || l.contains("super sticker") {
        "superchat"
    } else if l.contains("member") {
        "member"
    } else if l.contains("subscri") || l.contains("tier ") || l.contains("prime") {
        "sub"
    } else if l.contains("follow") {
        "follow"
    } else if matches!(m.highlight, Highlight::Paid(_)) {
        "paid"
    } else {
        "event"
    }
}
