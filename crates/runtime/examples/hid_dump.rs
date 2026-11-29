//! Device inventory dump: every HID interface with usages. Diagnostic tool, no writes.
//!
//! ponytail: a dev example, not a runtime feature. Delete if a real diagnostics
//! export (plan §11, M3) supersedes it.
fn main() {
    let Ok(api) = hidapi::HidApi::new() else {
        eprintln!("hidapi init failed");
        return;
    };
    let mut rows: Vec<_> = api.device_list().collect();
    rows.sort_by_key(|d| {
        (
            d.vendor_id(),
            d.product_id(),
            d.interface_number(),
            d.usage_page(),
        )
    });

    println!(
        "{:<10} {:<6} {:<5} {:<6} {:<7} {:<24} path",
        "vid:pid", "iface", "usage", "upage", "serial", "product"
    );
    for d in &rows {
        println!(
            "{:04x}:{:04x}  {:<6} {:<5} {:#06x} {:<7} {:<24} {}",
            d.vendor_id(),
            d.product_id(),
            d.interface_number(),
            d.usage(),
            d.usage_page(),
            d.serial_number().unwrap_or("-"),
            d.product_string().unwrap_or("-"),
            d.path().to_string_lossy(),
        );
    }
    println!("\n{} interfaces", rows.len());

    // Top-level physical devices, which is what a user thinks of as "a device".
    let mut physical: Vec<(u16, u16)> = rows
        .iter()
        .map(|d| (d.vendor_id(), d.product_id()))
        .collect();
    physical.dedup();
    println!("{} physical devices:", physical.len());
    for (v, p) in &physical {
        let name = rows
            .iter()
            .find(|d| d.vendor_id() == *v && d.product_id() == *p)
            .and_then(|d| d.product_string())
            .unwrap_or("(no product string)");
        let manufacturer = rows
            .iter()
            .find(|d| d.vendor_id() == *v && d.product_id() == *p)
            .and_then(|d| d.manufacturer_string())
            .unwrap_or("-");
        let ifaces = rows
            .iter()
            .filter(|d| d.vendor_id() == *v && d.product_id() == *p)
            .count();
        println!("  {v:04x}:{p:04x}  {ifaces} iface(s)  [{manufacturer}] {name}");
    }
}
