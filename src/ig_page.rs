//! Instagram Live viewers and joins (Windows), next to the comments from Meta's API (instagram.rs).
//!
//! Meta's API gives the comments of a live, but not how many watch or who joined (docs/INSTAGRAM.md, limitations
//! page). Instagram's own live page (instagram.com/<name>/live) shows both, even to the broadcasting account itself:
//! it asks Instagram every few seconds for the viewer count and for new joins. The app opens that page hidden in a
//! small WebView2 (like the TikTok page option, tiktok_page.rs) and `ig_page.js` listens to the page's own answers.
//! No request of our own goes to Instagram. The video, pictures and fonts are refused before they load.
//! The page keeps its own cookies in %LOCALAPPDATA%\FloppaStreamChat\instagram-page, so the Instagram login (done once
//! on the shown page) stays. It can break when Instagram changes its page; the comments don't depend on it.

use crate::model::{Event, Fix, Message, Source};
use crate::tiktok_page::{Parent, chat_only, hidden_bounds};
use wry::WebViewBuilderExtWindows;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SCRIPT: &str = include_str!("ig_page.js");

struct Page {
    web: wry::WebView,
    heard: Instant,
    loaded: Instant,
    polled: Instant,
    /// "live", "offline", "login" or "" (not known yet)
    state: String,
    answered: bool,
    last_error: String,
}

pub struct Pages {
    context: wry::WebContext,
    pages: HashMap<Source, Page>,
    tx: Sender<(Source, String)>,
    rx: Receiver<(Source, String)>,
    shown: Option<Source>,
    take_js: String,
}

fn live_url(name: &str) -> String {
    format!("https://www.instagram.com/{name}/live/")
}

