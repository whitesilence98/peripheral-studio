//! Every collection a device declares, read from its own report descriptor.
//!
//! `cargo run -p peripheral-runtime --example caps [vid:pid]`
#![cfg(windows)]
use peripheral_runtime::descriptor;

fn main() {
    let filter = std::env::args().nth(1);
    println!("DESCRIPTOR DUMP — read-only (GENERIC_READ), no reports sent\n");

    let Ok(api) = hidapi::HidApi::new() else {
        eprintln!("hidapi init failed");
        return;
    };
    let mut seen: Vec<(u16, u16)> = api
        .device_list()
        .filter(|d| {
            filter.as_ref().is_none_or(|f| {
                f.eq_ignore_ascii_case(&format!("{:04x}:{:04x}", d.vendor_id(), d.product_id()))
            })
        })
        .map(|d| (d.vendor_id(), d.product_id()))
        .collect();
    seen.sort_unstable();
    seen.dedup();

    for (vid, pid) in &seen {
        let caps = descriptor::describe_device(*vid, *pid);
        println!("{vid:04x}:{pid:04x}  {} collection(s)", caps.len());
        for c in &caps {
            println!(
                "   top {:#06x}:{:#06x}  in {} out {} feature {}{}",
                c.usage_page,
                c.usage,
                c.input_bytes,
                c.output_bytes,
                c.feature_bytes,
                match c.vendor {
                    Some((p, u)) => format!("   vendor {p:#06x}:{u:#06x}"),
                    None => String::new(),
                }
            );
        }
        match descriptor::summary(&caps) {
            Some(line) => println!("   → {}: {}", line.label, line.value),
            None => println!("   → nothing described"),
        }
        println!();
    }
    println!("{} device(s) inspected, nothing written", seen.len());
}
