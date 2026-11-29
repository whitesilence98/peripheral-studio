# Peripheral Studio — read-only slice

Windows 11 peripheral manager. **Real read-only discovery plus three compiled-in
read-only adapters. No demo devices, and no write path exists.** See
`rust-peripheral-rewrite-plan.md` §13.

## Run

Easiest — launches both and cleans up the runtime:

```powershell
.\run.ps1
```

Or manually, in two terminals:

```powershell
cargo run -p peripheral-runtime   # owns state + named pipe, prints discovered devices
cargo run -p peripheral-desktop   # native egui/wgpu window
```

The GUI reconnects on its own if the runtime is late; close the window and reopen it
while the runtime keeps running — state survives. `Ctrl+C` the runtime to stop it.

## What it actually does with hardware

- The device list starts **empty** — no demo rows. Press **Refresh** or wait 2 s and the
  runtime rescans, so a device you plug in appears without restarting anything.
- `discovery` enumerates HID interfaces via `hidapi` and **opens no handle**. One row per
  VID:PID, with a **stable id derived from vid:pid** so a replug keeps its identity.
- `adapters` then *reads* from three known devices; a device only becomes
  `Source::AdapterReadOnly` if a read came back. Nothing in `adapters` can write: there is
  no `send_feature_report` and no output report in that module.

| Device | Match | Read performed |
|---|---|---|
| Keyboard dongle | `05ac:024f`, page `0xff60` usage `0x61` | QMK raw HID `id_get_protocol_version` (output report, then bounded input read) |
| MSI board RGB | `1462:7d99`, page `0x0001` usage `0` | feature report `0x52` (184-byte state), size + hex shown |
| VXE mouse dongle | `373b:1085`, page `0xff04` usage `2` | feature report `0x06`, raw bytes only; labelled undocumented |

`\KBD` and mouse endpoints are never opened: `kbdhid`/`mouhid` hold them exclusively and
GENERIC_READ is denied — expected, not a bug.

## Layout

| Path | Role |
|---|---|
| `crates/core/src/contract.rs` | typed IPC contract, framing, DPI capability, `Reading` |
| `crates/runtime/src/discovery.rs` | read-only HID enumeration + usage classification |
| `crates/runtime/src/adapters.rs` | the three read-only adapters (no write path) |
| `crates/runtime/src/state.rs` | authoritative device state, revision conflicts |
| `crates/runtime/src/transport.rs` | `Transport` trait + fake/denied impls |
| `crates/runtime/src/ipc.rs` | bounded named-pipe server, request handling |
| `crates/desktop/src/ipc.rs` | pipe client, reader/writer threads |
| `crates/desktop/src/app.rs` | egui views, readings table, unsaved edits, pending/error |

## Deliberately absent (add at the milestone that needs it)

- **Any settings write.** Plan §6/§7 require explicit authorization per device; the MSI and
  VXE probes are read-only because their protocols are undocumented or owned by vendor
  software. Add a write path only with a documented current-value snapshot and a recovery
  step.
- Hotplug/events: `Event::DeviceChanged` is modelled but nothing emits it; discovery runs
  once at startup. The `Resync` path is wired so M2 can push without a redesign.
- SQLite profiles, migrations, tray, autostart, signing → M3.
- One client at a time (sequential accept). `ponytail:` markers in `ipc.rs`/`main.rs` name
  the ceiling.
- Pipe ACL is `reject_remote_clients` + per-user default. Explicit owner/session
  verification is M3 work (plan §11).

## Checks

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --release --locked
cargo run --release --example caps     # re-read descriptors
```

## Gotchas found while building this

- **eframe's `wgpu` feature enables no wgpu backend.** Without an explicit `wgpu`
  dependency the GUI panics at startup: `No wgpu backend feature ... was enabled`.
  Fixed by depending on `wgpu` with `features = ["dx12", "vulkan"]`.
- `windows` crate feature is `Win32_Devices_HumanInterfaceDevice`, not `Win32_Devices_Hid`.
  It is a **dev-dependency only** (used by `examples/caps.rs`), so the shipped runtime
  does not link it.
- **QMK raw HID has zero-length feature reports.** `get_feature_report` returns
  `Incorrect function` on page `0xff60`; the protocol is output reports + input reports.
  Any VIA probe that uses feature reports is wrong by construction.
- Measured on this machine (release, 2 demo devices): runtime 1.3 MB private,
  GUI 315 MB private. Both are far above the plan's provisional budgets
  (40 MiB / 160 MiB), so §12 calibration is real work, not a formality.
