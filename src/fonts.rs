//! Fonts: Segoe UI from Windows (like Chatterino), egui's built-in fonts as fallback,
//! and an Asian font that is only loaded once a message actually needs it.

use egui::{FontData, FontDefinitions, FontFamily};
use std::sync::Arc;

fn font_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if let Some(w) = std::env::var_os("WINDIR") {
        dirs.push(std::path::PathBuf::from(w).join("Fonts"));
    }
    dirs.push("C:\\Windows\\Fonts".into());
    dirs.push("/usr/share/fonts/truetype/dejavu".into());
    dirs.push("/usr/share/fonts/truetype/noto".into());
    dirs.push("/usr/share/fonts/opentype/noto".into());
    dirs
}

fn load(names: &[&str]) -> Option<FontData> {
    for dir in font_dirs() {
        for n in names {
            if let Ok(bytes) = std::fs::read(dir.join(n)) {
                return Some(FontData::from_owned(bytes));
            }
        }
    }
    None
}

pub fn setup(ctx: &egui::Context, cjk: bool) {
    let mut fonts = FontDefinitions::default();
    let defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut regular = Vec::new();
    let mut bold = Vec::new();
    if let Some(f) = load(&["segoeui.ttf", "DejaVuSans.ttf"]) {
        fonts.font_data.insert("ui".into(), Arc::new(f));
        regular.push("ui".to_string());
    }
    if let Some(f) = load(&["segoeuib.ttf", "DejaVuSans-Bold.ttf"]) {
        fonts.font_data.insert("ui-bold".into(), Arc::new(f));
        bold.push("ui-bold".to_string());
    }
    // Symbols and scripts Segoe UI lacks.
    let mut extra = Vec::new();
    if let Some(f) = load(&["seguisym.ttf"]) {
        fonts.font_data.insert("symbols".into(), Arc::new(f));
        extra.push("symbols".to_string());
    }
    if cjk {
        for (key, names) in [
            ("cjk", &["msyh.ttc", "YuGothM.ttc", "NotoSansCJK-Regular.ttc"][..]),
            ("korean", &["malgun.ttf"][..]),
        ] {
            if let Some(f) = load(names) {
                fonts.font_data.insert(key.into(), Arc::new(f));
                extra.push(key.to_string());
            }
        }
    }
    let mut prop = regular.clone();
    prop.extend(defaults.iter().cloned());
    prop.extend(extra.iter().cloned());
    let mut b = bold;
    b.extend(regular);
    b.extend(defaults);
    b.extend(extra);
    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(FontFamily::Name("bold".into()), b);
    ctx.set_fonts(fonts);
}
