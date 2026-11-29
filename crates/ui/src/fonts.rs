//! System font loading. Windows ships Segoe UI and Consolas; bundling them
//! would add ~1.4 MB to the binary for no visible gain.
//!
//! Falls back to egui's built-in fonts when the files are missing, so the app
//! still runs on a stripped install and under test harnesses.
use std::sync::Arc;

use egui::{Context, FontData, FontDefinitions, FontFamily};

const PROPORTIONAL: &str = "segoeui.ttf";
const MONOSPACE: &str = "consola.ttf";

fn font_dir() -> std::path::PathBuf {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_owned());
    std::path::Path::new(&root).join("Fonts")
}

/// Returns `true` when at least the proportional face was loaded.
pub fn install(ctx: &Context) -> bool {
    let dir = font_dir();
    let mut defs = FontDefinitions::default();
    let mut loaded_ui = false;

    if let Ok(bytes) = std::fs::read(dir.join(PROPORTIONAL)) {
        defs.font_data
            .insert("ui".to_owned(), Arc::new(FontData::from_owned(bytes)));
        // Prepend so our face wins, keeping egui's font as the fallback for
        // glyphs Segoe UI lacks (emoji, some symbols).
        if let Some(family) = defs.families.get_mut(&FontFamily::Proportional) {
            family.insert(0, "ui".to_owned());
        }
        loaded_ui = true;
    }

    if let Ok(bytes) = std::fs::read(dir.join(MONOSPACE)) {
        defs.font_data
            .insert("ui-mono".to_owned(), Arc::new(FontData::from_owned(bytes)));
        if let Some(family) = defs.families.get_mut(&FontFamily::Monospace) {
            family.insert(0, "ui-mono".to_owned());
        }
    }

    ctx.set_fonts(defs);
    loaded_ui
}
