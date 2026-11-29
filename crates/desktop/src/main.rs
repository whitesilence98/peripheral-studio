//! Desktop client: presentation + unsaved edits only. Never talks to HID (plan §5).
//! Closing this window does not stop the runtime — that is a separate process.
mod app;
mod ipc;

fn main() -> eframe::Result<()> {
    eframe::run_native(
        "Peripheral Studio",
        eframe::NativeOptions {
            viewport: eframe::egui::ViewportBuilder::default()
                .with_inner_size([760.0, 500.0])
                .with_min_inner_size([520.0, 360.0]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(app::App::new(cc.egui_ctx.clone())))),
    )
}
