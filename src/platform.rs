//! Platform helpers: links, notification sound, Windows window placement, Linux menu entry, Android glue.

/// Open a link or file in the system's default app (browser, text editor).
pub fn open_url(target: impl AsRef<std::ffi::OsStr>) -> std::io::Result<()> {
    #[cfg(target_os = "android")]
    {
        android::open_url(&target.as_ref().to_string_lossy())
    }
    #[cfg(not(target_os = "android"))]
    {
        open::that(target)
    }
}


/// Play the Windows "new message" notification sound.
pub fn play_highlight_sound() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
        let name: Vec<u16> = "Notification.IM\0".encode_utf16().collect();
        unsafe {
            PlaySoundW(name.as_ptr(), std::ptr::null_mut(), SND_ALIAS | SND_ASYNC | SND_NODEFAULT);
        }
    }
    #[cfg(target_os = "linux")]
    {
        // The desktop's own notification sound, through whichever player is installed.
        std::thread::spawn(|| {
            let ok = std::process::Command::new("canberra-gtk-play")
                .args(["-i", "message-new-instant"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            if !ok {
                for f in ["/usr/share/sounds/freedesktop/stereo/message-new-instant.oga", "/usr/share/sounds/freedesktop/stereo/message.oga"] {
                    if std::path::Path::new(f).exists() {
                        let _ = std::process::Command::new("paplay").arg(f).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
                        break;
                    }
                }
            }
        });
    }
}

/// Does a game run? FloppaOS' Game Mode writes it down (and keeps it in memory, no disk is touched). Looked up every 4 seconds
/// at most, and only when the window is drawn anyway. Everywhere else: no.
pub fn game_runs() -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::time::{Duration, Instant};
        static LAST: std::sync::Mutex<Option<(Instant, bool)>> = std::sync::Mutex::new(None);
        let Ok(mut last) = LAST.lock() else { return false };
        match *last {
            Some((at, runs)) if at.elapsed() < Duration::from_secs(4) => runs,
            _ => {
                let runs = std::fs::read_to_string("/run/floppaos-gamemode/status").is_ok_and(|t| names_a_game(&t));
                *last = Some((Instant::now(), runs));
                runs
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    false
}

/// {"game":"THE FINALS",...} while one runs, {"game":null,...} otherwise
#[cfg(target_os = "linux")]
fn names_a_game(status: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(status).is_ok_and(|s| s["game"].as_str().is_some_and(|g| !g.is_empty()))
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn reads_game_mode() {
    assert!(names_a_game("{\"game\":\"THE FINALS\",\"since\":1}\n"));
    assert!(!names_a_game("{\"game\":null,\"since\":0}\n") && !names_a_game("") && !names_a_game("{}") && !names_a_game("{\"game\":\"\"}"));
}

/// Linux: add a menu entry and icon for the app (once, or after it moved), so it shows up in the
/// desktop's app launcher like an installed program.
#[cfg(target_os = "linux")]
pub fn install_desktop_entry() {
    let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else { return };
    let Ok(exe) = std::env::current_exe() else { return };
    let data = std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).unwrap_or_else(|| home.join(".local/share"));
    let icon_dir = data.join("icons/hicolor/256x256/apps");
    let icon = icon_dir.join("floppa-streamchat.png");
    let entry = data.join("applications/floppa-streamchat.desktop");
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Floppa StreamChat\nComment=Twitch, YouTube, Kick and TikTok chat in one window\nExec=\"{}\"\nIcon=floppa-streamchat\nTerminal=false\nCategories=Network;Chat;\nStartupWMClass=floppa-streamchat\n",
        exe.display()
    );
    if std::fs::read_to_string(&entry).ok().as_deref() == Some(text.as_str()) {
        return;
    }
    let _ = std::fs::create_dir_all(&icon_dir);
    let _ = std::fs::write(&icon, include_bytes!("../assets/icon.png"));
    if let Some(dir) = entry.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&entry, text);
}

