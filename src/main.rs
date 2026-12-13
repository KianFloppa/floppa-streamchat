#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Desktop program: everything lives in the library (src/lib.rs), shared with the Android app.

fn main() -> eframe::Result {
    floppa_streamchat::run_desktop()
}
