//! Category rail. Only categories with real devices appear, so the rail can
//! never advertise support we do not have (plan §3).
use egui::{Align2, CornerRadius, FontId, Rect, Sense, Ui, Vec2};
use peripheral_core::{Device, DeviceKind};
use peripheral_ui::theme::Tokens;

use super::Action;

pub const WIDTH: f32 = 200.0;
const ROW: Vec2 = Vec2::new(WIDTH - 20.0, 34.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Category {
    #[default]
    All,
    Keyboards,
    Mice,
    Other,
}

pub const ALL: [Category; 4] = [
    Category::All,
    Category::Keyboards,
    Category::Mice,
    Category::Other,
];

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All devices",
            Self::Keyboards => "Keyboards",
            Self::Mice => "Mice",
            Self::Other => "Other",
        }
    }

    pub fn matches(self, kind: DeviceKind) -> bool {
        match self {
            Self::All => true,
            Self::Keyboards => kind == DeviceKind::Keyboard,
            Self::Mice => kind == DeviceKind::Mouse,
            Self::Other => kind == DeviceKind::Other,
        }
    }

    pub fn count(self, devices: &[Device]) -> usize {
        devices.iter().filter(|d| self.matches(d.kind)).count()
    }
}

pub fn show(ui: &mut Ui, t: &Tokens, current: &mut Category, devices: &[Device]) -> Option<Action> {
    let mut clicked = None;
    ui.add_space(2.0);
    ui.colored_label(t.text_disabled, "DEVICES");
    ui.add_space(6.0);

    for category in ALL {
        let count = category.count(devices);
        // Never show an empty bucket that is not "All": an empty category in
        // the rail is a promise of support (plan §3).
        if count == 0 && category != Category::All {
            continue;
        }
        let selected = *current == category;
        let (rect, response) = ui.allocate_exact_size(ROW, Sense::click());
        let id = response.id;
        let hovered = response.hovered();

        if selected {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), t.bg_card_active);
            ui.painter().rect_filled(
                Rect::from_min_size(
                    rect.left_top() + egui::vec2(0.0, 8.0),
                    egui::vec2(3.0, rect.height() - 16.0),
                ),
                CornerRadius::same(2),
                t.accent,
            );
        } else if hovered {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), t.bg_card_hover);
        }

        // Visible focus ring, only when reached by keyboard (plan §14).
        if ui.memory(|m| m.has_focus(id)) {
            ui.painter().rect_stroke(
                rect.shrink(1.0),
                CornerRadius::same(8),
                (2.0, t.accent),
                egui::StrokeKind::Inside,
            );
        }

        let color = if selected || hovered {
            t.text_primary
        } else {
            t.text_secondary
        };
        let text_pos = rect.left_center() + egui::vec2(14.0, 0.0);
        ui.painter().text(
            text_pos,
            Align2::LEFT_CENTER,
            category.label(),
            FontId::proportional(13.0),
            color,
        );
        ui.painter().text(
            rect.right_center() - egui::vec2(12.0, 0.0),
            Align2::RIGHT_CENTER,
            count.to_string(),
            FontId::monospace(11.5),
            if selected { t.accent } else { t.text_disabled },
        );

        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                true,
                selected,
                category.label(),
            )
        });

        if response.clicked() {
            *current = category;
            clicked = None; // selection lives in the rail; no device action
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);
    if ui
        .add(egui::Button::new("Scan for devices").min_size(Vec2::new(ROW.x, 30.0)))
        .clicked()
    {
        clicked = Some(Action::Refresh);
    }
    clicked
}
