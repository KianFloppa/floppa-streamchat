//! Floppa StreamChat Connector (the Chrome extension in extension/, docs/INSTAGRAM.md).
//!
//! Meta's API gives the comments of an Instagram Live but no viewer count and no joins, and Instagram shows its live
//! pages only to logged-in people. The streamer is logged in in their own Chrome anyway (Live Producer), so the
//! extension listens there to what Instagram's own page asks for (viewers, joins, comments) and posts it here.
//! No extra login, no extra window.
//!
//! This is a tiny listener on 127.0.0.1:17565 (this PC only). `POST /instagram` only takes requests with the header
//! `X-Floppa-Connector` (a web page can't send that to another site without the server allowing it, and this one
//! never does) and from no web page origin, and at most 256 KB.
//!
//! `GET /alerts` is a stream (Server-Sent Events) of the alerts of the streamer's own channels (subs, gifts, raids,
//! bits, follows, Super Chats, TikTok gifts...) for Floppa Studio's native "Stream alerts" source. Web pages are
//! refused (Origin header), the source in Floppa Studio sends none.

use crate::model::Event;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Sender, SyncSender, TrySendError, sync_channel};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub const PORT: u16 = 17565;

/// The extension as it ships with this app version (extension/), written to `folder()` so the streamer adds it once
/// with "Load unpacked"; every app update writes the new files there, and Chrome uses them after a restart.
const FILES: &[(&str, &[u8])] = &[
    ("manifest.json", include_bytes!("../extension/manifest.json")),
    ("hook.js", include_bytes!("../extension/hook.js")),
    ("relay.js", include_bytes!("../extension/relay.js")),
    ("bg.js", include_bytes!("../extension/bg.js")),
    ("icon.png", include_bytes!("../extension/icon.png")),
];

/// The extension's version in this app (from manifest.json).
pub fn bundled_version() -> String {
    let m: serde_json::Value = serde_json::from_slice(FILES[0].1).unwrap_or_default();
    m["version"].as_str().unwrap_or("").to_string()
}

/// %LOCALAPPDATA%\FloppaStreamChat\chrome-connector (Linux: ~/.local/share/FloppaStreamChat/chrome-connector)
pub fn folder() -> std::path::PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local").join("share")))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    base.join("FloppaStreamChat").join("chrome-connector")
}

/// Writes the extension files where they differ. `create`: also when the folder doesn't exist yet (the setup
/// button); at start only an existing folder is updated. Returns whether anything was written.
pub fn install(create: bool) -> std::io::Result<bool> {
    let dir = folder();
    if !create && !dir.join("manifest.json").exists() {
        return Ok(false);
    }
    std::fs::create_dir_all(&dir)?;
    let mut changed = false;
    for (name, data) in FILES {
        let p = dir.join(name);
        if std::fs::read(&p).ok().as_deref() != Some(*data) {
            std::fs::write(&p, data)?;
            changed = true;
        }
    }
    if changed {
        crate::log::log(format!("connector: extension {} written to {}", bundled_version(), dir.display()));
    }
    Ok(changed)
}

/// Is `have` (the version the running extension reports) older than the bundled one?
pub fn is_older(have: &str, bundled: &str) -> bool {
    let p = |v: &str| v.split('.').map(|x| x.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    !have.is_empty() && p(have) < p(bundled)
}
const MAX_BODY: usize = 256 * 1024;

/// Everyone listening on /alerts (normally one: Floppa Studio's alerts source).
fn listeners() -> &'static Mutex<Vec<SyncSender<String>>> {
    static L: OnceLock<Mutex<Vec<SyncSender<String>>>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(Vec::new()))
}

/// Hands one alert (JSON) to everyone listening; a listener that is gone or stuck is dropped.
pub fn alert(json: String) {
    let mut l = listeners().lock().unwrap_or_else(|e| e.into_inner());
    l.retain(|tx| !matches!(tx.try_send(json.clone()), Err(TrySendError::Disconnected(_))));
}

/// How many are listening (Floppa Studio's alerts sources), for the settings page.
pub fn alert_listeners() -> usize {
    listeners().lock().map(|l| l.len()).unwrap_or(0)
}

fn serve_alerts(mut s: TcpStream) {
    let (tx, rx) = sync_channel::<String>(64);
    if write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\n\r\n: hello\n\n").is_err() {
        return;
    }
    let _ = s.flush();
    s.set_read_timeout(None).ok();
    listeners().lock().unwrap_or_else(|e| e.into_inner()).push(tx);
    crate::log::log("connector: alerts listener connected");
    loop {
        let out = match rx.recv_timeout(Duration::from_secs(15)) {
            Ok(j) => format!("data: {}\n\n", j.replace('\n', " ")),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => ": ping\n\n".to_string(),
            Err(_) => return,
        };
        if s.write_all(out.as_bytes()).and_then(|_| s.flush()).is_err() {
            crate::log::log("connector: alerts listener gone");
            return;
        }
    }
}

/// Starts listening in the background. A port that is taken is logged and left alone.
pub fn start(events: Sender<Event>, ctx: egui::Context) {
    // keep an installed extension up to date with this app (Chrome uses the new files after a restart)
    if let Err(e) = install(false) {
        crate::log::log(format!("connector: could not update the extension files ({e})"));
    }
    let listener = match TcpListener::bind(("127.0.0.1", PORT)) {
        Ok(l) => l,
        Err(e) => {
            crate::log::log(format!("connector: port {PORT} not available ({e})"));
            return;
        }
    };
    crate::log::log(format!("connector: listening on 127.0.0.1:{PORT}"));
    let _ = std::thread::Builder::new().name("connector".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let (tx, c) = (events.clone(), ctx.clone());
            let _ = std::thread::Builder::new().name("connector-req".into()).spawn(move || serve(stream, tx, c));
        }
    });
}

fn reply(mut s: &TcpStream, status: &str) {
    let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n");
}

fn serve(stream: TcpStream, events: Sender<Event>, ctx: egui::Context) {
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() {
        return;
    }
    let mut len = 0usize;
    let mut marked = false;
    let mut web_origin = false;
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) if line == "\r\n" || line == "\n" => break,
            Ok(_) => {
                let (k, v) = line.split_once(':').unwrap_or((line.as_str(), ""));
                let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
                match k.as_str() {
                    "content-length" => len = v.parse().unwrap_or(usize::MAX),
                    "x-floppa-connector" => marked = true,
                    // the extension's own requests come from chrome-extension:// (or no origin); a web page never may
                    "origin" => web_origin = v.starts_with("http://") || v.starts_with("https://") || v == "null",
                    _ => {}
                }
            }
        }
    }
    let mut parts = first.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    if method == "GET" && path == "/alerts" {
        if web_origin {
            reply(&stream, "403 Forbidden");
            return;
        }
        drop(reader);
        serve_alerts(stream);
        return;
    }
    if method != "POST" || path != "/instagram" {
        reply(&stream, "404 Not Found");
        return;
    }
    if !marked || web_origin {
        reply(&stream, "403 Forbidden");
        return;
    }
    if len > MAX_BODY {
        reply(&stream, "413 Payload Too Large");
        return;
    }
    let mut body = vec![0u8; len];
    if reader.read_exact(&mut body).is_err() {
        return;
    }
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&body) else {
        reply(&stream, "400 Bad Request");
        return;
    };
    reply(&stream, "204 No Content");
    let _ = events.send(Event::IgConnector(v));
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_older("1.0.1", "1.0.2"));
        assert!(!is_older("1.0.2", "1.0.2"));
        assert!(!is_older("", "1.0.2"));
        assert!(!bundled_version().is_empty());
    }
}
