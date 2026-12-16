//! TikTok LIVE chat without an Euler Stream key (Windows, option 2, less recommended than the key).
//!
//! The app opens the streamer's own LIVE page (tiktok.com/@name/live) in a small WebView2 page inside its window,
//! placed outside the visible area, and reads the chat from it with `tiktok_page.js` (TikTok's data-e2e markers).
//! TikTok itself does all the signing, so no third-party service or key is involved. The video is kept paused.
//! The page keeps its own cookies in %LOCALAPPDATA%\FloppaStreamChat\tiktok-page, so a TikTok login stays.
//! It can break when TikTok changes its page; the Euler key (option 1) does not depend on the page.
//!
//! Chat only (1.0 of option 2, Kian 2026-12-14: "legit only the chat itself, ultra optimized"): the video stream,
//! every picture, sound and font are refused before they load (WebView2's request filter, also for the page's
//! workers), the page is told to use little memory, and the script hides everything but the chat and stops animations.
//! What is left is TikTok's own scripts (cached after the first start) and the chat requests.

use crate::model::{Event, Fix, Source};
use crate::store::Store;
use wry::WebViewBuilderExtWindows;
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle};
use std::collections::HashMap;
use std::num::NonZeroIsize;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SCRIPT: &str = include_str!("tiktok_page.js");

/// The main window as the parent of the pages.
pub(crate) struct Parent(pub(crate) isize);

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let h = NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?;
        // SAFETY: the main window lives as long as the app, and the pages are children of it
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(h))) })
    }
}

struct Page {
    web: wry::WebView,
    /// last sign of life from the page script, and whether the page showed a live room then
    heard: Instant,
    live: bool,
    loaded: Instant,
    /// what the page showed last ("live", "offline", "check", "login", "loading"), and loads in a row without any answer
    state: String,
    silent_loads: u32,
    zoom: f64,
    was_shown: bool,
    /// last time the app asked the page for new lines, and whether the page ever answered
    polled: Instant,
    answered: bool,
    last_error: String,
}

pub struct Pages {
    context: wry::WebContext,
    pages: HashMap<Source, Page>,
    tx: Sender<(Source, String)>,
    rx: Receiver<(Source, String)>,
    /// the first page is shown over the chat (to log in to TikTok or answer a check)
    shown: Option<Source>,
    connected: HashMap<Source, bool>,
    /// the page script plus "give me what is new" (run by the app every 1.5 s, so no page-to-app messages are needed)
    take_js: String,
}

