//! Small Windows-only helpers.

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

    /// True if a good part of the window, including its title bar, is on a monitor.
    fn usable(r: [i32; 4]) -> bool {
        if r[2] < 200 || r[3] < 150 {
            return false;
        }
        let rc = RECT { left: r[0], top: r[1], right: r[0] + r[2], bottom: r[1] + r[3] };
        let mon = unsafe { MonitorFromRect(&rc, MONITOR_DEFAULTTONULL) };
        if mon.is_null() {
            return false;
        }
        let Some(w) = work_area(mon) else { return false };
        let ix = (rc.right.min(w.right) - rc.left.max(w.left)).max(0) as i64;
        let iy = (rc.bottom.min(w.bottom) - rc.top.max(w.top)).max(0) as i64;
        let title_visible = rc.top >= w.top - 8 && rc.top < w.bottom - 30 && ix >= 120;
        title_visible && ix * iy * 10 >= (r[2] as i64) * (r[3] as i64) * 4
    }

    /// Put the window where it was last time, or centre it on the main screen at its default
    /// size if that place is not (fully enough) on any monitor any more.
    /// Returns true if it had to be centred.
    pub fn place(hwnd: isize, saved: Option<[i32; 4]>) -> bool {
        let h = hwnd as HWND;
        if let Some(r) = saved.filter(|r| usable(*r)) {
            unsafe { SetWindowPos(h, std::ptr::null_mut(), r[0], r[1], r[2], r[3], SWP_NOZORDER | SWP_NOACTIVATE) };
            return false;
        }
        let Some(cur) = rect(hwnd) else { return false };
        if saved.is_none() && usable(cur) {
            return false; // first start: Windows already placed it well
        }
        center(hwnd, cur);
        true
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

    fn center(hwnd: isize, cur: [i32; 4]) {
        let mon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        let Some(w) = work_area(mon) else { return };
        let (ww, wh) = (w.right - w.left, w.bottom - w.top);
        let width = cur[2].clamp(300, ww - 40);
        let height = cur[3].clamp(250, wh - 40);
        let x = w.left + (ww - width) / 2;
        let y = w.top + (wh - height) / 2;
        unsafe { SetWindowPos(hwnd as HWND, std::ptr::null_mut(), x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE) };
    }
}
