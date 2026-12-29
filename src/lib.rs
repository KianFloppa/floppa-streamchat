//! Floppa StreamChat: Twitch, YouTube, Kick and TikTok chat in one window, Chatterino style.
//! The desktop program (src/main.rs) and the Android app (android_main below) share this library.

mod app;
mod emoji;
mod fonts;
mod ig_login;
mod kick_login;
mod images;
mod instagram;
mod connector;
mod kick;
mod layout;
mod log;
mod model;
mod obsws;
mod overlay;
mod net;
mod platform;
mod settings;
mod bot;
mod split;
mod toast;
mod tray;
#[cfg(target_os = "linux")]
mod linuxtray;
#[cfg(target_os = "linux")]
mod traymenu_linux;
mod traymenu;
mod store;
mod studio;
mod twitch;
mod update;
mod tiktok;
#[cfg(windows)]
mod tiktok_page;

mod youtube;


fn icon() -> egui::IconData {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes).map(|i| i.to_rgba8()).ok();
    match img {
        Some(i) => egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() },
        None => egui::IconData::default(),
    }
}

fn options(settings: &settings::Settings, renderer: eframe::Renderer) -> eframe::NativeOptions {
    let mut vp = egui::ViewportBuilder::default()
        .with_title(format!("Floppa StreamChat {}", update::VERSION))
        .with_inner_size(if cfg!(windows) { [460.0, 720.0] } else { settings.window_size.filter(|s| s[0] >= 200.0 && s[1] >= 150.0).unwrap_or([460.0, 720.0]) })
        .with_min_inner_size([260.0, 200.0])
        .with_icon(std::sync::Arc::new(icon()))
        .with_app_id("floppa-streamchat");
    // On Windows the position is restored in pixels after the window exists (see platform::win),
    // and only if that spot is still on a monitor.
    if !cfg!(windows) {
        if let Some(p) = settings.window_pos {
            if p[0] > -10000.0 && p[1] > -10000.0 {
                vp = vp.with_position(p);
            }
        }
    }
    #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
    let mut o = eframe::NativeOptions { viewport: vp, renderer, ..Default::default() };
    // with the tray icon the window has to be able to hide and come back, which Wayland doesn't let it (see tray.rs)
    #[cfg(target_os = "linux")]
    if settings.tray_icon && linuxtray::x_server() {
        o.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            b.with_x11();
        }));
    }
    o
}

/// Desktop entry point (Windows, Linux).
pub fn run_desktop() -> eframe::Result {
    // ring builds cleanly for Windows without extra tools (aws-lc needs cmake + nasm).
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    log::install_panic_hook();
    let settings = settings::Settings::load();
    #[cfg(target_os = "linux")]
    platform::install_desktop_entry();
    log::log(format!(
        "start: version {}, {} {}, renderer setting {}",
        update::VERSION,
        std::env::consts::OS,
        std::env::args().skip(1).collect::<Vec<_>>().join(" "),
        settings.renderer
    ));
    // DirectX 12 / Vulkan (wgpu) by default: OpenGL windows on Windows can stay white or show white
    // previews in Alt+Tab and Task View on some drivers. OpenGL stays as the fallback.
    let first = if settings.renderer == "opengl" { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu };
    let s1 = settings.clone();
    // Linux: the processor draws the window, no graphics driver is loaded (window/)
    #[cfg(target_os = "linux")]
    let run = if settings.renderer == "opengl" { eframe::run_native } else { floppa_window::open };
    #[cfg(not(target_os = "linux"))]
    let run = eframe::run_native;
    let result = run(
        "Floppa StreamChat",
        options(&settings, first),
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, s1)))),
    );
    match result {
        Err(e) if first == eframe::Renderer::Wgpu => {
            log::log(format!("wgpu renderer failed ({e}), starting with OpenGL"));
            eframe::run_native(
                "Floppa StreamChat",
                options(&settings, eframe::Renderer::Glow),
                Box::new(move |cc| Ok(Box::new(app::App::new(cc, settings)))),
            )
        }
        other => {
            if let Err(e) = &other {
                log::log(format!("exit with error: {e}"));
            }
            other
        }
    }
}

/// Android entry point: android-activity starts the app here (NativeActivity).
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    if let Some(dir) = app.internal_data_path() {
        settings::set_data_dir(dir);
    }
    platform::android::init(&app);
    log::install_panic_hook();
    let settings = settings::Settings::load();
    log::log(format!("start: version {}, android", update::VERSION));
    let s1 = settings.clone();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        event_loop_builder: Some(Box::new(move |b| {
            b.with_android_app(app);
        })),
        ..Default::default()
    };
    if let Err(e) = eframe::run_native("Floppa StreamChat", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, s1))))) {
        log::log(format!("exit with error: {e}"));
    }
}
