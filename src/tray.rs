//! Windows tray icon: left click shows the window; right click opens the app's own menu (traymenu.rs, Floppa Studio's
//! look) with Show, Open / Get Floppa Studio, Check For Updates and Exit, in the same order and words as Floppa
//! Studio's tray menu.
//! The window is shown and hidden with its own handle (ShowWindow), which works while it's hidden
//! (a hidden window gets no frames, so egui's own viewport commands would wait for the next one).

#[cfg(windows)]
mod imp {
    use crate::traymenu::Item;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::sync::Arc;
    use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetForegroundWindow, ShowWindow, SW_HIDE, SW_RESTORE, SW_SHOW};

    static HWND: AtomicIsize = AtomicIsize::new(0);
    static QUIT: AtomicBool = AtomicBool::new(false);
    static CHECK: AtomicBool = AtomicBool::new(false);
    static HIDDEN: AtomicBool = AtomicBool::new(false);

    pub struct Tray {
        _icon: TrayIcon,
    }

    fn open_studio() {
        // done right here: a window hidden in the tray gets no frames to do it in
        match crate::studio::installed_exe() {
            Some(exe) => {
                if let Err(e) = crate::studio::open_app(&exe) {
                    crate::log::log(e);
                }
            }
            None => {
                let _ = crate::platform::open_url(crate::studio::SITE);
            }
        }
    }

    fn open_menu(ctx: egui::Context, x: i32, y: i32) {
        let studio = if crate::studio::installed_exe().is_some() { "Open Floppa Studio" } else { "Get Floppa Studio" };
        let items = vec![
            Item { label: "Show Floppa StreamChat".into(), line_above: false },
            Item { label: studio.into(), line_above: false },
            Item { label: "Check For Updates".into(), line_above: true },
            Item { label: "Exit".into(), line_above: false },
        ];
        crate::traymenu::show(
            x,
            y,
            items,
            Arc::new(move |i| {
                match i {
                    0 => show_window(),
                    1 => open_studio(),
                    // works quietly: the corner overlay answers, the window only comes up for an update
                    2 => CHECK.store(true, Ordering::Relaxed),
                    3 => {
                        QUIT.store(true, Ordering::Relaxed);
                        show_window();
                    }
                    _ => {}
                }
                ctx.request_repaint();
            }),
        );
    }

    pub fn create(ctx: egui::Context, hwnd: isize) -> Option<Tray> {
        HWND.store(hwnd, Ordering::Relaxed);
        let img = image::load_from_memory(include_bytes!("../assets/icon.png")).ok()?;
        let img = img.resize_exact(32, 32, image::imageops::FilterType::Lanczos3).to_rgba8();
        let icon = tray_icon::Icon::from_rgba(img.into_raw(), 32, 32).ok()?;
        let c = ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            match e {
                TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => {
                    show_window();
                    c.request_repaint();
                }
                TrayIconEvent::Click { button: MouseButton::Right, button_state: MouseButtonState::Up, position, .. } => {
                    open_menu(c.clone(), position.x as i32, position.y as i32);
                }
                _ => {}
            }
        }));
        let icon = TrayIconBuilder::new().with_icon(icon).with_tooltip("Floppa StreamChat").build().ok()?;
        Some(Tray { _icon: icon })
    }

    pub fn show_window() {
        let h = HWND.load(Ordering::Relaxed);
        if h != 0 {
            HIDDEN.store(false, Ordering::Relaxed);
            unsafe {
                ShowWindow(h as _, SW_SHOW);
                ShowWindow(h as _, SW_RESTORE);
                SetForegroundWindow(h as _);
            }
        }
    }

    pub fn hide_window() {
        let h = HWND.load(Ordering::Relaxed);
        if h != 0 {
            HIDDEN.store(true, Ordering::Relaxed);
            unsafe {
                ShowWindow(h as _, SW_HIDE);
            }
        }
    }

    pub fn take_quit() -> bool {
        QUIT.swap(false, Ordering::Relaxed)
    }

    impl Tray {
        /// Text when hovering the tray icon (e.g. the result of a quiet update check).
        pub fn set_tooltip(&self, text: &str) {
            let _ = self._icon.set_tooltip(Some(text));
        }
    }

    pub fn take_check() -> bool {
        CHECK.swap(false, Ordering::Relaxed)
    }
}

#[cfg(windows)]
pub use imp::*;

/// Other systems: no tray (yet); the calls do nothing.
#[cfg(not(windows))]
mod imp {
    pub struct Tray;
    impl Tray {
        pub fn set_tooltip(&self, _text: &str) {}
    }
    pub fn show_window() {}
    pub fn create(_ctx: egui::Context, _hwnd: isize) -> Option<Tray> {
        None
    }
    pub fn hide_window() {}
    pub fn take_quit() -> bool {
        false
    }
    pub fn take_check() -> bool {
        false
    }
}

#[cfg(not(windows))]
pub use imp::*;
