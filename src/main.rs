#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Floppa StreamChat: Twitch + YouTube chat in one window, Chatterino style.

mod app;
mod emoji;
mod fonts;
mod images;
mod kick;
mod layout;
mod log;
mod model;
mod net;
mod platform;
mod settings;
mod split;
mod store;
mod twitch;
mod update;
mod tiktok;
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
        .with_title("Floppa StreamChat")
        .with_inner_size(if cfg!(windows) { [460.0, 720.0] } else { settings.window_size.filter(|s| s[0] >= 200.0 && s[1] >= 150.0).unwrap_or([460.0, 720.0]) })
        .with_min_inner_size([260.0, 200.0])
        .with_icon(std::sync::Arc::new(icon()));
    // On Windows the position is restored in pixels after the window exists (see platform::win),
    // and only if that spot is still on a monitor.
    if !cfg!(windows) {
        if let Some(p) = settings.window_pos {
            if p[0] > -10000.0 && p[1] > -10000.0 {
                vp = vp.with_position(p);
            }
        }
    }
    eframe::NativeOptions { viewport: vp, renderer, ..Default::default() }
}

fn main() -> eframe::Result {
    // ring builds cleanly for Windows without extra tools (aws-lc needs cmake + nasm).
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    log::install_panic_hook();
    let settings = settings::Settings::load();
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
    let result = eframe::run_native(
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
