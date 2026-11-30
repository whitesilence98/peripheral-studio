//! Runtime: owns device state, serves the GUI over a named pipe.
//!
//! No demo devices. Every row comes from a read-only scan of the real hardware.
use std::process::ExitCode;

use peripheral_core::*;
use peripheral_runtime::{adapters, ipc, state::Store, transport::HidTransport};

#[tokio::main]
async fn main() -> ExitCode {
    let store = Store::new();
    println!("peripheral-runtime — live HID scan");
    println!("pipe {PIPE_NAME}, protocol v{PROTOCOL_VERSION}");
    // Rescans on every snapshot request, so plugging a device in and pressing
    // Refresh (or reopening the app) shows it.
    match ipc::serve(store, PIPE_NAME, adapters::scan, HidTransport).await {
        Ok(()) => ExitCode::SUCCESS,
        // Windows reports an already-claimed pipe name as `Access is denied`,
        // which reads like a security failure. It only ever means a second
        // launch, and the first one is already serving this same pipe.
        Err(e)
            if e.downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::PermissionDenied) =>
        {
            println!("another runtime already owns {PIPE_NAME}; nothing to do");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("runtime failed: {e}");
            ExitCode::FAILURE
        }
    }
}