/// Window placement on Windows, in real screen pixels. Positions saved in points break with
/// monitors that use different scaling, which can put the window outside every screen.
#[cfg(windows)]
pub mod win {
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, IsIconic, IsZoomed, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
    };

    pub fn hwnd(frame: &eframe::Frame) -> Option<isize> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match frame.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
            _ => None,
        }
    }

    /// Current window rectangle [x, y, width, height] in pixels, unless minimized or maximized.
    pub fn rect(hwnd: isize) -> Option<[i32; 4]> {
        let h = hwnd as HWND;
        unsafe {
            if IsIconic(h) != 0 || IsZoomed(h) != 0 {
                return None;
            }
            let mut r: RECT = std::mem::zeroed();
            if GetWindowRect(h, &mut r) == 0 {
                return None;
            }
            Some([r.left, r.top, r.right - r.left, r.bottom - r.top])
        }
    }

    /// The whole monitor (the title bar may sit over the taskbar area and still be grabbed).
    fn monitor_area(mon: windows_sys::Win32::Graphics::Gdi::HMONITOR) -> Option<RECT> {
        unsafe {
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(mon, &mut mi) == 0 {
                return None;
            }
            Some(mi.rcMonitor)
        }
    }

    fn work_area(mon: windows_sys::Win32::Graphics::Gdi::HMONITOR) -> Option<RECT> {
        unsafe {
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(mon, &mut mi) == 0 {
                return None;
            }
            Some(mi.rcWork)
        }
    }

    /// True if the window can still be grabbed: a piece of its title bar (at least 100 x 20 pixels) is on a monitor.
    /// Only a window that is really gone (a monitor unplugged, a bad saved place) is moved; one that hangs partly off a
    /// screen edge or sits across two monitors stays where the user put it (Kian 2026-12-14).
    fn usable(r: [i32; 4]) -> bool {
        if r[2] < 200 || r[3] < 150 {
            return false;
        }
        let bar = RECT { left: r[0] + 8, top: r[1], right: r[0] + r[2] - 8, bottom: r[1] + 30 };
        let mon = unsafe { MonitorFromRect(&bar, MONITOR_DEFAULTTONULL) };
        if mon.is_null() {
            return false;
        }
        let Some(m) = monitor_area(mon) else { return false };
        let ix = bar.right.min(m.right) - bar.left.max(m.left);
        let iy = bar.bottom.min(m.bottom) - bar.top.max(m.top);
        ix >= 100 && iy >= 20
    }

    /// Where the window should go at start: the saved place if it is still on a monitor (Some, false), the middle of
    /// the main screen if it isn't (Some, true), or nothing to do on a first start (None).
    pub fn start_place(hwnd: isize, saved: Option<[i32; 4]>) -> Option<([i32; 4], bool)> {
        if let Some(r) = saved.filter(|r| usable(*r)) {
            return Some((r, false));
        }
        let cur = rect(hwnd)?;
        if saved.is_none() && usable(cur) {
            return None; // first start: Windows already placed it well
        }
        Some((centered(cur)?, true))
    }

    /// Puts the window exactly on `r` (screen pixels).
    ///
    /// Moving it onto a monitor with other scaling makes Windows send WM_DPICHANGED, and winit then resizes the window
    /// to keep its size in points: the saved size was lost and the window opened a bit bigger or smaller (and a bit
    /// shifted) on every start. Setting the same rectangle a second time, once the window is on that monitor, keeps
    /// the exact pixels; the app also repeats it for a moment after start (winit can apply its resize later).
    pub fn set_rect(hwnd: isize, r: [i32; 4]) {
        let h = hwnd as HWND;
        for _ in 0..2 {
            unsafe { SetWindowPos(h, std::ptr::null_mut(), r[0], r[1], r[2], r[3], SWP_NOZORDER | SWP_NOACTIVATE) };
        }
    }

    /// True while the left mouse button is held (the user drags or resizes the window: leave it alone).
    pub fn mouse_down() -> bool {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 }
    }

    /// Move the window to the middle of the main screen if it is off every screen.
    pub fn keep_visible(hwnd: isize) -> bool {
        match rect(hwnd) {
            Some(cur) if !usable(cur) => {
                center(hwnd, cur);
                true
            }
            _ => false,
        }
    }

    fn centered(cur: [i32; 4]) -> Option<[i32; 4]> {
        let mon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        let w = work_area(mon)?;
        let (ww, wh) = (w.right - w.left, w.bottom - w.top);
        let width = cur[2].clamp(300, (ww - 40).max(300));
        let height = cur[3].clamp(250, (wh - 40).max(250));
        Some([w.left + (ww - width) / 2, w.top + (wh - height) / 2, width, height])
    }

    fn center(hwnd: isize, cur: [i32; 4]) {
        if let Some(r) = centered(cur) {
            set_rect(hwnd, r);
        }
    }
}

/// Android glue: links open through an ACTION_VIEW intent (JNI), and the app knows its activity.
#[cfg(target_os = "android")]
pub mod android {
    use std::sync::OnceLock;
    use winit::platform::android::activity::AndroidApp;

    static APP: OnceLock<AndroidApp> = OnceLock::new();

    pub fn init(app: &AndroidApp) {
        let _ = APP.set(app.clone());
    }

    pub fn app() -> Option<&'static AndroidApp> {
        APP.get()
    }

    pub fn open_url(url: &str) -> std::io::Result<()> {
        let err = |e: jni::errors::Error| std::io::Error::other(e.to_string());
        let app = APP.get().ok_or_else(|| std::io::Error::other("no activity"))?;
        let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut _) }.map_err(err)?;
        let mut env = vm.attach_current_thread().map_err(err)?;
        let activity = unsafe { jni::objects::JObject::from_raw(app.activity_as_ptr() as jni::sys::jobject) };
        let jurl = env.new_string(url).map_err(err)?;
        let uri = env
            .call_static_method("android/net/Uri", "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[(&jurl).into()])
            .and_then(|v| v.l())
            .map_err(err)?;
        let action = env.new_string("android.intent.action.VIEW").map_err(err)?;
        let intent = env
            .new_object("android/content/Intent", "(Ljava/lang/String;Landroid/net/Uri;)V", &[(&action).into(), (&uri).into()])
            .map_err(err)?;
        // FLAG_ACTIVITY_NEW_TASK
        env.call_method(&intent, "addFlags", "(I)Landroid/content/Intent;", &[0x1000_0000.into()]).map_err(err)?;
        env.call_method(&activity, "startActivity", "(Landroid/content/Intent;)V", &[(&intent).into()]).map_err(err)?;
        std::mem::forget(activity); // owned by android-activity
        Ok(())
    }
}
