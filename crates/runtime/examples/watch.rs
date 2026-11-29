//! Read-only capture aid: watch the VXE dongle's input channels while you change
//! DPI in the vendor app. Prints a hex diff. Sends nothing (plan §6).
//!
//! `cargo run --release --example watch -- 373b 1085`
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let vid = u16::from_str_radix(args.first().map(String::as_str).unwrap_or("373b"), 16).unwrap();
    let pid = u16::from_str_radix(args.get(1).map(String::as_str).unwrap_or("1085"), 16).unwrap();

    let Ok(api) = hidapi::HidApi::new() else {
        eprintln!("hidapi init failed");
        return;
    };
    // Every interface of this device that can deliver input reports.
    let targets: Vec<_> = api
        .device_list()
        .filter(|d| d.vendor_id() == vid && d.product_id() == pid)
        .map(|d| {
            (
                d.interface_number(),
                d.usage_page(),
                d.usage(),
                d.path().to_owned(),
            )
        })
        .collect();
    if targets.is_empty() {
        eprintln!("{vid:04x}:{pid:04x} not present");
        return;
    }

    let mut handles = Vec::new();
    for (iface, page, usage, path) in targets {
        match api.open_path(&path) {
            Ok(dev) => {
                println!("watching iface {iface} page {page:#06x} usage {usage:#06x}");
                handles.push((iface, page, usage, dev));
            }
            // Keyboard/mouse endpoints are owned by kbdhid/mouhid. Expected.
            Err(e) => println!("iface {iface} page {page:#06x} usage {usage:#06x}: {e}"),
        }
    }
    if handles.is_empty() {
        eprintln!("no interface could be opened read-only");
        return;
    }

    let secs: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(60);
    println!("\nChange DPI in the vendor app now. Watching {secs} s, printing any change.\n");
    let start = Instant::now();
    // Dedupe per (interface, command id) so a busy mouse does not drown the log.
    let mut last: std::collections::HashMap<(usize, u8), Vec<u8>> =
        std::collections::HashMap::new();
    while start.elapsed() < Duration::from_secs(secs) {
        for (i, (iface, page, usage, dev)) in handles.iter_mut().enumerate() {
            let mut buf = [0u8; 65];
            let Ok(n) = dev.read_timeout(&mut buf, 50) else {
                continue;
            };
            let now = buf[..n].to_vec();
            if now.is_empty() {
                continue;
            }
            // Command id is byte 1 for this dongle; dedupe on the whole frame for
            // interfaces that are not 0xff02.
            let key = (i, *now.get(1).unwrap_or(&0));
            if last.get(&key) == Some(&now) {
                continue;
            }
            let t = start.elapsed().as_secs_f32();
            println!(
                "{t:>6.2}s iface {iface} {page:#06x}/{usage:#06x}: {}",
                hex(&now)
            );
            last.insert(key, now);
        }
    }
    println!("\ndone — nothing was written");
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}
