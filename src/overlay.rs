//! OBS chat overlay: a tiny local web server (127.0.0.1 only) that serves a transparent chat page
//! for an OBS browser source and pushes every new message to it as Server-Sent Events.
//!
//! The page looks like ChatIS and reads the same link options:
//!   http://localhost:17564/?fade=30&size=3&font=11&shadow=1
//! fade = seconds until a message fades out (0 = never), size 1-3, font 1-12, shadow 0-3,
//! plus tags=1 (TW/YT/KK/TT tags), badges=0 (hide badges), bots=0 (hide common bots).

use crate::model::{Elem, Highlight, Kind, Message, Source};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 17564;
const PAGE: &str = include_str!("overlay/index.html");
const CSS: &str = include_str!("overlay/overlay.css");
const JS: &str = include_str!("overlay/overlay.js");

#[derive(Clone, Default)]
pub struct Overlay {
    clients: Arc<Mutex<Vec<SyncSender<Arc<str>>>>>,
    running: Arc<Mutex<Option<u16>>>,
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
        self.clients.lock().unwrap().len()
    }

    fn broadcast(&self, data: String) {
        let mut clients = self.clients.lock().unwrap();
        if clients.is_empty() {
            return;
        }
        let data: Arc<str> = Arc::from(data);
        // A page that stopped reading is dropped instead of blocking the chat.
        clients.retain(|c| !matches!(c.try_send(data.clone()), Err(TrySendError::Disconnected(_))));
    }

    pub fn message(&self, m: &Message) {
        if self.clients.lock().unwrap().is_empty() {
            return;
        }
        if let Some(json) = message_json(m) {
            self.broadcast(json);
        }
    }

    pub fn delete(&self, source: &Source, server_id: &str) {
        self.broadcast(serde_json::json!({"del": server_id, "src": source_key(source)}).to_string());
    }

    pub fn clear_user(&self, source: &Source, user_id: &str) {
        self.broadcast(serde_json::json!({"clearUser": user_id, "src": source_key(source)}).to_string());
    }

    pub fn clear(&self, source: &Source) {
        self.broadcast(serde_json::json!({"clear": source_key(source)}).to_string());
    }
}

fn source_key(s: &Source) -> String {
    format!("{}:{}", s.platform.tag(), s.name)
}

fn hex(c: egui::Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

fn message_json(m: &Message) -> Option<String> {
    use serde_json::json;
    if m.kind == Kind::System && m.system_text.is_none() && m.display_name.is_empty() {
        // connection notices etc. stay in the app
        return None;
    }
    let mut parts = Vec::new();
    for e in &m.elems {
        parts.push(match e {
            Elem::Text(t) | Elem::Colored(t, _) => json!({"t": t}),
            Elem::Link { text, .. } => json!({"t": text}),
            Elem::Mention { text, .. } => json!({"t": text, "m": 1}),
            Elem::Emote(e) => json!({
                "e": &*e.url, "n": e.name, "z": e.zero_width as u8,
                "w": e.size.map(|s| s.x).unwrap_or(0.0), "h": e.size.map(|s| s.y).unwrap_or(0.0),
            }),
            Elem::Glue => json!({"g": 1}),
        });
    }
    let badges: Vec<_> = m
        .badges
        .iter()
        .map(|b| match &b.url {
            Some(u) => json!({"u": &**u}),
            None => json!({"l": b.label, "c": hex(b.color)}),
        })
        .collect();
    let me = m.elems.iter().any(|e| matches!(e, Elem::Colored(..)));
    Some(
        json!({
            "id": m.server_id,
            "src": source_key(&m.source),
            "tag": m.source.platform.tag(),
            "tagBg": hex(m.source.platform.color()),
            "tagFg": hex(m.source.platform.tag_text()),
            "user": m.user_login,
            "uid": m.user_id,
            "name": m.display_name,
            "color": hex(m.color),
            "badges": badges,
            "parts": parts,
            "me": me,
            "sys": m.system_text,
            "notice": matches!(m.highlight, Highlight::Notice | Highlight::Paid(_)),
        })
        .to_string(),
    )
}

fn serve(stream: TcpStream, clients: Arc<Mutex<Vec<SyncSender<Arc<str>>>>>) {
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
            let (tx, rx) = sync_channel::<Arc<str>>(512);
            clients.lock().unwrap().push(tx);
            events(out, rx);
        }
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
