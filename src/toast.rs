//! Corner overlay for update checks (same look and sounds as Floppa Studio's): a small native popup at the bottom
//! right of the screen the mouse is on. It never takes the focus or brings the app to the front, plays a Windows
//! notification sound, fades out after a few seconds and closes on a click. It has its own window and thread, so it
//! also shows while the app is hidden in the tray (a hidden egui window gets no frames). Other systems: sound-less
//! no-op (the in-chat toast still shows there).

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    UpToDate,
    Update,
    Failed,
}

/// Just the sound (an update keeps the app's own update bar).
pub fn sound(kind: Kind) {
    #[cfg(windows)]
    imp::sound(kind);
    #[cfg(not(windows))]
    let _ = kind;
}

/// The overlay with its sound.
pub fn show(title: &str, text: &str, kind: Kind) {
    #[cfg(windows)]
    imp::show(title.to_string(), text.to_string(), kind);
    // Linux: a normal desktop notification (the answer to "Check For Updates" in the tray menu)
    #[cfg(target_os = "linux")]
    {
        let _ = kind;
        let _ = std::process::Command::new("notify-send").args(["-a", "Floppa StreamChat", "-i", "floppa-streamchat", title, text]).status();
    }
    #[cfg(target_os = "android")]
    let _ = (title, text, kind);
}

#[cfg(windows)]
#[allow(unsafe_op_in_unsafe_fn)] // a small Win32 window: every call in these functions is a plain Win32 call
mod imp {
    use super::Kind;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    /// The overlay that is showing (a new one closes it).
    static CURRENT: AtomicIsize = AtomicIsize::new(0);

    const LIFETIME_TIMER: usize = 1;
    const FADE_TIMER: usize = 2;
    const W: i32 = 360;
    const H: i32 = 84;

    struct Data {
        title: Vec<u16>,
        text: Vec<u16>,
        accent: u32,
        alpha: u8,
        dpi: u32,
        icon: HICON,
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn rgb(r: u8, g: u8, b: u8) -> u32 {
        r as u32 | (g as u32) << 8 | (b as u32) << 16
    }

    pub fn sound(kind: Kind) {
        let name = match kind {
            Kind::Update => "Notification.Reminder",
            Kind::Failed => "SystemExclamation",
            Kind::UpToDate => "Notification.Default",
        };
        let w = wide(name);
        unsafe {
            PlaySoundW(w.as_ptr(), std::ptr::null_mut(), SND_ALIAS | SND_ASYNC | SND_NODEFAULT);
        }
    }

    pub fn show(title: String, text: String, kind: Kind) {
        let old = CURRENT.swap(0, Ordering::Relaxed);
        if old != 0 {
            unsafe {
                PostMessageW(old as HWND, WM_CLOSE, 0, 0);
            }
        }
        sound(kind);
        let _ = std::thread::Builder::new().name("update-overlay".into()).spawn(move || unsafe { run(title, text, kind) });
    }