impl Pages {
    pub fn new() -> Self {
        let dir = std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("FloppaStreamChat").join("tiktok-page"));
        let (tx, rx) = channel();
        let take_js = format!("{SCRIPT}\n;(window.__floppaTikTok ? window.__floppaTikTok.take() : '[]')");
        Pages { context: wry::WebContext::new(dir), pages: HashMap::new(), tx, rx, shown: None, connected: HashMap::new(), take_js }
    }

    pub fn is_shown(&self) -> bool {
        self.shown.is_some()
    }

    /// Show the first TikTok page over the chat (to log in), or hide it again.
    pub fn show(&mut self, on: bool) {
        self.shown = if on { self.pages.keys().next().cloned() } else { None };
    }

    /// Show the page of one TikTok chat over the chat (its login or check), if it is open.
    pub fn show_source(&mut self, s: &Source) {
        if self.pages.contains_key(s) {
            self.shown = Some(s.clone());
        } else {
            self.show(true);
        }
    }

    /// Opens a page for every TikTok chat in `want` and closes the others. `area` is the chat area in physical pixels
    /// (x, y, w, h): a shown page covers it, a hidden one sits outside the window.
    pub fn sync(&mut self, hwnd: isize, want: &[Source], area: (i32, i32, u32, u32), ctx: &egui::Context, events: &Sender<Event>) {
        self.pages.retain(|s, _| want.contains(s));
        self.connected.retain(|s, _| want.contains(s));
        if self.shown.as_ref().is_some_and(|s| !self.pages.contains_key(s)) {
            self.shown = None;
        }
        for s in want {
            if self.pages.contains_key(s) {
                continue;
            }
            let (tx, src, c) = (self.tx.clone(), s.clone(), ctx.clone());
            let built = wry::WebViewBuilder::new_with_web_context(&mut self.context)
                .with_url(format!("https://www.tiktok.com/@{}/live", s.name))
                .with_initialization_script(SCRIPT)
                // keep TikTok's page running at full speed while it is out of sight (Chromium slows down or stops
                // pages it thinks nobody sees); wry's own defaults are kept
                .with_additional_browser_args(
                    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion \
                     --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows",
                )
                .with_autoplay(false)
                // never take the keyboard: typing belongs to the app (Change channels, chat box), not the hidden page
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
                        crate::log::log(format!("tiktok page {}: could not block the video ({e}), it stays paused", s.name));
                    }
                    use wry::WebViewExtWindows;
                    let _ = web.set_memory_usage_level(wry::MemoryUsageLevel::Low);
                    let _ = web.focus_parent();
                    crate::log::log(format!("tiktok page {}: opened", s.name));
                    let _ = events.send(Event::Status { source: s.clone(), text: "Opening the TikTok LIVE page...".into(), live: false });
                    self.pages.insert(s.clone(), Page { web, heard: Instant::now(), live: false, loaded: Instant::now(), state: String::new(), silent_loads: 0, zoom: 1.0, was_shown: false, polled: Instant::now(), answered: false, last_error: String::new() });
                }
                Err(e) => {
                    crate::log::log(format!("tiktok page {}: {e}", s.name));
                    let _ = events.send(Event::Status { source: s.clone(), text: format!("Could not open the TikTok page ({e}). WebView2 is needed."), live: false });
                    let need = (format!("TikTok @{}: the TikTok page could not open here (WebView2 is missing). Use an Euler Stream key instead.", s.name), Fix::OpenAccounts);
                    let _ = events.send(Event::Attention { source: s.clone(), need: Some(need) });
                }
            }
        }
        // TikTok's page needs about 1,100 pixels of width: a shown page is zoomed out to fit the window (a small
        // window showed only part of it before)
        let ppp = ctx.native_pixels_per_point().unwrap_or(1.0).max(0.5) as f64;
        let fit = ((area.2 as f64 / ppp) / 1100.0).clamp(0.45, 1.0);
        let fit = (fit * 20.0).floor() / 20.0;
        for (s, p) in &mut self.pages {
            let shown = self.shown.as_ref() == Some(s);
            let b = if shown {
                wry::Rect { position: wry::dpi::PhysicalPosition::new(area.0, area.1).into(), size: wry::dpi::PhysicalSize::new(area.2.max(200), area.3.max(200)).into() }
            } else {
                hidden_bounds()
            };
            let _ = p.web.set_bounds(b);
            let z = if shown { fit } else { 1.0 };
            if (p.zoom - z).abs() > 0.01 {
                p.zoom = z;
                let _ = p.web.zoom(z);
            }
            if p.was_shown && !shown {
                let _ = p.web.focus_parent(); // back to the app's typing after Done
            }
            p.was_shown = shown;
        }
    }

    /// Hands the chat lines the pages read to the app, keeps the live state and reloads offline pages every minute.
    pub fn drain(&mut self, store: &Arc<Store>, events: &Sender<Event>, ctx: &egui::Context) {
        while let Ok((s, body)) = self.rx.try_recv() {
            // an answer to take() comes as a JSON text inside JSON (WebView2), a posted message as plain JSON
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
            if !p.answered && v["t"] == "tick" {
                p.answered = true;
                crate::log::log(format!("tiktok page {}: reading works (page: {})", s.name, v["state"].as_str().unwrap_or("?")));
            }
            if let Some(e) = v["error"].as_str().filter(|e| !e.is_empty()) {
                if p.last_error != e {
                    p.last_error = e.to_string();
                    crate::log::log(format!("tiktok page {}: script error {e}", s.name));
                }
            }
            match v["t"].as_str().unwrap_or("") {
                "tick" => {
                    let live = v["live"].as_bool().unwrap_or(false);
                    let mut state = v["state"].as_str().unwrap_or(if live { "live" } else { "offline" }).to_string();
                    // Right after each reload (every minute while offline) TikTok's page briefly looks like a
                    // login / check page: only believe that if it is still so 12 seconds after loading,
                    // otherwise the "not connected" note flashed up every minute.
                    if (state == "check" || state == "login") && p.loaded.elapsed() < Duration::from_secs(12) && p.state != state {
                        state = p.state.clone();
                        if state.is_empty() {
                            state = "offline".into();
                        }
                    }
                    let was_silent = p.silent_loads >= 2;
                    p.silent_loads = 0;
                    if was_silent && state != "check" && state != "login" {
                        let _ = events.send(Event::Attention { source: s.clone(), need: None });
                    }
                    // a login or check done on the shown page: back to the chat by itself
                    if state == "live" && matches!(p.state.as_str(), "check" | "login") && self.shown.as_ref() == Some(&s) {
                        self.shown = None;
                    }
                    if state != p.state {
                        let need = match state.as_str() {
                            "check" | "login" => Some((
                                format!("TikTok @{} is not connected yet: TikTok wants a {} first. Show the page, do it once, then hide it.", s.name, if state == "check" { "quick check" } else { "login" }),
                                Fix::ShowTikTokPage,
                            )),
                            _ => None,
                        };
                        if need.is_some() || matches!(p.state.as_str(), "check" | "login" | "") {
                            let _ = events.send(Event::Attention { source: s.clone(), need });
                        }
                        if state == "check" || state == "login" {
                            let _ = events.send(Event::Status { source: s.clone(), text: "Waiting for a login or check on the TikTok page".into(), live: false });
                        }
                        p.state = state;
                    }
                    if live != p.live || p.loaded.elapsed() < Duration::from_secs(20) {
                        let text = if live { "Live (read from the TikTok page)" } else { "Offline (the TikTok page is checked every minute)" };
                        let _ = events.send(Event::Status { source: s.clone(), text: text.into(), live });
                    }
                    if live && !self.connected.get(&s).copied().unwrap_or(false) {
                        self.connected.insert(s.clone(), true);
                        let m = crate::model::Message::system(s.clone(), format!("TikTok chat connected through the TikTok page (@{})", s.name));
                        let _ = events.send(Event::Message(Arc::new(m)));
                    }
                    p.live = live;
                    let viewers = if live { v["viewers"].as_u64() } else { None };
                    let _ = events.send(Event::Viewers { source: s.clone(), viewers });
                }
                "gift" => {
                    let name = v["name"].as_str().unwrap_or("").trim();
                    let text = v["text"].as_str().unwrap_or("").trim();
                    if let Some(m) = crate::tiktok::page_gift(&s, name, text, v["gift"].as_str().unwrap_or("").trim()) {
                        let _ = events.send(Event::Message(Arc::new(m)));
                    }
                }
                "chat" | "event" => {
                    let name = v["name"].as_str().unwrap_or("").trim();
                    let text = v["text"].as_str().unwrap_or("").trim();
                    if let Some(m) = crate::tiktok::page_line(&s, store, v["t"] == "chat", name, text) {
                        let _ = events.send(Event::Message(Arc::new(m)));
                    }
                }
                _ => {}
            }
            }
        }
        // ask every page for what is new (its answer arrives through `tx` and is handled on the next frame)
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
            // offline: look again every minute; a page that stopped talking is loaded again
            let quiet = p.heard.elapsed() > Duration::from_secs(45);
            let offline_check = !p.live && p.loaded.elapsed() > Duration::from_secs(60);
            if quiet || offline_check {
                if quiet {
                    p.silent_loads += 1;
                    if p.silent_loads == 2 {
                        let need = (format!("TikTok @{}: the TikTok page does not answer. Show it to see what it shows.", s.name), Fix::ShowTikTokPage);
                        let _ = events.send(Event::Attention { source: s.clone(), need: Some(need) });
                    }
                }
                let _ = p.web.load_url(&format!("https://www.tiktok.com/@{}/live", s.name));
                if self.shown.as_ref() != Some(s) {
                    let _ = p.web.focus_parent(); // a reload never takes the keyboard from the app
                }
                p.loaded = Instant::now();
                p.heard = Instant::now();
            }
        }
    }
}

