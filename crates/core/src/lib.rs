//! Platform-independent domain + IPC contract.
//!
//! M1 keeps the contract in one module. Split into `device.rs`/`capability.rs`/
//! `contract.rs` (plan §5) when profiles and adapters land.
pub mod contract;

pub use contract::*;
