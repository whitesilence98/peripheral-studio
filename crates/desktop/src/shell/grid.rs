//! Wrapping card grid + empty state. The empty state is the first screen most
//! users see, so it explains what to do instead of showing a blank panel.
use egui::{Align2, CornerRadius, FontId, Rect, Sense, Ui, Vec2};
use peripheral_core::{Device, DeviceId};
use peripheral_ui::theme::Tokens;

use super::{Action, device_card};

pub fn show(
    ui: &mut Ui,
    t: &Tokens,
    devices: &[Device],
    selected: Option<DeviceId>,
    actions: &mut Vec<Action>,
    connected: bool,
    mut art: Option<&mut crate::shell::art::Art>,
) {
    if devices.is_empty() {
        if empty_state(ui, t, connected) {
            actions.push(Action::Refresh);
        }
        return;
    }

    ui.colored_label(
        t.text_secondary,
        "Pick a device to adjust its onboard settings.",
    );
    ui.add_space(10.0);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(t.gap, t.gap);
        for device in devices {
            let response = device_card::show(
                ui,
                t,
                device,
                selected == Some(device.id),
                art.as_deref_mut()
                    .and_then(|art| device.hardware.and_then(|hw| art.texture(ui.ctx(), hw))),
            );
            if response.clicked() {
                actions.push(Action::Select(device.id));
            }
        }
        if add_tile(ui, t) {
            actions.push(Action::Refresh);
        }
    });
}

fn add_tile(ui: &mut Ui, t: &Tokens) -> bool {
    let (rect, response) = ui.allocate_exact_size(device_card::CARD, Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        t.radius_card,
        if hovered { t.bg_card_hover } else { t.bg_card },
    );
    painter.rect_stroke(
        rect,
        t.radius_card,
        (1.0, t.border),
        egui::StrokeKind::Inside,
    );
    // Corner ticks read as "this is a slot, not a device".
    let c = 12.0;
    for (corner, sign) in [
        (rect.left_top(), Vec2::new(1.0, 1.0)),
        (rect.right_top(), Vec2::new(-1.0, 1.0)),
        (rect.left_bottom(), Vec2::new(1.0, -1.0)),
        (rect.right_bottom(), Vec2::new(-1.0, -1.0)),
    ] {
        let o = corner + egui::vec2(10.0 * sign.x, 10.0 * sign.y);
        painter.line_segment([o, o + egui::vec2(c * sign.x, 0.0)], (1.0, t.border));
        painter.line_segment([o, o + egui::vec2(0.0, c * sign.y)], (1.0, t.border));
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "+  Scan for devices",
        FontId::proportional(13.0),
        if hovered { t.accent } else { t.text_secondary },
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Scan for devices")
    });
    response.clicked()
}

fn empty_state(ui: &mut Ui, t: &Tokens, connected: bool) -> bool {
    let mut rescan = false;
    let rect = Rect::from_center_size(ui.max_rect().center(), Vec2::new(360.0, 150.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.vertical_centered(|ui| {
        ui.add_space(10.0);
        // An empty list has two very different causes, and saying the wrong one
        // sends the user plugging devices in when the runtime is simply down.
        let (title, body) = if connected {
            (
                "No HID devices found",
                "Plug a keyboard or mouse in; it appears within a couple of seconds.",
            )
        } else {
            (
                "Runtime not connected",
                "The background runtime that scans HID devices is not running.\nStart it with .\\run.ps1, then press Scan now.",
            )
        };
        ui.colored_label(t.text_primary, egui::RichText::new(title).size(16.0));
        ui.add_space(6.0);
        ui.colored_label(t.text_secondary, body);
        ui.add_space(12.0);
        if ui
            .add(
                egui::Button::new("Scan now")
                    .corner_radius(CornerRadius::same(6))
                    .min_size(Vec2::new(110.0, 28.0)),
            )
            .clicked()
        {
            rescan = true;
        }
        ui.add_space(2.0);
        ui.colored_label(t.text_disabled, "No adapter is guessed: unnamed devices stay read-only.");
    });
    rescan
}
