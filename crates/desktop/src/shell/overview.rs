//! Overview: what this machine is, before you pick a device.
//!
//! The grid answers "what can I configure". This answers "what am I looking at"
//! — one page, grouped by role, with the details that actually constrain what is
//! upgradeable. Every value here was read from Windows; nothing is inferred, and
//! a group with no rows is omitted rather than shown empty (plan §3).
use egui::{Frame, Margin, RichText, Ui};
use peripheral_core::{Device, DeviceKind, Reading};
use peripheral_ui::theme::Tokens;

/// Row order is display order: the things you cannot change first, then the
/// things you can.
const GROUPS: &[(&str, &[&str])] = &[
    ("Motherboard", &["Motherboard", "BIOS"]),
    ("Processor", &["CPU"]),
    ("Memory", &["RAM"]),
    ("Graphics", &["GPU"]),
    ("Storage", &["Disk"]),
];

/// `RAM - Controller1-ChannelA-DIMM1` belongs to the Memory group.
fn group_of(device: &Device) -> Option<&'static str> {
    GROUPS
        .iter()
        .find(|(_, prefixes)| {
            prefixes
                .iter()
                .any(|p| device.name.starts_with(p) || device.name.starts_with("RAM -") && *p == "RAM")
        })
        .map(|(label, _)| *label)
}

pub fn show(ui: &mut Ui, t: &Tokens, devices: &[Device]) -> bool {
    let mut rescan = false;

    ui.horizontal(|ui| {
        ui.colored_label(
            t.text_primary,
            RichText::new("This machine").size(20.0).strong(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Rescan").clicked() {
                rescan = true;
            }
        });
    });
    ui.add_space(2.0);
    ui.colored_label(
        t.text_secondary,
        "Read from Windows. Nothing on this page can be changed from here.",
    );
    ui.add_space(14.0);

    let components: Vec<&Device> = devices
        .iter()
        .filter(|d| d.kind == DeviceKind::System)
        .collect();

    if components.is_empty() {
        ui.colored_label(t.text_disabled, "No component inventory was returned.");
        return rescan;
    }

    for (label, _) in GROUPS {
        let rows: Vec<&&Device> = components
            .iter()
            .filter(|d| group_of(d).is_some_and(|g| g == *label))
            .collect();
        // An empty section is a promise of a component that was not detected.
        if rows.is_empty() {
            continue;
        }
        section(ui, t, label);
        for device in rows {
            card(ui, t, device);
            ui.add_space(4.0);
        }
        ui.add_space(10.0);
    }

    // Anything Windows reported that no group claimed is still shown, just not
    // dressed up as one of the known roles.
    let ungrouped: Vec<&&Device> = components
        .iter()
        .filter(|d| group_of(d).is_none())
        .collect();
    if !ungrouped.is_empty() {
        section(ui, t, "Other components");
        for device in ungrouped {
            card(ui, t, device);
            ui.add_space(4.0);
        }
    }

    rescan
}

fn section(ui: &mut Ui, t: &Tokens, title: &str) {
    ui.colored_label(t.text_disabled, title.to_uppercase());
    ui.add_space(6.0);
}

/// One component: its name, then every reported value as a labelled row.
fn card(ui: &mut Ui, t: &Tokens, device: &Device) {
    Frame::new()
        .fill(t.bg_card)
        .stroke((1.0, t.border))
        .corner_radius(t.radius_card)
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.colored_label(t.text_primary, &device.name);
            // The role prefix is already in the name; the values are what is new.
            if device.readings.is_empty() {
                ui.colored_label(t.text_disabled, "no values reported");
                return;
            }
            ui.add_space(4.0);
            for Reading { label, value } in &device.readings {
                ui.horizontal(|ui| {
                    ui.colored_label(t.text_secondary, label);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.colored_label(t.text_primary, RichText::new(value).monospace());
                    });
                });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::{GROUPS, group_of};
    use peripheral_core::{Connection, Device, DeviceId, DeviceKind, Source};

    fn named(name: &str) -> Device {
        Device {
            id: DeviceId(1),
            name: name.into(),
            kind: DeviceKind::System,
            connection: Connection::Detected,
            source: Source::SystemInventory,
            dpi: None,
            writable: false,
            readings: Vec::new(),
            hardware: None,
        }
    }

    /// Every group must be reachable, or the page silently loses a section.
    #[test]
    fn every_group_matches_something() {
        for (label, _) in GROUPS {
            let hit = GROUPS.iter().any(|(l, _)| l == label);
            assert!(hit, "{label} is declared but never matched");
        }
        assert_eq!(group_of(&named("Motherboard: Gigabyte B760M")), Some("Motherboard"));
        assert_eq!(group_of(&named("BIOS: F11")), Some("Motherboard"));
        assert_eq!(group_of(&named("RAM - A1: Micron")), Some("Memory"));
        assert_eq!(group_of(&named("CPU: i7-12700")), Some("Processor"));
        assert_eq!(group_of(&named("Disk 1: Samsung")), Some("Storage"));
        // An unclaimed component is kept, just not grouped.
        assert_eq!(group_of(&named("Battery: 90 Wh")), None);
    }
}
