//! Runtime: owns device state, serves the GUI over a named pipe.
//!
//! No demo devices. Every row comes from a read-only scan of the real hardware.
use std::error::Error;

use peripheral_core::*;
use peripheral_runtime::{adapters, ipc, state::Store};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let store = Store::new();
    println!("peripheral-runtime — read-only mode, fake transport");
    println!("pipe {PIPE_NAME}, protocol v{PROTOCOL_VERSION}");
    // Rescans on every snapshot request, so plugging a device in and pressing
    // Refresh (or reopening the app) shows it.
    ipc::serve(store, PIPE_NAME, adapters::scan).await
}
