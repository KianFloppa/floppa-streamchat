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

/// The extension as it ships with this app version (extension/), written to `folder()` at every start so the streamer
/// adds it once with "Load unpacked"; every app update writes the new files there, and the extension (1.0.3 and newer)
/// reloads itself when it sees that StreamChat has a newer one (`POST /hello`).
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

/// The user's Documents folder (Windows: the real one, also when OneDrive moved it)
fn documents() -> std::path::PathBuf {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Com::CoTaskMemFree;
        use windows_sys::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath};
        let mut p: *mut u16 = std::ptr::null_mut();
        if SHGetKnownFolderPath(&FOLDERID_Documents, 0, std::ptr::null_mut(), &mut p) == 0 && !p.is_null() {
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            CoTaskMemFree(p as *const std::ffi::c_void);
            return std::path::PathBuf::from(s);
        }
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| std::path::PathBuf::from(h).join("Documents"))
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

/// Documents\Floppa StreamChat Connector: easy to find, and the same path for every version
pub fn folder() -> std::path::PathBuf {
    documents().join("Floppa StreamChat Connector")
}

/// Where 0.5.17 and 0.5.18 put it (%LOCALAPPDATA%\FloppaStreamChat\chrome-connector): still kept up to date if it
/// exists, because Chrome may load it from there
fn old_folder() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|b| std::path::PathBuf::from(b).join("FloppaStreamChat").join("chrome-connector"))
}

/// Writes the extension files into `dir` where they differ, plus "Version x.y.z.txt" (older ones removed)
fn write_to(dir: &std::path::Path) -> std::io::Result<bool> {
    std::fs::create_dir_all(dir)?;
    let mut changed = false;
    for (name, data) in FILES {
        let p = dir.join(name);
        if std::fs::read(&p).ok().as_deref() != Some(*data) {
            std::fs::write(&p, data)?;
            changed = true;
        }
    }
    let version = bundled_version();
    let note = format!(
        "Floppa StreamChat Connector {version}\r\n\r\n\
         Floppa StreamChat writes this folder at every start and keeps it up to date. Load it once in Chrome:\r\n\
         chrome://extensions, switch on Developer mode, Load unpacked, choose this folder.\r\n\
         After that it updates itself. Help: https://floppastreamchat.pages.dev/help/#connector\r\n"
    );
    let vfile = format!("Version {version}.txt");
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with("Version ") && n.ends_with(".txt") && n != vfile {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    if std::fs::read(dir.join(&vfile)).ok().as_deref() != Some(note.as_bytes()) {
        std::fs::write(dir.join(&vfile), note)?;
    }
    if changed {
        crate::log::log(format!("connector: extension {version} written to {}", dir.display()));
    }
    Ok(changed)
}

/// Puts the extension into `folder()` (and updates the old folder if there is one). Returns whether anything changed.
pub fn install() -> std::io::Result<bool> {
    if let Some(old) = old_folder().filter(|d| d.join("manifest.json").exists()) {
        if let Err(e) = write_to(&old) {
            crate::log::log(format!("connector: could not update {} ({e})", old.display()));
        }
    }
    write_to(&folder())
}

/// The last `POST /hello` of the extension: when, and its version. The extension says hello every minute while
/// Chrome runs, so StreamChat knows it is installed even when no live is open.
static HELLO: Mutex<Option<(std::time::Instant, String)>> = Mutex::new(None);

/// Seconds since the extension last said hello, and its version
pub fn hello() -> Option<(u64, String)> {
    HELLO.lock().ok()?.as_ref().map(|(t, v)| (t.elapsed().as_secs(), v.clone()))
}

/// Opens chrome://extensions in Chrome (a web link can't open it, Chrome itself can)
pub fn open_chrome_extensions() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // "start chrome" finds Chrome through Windows' App Paths, wherever it is installed
        return std::process::Command::new("cmd")
            .args(["/C", "start", "", "chrome", "chrome://extensions"])
            .creation_flags(0x0800_0000)
            .spawn()
            .is_ok();
    }
    #[allow(unreachable_code)]
    false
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
    // the extension's folder is always there and up to date with this app (it reloads itself when it is older)
    if let Err(e) = install() {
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
    if method == "POST" && path == "/hello" {
        if !marked || web_origin || len > 4096 {
            reply(&stream, "403 Forbidden");
            return;
        }
        let mut body = vec![0u8; len];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
        let have = v["v"].as_str().unwrap_or("").chars().take(20).collect::<String>();
        let first = HELLO.lock().ok().map(|h| h.as_ref().map(|x| x.1 != have).unwrap_or(true)).unwrap_or(false);
        if first {
            crate::log::log(format!("connector: extension {have} said hello"));
        }
        if let Ok(mut h) = HELLO.lock() {
            *h = Some((std::time::Instant::now(), have));
        }
        let answer = serde_json::json!({ "version": bundled_version() }).to_string();
        let mut s = &stream;
        let _ = write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{answer}",
            answer.len()
        );
        ctx.request_repaint();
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
