//! Diagnostic: print exactly what the read-only adapters report. No writes.
//!
//! `cargo run --release --example readings`
fn main() {
    let mut devices = peripheral_runtime::discovery::enumerate();
    peripheral_runtime::adapters::augment(&mut devices);
    for d in &devices {
        println!("{} [{:?}] {:?}", d.name, d.kind, d.source);
        for r in &d.readings {
            println!("   {:<28} {}", r.label, r.value);
        }
    }
}
