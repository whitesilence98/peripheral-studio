//! Runtime library: state, transport boundary, adapters, IPC server.
//! Split into `discovery`/`scheduler`/`store`/`platform::windows` at M3 (plan §5).
pub mod adapters;
pub mod atk;
pub mod descriptor;
pub mod discovery;
pub mod ipc;
pub mod state;
pub mod system;
pub mod transport;
