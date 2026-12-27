//! Working together with Floppa Studio (a separate app: each one works fully without the other).
//!
//! When both are on the same PC:
//! - at every start this app writes its own path to `%LOCALAPPDATA%\FloppaStreamChat\app-path.txt`, so Floppa Studio's
//!   "Open Floppa StreamChat" works;
//! - while Floppa Studio's WebSocket server runs, it keeps `%APPDATA%\FloppaStudio\streamchat-link.json`
//!   (`{"address": "ws://127.0.0.1:<port>", "password": "...", "app": "Floppa Studio"}`). This app reads it and
//!   connects by itself, so nobody has to copy the password. The address and password typed on the Instagram Live
//!   page stay as the fallback (link switched off, or no link file);
//! - while connected, this app calls the vendor request `streamchat_hello` every 5 seconds: Floppa Studio's bottom bar
//!   then shows "StreamChat: connected" (it waits 15 seconds for the next hello).
//!
//! On Linux the two files are in `~/.local/share/FloppaStreamChat` and `~/.config/FloppaStudio` (from Floppa Studio 0.8.5 on).
//!
//! One background thread does all of it. It sleeps 5 seconds between looks and only asks for a repaint when the
//! state changes. Without Floppa Studio on the PC it reads one small file path every 5 seconds and nothing else.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Where to get Floppa Studio.
pub const SITE: &str = "https://floppastudio.pages.dev";

/// How often the link is looked at and the hello is sent.
const TICK: Duration = Duration::from_secs(5);
/// A connection with the typed address that failed is tried again this much later (not every 5 seconds).
const MANUAL_RETRY: Duration = Duration::from_secs(30);

/// Address and password of Floppa Studio's WebSocket server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub address: String,
    pub password: String,
}

/// Reads the link file's text. Only an address on this PC is taken: the file is written by Floppa Studio for
/// this PC only, and a stream key must never go anywhere else because a file said so.
pub fn parse_link(text: &str) -> Option<Target> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let address = v["address"].as_str()?.trim().to_string();
    let password = v["password"].as_str()?.to_string();
    let rest = address.strip_prefix("ws://")?;
    let (host, port) = rest.trim_end_matches('/').rsplit_once(':')?;
    if !(host == "127.0.0.1" || host == "localhost") || port.parse::<u16>().is_err() {
        return None;
    }
    Some(Target { address, password })
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The two folders both apps know. Windows: `%LOCALAPPDATA%` and `%APPDATA%`. Linux: `~/.local/share` and `~/.config`, or what
/// XDG_DATA_HOME and XDG_CONFIG_HOME say (the same rule stands in Floppa Studio, patches/aitum/0002 and patches/obs-websocket/0002).
fn local() -> Option<PathBuf> {
    if cfg!(target_os = "linux") { xdg("XDG_DATA_HOME", ".local/share") } else { env_dir("LOCALAPPDATA") }
}
fn roaming() -> Option<PathBuf> {
    if cfg!(target_os = "linux") { xdg("XDG_CONFIG_HOME", ".config") } else { env_dir("APPDATA") }
}
fn xdg(name: &str, usual: &str) -> Option<PathBuf> {
    env_dir(name).filter(|p| p.is_absolute()).or_else(|| Some(env_dir("HOME")?.join(usual)))
}

/// `%APPDATA%\FloppaStudio\streamchat-link.json`, on Linux `~/.config/FloppaStudio/streamchat-link.json`
fn link_path() -> Option<PathBuf> {
    Some(roaming()?.join("FloppaStudio").join("streamchat-link.json"))
}

/// The link file's content, when Floppa Studio's server is running with a password on this PC.
pub fn read_link() -> Option<Target> {
    let text = std::fs::read_to_string(link_path()?).ok()?;
    parse_link(&text)
}

/// The address and password to use right now: the link file when the link is on and the file is there,
/// otherwise what was typed on the Instagram Live page.
pub fn target(link_on: bool, manual: &Target) -> (Target, bool) {
    match if link_on { read_link() } else { None } {
        Some(t) => (t, true),
        None => (manual.clone(), false),
    }
}

