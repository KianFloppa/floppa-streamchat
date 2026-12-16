//! OBS chat overlay: a tiny local web server (127.0.0.1 only) that serves a chat page
//! for an OBS browser source and pushes every new message to it as Server-Sent Events.
//!
//! Two looks (0.4.7):
//!  - Same as the app (the plain link http://localhost:17564/, the default): the page shows the tab that is open in
//!    the app, with the app's own settings (font size, timestamps, badges, platform tags, name colors, highlights,
//!    alternate rows, separators, deleted messages). The app sends its look as a "style" event whenever a setting
//!    changes, and the recent messages again when another tab is opened, so the link never has to change.
//!    A page that connects (OBS starting, a refresh) gets the look and the last messages right away.
//!  - Own look (a link with options, like ChatIS):
//!   http://localhost:17564/?fade=30&size=3&font=11&shadow=1
//! fade = seconds until a message fades out (0 = never), size 1-3, font 1-12, shadow 0-3,
//! plus tags=1 (TW/YT/KK/TT tags), badges=0 (hide badges), bots=0 (hide common bots).

use crate::model::{Elem, Highlight, Kind, Message, Source};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 17564;
const PAGE: &str = include_str!("overlay/index.html");
const CSS: &str = include_str!("overlay/overlay.css");
const JS: &str = include_str!("overlay/overlay.js");

/// What a page that connects gets first: the look, and the last messages (and deletes) in order.
#[derive(Default)]
struct Shown {
    style: Option<Arc<str>>,
    recent: VecDeque<Arc<str>>,
}
const RECENT: usize = 300;

type Clients = Arc<Mutex<(Vec<SyncSender<Arc<str>>>, Shown)>>;

#[derive(Clone, Default)]
pub struct Overlay {
    clients: Clients,
    running: Arc<Mutex<Option<u16>>>,
}

/// How the app shows a message, so the overlay can show it the same way.
pub struct Look<'a> {
    pub ts_format: &'static str,
    pub readable: bool,
    pub colors: &'a HashMap<String, egui::Color32>,
    /// platform icons instead of the TW / YT text tags (the app's setting, on by default)
    pub icons: bool,
}

impl Overlay {
    /// Start listening (once). Returns an error text when the port is taken.
    pub fn start(&self, port: u16) -> Result<(), String> {
        let mut running = self.running.lock().unwrap();
        if running.is_some() {
            return Ok(());
        }
        let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("port {port}: {e}"))?;
        *running = Some(port);
        let clients = self.clients.clone();
        std::thread::Builder::new()
            .name("overlay".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let clients = clients.clone();
                    std::thread::spawn(move || serve(stream, clients));
                }
            })
            .map_err(|e| e.to_string())?;
        crate::log::log(format!("overlay listening on http://localhost:{port}/"));
        Ok(())
    }

    pub fn port(&self) -> Option<u16> {
        *self.running.lock().unwrap()
    }

    pub fn viewers(&self) -> usize {
        self.clients.lock().unwrap().0.len()
    }

    /// Send to every page, and keep it for pages that connect later (`keep`).
    fn broadcast(&self, data: String, keep: bool) {
        allow_images(&data);
        let mut g = self.clients.lock().unwrap();
        let data: Arc<str> = Arc::from(data);
        if keep {
            g.1.recent.push_back(data.clone());
            while g.1.recent.len() > RECENT {
                g.1.recent.pop_front();
            }
        }
        // A page that stopped reading is dropped instead of blocking the chat.
        g.0.retain(|c| !matches!(c.try_send(data.clone()), Err(TrySendError::Disconnected(_))));
    }

    pub fn message(&self, m: &Message, look: &Look) {
        if let Some(json) = message_json(m, look) {
            self.broadcast(json, true);
        }
    }

    /// The app's look changed (or the overlay switched looks): every page redraws with it.
    pub fn set_style(&self, json: String) {
        self.clients.lock().unwrap().1.style = Some(Arc::from(json.as_str()));
        self.broadcast(json, false);
    }

    /// Another tab is shown: the pages start over with its last messages (oldest first).
    pub fn reset(&self, msgs: &[&Message], look: &Look) {
        {
            self.clients.lock().unwrap().1.recent.clear();
        }
        self.broadcast(serde_json::json!({"reset": 1}).to_string(), true);
        for m in msgs.iter().rev().take(150).rev() {
            self.message(m, look);
        }
    }

    pub fn delete(&self, source: &Source, server_id: &str) {
        self.broadcast(serde_json::json!({"del": server_id, "src": source_key(source)}).to_string(), true);
    }

    pub fn clear_user(&self, source: &Source, user_id: &str) {
        self.broadcast(serde_json::json!({"clearUser": user_id, "src": source_key(source)}).to_string(), true);
    }

    pub fn clear(&self, source: &Source) {
        self.broadcast(serde_json::json!({"clear": source_key(source)}).to_string(), true);
    }
}

