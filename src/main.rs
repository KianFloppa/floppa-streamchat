#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Floppa StreamChat: Twitch + YouTube chat in one window, Chatterino style.

mod app;
mod emoji;
mod fonts;
mod images;
mod layout;
mod model;
mod net;
mod platform;
mod settings;
mod split;
mod store;
mod twitch;
mod update;
mod youtube;

fn icon() -> egui::IconData {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes).map(|i| i.to_rgba8()).ok();
    match img {
        Some(i) => egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() },
        None => egui::IconData::default(),
    }
}

fn main() -> eframe::Result {
    // ring builds cleanly for Windows without extra tools (aws-lc needs cmake + nasm).
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let settings = settings::Settings::load();
    let mut vp = egui::ViewportBuilder::default()
        .with_title("Floppa StreamChat")
        .with_inner_size(settings.window_size.unwrap_or([460.0, 720.0]))
        .with_min_inner_size([260.0, 200.0])
        .with_icon(std::sync::Arc::new(icon()));
    if let Some(p) = settings.window_pos {
        if p[0] > -10000.0 && p[1] > -10000.0 {
            vp = vp.with_position(p);
        }
    }
    let options = eframe::NativeOptions { viewport: vp, ..Default::default() };
    eframe::run_native("Floppa StreamChat", options, Box::new(|cc| Ok(Box::new(app::App::new(cc, settings)))))
}
