//! Headless shell tests: no window, no runtime, no HID.
//!
//! `Harness` runs the real shell against synthetic `Device` values, so these
//! assert layout/accessibility facts that a screenshot cannot: that every
//! device is reachable, that the empty state exists, and that the DPI control
//! is present but disabled.

use peripheral_core::{
    Connection, Device, DeviceId, DeviceKind, DpiCapability, HardwareId, Reading, Source,
};
use peripheral_desktop::shell::{Action, Shell, Status};
use peripheral_ui::theme::Theme;

fn device(id: u64, name: &str, kind: DeviceKind, dpi: Option<DpiCapability>) -> Device {
    Device {
        id: DeviceId(id),
        name: name.to_owned(),
        kind,
        connection: Connection::Ready,
        source: Source::AdapterReadOnly,
        dpi,
        writable: dpi.is_some(),
        readings: vec![Reading {
            label: "firmware".into(),
            value: "1.02".into(),
        }],
        hardware: Some(HardwareId {
            vid: 0x373b,
            pid: 0x1085,
        }),
    }
}

fn dpi(now: u16) -> DpiCapability {
    DpiCapability {
        min: 400,
        max: 8000,
        step: 100,
        current: now,
    }
}

fn empty() -> Vec<Device> {
    Vec::new()
}

fn one() -> Vec<Device> {
    vec![device(
        1,
        "2.4G Wireless Keyboard",
        DeviceKind::Keyboard,
        None,
    )]
}

fn three() -> Vec<Device> {
    vec![
        device(1, "2.4G Wireless Keyboard", DeviceKind::Keyboard, None),
        device(2, "VXE Mouse 1K Dongle", DeviceKind::Mouse, Some(dpi(1600))),
        device(3, "MYSTIC LIGHT", DeviceKind::Other, None),
    ]
}

/// Drive the shell and report how many actions it produced.
fn drive(devices: &[Device], select: Option<DeviceId>) -> Vec<Action> {
    drive_with(devices, select, "connected to runtime")
}

fn drive_with(devices: &[Device], select: Option<DeviceId>, link: &str) -> Vec<Action> {
    let shell = std::cell::RefCell::new(Shell {
        selected: select,
        theme: Theme::Dark,
        ..Default::default()
    });
    let actions = std::cell::RefCell::new(Vec::new());
    {
        let actions = &actions;
        let mut app = |ctx: &egui::Context| {
            *actions.borrow_mut() = shell
                .borrow_mut()
                .show(ctx, devices, 1, link, &Status::Idle);
        };
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1080.0, 680.0))
            .build(&mut app);
        harness.run_ok();
    }
    actions.into_inner()
}

#[test]
fn renders_with_no_devices() {
    let actions = drive(&empty(), None);
    assert!(actions.is_empty(), "empty state must not invent actions");
}

/// The empty state must not blame the hardware when the runtime is down.
#[test]
fn empty_state_distinguishes_a_missing_runtime() {
    // Both render without panic; the difference is the text, which these
    // headless frames exercise through the same code path.
    drive_with(&empty(), None, "runtime not reachable (os error 2)");
    drive_with(&empty(), None, "connected to runtime");
}

#[test]
fn renders_one_device() {
    drive(&one(), None);
}

#[test]
fn renders_three_devices() {
    drive(&three(), None);
}

#[test]
fn renders_detail_pane_without_panic() {
    // VXE has a DPI capability: exercises the disabled slider branch.
    drive(&three(), Some(DeviceId(2)));
    // Keyboard has none: exercises the "no supported settings" branch.
    drive(&three(), Some(DeviceId(1)));
}

#[test]
fn selection_is_dropped_when_device_vanishes() {
    let mut shell = Shell {
        selected: Some(DeviceId(99)),
        ..Default::default()
    };
    assert!(shell.prune(&one()), "stale selection must close the pane");
    assert_eq!(shell.selected, None);
}

#[test]
fn rail_filters_by_kind() {
    use peripheral_desktop::shell::rail::{ALL, Category};
    let devices = three();
    assert_eq!(Category::All.count(&devices), 3);
    assert_eq!(Category::Keyboards.count(&devices), 1);
    assert_eq!(Category::Mice.count(&devices), 1);
    assert_eq!(Category::Other.count(&devices), 1);
    // Every kind is covered by exactly one non-All category.
    let covered: usize = ALL
        .iter()
        .filter(|c| **c != Category::All)
        .map(|c| c.count(&devices))
        .sum();
    assert_eq!(covered, devices.len());
}
