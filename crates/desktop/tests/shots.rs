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

fn render(name: &str, devices: &[Device], selected: Option<DeviceId>) -> bool {
    let shell = RefCell::new(Shell {
        selected,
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
}
