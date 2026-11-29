//! 48 px title bar. Deliberately only two things: what this is, and how many
//! devices were found. The reference shell's Games / What's new / Help / account
//! chip are omitted because nothing implements them (plan §3: no cosmetic lies).
use egui::{Align, Layout, Ui};
use peripheral_ui::theme::Tokens;

pub const HEIGHT: f32 = 48.0;

pub fn show(ui: &mut Ui, t: &Tokens, count: usize) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0, t.bg_rail);
    ui.painter()
        .hline(rect.x_range(), rect.bottom() - 0.5, (1.0, t.border));

    ui.horizontal_centered(|ui| {
        ui.add_space(2.0);
        let (mark, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(mark, egui::CornerRadius::same(5), t.accent);
        p.rect_filled(
            egui::Rect::from_center_size(mark.center(), egui::vec2(6.0, 6.0)),
            egui::CornerRadius::same(1),
            t.bg_app,
        );
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("Peripheral Studio")
                .color(t.text_primary)
                .strong(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(2.0);
            ui.colored_label(
                t.text_secondary,
                format!("{count} device{}", if count == 1 { "" } else { "s" }),
            );
        });
    });
}
