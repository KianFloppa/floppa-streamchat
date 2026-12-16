//! Windows tray icon: click shows the window; menu with Show, Check for updates, Floppa Studio and Quit.
//! The window is shown and hidden with its own handle (ShowWindow), which works while it's hidden
//! (a hidden window gets no frames, so egui's own viewport commands would wait for the next one).

#[cfg(windows)]
mod imp {
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetForegroundWindow, ShowWindow, SW_HIDE, SW_RESTORE, SW_SHOW};

    static HWND: AtomicIsize = AtomicIsize::new(0);
    static QUIT: AtomicBool = AtomicBool::new(false);
    static CHECK: AtomicBool = AtomicBool::new(false);
    static HIDDEN: AtomicBool = AtomicBool::new(false);

    pub struct Tray {
        _icon: TrayIcon,
    }

    pub fn create(ctx: egui::Context, hwnd: isize) -> Option<Tray> {
        HWND.store(hwnd, Ordering::Relaxed);
        let img = image::load_from_memory(include_bytes!("../assets/icon.png")).ok()?;
        let img = img.resize_exact(32, 32, image::imageops::FilterType::Lanczos3).to_rgba8();
        let icon = tray_icon::Icon::from_rgba(img.into_raw(), 32, 32).ok()?;
        let menu = Menu::new();
        let show = MenuItem::new("Show Floppa StreamChat", true, None);
        let check = MenuItem::new("Check for updates", true, None);
        // Floppa Studio (a separate app): opens it when it is on this PC, otherwise its website
        let studio = MenuItem::new(if crate::studio::installed_exe().is_some() { "Open Floppa Studio" } else { "Get Floppa Studio" }, true, None);
        let quit = MenuItem::new("Quit", true, None);
        menu.append_items(&[&show, &check, &studio, &PredefinedMenuItem::separator(), &quit]).ok()?;
        let (show_id, check_id, studio_id, quit_id) = (show.id().clone(), check.id().clone(), studio.id().clone(), quit.id().clone());
        let c = ctx.clone();
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            if e.id == check_id {
                CHECK.store(true, Ordering::Relaxed);
            } else if e.id == studio_id {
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
            } else if e.id == quit_id {
                QUIT.store(true, Ordering::Relaxed);
            }
            // Check for updates works quietly: the window only comes up when there is an update.
            if e.id == show_id || e.id == quit_id {
                show_window();
            }
            c.request_repaint();
        }));
        let c = ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show_window();
                c.request_repaint();
            }
        }));
        let icon = TrayIconBuilder::new().with_icon(icon).with_tooltip("Floppa StreamChat").with_menu(Box::new(menu)).build().ok()?;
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