/// Writes this app's path to `%LOCALAPPDATA%\FloppaStreamChat\app-path.txt` (Linux: `~/.local/share/...`), so Floppa Studio can open it.
pub fn write_app_path() {
    #[cfg(any(windows, target_os = "linux"))]
    {
        let (Some(dir), Ok(exe)) = (local().map(|d| d.join("FloppaStreamChat")), std::env::current_exe()) else { return };
        let file = dir.join("app-path.txt");
        let text = exe.to_string_lossy().to_string();
        if std::fs::read_to_string(&file).ok().as_deref() == Some(text.as_str()) {
            return;
        }
        let _ = std::fs::create_dir_all(&dir);
        if let Err(e) = std::fs::write(&file, text) {
            crate::log::log(format!("floppa studio: could not write app-path.txt: {e}"));
        }
    }
}

/// Floppa Studio's `FloppaStudio.exe` on this PC, if it is installed: the path it wrote itself
/// (`%APPDATA%\FloppaStudio\app-path.txt`, for a later Floppa Studio version), then the installer's folder, then the
/// folder of the older install script.
pub fn installed_exe() -> Option<PathBuf> {
    if cfg!(target_os = "linux") {
        return Some(PathBuf::from("/usr/bin/floppa-studio")).filter(|p| p.is_file()); // its package
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = env_dir("APPDATA").map(|d| d.join("FloppaStudio").join("app-path.txt")) {
        if let Ok(t) = std::fs::read_to_string(p) {
            let t = t.trim();
            if !t.is_empty() {
                candidates.push(PathBuf::from(t));
            }
        }
    }
    if let Some(d) = env_dir("LOCALAPPDATA") {
        candidates.push(d.join("Programs").join("FloppaStudio").join("FloppaStudio.exe"));
    }
    if let Some(d) = env_dir("USERPROFILE") {
        candidates.push(d.join("Documents").join("FloppaStudio").join("FloppaStudio.exe"));
    }
    candidates.into_iter().find(|p| p.is_file() && p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("FloppaStudio.exe")))
}

/// Starts Floppa Studio (in its own folder, like its shortcut does).
pub fn open_app(exe: &std::path::Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new(exe);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("Could not start Floppa Studio: {e}"))
}

/// What the link is doing, for the Instagram Live page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// The link is switched off, or there is nothing to connect to.
    Idle = 0,
    /// Floppa Studio offers the link (or an address was typed) but the connection doesn't work right now.
    NotConnected = 1,
    /// Connected through Floppa Studio's link file (no password typed).
    Linked = 2,
    /// Connected with the address and password typed on the Instagram Live page.
    Manual = 3,
}

/// Shared between the window and the link thread.
pub struct Link {
    /// "Connect to Floppa Studio by itself" (Settings, TikTok & Instagram).
    pub on: AtomicBool,
    /// Address and password typed on the Instagram Live page (the fallback).
    pub manual: Mutex<Target>,
    state: AtomicU8,
}

impl Link {
    pub fn new(on: bool, manual: Target) -> Arc<Link> {
        Arc::new(Link { on: AtomicBool::new(on), manual: Mutex::new(manual), state: AtomicU8::new(State::Idle as u8) })
    }

    pub fn state(&self) -> State {
        match self.state.load(Ordering::Relaxed) {
            1 => State::NotConnected,
            2 => State::Linked,
            3 => State::Manual,
            _ => State::Idle,
        }
    }
}

/// One step of the link: who to talk to (if anyone), keep or open the connection, say hello.
struct Runner {
    session: Option<(crate::obsws::Session, Target)>,
    /// The other side answered but doesn't know `streamchat_hello` (older Floppa Studio, or plain OBS): said in
    /// the log once per connection.
    hello_unknown: bool,
    manual_retry_at: Option<Instant>,
    last_error: String,
}

