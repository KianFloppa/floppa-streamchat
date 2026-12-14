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
pub const WHATS_NEW: &str = "The OBS overlay now looks exactly like the app (the open tab, your settings, live). A chat that is not connected says so above the chat, with a button that connects it. The split menu scrolls, and the window keeps its size and place.";

#[derive(Clone, Debug, serde::Deserialize)]
pub struct UpdateInfo {
    pub version: String,
    pub sha256: String,
    pub file: String,
    #[serde(default)]
    pub notes: String,
    /// Linux build (file name + hash); "file"/"sha256" above stay the Windows exe for older versions.
    #[serde(default)]
    pub linux: Option<PlatformFile>,
    /// Android APK: "Update now" opens its download, Android's installer does the rest.
    #[serde(default)]
    pub android: Option<PlatformFile>,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct PlatformFile {
    pub file: String,
    pub sha256: String,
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
    #[allow(unused_mut)]
    let mut info: UpdateInfo = serde_json::from_value(v).map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    {
        // Non-Windows builds update from their own file; no file for this system means no update yet.
        let own = if cfg!(target_os = "android") { info.android.clone() } else { info.linux.clone() };
        let Some(l) = own else { return Ok(None) };
        info.file = l.file;
        info.sha256 = l.sha256;
    }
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
/// Download, check and update right away (used at start and when nothing was prepared).
pub fn apply(info: &UpdateInfo) -> Result<(), String> {
    if cfg!(target_os = "android") {
        // Apps can't replace themselves on Android: open the new APK, Android asks to install it.
        check_name(info)?;
        return crate::platform::open_url(format!("{BASE}/{}", info.file)).map_err(|e| e.to_string());
    }
    prepare(info)?;
    install(info)
}

fn check_name(info: &UpdateInfo) -> Result<(), String> {
    if info.file.contains('/') || info.file.contains('\\') || info.file.contains("..") {
        return Err("bad file name in version.json".into());
    }
    Ok(())
}

fn sha_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Download and check the new version in the background and keep it next to the program,
/// so "Restart now" only has to swap two files.
pub fn prepare(info: &UpdateInfo) -> Result<(), String> {
    check_name(info)?;
    let exe = exe_path()?;
    let (new, _) = side_files(&exe);
    if std::fs::read(&new).is_ok_and(|d| sha_hex(&d).eq_ignore_ascii_case(info.sha256.trim())) {
        return Ok(()); // already downloaded
    }
    let data = crate::net::get_bytes(&format!("{BASE}/{}", info.file))?;
    if !sha_hex(&data).eq_ignore_ascii_case(info.sha256.trim()) {
        return Err("download check failed (hash mismatch), nothing was changed".into());
    }
    let magic: &[u8] = if cfg!(windows) { b"MZ" } else { b"\x7fELF" };
    if data.len() < 1 << 20 || !data.starts_with(magic) {
        return Err("download is not a valid program file, nothing was changed".into());
    }
    std::fs::write(&new, &data).map_err(|e| format!("could not save the update: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755));
    }
    crate::log::log(format!("update {} downloaded and checked", info.version));
    Ok(())
}

/// Swap in the prepared version and restart (a fraction of a second).
pub fn install(info: &UpdateInfo) -> Result<(), String> {
    let exe = exe_path()?;
    let (new, old) = side_files(&exe);
    // Never install a file that doesn't match what version.json promised.
    if !std::fs::read(&new).is_ok_and(|d| sha_hex(&d).eq_ignore_ascii_case(info.sha256.trim())) {
        return Err("the downloaded update is missing or damaged".into());
    }
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| format!("could not replace the program: {e}"))?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("could not replace the program: {e}"));
    }
    crate::log::log(format!("updated to {}, restarting", info.version));
    if let Err(e) = std::process::Command::new(&exe).arg("--after-update").spawn() {
        crate::log::log(format!("restart after update failed: {e}"));
    }
    std::process::exit(0);
}

/// Where the downloaded and the previous version are kept during an update.
fn side_files(exe: &std::path::Path) -> (PathBuf, PathBuf) {
    if cfg!(windows) {
        (exe.with_extension("new.exe"), exe.with_extension("old.exe"))
    } else {
        let s = exe.as_os_str().to_string_lossy();
        (PathBuf::from(format!("{s}.new")), PathBuf::from(format!("{s}.old")))
    }
}

/// Remove the previous version left over from the last update.
pub fn cleanup_old() {
    if let Ok(exe) = exe_path() {
        let (_, old) = side_files(&exe);
        for _ in 0..20 {
            if !old.exists() || std::fs::remove_file(&old).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}
