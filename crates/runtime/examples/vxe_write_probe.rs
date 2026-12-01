//! Diagnostic: can this device actually be *written*, per setting row?
//!
//! `cargo run -p peripheral-runtime --example vxe_write_probe`
//!
//! Two writes per row, both through the same `write_verified` the app uses:
//!
//! 1. echo — write the row back unchanged. Establishes the frame is accepted.
//! 2. corrupt — flip the target pair's checksum byte, read it back, restore.
//!    An echo cannot tell "write landed" from "write silently ignored", so this
//!    is the only step that answers the question. The bad byte is written and
//!    replaced within milliseconds, and it is a *checksum* byte: the decoder
//!    already rejects a pair that does not sum to 0x55, so the device reads the
//!    same value it did before, just from an unverifiable pair.
//!
//! A row whose corrupt write is not seen on read-back has no verified write
//! frame, so its `SettingField` stays out of the contract.
use peripheral_runtime::atk;

struct Row {
    label: &'static str,
    addr: u16,
    len: u8,
    pair: usize,
}

const ROWS: &[Row] = &[
    Row { label: "polling rate", addr: atk::REG_SYSTEM, len: 10, pair: 0 },
    Row { label: "lift-off distance", addr: atk::REG_LOD, len: 2, pair: 0 },
    Row { label: "debounce", addr: atk::REG_ADVANCED, len: 10, pair: 0 },
    Row { label: "motion sync", addr: atk::REG_ADVANCED, len: 10, pair: 1 },
];

fn main() {
    let Ok(api) = hidapi::HidApi::new() else {
        println!("hidapi init failed");
        return;
    };
    let Some(info) = api.device_list().find(|d| {
        d.vendor_id() == 0x373b
            && d.product_id() == 0x1085
            && d.usage_page() == 0xff02
            && d.usage() == 0x0002
    }) else {
        println!("no VXE dongle on 0xff02:0x0002");
        return;
    };
    let Ok(dev) = api.open_path(info.path()) else {
        println!("open failed");
        return;
    };
    if !atk::awake(&dev) {
        println!("mouse asleep — wake it and rerun");
        return;
    }

    for row in ROWS {
        let Some(orig) = atk::read_row(&dev, row.addr, row.len) else {
            println!("{:<17} unreadable — skipped", row.label);
            continue;
        };
        let value = atk::pair(&orig, row.pair).map(u16::from);

        let echo = atk::write_verified(&dev, row.addr, &orig, |b| {
            atk::pair(b, row.pair).map(u16::from)
        });
        let echoed = matches!(&echo, Ok(v) if *v == value);

        // The byte that makes the pair fail its 0x55 sum check.
        let slot = row.pair * 2 + 1;
        let mut bad = orig.clone();
        if let Some(b) = bad.get_mut(slot) {
            *b = b.wrapping_add(1);
        }
        let seen = atk::write_verified(&dev, row.addr, &bad, |b| b.get(slot).copied().map(u16::from));
        let landed = matches!(&seen, Ok(Some(v)) if *v == u16::from(bad[slot]));

        let restored = atk::write_verified(&dev, row.addr, &orig, |b| {
            atk::pair(b, row.pair).map(u16::from)
        });
        let back = matches!(&restored, Ok(v) if *v == value);

        println!(
            "{:<17} value {:<6} echo {:<6} write {:<9} restore {}",
            row.label,
            value.map(|v| v.to_string()).unwrap_or("none".into()),
            if echoed { "ok" } else { "FAILED" },
            if landed { "VERIFIED" } else { "no effect" },
            if back { "ok" } else { "FAILED — restore manually" },
        );
    }
}
