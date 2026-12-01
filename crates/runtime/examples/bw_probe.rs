//! Diagnostic: does the BlackWidow V5 X's vendor feature channel answer a read?
//!
//! **Read-only.** This calls `get_feature_report` and nothing else. It does not
//! send a request, so there is no path by which it could change a setting, a
//! profile, or the lighting. A 91-byte zero write would plausibly blank the LEDs,
//! so this probe deliberately never sends one.
//!
//! `cargo run -q --release --example bw_probe -p peripheral-runtime`
//!
//! Verdict rules, stated before the bytes are seen:
//!   all zero   -> the channel holds nothing readable without a request. To go
//!                 further we would need a request frame, which means a send, and
//!                 that needs the user's explicit go-ahead.
//!   structured -> the device volunteers data. Worth decoding.
//!
//! Measured 2026-12-01 on this machine: 92/91/91 bytes for report ids 0/1/2, every
//! payload byte zero. The channel exists, opens and answers, but volunteers
//! nothing — the payload is request-driven, so a codec needs a capture of a real
//! request frame rather than a guessed one.
fn main() {
    let Ok(api) = hidapi::HidApi::new() else {
        eprintln!("hidapi init failed");
        return;
    };

    const VID: u16 = 0x1532;
    const PID: u16 = 0x02f7;
    // Interface 3 is the one whose descriptor declares the vendor collection;
    // hidapi reports its top-level collection as generic-desktop vendor-defined.
    const IFACE: i32 = 3;
    const REPORT_LEN: usize = 91;

    let some_path = api
        .device_list()
        .find(|d| d.vendor_id() == VID && d.product_id() == PID && d.interface_number() == IFACE)
        .map(|d| d.path().to_owned());
    let Some(path) = some_path else {
        println!("{VID:04x}:{PID:04x} interface {IFACE} not present");
        return;
    };

    let Ok(dev) = api.open_path(&path) else {
        println!("open failed (another process may hold it exclusively)");
        return;
    };
    println!("opened {VID:04x}:{PID:04x} interface {IFACE}");

    // Report id 0, then the payload. No request bytes are sent beforehand.
    for report_id in [0u8, 0x01, 0x02] {
        let mut buf = vec![0u8; REPORT_LEN + 1];
        buf[0] = report_id;
        match dev.get_feature_report(&mut buf) {
            Ok(n) => {
                let raw = &buf[..n];
                // hidapi keeps the report id at index 0, so it is excluded: counting
                // it made an all-zero reply look like data on the first run.
                let payload = raw.get(1..).unwrap_or(&[]);
                let nonzero = payload.iter().filter(|b| **b != 0).count();
                println!("  report {report_id:#04x}: {n} bytes, {nonzero} non-zero past the id");
                if nonzero > 0 {
                    println!("    {:02x?}", &raw[..raw.len().min(32)]);
                    println!("    VERDICT: structured — the device volunteers data here.");
                }
            }
            Err(e) => println!("  report {report_id:#04x}: {e}"),
        }
    }

    println!(
        "\nIf every report above read back all-zero or errored, the channel needs a\n\
         request frame to answer. Sending one is a write to the device, so it needs\n\
         an explicit decision, not a probe."
    );
}