impl Runner {
    fn step(&mut self, link: &Link) -> State {
        if !link.on.load(Ordering::Relaxed) {
            self.drop_session();
            return State::Idle;
        }
        let manual = link.manual.lock().map(|m| m.clone()).unwrap_or(Target { address: String::new(), password: String::new() });
        let (want, from_link) = match read_link() {
            Some(t) => (t, true),
            // the typed address only counts once a password was typed: nobody without Floppa Studio gets polled
            None if !manual.password.is_empty() && !manual.address.trim().is_empty() => (manual, false),
            None => {
                self.drop_session();
                return State::Idle;
            }
        };
        let good = if from_link { State::Linked } else { State::Manual };
        if self.session.as_ref().is_some_and(|(_, t)| *t != want) {
            self.drop_session();
        }
        if self.session.is_none() {
            if !from_link && self.manual_retry_at.is_some_and(|at| Instant::now() < at) {
                return State::NotConnected;
            }
            match crate::obsws::Session::open(&want.address, &want.password) {
                Ok(s) => {
                    crate::log::log(format!("floppa studio: connected ({})", if from_link { "by itself" } else { "typed address" }));
                    self.session = Some((s, want));
                    self.hello_unknown = false;
                    self.manual_retry_at = None;
                    self.last_error.clear();
                }
                Err(e) => {
                    if e != self.last_error {
                        crate::log::log(format!("floppa studio: not connected: {e}"));
                        self.last_error = e;
                    }
                    self.manual_retry_at = Some(Instant::now() + MANUAL_RETRY);
                    return State::NotConnected;
                }
            }
        }
        let answer = match &mut self.session {
            Some((s, _)) => s.call(crate::obsws::AITUM, "streamchat_hello", serde_json::json!({})),
            None => return State::NotConnected,
        };
        match answer {
            Ok(_) => good,
            // an older Floppa Studio (or plain OBS) without the hello: still connected, Go live works; the hello
            // keeps going out (it also notices a closed connection), the log line is written once
            Err(e) if e == crate::obsws::UNKNOWN_REQUEST => {
                if !self.hello_unknown {
                    crate::log::log("floppa studio: connected, but this version has no StreamChat status (needs Floppa Studio 0.5.8)");
                    self.hello_unknown = true;
                }
                good
            }
            Err(e) => {
                crate::log::log(format!("floppa studio: connection lost: {e}"));
                self.session = None;
                State::NotConnected
            }
        }
    }

    fn drop_session(&mut self) {
        if let Some((s, _)) = self.session.take() {
            s.close();
        }
        self.hello_unknown = false;
        self.manual_retry_at = None;
    }
}