/// The video (DASH pieces from Instagram's CDN), pictures and fonts: not needed for the numbers.
fn blocked(uri: &str, context: webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> bool {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    if context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE || context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA || context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT {
        return true;
    }
    is_video_url(uri)
}

fn is_video_url(uri: &str) -> bool {
    let u = uri.to_ascii_lowercase();
    let path = u.split('?').next().unwrap_or("");
    path.contains("cdninstagram.com") && (path.contains("/hvideo") || path.ends_with(".mpd") || path.ends_with(".m4v") || path.ends_with(".m4a") || path.ends_with(".mp4"))
}

impl Pages {
    pub fn new() -> Self {
        let dir = std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("FloppaStreamChat").join("instagram-page"));
        let (tx, rx) = channel();
        let take_js = format!("{SCRIPT}\n;(window.__floppaIg ? window.__floppaIg.take() : '[]')");
        Pages { context: wry::WebContext::new(dir), pages: HashMap::new(), tx, rx, shown: None, take_js }
    }

    pub fn is_shown(&self) -> bool {
        self.shown.is_some()
    }

    pub fn show(&mut self, on: bool) {
        self.shown = if on { self.pages.keys().next().cloned() } else { None };
    }

    pub fn show_source(&mut self, s: &Source) {
        if self.pages.contains_key(s) {
            self.shown = Some(s.clone());
        } else {
            self.show(true);
        }
    }

    /// One hidden page per Instagram chat in `want` (others are closed). `area` is the chat area in physical pixels.
    pub fn sync(&mut self, hwnd: isize, want: &[Source], area: (i32, i32, u32, u32), ctx: &egui::Context, events: &Sender<Event>) {
        let before: Vec<Source> = self.pages.keys().cloned().collect();
        self.pages.retain(|s, _| want.contains(s));
        for s in before.iter().filter(|s| !want.contains(s)) {
            let _ = events.send(Event::Viewers { source: s.clone(), viewers: None });
        }
        if self.shown.as_ref().is_some_and(|s| !self.pages.contains_key(s)) {
            self.shown = None;
        }
        for s in want {
            if self.pages.contains_key(s) {
                continue;
            }
            let (tx, src, c) = (self.tx.clone(), s.clone(), ctx.clone());
            let built = wry::WebViewBuilder::new_with_web_context(&mut self.context)
                .with_url(live_url(&s.name))
                .with_initialization_script(SCRIPT)
                .with_additional_browser_args(
                    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion \
                     --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows",
                )
                .with_autoplay(false)
                .with_focused(false)
                .with_ipc_handler(move |req| {
                    let _ = tx.send((src.clone(), req.body().clone()));
                    c.request_repaint();
                })
                .with_bounds(hidden_bounds())
                .build_as_child(&Parent(hwnd));
            match built {
                Ok(web) => {
                    if let Err(e) = chat_only(&web, blocked) {
                        crate::log::log(format!("instagram page {}: could not block the video ({e})", s.name));
                    }
                    use wry::WebViewExtWindows;
                    let _ = web.set_memory_usage_level(wry::MemoryUsageLevel::Low);
                    let _ = web.focus_parent();
                    crate::log::log(format!("instagram page {}: opened", s.name));
                    let now = Instant::now();
                    self.pages.insert(s.clone(), Page { web, heard: now, loaded: now, polled: now, state: String::new(), answered: false, last_error: String::new() });
                }
                Err(e) => crate::log::log(format!("instagram page {}: {e}", s.name)),
            }
        }
        for (s, p) in &mut self.pages {
            let shown = self.shown.as_ref() == Some(s);
            let b = if shown {
                wry::Rect { position: wry::dpi::PhysicalPosition::new(area.0, area.1).into(), size: wry::dpi::PhysicalSize::new(area.2.max(200), area.3.max(200)).into() }
            } else {
                hidden_bounds()
            };
            let _ = p.web.set_bounds(b);
        }
    }

    /// Viewers and joins to the app; offline pages are looked at again every minute.
    pub fn drain(&mut self, events: &Sender<Event>, ctx: &egui::Context, joins: bool) {
        while let Ok((s, body)) = self.rx.try_recv() {
            let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&body) else { continue };
            if let Some(inner) = v.as_str() {
                let Ok(x) = serde_json::from_str::<serde_json::Value>(inner) else { continue };
                v = x;
            }
            let items = match v {
                serde_json::Value::Array(a) => a,
                o @ serde_json::Value::Object(_) => vec![o],
                _ => continue,
            };
            for v in items {
                let Some(p) = self.pages.get_mut(&s) else { continue };
                p.heard = Instant::now();
                if let Some(e) = v["error"].as_str().filter(|e| !e.is_empty()) {
                    if p.last_error != e {
                        p.last_error = e.to_string();
                        crate::log::log(format!("instagram page {}: script error {e}", s.name));
                    }
                }
                match v["t"].as_str().unwrap_or("") {
                    "tick" => {
                        let mut state = v["state"].as_str().unwrap_or("offline").to_string();
                        // right after a load the page can look like a login page for a moment
                        if state == "login" && p.loaded.elapsed() < Duration::from_secs(10) && p.state != "login" {
                            state = if p.state.is_empty() { "offline".into() } else { p.state.clone() };
                        }
                        if !p.answered {
                            p.answered = true;
                            crate::log::log(format!("instagram page {}: reading works (page: {state})", s.name));
                        }
                        if state != p.state {
                            crate::log::log(format!("instagram page {}: {state}", s.name));
                            let need = (state == "login").then(|| {
                                (
                                    format!("Instagram viewers and joins for @{}: log in to Instagram once on the page. Show it, log in, then press Done.", s.name),
                                    Fix::ShowInstagramPage,
                                )
                            });
                            if need.is_some() || p.state == "login" {
                                let _ = events.send(Event::Attention { source: s.clone(), need });
                            }
                            if state == "live" && p.state == "login" && self.shown.as_ref() == Some(&s) {
                                self.shown = None;
                            }
                            p.state = state.clone();
                        }
                        let viewers = if state == "live" { v["viewers"].as_u64() } else { None };
                        let _ = events.send(Event::Viewers { source: s.clone(), viewers });
                    }
                    "join" if joins => {
                        let name = v["name"].as_str().unwrap_or("").trim();
                        let text = v["text"].as_str().unwrap_or("").trim();
                        if let Some(m) = join_line(&s, name, text) {
                            let _ = events.send(Event::Message(Arc::new(m)));
                        }
                    }
                    _ => {}
                }
            }
        }
        for (s, p) in &mut self.pages {
            if p.polled.elapsed() >= Duration::from_millis(1500) {
                p.polled = Instant::now();
                let (tx, src, c) = (self.tx.clone(), s.clone(), ctx.clone());
                let _ = p.web.evaluate_script_with_callback(&self.take_js, move |res| {
                    if !res.is_empty() {
                        let _ = tx.send((src.clone(), res));
                        c.request_repaint();
                    }
                });
            }
        }
        for (s, p) in &mut self.pages {
            // offline: look again every minute (a live that starts later shows up); a silent page is loaded again;
            // never while it is shown (someone may be typing their login)
            let quiet = p.heard.elapsed() > Duration::from_secs(45);
            let offline_check = p.state != "live" && p.state != "login" && p.loaded.elapsed() > Duration::from_secs(60);
            if self.shown.as_ref() != Some(s) && (quiet || offline_check) {
                let _ = p.web.load_url(&live_url(&s.name));
                let _ = p.web.focus_parent();
                p.loaded = Instant::now();
                p.heard = Instant::now();
            }
        }
    }
}

/// A join from the page as a quiet event line ("kyanfloppa joined").
fn join_line(source: &Source, name: &str, text: &str) -> Option<Message> {
    if name.is_empty() && text.is_empty() {
        return None;
    }
    let line = if text.is_empty() {
        format!("{name} joined")
    } else if name.is_empty() || text.to_lowercase().contains(&name.to_lowercase()) {
        text.to_string()
    } else {
        format!("{name} {text}")
    };
    let mut m = Message::new(source.clone());
    m.user_login = name.to_string();
    m.display_name = String::new();
    m.color = crate::model::default_color(name);
    m.system_text = Some(line);
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_is_blocked() {
        assert!(is_video_url("https://scontent-dus1-1.cdninstagram.com/hvideo-prn-ftw/x/live-dash/dash-abr/1.mpd?a=1"));
        assert!(!is_video_url("https://www.instagram.com/api/v1/live/1/get_comment/"));
    }
}
