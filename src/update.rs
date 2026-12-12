//! Self-update from floppastreamchat.pages.dev (Cloudflare Pages, served from the repo's updates/ folder).
//! version.json: { "version": "0.2.0", "sha256": "<hex>", "file": "FloppaStreamChat.exe", "notes": "...", "date": "..." }
//! Same system as Floppa Boost: the download is checked against the SHA-256 before it replaces
//! anything, the running exe is renamed (Windows allows that), the new one is put in its place and
//! started, and the old copy is deleted on the next start.
//!
//! A chat app should never restart by itself in the middle of a stream, so updates install
//! automatically only right after the app starts. Later checks (every 30 minutes) only show an
//! "Update now" bar.

use crate::model::Event;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BASE: &str = "https://floppastreamchat.pages.dev";
/// Shown once after the app updated itself.
pub const WHATS_NEW: &str = "The window now draws with DirectX, which fixes white windows and white previews.";

#[derive(Clone, Debug, serde::Deserialize)]
pub struct UpdateInfo {
    pub version: String,
    pub sha256: String,
    pub file: String,
    #[serde(default)]
    pub notes: String,
}

fn parse(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches('v').split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    parse(remote) > parse(local)
}

pub fn check() -> Result<Option<UpdateInfo>, String> {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let v = crate::net::get_json(&format!("{BASE}/version.json?t={t}"), &[])?;
    let info: UpdateInfo = serde_json::from_value(v).map_err(|e| e.to_string())?;
    Ok(if is_newer(&info.version, VERSION) { Some(info) } else { None })
}

/// Background checker: right away, then every 30 minutes.
pub fn start_checker(tx: Sender<Event>, ctx: egui::Context) {
    std::thread::Builder::new()
        .name("update-check".into())
        .spawn(move || {
            cleanup_old();
            let mut first = true;
            loop {
                match check() {
                    Ok(Some(info)) => {
                        let _ = tx.send(Event::UpdateAvailable(info, first));
                        ctx.request_repaint();
                    }
                    Ok(None) => {}
                    Err(e) => crate::log::log(format!("update check failed: {e}")),
                }
                first = false;
                std::thread::sleep(Duration::from_secs(30 * 60));
            }
        })
        .ok();
}

fn exe_path() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| e.to_string())
}

/// Download, verify and swap in the new exe, then restart.
pub fn apply(info: &UpdateInfo) -> Result<(), String> {
    if info.file.contains('/') || info.file.contains('\\') || info.file.contains("..") {
        return Err("bad file name in version.json".into());
    }
    let data = crate::net::get_bytes(&format!("{BASE}/{}", info.file))?;
    let hex: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
    if !hex.eq_ignore_ascii_case(info.sha256.trim()) {
        return Err("download check failed (hash mismatch), nothing was changed".into());
    }
    if data.len() < 1 << 20 || &data[..2] != b"MZ" {
        return Err("download is not a valid exe, nothing was changed".into());
    }
    let exe = exe_path()?;
    let new = exe.with_extension("new.exe");
    let old = exe.with_extension("old.exe");
    std::fs::write(&new, &data).map_err(|e| format!("could not save the update: {e}"))?;
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| format!("could not replace the exe: {e}"))?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("could not replace the exe: {e}"));
    }
    crate::log::log(format!("updated to {}, restarting", info.version));
    if let Err(e) = std::process::Command::new(&exe).arg("--after-update").spawn() {
        crate::log::log(format!("restart after update failed: {e}"));
    }
    std::process::exit(0);
}

/// Remove the previous version left over from the last update.
pub fn cleanup_old() {
    if let Ok(exe) = exe_path() {
        let old = exe.with_extension("old.exe");
        for _ in 0..20 {
            if !old.exists() || std::fs::remove_file(&old).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}
