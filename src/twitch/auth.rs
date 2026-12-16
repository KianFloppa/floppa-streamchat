//! Twitch login.
//!
//! Two ways:
//! 1. "Log in with Twitch": opens the browser on Twitch's login page. Twitch sends
//!    the token back to a tiny local page at http://localhost:17563 (needs a
//!    Twitch application Client ID, see docs/TWITCH_LOGIN.md).
//! 2. Paste an existing OAuth token. It is validated with Twitch, which also tells
//!    us the matching Client ID.

use crate::model::Event;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

/// Client ID of the official "Floppa StreamChat" Twitch application (dev.twitch.tv, owned by KianFloppa,
/// OAuth redirect http://localhost:17563, client type Public). Client IDs are public, so it can live here.
/// While it's empty, users enter the Client ID of their own Twitch application in Settings.
pub const BUILTIN_CLIENT_ID: &str = "mlrc7ldr84h49lmanwnjdutqdeb5zr";

/// The Client ID to log in with: the user's own if set, otherwise the built-in one.
pub fn client_id(custom: &str) -> Option<String> {
    let c = custom.trim();
    if !c.is_empty() {
        Some(c.to_string())
    } else if !BUILTIN_CLIENT_ID.is_empty() {
        Some(BUILTIN_CLIENT_ID.to_string())
    } else {
        None
    }
}

pub const REDIRECT_PORT: u16 = 17563;
pub const REDIRECT_URI: &str = "http://localhost:17563";
/// Login permissions: chat, your emotes (sub emotes), and the moderator / streamer tools.
pub const SCOPES: &str = "chat:read chat:edit user:read:chat user:read:emotes \
moderator:manage:banned_users moderator:manage:chat_messages moderator:manage:chat_settings \
moderator:manage:announcements moderator:manage:automod moderator:manage:shield_mode moderator:manage:warnings \
moderator:manage:shoutouts moderator:read:suspicious_users moderator:manage:unban_requests moderator:read:followers \
channel:manage:moderators channel:manage:vips channel:manage:raids channel:read:redemptions channel:manage:redemptions \
bits:read channel:read:hype_train";

/// Permissions the account's token doesn't have yet (logged in with an older version).
pub fn missing_scopes(acc: &Account) -> Vec<&'static str> {
    if acc.scopes.is_empty() && acc.client_id.is_empty() {
        return Vec::new(); // pasted token, unknown
    }
    SCOPES.split_whitespace().filter(|s| !acc.scopes.iter().any(|h| h == s)).collect()
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Account {
    pub login: String,
    pub user_id: String,
    pub token: String,
    pub client_id: String,
    /// What the token may do (from Twitch's validate endpoint).
    #[serde(default)]
    pub scopes: Vec<String>,
}

/// Check a token with Twitch and build the account from it.
pub fn validate(token: &str) -> Result<Account, String> {
    let token = token.trim().trim_start_matches("oauth:").to_string();
    if token.is_empty() {
        return Err("Empty token".into());
    }
    let v = crate::net::get_json("https://id.twitch.tv/oauth2/validate", &[("Authorization", &format!("OAuth {token}"))])
        .map_err(|e| if e.contains("401") { "Token is invalid or expired".to_string() } else { e })?;
    Ok(Account {
        login: v["login"].as_str().ok_or("No login in response")?.to_string(),
        user_id: v["user_id"].as_str().unwrap_or_default().to_string(),
        client_id: v["client_id"].as_str().unwrap_or_default().to_string(),
        scopes: v["scopes"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect(),
        token,
    })
}

const PAGE: &str = r#"<!doctype html><html><head><meta charset="utf-8"><title>Floppa StreamChat</title>
<style>body{background:#121212;color:#e0e0e0;font-family:Segoe UI,sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0}
div{text-align:center}h1{font-weight:600;font-size:22px}p{color:#999}</style></head><body><div><h1 id="t">Logging in...</h1><p id="p"></p></div>
<script>
const h=new URLSearchParams(location.hash.slice(1)), q=new URLSearchParams(location.search);
const tok=h.get('access_token');
if(tok){fetch('/token?access_token='+encodeURIComponent(tok)).then(()=>{document.getElementById('t').textContent='Logged in';document.getElementById('p').textContent='You can close this tab and go back to Floppa StreamChat.'})}
else{document.getElementById('t').textContent='Login failed';document.getElementById('p').textContent=q.get('error_description')||'No token received.';fetch('/token?error=1')}
</script></body></html>"#;

/// Open the browser for login and wait (in a background thread) for the token.
pub fn start_browser_login(client_id: String, tx: Sender<Event>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let result = browser_login(&client_id);
        let _ = tx.send(Event::Login(result));
        ctx.request_repaint();
    });
}

fn browser_login(client_id: &str) -> Result<Account, String> {
    let listener = TcpListener::bind(("127.0.0.1", REDIRECT_PORT))
        .map_err(|e| format!("Port {REDIRECT_PORT} is busy ({e}). Close other login windows and try again."))?;
    listener.set_nonblocking(true).ok();
    let url = format!(
        "https://id.twitch.tv/oauth2/authorize?response_type=token&client_id={}&redirect_uri={}&scope={}&force_verify=true",
        crate::net::urlenc(client_id),
        crate::net::urlenc(REDIRECT_URI),
        crate::net::urlenc(SCOPES)
    );
    crate::platform::open_url(&url).map_err(|e| format!("Could not open the browser: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(300);
    while Instant::now() < deadline {
        let (mut stream, _) = match listener.accept() {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        stream.set_nonblocking(false).ok();
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).ok();
        let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
        if let Some(query) = path.strip_prefix("/token?") {
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
            if query.starts_with("error") {
                return Err("Login was cancelled".into());
            }
            let token = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("access_token="))
                .ok_or("No token received")?;
            return validate(token);
        }
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            PAGE.len(),
            PAGE
        );
        let _ = stream.write_all(resp.as_bytes());
    }
    Err("Login timed out".into())
}