    unsafe fn run(title: String, text: String, kind: Kind) {
        let hinst = GetModuleHandleW(std::ptr::null());
        let class = wide("FloppaStreamChatOverlay");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc_),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        RegisterClassW(&wc); // fails harmlessly when already registered
        let accent = match kind {
            Kind::Update => rgb(0x3d, 0xdc, 0x84),
            Kind::Failed => rgb(0xf0, 0xa0, 0x20),
            Kind::UpToDate => rgb(0x5a, 0x9b, 0xff),
        };
        // the app's own icon (resource 1 in the exe)
        let icon = LoadImageW(hinst, 1 as _, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE | LR_SHARED) as HICON;
        let data = Box::into_raw(Box::new(Data { title: wide(&title), text: wide(&text), accent, alpha: 0, dpi: 96, icon }));
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            0,
            0,
            W,
            H,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            data as _,
        );
        if hwnd.is_null() {
            drop(Box::from_raw(data));
            return;
        }
        CURRENT.store(hwnd as isize, Ordering::Relaxed);
        // bottom right of the screen the mouse is on, above the taskbar, in that screen's scale
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        let area = mi.rcWork;
        SetWindowPos(hwnd, std::ptr::null_mut(), area.left, area.top, W, H, SWP_NOACTIVATE | SWP_NOZORDER);
        let dpi = GetDpiForWindow(hwnd).max(96);
        (*data).dpi = dpi;
        let s = |v: i32| v * dpi as i32 / 96;
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            area.right - s(W) - s(16),
            area.bottom - s(H) - s(16),
            s(W),
            s(H),
            SWP_NOACTIVATE,
        );
        SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(hwnd, FADE_TIMER, 15, None); // fade in
        SetTimer(hwnd, LIFETIME_TIMER, if kind == Kind::Update { 15000 } else { 5000 }, None);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    unsafe fn data(hwnd: HWND) -> *mut Data {
        GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Data
    }

    unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_NCCREATE => {
                let cs = lp as *const CREATESTRUCTW;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*cs).lpCreateParams as isize);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            // a click never activates it: the game or the app keeps the focus
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                start_fade_out(hwnd);
                0
            }
            WM_TIMER => {
                let d = data(hwnd);
                if d.is_null() {
                    return 0;
                }
                if wp == LIFETIME_TIMER {
                    KillTimer(hwnd, LIFETIME_TIMER);
                    start_fade_out(hwnd);
                } else if wp == FADE_TIMER {
                    let fading_out = GetPropW(hwnd, wide("out").as_ptr()) as usize == 1;
                    if fading_out {
                        (*d).alpha = (*d).alpha.saturating_sub(24);
                        if (*d).alpha == 0 {
                            DestroyWindow(hwnd);
                            return 0;
                        }
                    } else {
                        (*d).alpha = (*d).alpha.saturating_add(36);
                        if (*d).alpha == 255 {
                            KillTimer(hwnd, FADE_TIMER);
                        }
                    }
                    SetLayeredWindowAttributes(hwnd, 0, (*d).alpha, LWA_ALPHA);
                }
                0
            }
            WM_PAINT => {
                paint(hwnd);
                0
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                let d = data(hwnd);
                if !d.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(d));
                }
                RemovePropW(hwnd, wide("out").as_ptr());
                let _ = CURRENT.compare_exchange(hwnd as isize, 0, Ordering::Relaxed, Ordering::Relaxed);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }

    unsafe fn start_fade_out(hwnd: HWND) {
        SetPropW(hwnd, wide("out").as_ptr(), 1 as _);
        SetTimer(hwnd, FADE_TIMER, 15, None);
    }

    unsafe fn paint(hwnd: HWND) {
        let d = data(hwnd);
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        if !d.is_null() {
            let s = |v: i32| v * (*d).dpi as i32 / 96;
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            // true black, a thin line around, the color bar on the left (Floppa Studio's OLED look)
            let black = CreateSolidBrush(0);
            FillRect(dc, &rc, black);
            DeleteObject(black as _);
            let line = CreateSolidBrush(rgb(0x2a, 0x2a, 0x2a));
            FrameRect(dc, &rc, line);
            DeleteObject(line as _);
            let bar = CreateSolidBrush((*d).accent);
            let br = RECT { left: 0, top: 0, right: s(4), bottom: rc.bottom };
            FillRect(dc, &br, bar);
            DeleteObject(bar as _);
            if !(*d).icon.is_null() {
                DrawIconEx(dc, s(16), s(14), (*d).icon, s(36), s(36), 0, std::ptr::null_mut(), DI_NORMAL);
            }
            SetBkMode(dc, TRANSPARENT as _);
            SetTextColor(dc, rgb(0xe6, 0xe6, 0xe6));
            let face = wide("Segoe UI");
            let bold = CreateFontW(-s(15), 0, 0, 0, FW_BOLD as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, face.as_ptr());
            let normal = CreateFontW(-s(13), 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, face.as_ptr());
            let old = SelectObject(dc, bold as _);
            let mut tr = RECT { left: s(64), top: s(14), right: rc.right - s(14), bottom: s(36) };
            DrawTextW(dc, (*d).title.as_ptr(), -1, &mut tr, DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
            SelectObject(dc, normal as _);
            let mut br2 = RECT { left: s(64), top: s(38), right: rc.right - s(14), bottom: rc.bottom - s(8) };
            DrawTextW(dc, (*d).text.as_ptr(), -1, &mut br2, DT_WORDBREAK | DT_END_ELLIPSIS | DT_NOPREFIX);
            SelectObject(dc, old);
            DeleteObject(bold as _);
            DeleteObject(normal as _);
        }
        EndPaint(hwnd, &ps);
    }
}
