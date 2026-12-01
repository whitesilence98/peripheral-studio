//! One device tile: painted as a single visual unit rather than a stack of
//! widgets, so hover/selected states cost one rect each per frame.
use egui::{Align2, CornerRadius, FontId, Rect, Response, Sense, TextureHandle, Ui, Vec2};
use peripheral_core::{Device, DeviceKind};
use peripheral_ui::theme::Tokens;

pub const CARD: Vec2 = Vec2::new(230.0, 132.0);
/// Where a photo sits on the card, when the device has one. Same box the type
/// plate occupies, so a card with art and a card without line up.
pub const ART_WELL: Vec2 = Vec2::new(96.0, 44.0);

/// Truncate to `max` chars on a char boundary, never mid-codepoint.
pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn status_color(device: &Device, t: &Tokens) -> egui::Color32 {
    use peripheral_core::Connection;
    match device.connection {
        Connection::Ready => t.ok,
        Connection::Busy => t.warn,
        Connection::Degraded => t.warn,
        Connection::Disconnected => t.danger,
        Connection::Detected => t.text_disabled,
    }
}

fn glyph(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Keyboard => "KBD",
        DeviceKind::Mouse => "MSE",
        DeviceKind::Headset => "AUD",
        DeviceKind::Mousepad => "PAD",
        DeviceKind::Dock => "DCK",
        DeviceKind::Other => "HID",
        DeviceKind::System => "SYS",
    }
}

pub fn show(
    ui: &mut Ui,
    t: &Tokens,
    device: &Device,
    selected: bool,
    art: Option<&TextureHandle>,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(CARD, Sense::click());
    let id = response.id;
    let hovered = response.hovered();
    let focused = ui.memory(|m| m.has_focus(id));

    let fill = if selected {
        t.bg_card_active
    } else if hovered {
        t.bg_card_hover
    } else {
        t.bg_card
    };
    let painter = ui.painter();
    painter.rect_filled(rect, t.radius_card, fill);
    painter.rect_stroke(
        rect,
        t.radius_card,
        (
            1.0,
            if selected || focused {
                t.accent
            } else {
                t.border
            },
        ),
        egui::StrokeKind::Inside,
    );
    if focused && !selected {
        painter.rect_stroke(
            rect.shrink(3.0),
            CornerRadius::same(8),
            (2.0, t.accent),
            egui::StrokeKind::Inside,
        );
    }

    // Type plate, or the device's own photo when we ship one.
    if let Some(tex) = art {
        let well = Rect::from_min_size(rect.min + egui::vec2(14.0, 14.0), ART_WELL);
        // Fit, do not stretch: a wide render keeps its aspect inside the well.
        let size = tex.size_vec2();
        let scale = (ART_WELL.x / size.x).min(ART_WELL.y / size.y);
        let fitted = egui::vec2(size.x * scale, size.y * scale);
        let box_ = Rect::from_center_size(well.center(), fitted);
        ui.painter().image(
            tex.id(),
            box_,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    } else {
        let plate =
            Rect::from_min_size(rect.min + egui::vec2(14.0, 14.0), egui::vec2(38.0, 22.0));
        painter.rect_filled(plate, CornerRadius::same(5), t.bg_app);
        painter.text(
            plate.center(),
            Align2::CENTER_CENTER,
            glyph(device.kind),
            FontId::monospace(10.0),
            t.accent,
        );
    }

    // Status dot + word, top right.
    let dot = rect.right_top() + egui::vec2(-14.0, 25.0);
    let dot_color = status_color(device, t);
    painter.circle_filled(dot, 3.5, dot_color);
    painter.text(
        dot - egui::vec2(8.0, 0.0),
        Align2::RIGHT_CENTER,
        device.connection.to_string(),
        FontId::proportional(10.5),
        dot_color,
    );

    // Name, then ids. With art the well owns the top of the card, so the text
    // drops below it; without art nothing moves.
    let text_top = if art.is_some() { 68.0 } else { 52.0 };
    painter.text(
        rect.min + egui::vec2(14.0, text_top),
        Align2::LEFT_TOP,
        truncate(&device.name, 26),
        FontId::proportional(13.5),
        t.text_primary,
    );
    let ids = match device.hardware {
        Some(hw) => format!("{:04x}:{:04x}", hw.vid, hw.pid),
        None => "no usb ids".to_owned(),
    };
    painter.text(
        rect.min + egui::vec2(14.0, text_top + 22.0),
        Align2::LEFT_TOP,
        ids,
        FontId::monospace(11.0),
        t.text_secondary,
    );

    // Footer: what we can actually do with it.
    let footer = if device.writable {
        "DPI adjustable"
    } else if device.dpi.is_some() {
        "DPI readable"
    } else {
        "read-only"
    };
    painter.text(
        rect.left_bottom() + egui::vec2(14.0, -14.0),
        Align2::LEFT_BOTTOM,
        footer,
        FontId::proportional(11.0),
        if device.writable || device.dpi.is_some() {
            t.text_secondary
        } else {
            t.text_disabled
        },
    );

    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    response.clone().on_hover_text(format!(
        "{}  ·  {}",
        device.name,
        super::source_note(device.source)
    ));

    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            true,
            selected,
            format!("{} ({})", device.name, device.connection),
        )
    });

    response
}

#[cfg(test)]
mod tests {
    use super::truncate;

    #[test]
    fn truncate_is_char_safe() {
        assert_eq!(truncate("VXE Mouse 1K Dongle", 40), "VXE Mouse 1K Dongle");
        assert_eq!(truncate("abcdef", 4), "abc…");
        // 4 CJK chars + a 4-byte emoji: char boundaries, not byte slicing.
        assert_eq!(truncate("键盘设备🎮", 3), "键盘…");
        assert_eq!(truncate("🎮🎮🎮", 2), "🎮…");
    }
}