fn source_key(s: &Source) -> String {
    format!("{}:{}", s.platform.tag(), s.name)
}

fn hex(c: egui::Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

fn message_json(m: &Message, look: &Look) -> Option<String> {
    use serde_json::json;
    if m.kind == Kind::System && m.system_text.is_none() && m.display_name.is_empty() {
        // connection notices etc. stay in the app
        return None;
    }
    let theme = &crate::layout::THEME;
    let fix = |c: egui::Color32| if look.readable { crate::model::readable(c, theme.bg) } else { c };
    let mut parts = Vec::new();
    for e in &m.elems {
        parts.push(match e {
            Elem::Text(t) => json!({"t": t}),
            Elem::Colored(t, c) => json!({"t": t, "c": hex(fix(*c))}),
            Elem::Link { text, .. } => json!({"t": text, "l": 1}),
            Elem::Mention { text, login } => json!({"t": text, "m": 1, "c": look.colors.get(login).map(|c| hex(fix(*c)))}),
            Elem::Emote(e) => json!({
                "e": &*e.url, "n": e.name, "z": e.zero_width as u8,
                "w": e.size.map(|s| s.x).unwrap_or(0.0), "h": e.size.map(|s| s.y).unwrap_or(0.0),
                "s": e.scale, "emoji": (e.provider == "Emoji") as u8,
            }),
            Elem::Glue => json!({"g": 1}),
        });
    }
    // badges that weren't loaded when the message came in are looked up again (same as the app)
    let badges: Vec<_> = m
        .badges
        .iter()
        .filter_map(|b| {
            let found = match (&b.url, &b.key) {
                (None, Some(key)) => crate::twitch::lookup_badge(&m.source.name, key),
                _ => None,
            };
            let b = found.as_ref().unwrap_or(b);
            match &b.url {
                Some(u) => Some(json!({"u": &**u})),
                None if b.label.is_empty() => None,
                None => Some(json!({"l": b.label, "c": hex(b.color)})),
            }
        })
        .collect();
    let me = m.elems.iter().any(|e| matches!(e, Elem::Colored(..)));
    // the row's background and the bar on its left, as the app paints them (layout.rs, paint)
    let (hl, bar) = match m.highlight {
        Highlight::Mention => (Some(theme.mention_bg), Some(egui::Color32::from_rgb(0xE0, 0x40, 0x40))),
        Highlight::FirstMessage => (Some(theme.first_bg), None),
        Highlight::Redeemed => (Some(theme.redeem_bg), Some(egui::Color32::from_rgb(0x91, 0x46, 0xFF))),
        Highlight::Notice => (Some(theme.notice_bg), Some(egui::Color32::from_rgb(0x91, 0x46, 0xFF))),
        Highlight::Paid(c) => (Some(egui::Color32::from_rgb(c.r() / 3, c.g() / 3, c.b() / 3)), Some(c)),
        Highlight::None => (None, None),
    };
    let reply = m.reply.as_ref().map(|(name, body)| {
        let mut b: String = body.chars().take(90).collect();
        if body.chars().count() > 90 {
            b.push_str("...");
        }
        format!("Replying to @{name}: {b}")
    });
    Some(
        json!({
            "id": m.server_id,
            "src": source_key(&m.source),
            "tag": m.source.platform.tag(),
            "tagBg": hex(m.source.platform.color()),
            "tagFg": hex(m.source.platform.tag_text()),
            // the platform's icon (the overlay and Floppa Studio's native chat show it instead of the text tag)
            "tagIcon": if look.icons { Some(m.source.platform.icon_url()) } else { None },
            "user": m.user_login,
            "uid": m.user_id,
            "name": m.display_name,
            "color": hex(m.color),
            "mcolor": hex(fix(m.color)),
            "badges": badges,
            "parts": parts,
            "me": me,
            "action": m.kind == Kind::Action,
            "system": m.kind == Kind::System,
            "sys": m.system_text,
            "paid": matches!(m.highlight, Highlight::Paid(_)),
            "notice": matches!(m.highlight, Highlight::Notice | Highlight::Paid(_)),
            "ts": m.time.format(look.ts_format).to_string(),
            "hl": hl.map(hex),
            "bar": bar.map(hex),
            "reply": reply,
            "deleted": m.is_deleted(),
        })
        .to_string(),
    )
}

/// Pictures `/img` may hand out: only the emotes and badges of messages the overlay was sent (so the app never
/// fetches other addresses for anyone)
static ALLOWED: Mutex<Option<std::collections::HashSet<String>>> = Mutex::new(None);

fn allow_images(data: &str) {
    if !data.contains("https://") {
        return;
    }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(data) else { return };
    let urls = v["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p["e"].as_str())
        .chain(v["badges"].as_array().into_iter().flatten().filter_map(|b| b["u"].as_str()))
        .chain(v["tagIcon"].as_str())
        .filter(|u| u.starts_with("https://"));
    let mut g = ALLOWED.lock().unwrap();
    let set = g.get_or_insert_with(Default::default);
    for u in urls {
        if set.len() > 20_000 {
            set.clear();
        }
        set.insert(u.to_string());
    }
}

/// %xx and + decoded (the u= of /img)
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 3;
                        continue;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// GET /img?u=<address>: an emote or badge for Floppa Studio's native chat source, as images::frames_for_overlay
fn image(out: &mut TcpStream, query: &str) {
    let url = query.split('&').find_map(|kv| kv.strip_prefix("u=")).map(unescape).unwrap_or_default();
    // the platform icons are always allowed (the alerts in Floppa Studio show them too)
    use crate::model::Platform;
    let icon = [Platform::Twitch, Platform::YouTube, Platform::Kick, Platform::TikTok, Platform::Instagram].iter().any(|p| p.icon_url() == url);
    let allowed = icon || ALLOWED.lock().unwrap().as_ref().is_some_and(|s| s.contains(&url));
    let body = if allowed { crate::images::frames_for_overlay(&url) } else { None };
    match body {
        Some(b) => {
            let _ = write!(
                out,
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                b.len()
            );
            let _ = out.write_all(&b);
        }
        None => {
            let _ = write!(out, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
    }
}

fn serve(stream: TcpStream, clients: Clients) {
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() {
        return;
    }
    // skip the rest of the request headers
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) if line == "\r\n" || line == "\n" => break,
            _ => {}
        }
    }
    let path = first.split_whitespace().nth(1).unwrap_or("/");
    let route = path.split('?').next().unwrap_or("/");
    let mut out = stream;
    match route {
        "/events" => {
            let (tx, rx) = sync_channel::<Arc<str>>(RECENT + 512);
            {
                // the look and the last messages first, then everything new (one lock: nothing is missed or doubled)
                let mut g = clients.lock().unwrap();
                if let Some(st) = &g.1.style {
                    let _ = tx.try_send(st.clone());
                }
                for d in &g.1.recent {
                    let _ = tx.try_send(d.clone());
                }
                g.0.push(tx);
            }
            events(out, rx);
        }
        "/img" => image(&mut out, path.split_once('?').map(|x| x.1).unwrap_or("")),
        "/" | "/index.html" => file(&mut out, "text/html; charset=utf-8", PAGE),
        "/overlay.css" => file(&mut out, "text/css; charset=utf-8", CSS),
        "/overlay.js" => file(&mut out, "text/javascript; charset=utf-8", JS),
        _ => {
            let _ = write!(out, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
    }
}

fn events(mut out: TcpStream, rx: Receiver<Arc<str>>) {
    if write!(out, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\n\r\nretry: 2000\n\n").is_err() {
        return;
    }
    loop {
        let r = match rx.recv_timeout(Duration::from_secs(15)) {
            Ok(data) => write!(out, "data: {data}\n\n"),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => write!(out, ": ping\n\n"),
            Err(_) => return,
        };
        if r.and_then(|_| out.flush()).is_err() {
            return; // page closed; the sender is dropped on the next broadcast
        }
    }
}

fn file(out: &mut TcpStream, kind: &str, body: &str) {
    let _ = write!(
        out,
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_addresses() {
        assert_eq!(unescape("https%3A%2F%2Fcdn.7tv.app%2Femote%2Fab%2F2x.webp"), "https://cdn.7tv.app/emote/ab/2x.webp");
        assert_eq!(unescape("a%2"), "a%2");
        allow_images(r#"{"parts":[{"t":"hi"},{"e":"https://cdn.betterttv.net/emote/1/1x"}],"badges":[{"u":"https://static-cdn.jtvnw.net/badges/v1/x/1"},{"l":"MOD"}]}"#);
        let g = ALLOWED.lock().unwrap();
        let s = g.as_ref().unwrap();
        assert!(s.contains("https://cdn.betterttv.net/emote/1/1x") && s.contains("https://static-cdn.jtvnw.net/badges/v1/x/1"));
    }
}
