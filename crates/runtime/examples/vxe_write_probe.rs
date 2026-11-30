//! Diagnostic: find the ATK/VXE EEPROM *write* command by writing the current
//! DPI row back unchanged and reading the row after each attempt. Writing a value
//! that is already there cannot change device behaviour, so this is a no-op test
//! even for the command that turns out to be correct.
//!
//! `cargo run -p peripheral-runtime --example vxe_write_probe`
use peripheral_runtime::atk;
use std::time::Duration;

fn main() {
    let Ok(api) = hidapi::HidApi::new() else {
        eprintln!("hidapi init failed");
        return;
    };
    let Some(info) = api
        .device_list()
        .find(|d| d.vendor_id() == 0x373b && d.product_id() == 0x1085 && d.usage_page() == 0xff02 && d.usage() == 0x0002)
    else {
        println!("no VXE dongle on 0xff02:0x0002");
        return;
    };
    let Ok(dev) = api.open_path(info.path()) else {
        println!("open failed");
        return;
    };
    if !atk::awake(&dev) {
        println!("mouse asleep — nothing to do");
        return;
    }

    let Some(before) = atk::read_row(&dev, atk::REG_DPI, 4) else {
        println!("could not read the DPI row");
        return;
    };
    println!("current dpi row @0x000c = {before:02x?}  decoded {:?}", atk::dpi_stage(&before));

    // Write-EEPROM candidates. Every one of them gets the identical row, so a
    // wrong guess sends a harmless echo of what is already stored.
    // Only 0x07. It is the documented write opcode for this family
    // (`OpenMouse-Project/mouse-protocol`, `src/endgame-gear/wireless.ts:14`);
    // nothing else is probed because 0x09 in the ATK COMPX id space is
    // `restoreFactory`, which would wipe the device's own settings.
    for cmd in [0x07u8] {
        let mut data = vec![0u8, 0x00, atk::REG_DPI as u8];
        data.push(before.len() as u8);
        data.extend_from_slice(&before);
        data.resize(14, 0);
        let sent = atk::frame(cmd, &data);
        if dev.write(&sent).is_err() {
            println!("cmd {cmd:#04x}: write failed");
            continue;
        }
        let mut buf = [0u8; 65];
        let reply = dev
            .read_timeout(&mut buf, 400)
            .ok()
            .filter(|n| *n > 0)
            .map(|n| buf[..n].to_vec());
        let after = atk::read_row(&dev, atk::REG_DPI, 4);
        println!(
            "cmd {cmd:#04x}: reply {}  row after {:02x?}  {}",
            match &reply {
                Some(r) => format!("{r:02x?}"),
                None => "silent".into(),
            },
            after.as_deref().unwrap_or(&[]),
            if after.as_deref() == Some(&before[..]) { "unchanged" } else { "CHANGED" }
        );
        std::thread::sleep(Duration::from_millis(120));
    }
}