/// What the chat never needs: the live video and audio, pictures (avatars, gifts, banners) and fonts. The page's
/// scripts, its chat requests and its security checks all still load.
fn blocked(uri: &str, context: webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> bool {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    if context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE || context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA || context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT {
        return true;
    }
    crate::tiktok::is_stream_url(uri)
}

/// Refuses everything `blocked` names, for the page and its workers.
pub(crate) type Blocked = fn(&str, webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> bool;

pub(crate) fn chat_only(web: &wry::WebView, blocked: Blocked) -> windows_core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::WebResourceRequestedEventHandler;
    use windows_core::{HSTRING, Interface, PWSTR};
    use wry::WebViewExtWindows;
    let core = web.webview();
    let env = web.environment();
    let filter = HSTRING::from("*");
    unsafe {
        match core.cast::<ICoreWebView2_22>() {
            Ok(c22) => c22.AddWebResourceRequestedFilterWithRequestSourceKinds(&filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL)?,
            Err(_) => core.AddWebResourceRequestedFilter(&filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?,
        }
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
            args.ResourceContext(&mut context)?;
            let uri = {
                let mut p = PWSTR::null();
                args.Request()?.Uri(&mut p)?;
                webview2_com::take_pwstr(p)
            };
            if blocked(&uri, context) {
                let reason = HSTRING::from("Blocked");
                let none = HSTRING::new();
                let response = env.CreateWebResourceResponse(None, 403, &reason, &none)?;
                args.SetResponse(&response)?;
            }
            Ok(())
        }));
        let mut token = 0i64;
        core.add_WebResourceRequested(&handler, &mut token)?;
    }
    Ok(())
}

pub(crate) fn hidden_bounds() -> wry::Rect {
    // outside the window: the page still runs like a visible one (no throttling), the user never sees it
    wry::Rect { position: wry::dpi::PhysicalPosition::new(-5000, -5000).into(), size: wry::dpi::PhysicalSize::new(1000u32, 700u32).into() }
}
