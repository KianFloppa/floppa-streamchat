//! Small log file: %APPDATA%\FloppaStreamChat\log.txt (startup, renderer, updates, errors, crashes).
//! Kept under 512 KB; the older half is dropped when it grows past that.

use std::io::Write;
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());

pub fn path() -> std::path::PathBuf {
    crate::settings::config_dir().join("log.txt")
}

pub fn log(msg: impl AsRef<str>) {
    let _g = LOCK.lock();
    let p = path();
    std::fs::create_dir_all(p.parent().unwrap_or(std::path::Path::new("."))).ok();
    if std::fs::metadata(&p).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
        if let Ok(old) = std::fs::read_to_string(&p) {
            let half = old.len() / 2;
            let cut = old[half..].find('\n').map(|i| half + i + 1).unwrap_or(half);
            std::fs::write(&p, &old[cut..]).ok();
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "{} {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), msg.as_ref());
    }
}

/// Write panics (crashes) to the log, since the app has no console window.
pub fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log(format!("CRASH: {info}"));
        default(info);
    }));
}
