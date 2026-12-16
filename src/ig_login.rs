//! "Log in with Instagram" (docs/INSTAGRAM.md): the easy way to get the comments token, instead of making an own Meta
//! app and pasting a token.
//!
//! The app makes a random `state` and opens Meta's login (Facebook Login for Business with the configuration
//! "StreamChat comments") for Floppa StreamChat's Meta app. Meta sends the browser to
//! floppastreamchat.pages.dev/api/ig/callback. That function swaps the one-time code for a token with the app secret
//! (which only it knows), finds the Facebook Page linked to the Instagram account and keeps that Page's token (it
//! doesn't expire) 10 minutes under the state. This module asks /api/ig/pickup every 2 seconds for up to 10 minutes
//! and takes the token once. The token then lives in settings.json like a pasted one; instagram.rs sees from its
//! kind which Meta host to ask.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Floppa StreamChat's Meta app ("Floppa StreamChat", business portfolio KianFloppa). Empty = the button stays hidden.
pub const APP_ID: &str = "1966011194812478";
/// Its Facebook Login for Business configuration "StreamChat comments" (user token; instagram_basic,
/// instagram_manage_comments, pages_show_list, pages_read_engagement, business_management).
const CONFIG_ID: &str = "2150303895601162";
const REDIRECT: &str = "https://floppastreamchat.pages.dev/api/ig/callback";
const PICKUP: &str = "https://floppastreamchat.pages.dev/api/ig/pickup";

#[derive(Clone, Default)]
pub enum Login {
    #[default]
    Idle,
    /// the browser is open, waiting for the login there
    Waiting,
    /// done: the token (handed to the settings by the app once)
    Done(String),
    Failed(String),
}

pub fn available() -> bool {
    !APP_ID.is_empty()
}

fn new_state() -> Option<String> {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).ok()?;
    Some(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Opens the login in the browser and waits for the token in the background
pub fn start(slot: Arc<Mutex<Login>>, ctx: egui::Context) {
    let Some(state) = new_state() else {
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Login::Failed("No random number from the system".into());
        return;
    };
    let url = format!(
        "https://www.facebook.com/dialog/oauth?client_id={APP_ID}&redirect_uri={}&response_type=code&config_id={CONFIG_ID}&state={state}",
        urlencode(REDIRECT)
    );
    if let Err(e) = crate::platform::open_url(&url) {
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Login::Failed(format!("Could not open the browser ({e})"));
        return;
    }
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Login::Waiting;
    std::thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(600);
        while Instant::now() < until {
            std::thread::sleep(Duration::from_secs(2));
            // the user pressed the button again or gave up: a newer login replaced this one
            if !matches!(*slot.lock().unwrap_or_else(|e| e.into_inner()), Login::Waiting) {
                return;
            }
            let Ok(mut r) = crate::net::agent().get(&format!("{PICKUP}?state={state}")).call() else { continue };
            if r.status() != 200 {
                continue;
            }
            let v: serde_json::Value = match r.body_mut().read_json() {
                Ok(v) => v,
                Err(_) => continue,
            };
            if let Some(e) = v["error"].as_str().filter(|e| !e.is_empty()) {
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Login::Failed(e.to_string());
                ctx.request_repaint();
                return;
            }
            if let Some(t) = v["token"].as_str().filter(|t| !t.is_empty()) {
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Login::Done(t.to_string());
                ctx.request_repaint();
                return;
            }
        }
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Login::Failed("The Instagram login took longer than 10 minutes. Try again.".into());
        ctx.request_repaint();
    });
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}
