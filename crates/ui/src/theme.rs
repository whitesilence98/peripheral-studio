//! Colour, spacing and type tokens. One dark theme; `light()` exists so the
//! palette is not baked into call sites, but no UI switch ships yet (M3 adds a
//! preference file).
use egui::{Color32, CornerRadius, FontId, Margin, Stroke, Style, TextStyle, Vec2, Visuals};

#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub bg_app: Color32,
    pub bg_rail: Color32,
    pub bg_card: Color32,
    pub bg_card_hover: Color32,
    pub bg_card_active: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_disabled: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub danger: Color32,
    pub radius_card: CornerRadius,
    pub radius_pill: CornerRadius,
    pub pad_card: Margin,
    pub gap: f32,
}

pub const DARK: Tokens = Tokens {
    bg_app: Color32::from_rgb(0x0e, 0x0f, 0x12),
    bg_rail: Color32::from_rgb(0x14, 0x16, 0x1a),
    bg_card: Color32::from_rgb(0x1b, 0x1e, 0x24),
    bg_card_hover: Color32::from_rgb(0x22, 0x26, 0x2d),
    bg_card_active: Color32::from_rgb(0x26, 0x2b, 0x34),
    border: Color32::from_rgb(0x2a, 0x2e, 0x36),
    accent: Color32::from_rgb(0x44, 0xd6, 0x2a),
    text_primary: Color32::from_rgb(0xe8, 0xea, 0xed),
    text_secondary: Color32::from_rgb(0x9a, 0xa2, 0xae),
    text_disabled: Color32::from_rgb(0x6b, 0x73, 0x7e),
    ok: Color32::from_rgb(0x4a, 0xc7, 0x6a),
    warn: Color32::from_rgb(0xd8, 0xa3, 0x3a),
    danger: Color32::from_rgb(0xe0, 0x5c, 0x5c),
    radius_card: CornerRadius::same(10),
    radius_pill: CornerRadius::same(30),
    pad_card: Margin::same(14),
    gap: 12.0,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    #[default]
    Dark,
}

impl Theme {
    pub fn tokens(self) -> &'static Tokens {
        match self {
            Self::Dark => &DARK,
        }
    }

    /// Widget visuals derived from the tokens. Applied once at startup.
    pub fn visuals(self) -> Visuals {
        let t = self.tokens();
        let mut v = Visuals::dark();
        v.panel_fill = t.bg_app;
        v.window_fill = t.bg_card;
        v.window_stroke = Stroke::new(1.0_f32, t.border);
        v.window_corner_radius = t.radius_card;
        v.extreme_bg_color = t.bg_app;
        v.faint_bg_color = t.bg_card;
        v.code_bg_color = t.bg_app;
        v.override_text_color = Some(t.text_primary);
        v.warn_fg_color = t.warn;
        v.error_fg_color = t.danger;
        v.hyperlink_color = t.accent;
        v.selection.bg_fill = t.accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0_f32, t.text_primary);
        v.weak_text_color = Some(t.text_secondary);

        let card = |fill: Color32| egui::style::WidgetVisuals {
            bg_fill: fill,
            weak_bg_fill: fill,
            bg_stroke: Stroke::new(1.0_f32, t.border),
            corner_radius: t.radius_card,
            fg_stroke: Stroke::new(1.0_f32, t.text_primary),
            expansion: 0.0,
        };
        v.widgets.noninteractive = card(t.bg_app);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, t.text_secondary);
        v.widgets.inactive = card(t.bg_card);
        v.widgets.hovered = card(t.bg_card_hover);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, t.accent.gamma_multiply(0.7));
        v.widgets.active = card(t.bg_card_active);
        v.widgets.active.bg_stroke = Stroke::new(1.0_f32, t.accent);
        v.widgets.open = card(t.bg_card_active);
        v.disabled_alpha = 1.0;
        v
    }

    /// Type scale and spacing. Kept separate from `visuals()` because egui
    /// stores text styles on `Style`, not `Visuals`.
    pub fn apply_style(self, style: &mut Style) {
        let t = self.tokens();
        style.spacing.item_spacing = Vec2::new(t.gap, t.gap);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.slider_width = 180.0;
        style.visuals.striped = false;
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Body, FontId::proportional(13.5)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Heading, FontId::proportional(18.0)),
            (TextStyle::Monospace, FontId::monospace(12.0)),
        ]
        .into();
    }
}

/// WCAG relative luminance, used only by the contrast test.
#[cfg(test)]
fn luminance(c: Color32) -> f64 {
    let f = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.039_28 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

#[cfg(test)]
fn ratio(a: Color32, b: Color32) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    let (hi, lo) = if x > y { (x, y) } else { (y, x) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_meets_wcag_aa_on_both_surfaces() {
        let t = &DARK;
        for bg in [t.bg_app, t.bg_rail, t.bg_card] {
            assert!(
                ratio(t.text_primary, bg) >= 7.0,
                "primary on {bg:?} = {}",
                ratio(t.text_primary, bg)
            );
            assert!(
                ratio(t.text_secondary, bg) >= 4.5,
                "secondary on {bg:?} = {}",
                ratio(t.text_secondary, bg)
            );
        }
        // Disabled text is exempt from AA but must still be legible.
        assert!(ratio(t.text_disabled, t.bg_card) >= 3.0);
        // Accent is used as a 3 px focus indicator: needs 3:1 against the card.
        assert!(ratio(t.accent, t.bg_card) >= 3.0);
    }
}
