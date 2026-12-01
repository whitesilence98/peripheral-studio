//! Renders the shell to PNG so the layout can be reviewed without launching the
//! app. Dev-only: `egui_kittest`'s `wgpu` feature pulls no runtime dependency
//! into the shipped binary.
//!
//! Skipped automatically when no GPU adapter is available (CI, RDP).
use std::cell::RefCell;
use std::path::PathBuf;

use peripheral_core::{
    Connection, Device, DeviceId, DeviceKind, DpiCapability, HardwareId, Reading, Source,
};
use peripheral_desktop::shell::{Shell, Status};
use peripheral_ui::theme::Theme;

fn dev(id: u64, name: &str, kind: DeviceKind, dpi: Option<DpiCapability>) -> Device {
    Device {
        id: DeviceId(id),
        name: name.to_owned(),
        kind,
        connection: Connection::Ready,
        source: Source::AdapterReadOnly,
        dpi,
        writable: dpi.is_some(),
        readings: vec![
            Reading {
                label: "firmware".into(),
                value: "1.02".into(),
            },
            Reading {
                label: "protocol version".into(),
                value: "0x11".into(),
            },
        ],
        hardware: Some(HardwareId {
            vid: 0x373b,
            pid: 0x1085,
        }),
    }
}

fn three() -> Vec<Device> {
    vec![
        dev(1, "2.4G Wireless Keyboard", DeviceKind::Keyboard, None),
        dev(
            2,
            "VXE Mouse 1K Dongle",
            DeviceKind::Mouse,
            Some(DpiCapability {
                min: 400,
                max: 8000,
                step: 100,
                current: 1600,
            }),
        ),
        dev(3, "MYSTIC LIGHT", DeviceKind::Other, None),
    ]
}

/// The shape `system.rs` actually returns on this machine, shortened.
fn with_system() -> Vec<Device> {
    let sys = |id: u64, role: &str, name: &str, values: &[(&str, &str)]| Device {
        id: DeviceId(id),
        name: format!("{role}: {name}"),
        kind: DeviceKind::System,
        connection: Connection::Detected,
        source: Source::SystemInventory,
        dpi: None,
        writable: false,
        readings: values
            .iter()
            .map(|(l, v)| Reading {
                label: (*l).into(),
                value: (*v).into(),
            })
            .collect(),
        hardware: None,
    };
    let mut devices = three();
    devices.push(sys(
        10,
        "Motherboard",
        "Gigabyte Technology Co., Ltd. B760M DS3H DDR4",
        &[
            ("manufacturer", "Gigabyte Technology Co., Ltd."),
            ("version", "x.x"),
        ],
    ));
    devices.push(sys(11, "BIOS", "F11", &[("vendor", "American Megatrends")]));
    devices.push(sys(
        12,
        "CPU",
        "12th Gen Intel(R) Core(TM) i7-12700",
        &[("cores", "12 physical / 20 logical"), ("socket", "U3E1")],
    ));
    devices.push(sys(
        13,
        "RAM - Controller1-ChannelA-DIMM1",
        "JM3200HLE-16G",
        &[("size", "16 GB"), ("speed", "3200 MT/s configured"), ("slots", "1 of 4 populated")],
    ));
    devices.push(sys(
        14,
        "GPU",
        "Intel(R) UHD Graphics 770",
        &[("driver", "32.0.101")],
    ));
    devices.push(sys(
        15,
        "Disk 1",
        "Samsung SSD 980 500GB",
        &[("size", "465 GB"), ("interface", "SCSI")],
    ));
    devices
}

fn render(name: &str, devices: &[Device], selected: Option<DeviceId>) -> bool {
    render_with(name, devices, selected, false)
}

fn render_with(
    name: &str,
    devices: &[Device],
    selected: Option<DeviceId>,
    overview: bool,
) -> bool {
    let shell = RefCell::new(Shell {
        selected,
        overview,
        theme: Theme::Dark,
        ..Default::default()
    });
    let mut app = |ctx: &egui::Context| {
        shell
            .borrow_mut()
            .show(ctx, devices, 12, "connected to runtime", &Status::Idle);
    };
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1080.0, 680.0))
        .with_pixels_per_point(1.5)
        .wgpu()
        .build(&mut app);
    harness.run_ok();

    let Ok(image) = harness.render() else {
        return false;
    };
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/shell-shots");
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let path = dir.join(format!("{name}.png"));
    let ok = image.save(&path).is_ok();
    if ok {
        println!("wrote {}", path.display());
    }
    ok
}

#[test]
fn renders_reference_screens() {
    // A headless GPU may be absent; the shell tests above are the real gate.
    if !render("01-empty", &[], None) {
        eprintln!("no GPU adapter: skipping screenshots");
        return;
    }
    assert!(render("02-grid", &three(), None), "grid render failed");
    assert!(
        render("03-detail-vxe", &three(), Some(DeviceId(2))),
        "detail render failed"
    );
    assert!(
        render("04-detail-keyboard", &three(), Some(DeviceId(1))),
        "keyboard detail render failed"
    );
    assert!(
        render_with("05-overview", &with_system(), None, true),
        "overview render failed"
    );
}
