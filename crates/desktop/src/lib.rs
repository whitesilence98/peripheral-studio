//! Presentation layer. Exposed as a library so `tests/shell.rs` can drive the
//! shell headlessly without launching a window or the runtime.
pub mod app;
pub mod ipc;
pub mod shell;
