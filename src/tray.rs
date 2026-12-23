//! Tray icon (Windows; Linux further down): left click shows the window; right click opens the app's own menu (traymenu.rs, Floppa Studio's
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

    pub fn can_hide() -> bool {
        true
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

/// Linux: the same icon and menu (linuxtray.rs, traymenu_linux.rs). The window is shown and hidden with egui's commands,
/// which only work for an X11 window: lib.rs makes one when the tray is on (`linuxtray::x_server`).
#[cfg(target_os = "linux")]
mod imp {
    use crate::linuxtray::{self, Click};
    use crate::traymenu::Item;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, OnceLock};

    static CTX: OnceLock<egui::Context> = OnceLock::new();
    static QUIT: AtomicBool = AtomicBool::new(false);
    static CHECK: AtomicBool = AtomicBool::new(false);

    pub struct Tray(linuxtray::Tray);

    pub fn create(ctx: egui::Context, _hwnd: isize) -> Option<Tray> {
        let _ = CTX.set(ctx.clone());
        let img = image::load_from_memory(include_bytes!("../assets/icon.png")).ok()?;
        let img = img.resize_exact(64, 64, image::imageops::FilterType::Lanczos3).to_rgba8();
        // without "Get Floppa Studio": that one is for Windows only
        let items = || {
            vec![
                Item { label: "Show Floppa StreamChat".into(), line_above: false },
                Item { label: "Check For Updates".into(), line_above: true },
                Item { label: "Exit".into(), line_above: false },
            ]
        };
        let on = move |c| {
            match c {
                Click::Left | Click::Item(0) => show_window(),
                Click::Item(1) => CHECK.store(true, Ordering::Relaxed),
                Click::Item(_) => {
                    QUIT.store(true, Ordering::Relaxed);
                    show_window();
                }
            }
            ctx.request_repaint();
        };
        linuxtray::start("floppa-streamchat", "Floppa StreamChat", img.into_raw(), 64, 64, Arc::new(items), Arc::new(on)).map(Tray)
    }

    fn send(cmds: Vec<egui::ViewportCommand>) {
        if let Some(c) = CTX.get() {
            for m in cmds {
                c.send_viewport_cmd_to(egui::ViewportId::ROOT, m);
            }
            c.request_repaint_of(egui::ViewportId::ROOT);
        }
    }
    pub fn show_window() {
        send(vec![egui::ViewportCommand::Visible(true), egui::ViewportCommand::Minimized(false), egui::ViewportCommand::Focus]);
    }
    pub fn hide_window() {
        send(vec![egui::ViewportCommand::Visible(false)]);
    }
    /// Closing may only hide the window when it can come back.
    pub fn can_hide() -> bool {
        linuxtray::x_server() && linuxtray::has_place()
    }
    pub fn take_quit() -> bool {
        QUIT.swap(false, Ordering::Relaxed)
    }
    pub fn take_check() -> bool {
        CHECK.swap(false, Ordering::Relaxed)
    }
    impl Tray {
        pub fn set_tooltip(&self, text: &str) {
            self.0.set_tooltip(text);
        }
    }
}

/// Android: no tray; the calls do nothing.
#[cfg(target_os = "android")]
mod imp {
    pub fn can_hide() -> bool {
        false
    }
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
