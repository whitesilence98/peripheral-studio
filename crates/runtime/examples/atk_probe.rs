//! Diagnostic: send every known ATK/VXE command and print the raw reply with its
//! checksum verdict. Read-only — no command below mutates the device.
//!
//! `cargo run -p peripheral-runtime --example atk_probe`
fn main() {
    let Ok(api) = hidapi::HidApi::new() else {
        eprintln!("hidapi init failed");
        return;
    };
    let targets: Vec<(String, std::ffi::CString)> = api
        .device_list()
        .filter(|d| d.vendor_id() == 0x373b && d.product_id() == 0x1085)
        .map(|d| {
            (
                format!("{:#06x}:{:#06x}", d.usage_page(), d.usage()),
                d.path().to_owned(),
            )
        })
        .collect();

    for (label, path) in &targets {
        if label != "0xff02:0x0002" {
            continue;
        }
        println!("== {label}");
        let Ok(dev) = api.open_path(path.as_c_str()) else {
            println!("   open failed");
            continue;
        };
        println!("   awake?   {}", peripheral_runtime::atk::awake(&dev));
        for (name, cmd) in [
            ("online", peripheral_runtime::atk::CMD_ONLINE),
            ("pairing", peripheral_runtime::atk::CMD_PAIRING),
            ("cidmid", peripheral_runtime::atk::CMD_CIDMID),
            ("version", peripheral_runtime::atk::CMD_VERSION),
            ("battery", peripheral_runtime::atk::CMD_BATTERY),
            ("eeprom0", peripheral_runtime::atk::CMD_READ_EEPROM),
        ] {
            let data = if cmd == peripheral_runtime::atk::CMD_READ_EEPROM {
                [0u8, 0x00, 0x00, 6]
            } else {
                [0u8; 4]
            };
            let sent = peripheral_runtime::atk::frame(cmd, &data);
            match peripheral_runtime::atk::exchange(
                &dev,
                cmd,
                &data,
                peripheral_runtime::atk::TIMEOUT,
            ) {
                Some(reply) => println!("   {name:<8} ok    {reply:02x?}"),
                None => println!(
                    "   {name:<8} silent (sent {:02x?})",
                    &sent[..8]
                ),
            }
        }
    }
    println!("\n{} HID interfaces seen", targets.len());
}
