//! View layer: paints the shell and reports what the user asked for.
//!
//! Nothing here talks to the runtime or to hardware. Every function returns
//! [`Action`]s and `app.rs` decides what to do with them, so the whole shell is
//! testable without IPC (`tests/shell.rs`).
pub mod detail;
pub mod device_card;
pub mod grid;
pub mod rail;

use egui::{Align, Context, Frame, Layout, Margin};
use peripheral_core::{Device, DeviceId, Revision};
use peripheral_ui::theme::{Theme, Tokens};

/// What the user did this frame. Empty most frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Select(DeviceId),
    Close,
    Refresh,
    /// The user committed a DPI value. `app.rs` turns this into a request.
    SetDpi(DeviceId, u16),
}

#[derive(Debug, Default, Clone)]
pub enum Status {
    #[default]
    Idle,
    Ok(String),
    Error(String),
}

/// Persistent view state. Owned by `App`.
pub struct Shell {
    pub category: rail::Category,
    pub selected: Option<DeviceId>,
    pub theme: Theme,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            category: rail::Category::All,
            selected: None,
            theme: Theme::Dark,
        }
    }
}

impl Shell {
    pub fn tokens(&self) -> &'static Tokens {
        self.theme.tokens()
    }

    /// Drop a selection that no longer exists. Returns `true` if it closed.
    pub fn prune(&mut self, devices: &[Device]) -> bool {
        if self.selected.is_some() && !devices.iter().any(|d| Some(d.id) == self.selected) {
            self.selected = None;
            return true;
        }
        false
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        devices: &[Device],
        revision: Revision,
        link: &str,
        status: &Status,
    ) -> Vec<Action> {
        let t = self.tokens();
        let mut actions = Vec::new();

        egui::TopBottomPanel::bottom("status")
            .frame(
                Frame::new()
                    .fill(t.bg_rail)
                    .inner_margin(Margin::symmetric(16, 6)),
            )
            .show(ctx, |ui| status_line(ui, t, link, status, devices.len()));

        egui::SidePanel::left("rail")
            .resizable(false)
            .exact_width(rail::WIDTH)
            .frame(
                Frame::new()
                    .fill(t.bg_rail)
                    .inner_margin(Margin::symmetric(10, 12)),
            )
            .show(ctx, |ui| {
                if let Some(action) = rail::show(ui, t, &mut self.category, devices) {
                    actions.push(action);
                }
            });

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(t.bg_app)
                    .inner_margin(Margin::symmetric(20, 18)),
            )
            .show(ctx, |ui| {
                let visible: Vec<Device> = devices
                    .iter()
                    .filter(|d| self.category.matches(d.kind))
                    .cloned()
                    .collect();

                // A VXE dongle reports a dozen values; without this the last rows
                // are simply unreachable on a short window.
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        match self
                            .selected
                            .and_then(|id| devices.iter().find(|d| d.id == id))
                        {
                            Some(device) => {
                                if let Some(action) = detail::show(ui, t, device, revision) {
                                    actions.push(action);
                                }
                            }
                            None => grid::show(
                                ui,
                                t,
                                &visible,
                                self.selected,
                                &mut actions,
                                link == "connected to runtime",
                            ),
                        }
                    });
            });

        actions
    }
}

fn status_line(
    ui: &mut egui::Ui,
    t: &Tokens,
    link: &str,
    status: &Status,
    count: usize,
) {
    ui.horizontal_centered(|ui| {
        let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
        let connected = link == "connected to runtime";
        ui.painter()
            .circle_filled(dot.center(), 3.5, if connected { t.ok } else { t.warn });
        ui.add_space(2.0);
        ui.colored_label(t.text_secondary, link);
        ui.add_space(8.0);
        match status {
            Status::Idle => ui.colored_label(t.text_disabled, "idle"),
            Status::Ok(text) => ui.colored_label(t.ok, text),
            Status::Error(text) => ui.colored_label(t.danger, text),
        };
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.colored_label(
                t.text_disabled,
                format!("{count} device{}", if count == 1 { "" } else { "s" }),
            );
        });
    });
}

/// Honest one-liner about how much we actually know (plan §3, §7).
pub fn source_note(source: peripheral_core::Source) -> &'static str {
    match source {
        peripheral_core::Source::HidReadOnly => "detected — no adapter, read-only",
        peripheral_core::Source::AdapterReadOnly => "adapter read-only — no writes",
    }
}
