//! Desktop client: presentation + unsaved edits only. Never talks to HID (plan §5).
//! Closing this window does not stop the runtime — that is a separate process.
#![cfg_attr(not(test), windows_subsystem = "windows")]

use peripheral_desktop::app;

const TITLE: &str = "Peripheral Studio";

fn main() -> eframe::Result<()> {
    eframe::run_native(
        TITLE,
        eframe::NativeOptions {
            viewport: eframe::egui::ViewportBuilder::default()
                // `run_native`'s first argument is only a default; without an
                // explicit title eframe leaves the Win32 caption empty.
                .with_title(TITLE)
                .with_inner_size([1080.0, 680.0])
                .with_min_inner_size([860.0, 520.0])
                .with_app_id("peripheral-studio"),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(app::App::new(cc.egui_ctx.clone())))),
    )
}
