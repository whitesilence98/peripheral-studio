//! Detail pane for one device: what the device reports, and the one control we
//! could write. That control stays disabled with a visible reason until a
//! verified write frame exists — a disabled control that explains itself is
//! honest; a working-looking control that silently fails is not (plan §3, §7).
use egui::{CornerRadius, Frame, Margin, RichText, Ui};
use peripheral_core::{Device, Revision, SettingField};
use peripheral_ui::theme::Tokens;

use super::Action;

pub fn show(
    ui: &mut Ui,
    t: &Tokens,
    device: &Device,
    revision: Revision,
    art: Option<&egui::TextureHandle>,
) -> Option<Action> {
    let mut action = None;

    ui.horizontal(|ui| {
        if ui
            .add(egui::Button::new("‹  All devices").frame(false))
            .clicked()
        {
            action = Some(Action::Close);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Rescan").clicked() {
                action = Some(Action::Refresh);
            }
            ui.colored_label(t.text_disabled, format!("revision {revision}"));
        });
    });

    ui.add_space(6.0);
    ui.colored_label(
        t.text_primary,
        RichText::new(&device.name).size(20.0).strong(),
    );
    ui.add_space(2.0);
    ui.colored_label(
        t.text_secondary,
        format!(
            "{}  ·  {}  ·  {}",
            kind_label(device.kind),
            device.connection,
            super::source_note(device.source)
        ),
    );

    if let Some(hw) = device.hardware {
        ui.colored_label(
            t.text_disabled,
            RichText::new(format!("usb {:04x}:{:04x}", hw.vid, hw.pid)).monospace(),
        );
    }

    if let Some(tex) = art {
        ui.add_space(12.0);
        ui.add(
            egui::Image::new(tex)
                .max_width(260.0)
                .corner_radius(CornerRadius::same(10))
                .maintain_aspect_ratio(true),
        );
    }

    ui.add_space(14.0);

    if !device.readings.is_empty() {
        section(ui, t, "Reported by the device");
        for reading in &device.readings {
            Frame::new()
                .fill(t.bg_card)
                .stroke((1.0, t.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.colored_label(t.text_secondary, &reading.label);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.colored_label(
                                t.text_primary,
                                RichText::new(&reading.value).monospace(),
                            );
                        });
                    });
                });
            ui.add_space(4.0);
        }
        ui.add_space(8.0);
    }

    section(ui, t, "Onboard settings");

    let Some(cap) = device.dpi else {
        ui.colored_label(
            t.text_disabled,
            "No supported settings for this device. Showing reported values only.",
        );
        return action;
    };

    // A slider is the right shape either way: it shows the reported value in
    // context of the device's real range. It is enabled only when an adapter can
    // actually write this device (`writable`), so a control that looks live
    // always is live.
    let mut value = cap.current;
    let response = ui.add_enabled_ui(device.writable, |ui| {
        ui.add(
            egui::Slider::new(&mut value, cap.min..=cap.max)
                .step_by(cap.step.max(1) as f64)
                .clamping(egui::SliderClamping::Always)
                .text("DPI"),
        )
    });
    // `drag_stopped` = the user let go. Committing mid-drag would send a write
    // per pixel moved, and each write costs a full HID round trip.
    if device.writable
        && response.inner.drag_stopped()
        && value != cap.current
    {
        action = Some(Action::Set(device.id, SettingField::Dpi, cap.clamp(value)));
    }
    ui.colored_label(
        t.text_disabled,
        if device.writable {
            format!("{}–{} step {}", cap.min, cap.max, cap.step)
        } else {
            format!(
                "{}–{} step {}  ·  read-only: the write frame has not been verified on this device",
                cap.min, cap.max, cap.step
            )
        },
    );

    action
}

fn kind_label(kind: peripheral_core::DeviceKind) -> &'static str {
    use peripheral_core::DeviceKind;
    match kind {
        DeviceKind::Keyboard => "keyboard",
        DeviceKind::Mouse => "mouse",
        DeviceKind::Headset => "headset",
        DeviceKind::Mousepad => "mousepad",
        DeviceKind::Dock => "dock",
        DeviceKind::Other => "other HID",
        DeviceKind::System => "system component",
    }
}

fn section(ui: &mut Ui, t: &Tokens, title: &str) {
    ui.colored_label(t.text_disabled, title.to_uppercase());
    ui.add_space(6.0);
}