/// Starts the link thread. It ends with the app.
pub fn start(link: Arc<Link>, ctx: egui::Context) {
    let spawned = std::thread::Builder::new().name("floppa-studio".into()).spawn(move || {
        let mut runner = Runner { session: None, hello_unknown: false, manual_retry_at: None, last_error: String::new() };
        loop {
            let state = runner.step(&link);
            if link.state.swap(state as u8, Ordering::Relaxed) != state as u8 {
                ctx.request_repaint();
            }
            std::thread::sleep(TICK);
        }
    });
    if let Err(e) = spawned {
        crate::log::log(format!("floppa studio: link thread did not start: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn link_file_only_for_this_pc() {
        let ok = parse_link(r#"{"address":"ws://127.0.0.1:4455","password":"abc","app":"Floppa Studio"}"#).unwrap();
        assert_eq!(ok, Target { address: "ws://127.0.0.1:4455".into(), password: "abc".into() });
        assert!(parse_link(r#"{"address":"ws://localhost:4460/","password":"abc"}"#).is_some());
        // another computer, no port, not JSON
        assert!(parse_link(r#"{"address":"ws://192.168.0.20:4455","password":"abc"}"#).is_none());
        assert!(parse_link(r#"{"address":"ws://example.com:4455","password":"abc"}"#).is_none());
        assert!(parse_link(r#"{"address":"wss://127.0.0.1:4455","password":"abc"}"#).is_none());
        // a server without a password says so with an empty one (Floppa Studio 0.8.7); without the word it is not our file
        assert!(parse_link(r#"{"address":"ws://127.0.0.1:4455","password":""}"#).is_some());
        assert!(parse_link(r#"{"address":"ws://127.0.0.1:4455"}"#).is_none());
        assert!(parse_link(r#"{"address":"ws://127.0.0.1","password":"abc"}"#).is_none());
        assert!(parse_link("").is_none());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn the_same_folders_as_floppa_studio() {
        // (own names, so no other test sees them)
        assert_eq!(xdg("FD_NOT_SET", ".config"), env_dir("HOME").map(|h| h.join(".config")));
        assert!(link_path().unwrap().ends_with("FloppaStudio/streamchat-link.json") && local().unwrap().is_absolute());
    }

    /// A fake Floppa Studio: no password, counts hellos. `known` = it has the `streamchat_hello` request.
    fn fake_studio(known: bool, hellos: Arc<std::sync::atomic::AtomicUsize>) -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (sock, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(sock).unwrap();
            let text = |v: Value| tungstenite::Message::Text(v.to_string().into());
            ws.send(text(json!({"op": 0, "d": {"rpcVersion": 1}}))).unwrap();
            let _ = ws.read().unwrap();
            ws.send(text(json!({"op": 2, "d": {"negotiatedRpcVersion": 1}}))).unwrap();
            while let Ok(m) = ws.read() {
                let Ok(t) = m.into_text() else { break };
                let Ok(req) = serde_json::from_str::<Value>(&t) else { break };
                assert_eq!(req["d"]["requestData"]["requestType"], "streamchat_hello");
                hellos.fetch_add(1, Ordering::Relaxed);
                let answer = if known {
                    json!({"op": 7, "d": {"requestId": req["d"]["requestId"], "requestStatus": {"result": true, "code": 100},
                        "responseData": {"responseData": {"success": true}}}})
                } else {
                    json!({"op": 7, "d": {"requestId": req["d"]["requestId"],
                        "requestStatus": {"result": false, "code": 604, "comment": "No vendor request"}}})
                };
                if ws.send(text(answer)).is_err() {
                    break;
                }
            }
        });
        port
    }

    fn runner() -> Runner {
        Runner { session: None, hello_unknown: false, manual_retry_at: None, last_error: String::new() }
    }

    // These tests use the typed address (no APPDATA in the test run, so no link file is read).

    #[test]
    fn says_hello_on_one_connection() {
        let hellos = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let port = fake_studio(true, hellos.clone());
        let link = Link::new(true, Target { address: format!("ws://127.0.0.1:{port}"), password: "pw".into() });
        let mut r = runner();
        assert_eq!(r.step(&link), State::Manual);
        assert_eq!(r.step(&link), State::Manual);
        assert_eq!(r.step(&link), State::Manual);
        assert_eq!(hellos.load(Ordering::Relaxed), 3);
        // switched off: the connection is closed, nothing more is sent
        link.on.store(false, Ordering::Relaxed);
        assert_eq!(r.step(&link), State::Idle);
        assert!(r.session.is_none());
    }

    #[test]
    fn older_floppa_studio_without_hello_stays_connected() {
        let hellos = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let port = fake_studio(false, hellos.clone());
        let link = Link::new(true, Target { address: format!("ws://127.0.0.1:{port}"), password: "pw".into() });
        let mut r = runner();
        assert_eq!(r.step(&link), State::Manual);
        assert_eq!(r.step(&link), State::Manual);
        assert!(r.hello_unknown && r.session.is_some());
        assert_eq!(hellos.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn nothing_typed_means_nothing_is_tried() {
        let link = Link::new(true, Target { address: crate::obsws::DEFAULT_ADDRESS.into(), password: String::new() });
        let mut r = runner();
        assert_eq!(r.step(&link), State::Idle);
        assert!(r.manual_retry_at.is_none());
    }

    #[test]
    fn unreachable_address_waits_before_the_next_try() {
        // a port nothing listens on
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let link = Link::new(true, Target { address: format!("ws://127.0.0.1:{port}"), password: "pw".into() });
        let mut r = runner();
        assert_eq!(r.step(&link), State::NotConnected);
        assert!(r.manual_retry_at.is_some());
        assert_eq!(r.step(&link), State::NotConnected);
    }
}
