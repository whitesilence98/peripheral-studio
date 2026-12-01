//! Compiled-in adapters (M2).
//!
//! Reading is the default: every `read` below only queries. The single exception is
//! the VXE dongle, whose DPI stage has a documented and read-back-verified write
//! frame (`atk::write_dpi`), so that device alone is marked `writable`. Nothing
//! here mutates a device without that authorization (plan §6, §7).
//!
//! Matching is on exact vendor/product id plus the interface usage page the
//! protocol actually lives on. Never on a product or brand string (§5).
use peripheral_core::{Device, Reading, Source};

/// Full read-only scan: enumerate, then let any matching adapter read its values.
/// Safe to call repeatedly; it opens no exclusive handle and writes nothing.
pub fn scan() -> Vec<Device> {
    let mut devices = crate::discovery::enumerate();
    augment(&mut devices);
    // Appended after `augment`, so no HID descriptor query is ever pointed at a
    // component that has no HID interface.
    devices.extend(crate::system::scan());
    devices
}

/// Attach readings to devices that have a compiled-in adapter.
pub fn augment(devices: &mut [Device]) {
    for device in devices.iter_mut() {
        let Some(hw) = device.hardware else { continue };
        match (hw.vid, hw.pid) {
            (0x05ac, 0x024f) => apply(device, via::read()),
            (0x1462, 0x7d99) => apply(device, msi::read()),
            (0x373b, 0x1085) => {
                vxe::apply(device);
                // The only device with a verified write frame; the UI reads this
                // flag to decide whether its DPI slider may do anything.
                device.writable = device.dpi.is_some();
            }
            (vid, pid) => describe(device, vid, pid),
        }
    }
}

/// Read the device's own report descriptor and report whether it declares a
/// control channel at all.
///
/// This is the one thing a WebHID client cannot do: the browser exposes a
/// collection's top-level usage and nothing else, so a client must hard-code
/// report sizes. `HidP_GetCaps` answers from the device's own descriptor.
///
/// Read-only: opens `GENERIC_READ` and sends nothing. Finding a channel only means
/// we can *talk* to the device, so `writable` stays untouched (plan §7).
fn describe(device: &mut Device, vid: u16, pid: u16) {
    let caps = crate::descriptor::describe_device(vid, pid);
    let lines = crate::descriptor::lines(&caps);
    if lines.is_empty() {
        return;
    }
    device.readings.push(crate::descriptor::summary(&caps).unwrap_or_else(|| {
        Reading::new("collection", "descriptor unreadable")
    }));
    device.readings.extend(lines);
    if device.source == Source::HidReadOnly {
        device.source = Source::AdapterReadOnly;
    }
}

/// A device only becomes `AdapterReadOnly` when a read actually came back.
fn apply(device: &mut Device, readings: Vec<Reading>) {
    if !readings.is_empty() {
        device.readings = readings;
        device.source = Source::AdapterReadOnly;
    }
}

/// Hex for display, capped so one bad report cannot bloat the frame.
fn hex(bytes: &[u8]) -> String {
    let cap = bytes.len().min(24);
    let mut out = String::with_capacity(cap * 3);
    for (i, b) in bytes[..cap].iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&format!("{b:02x}"));
    }
    if bytes.len() > cap {
        out.push_str(" …");
    }
    out
}

fn open(
    api: &hidapi::HidApi,
    vid: u16,
    pid: u16,
    page: u16,
    usage: u16,
) -> Option<hidapi::HidDevice> {
    let info = api.device_list().find(|d| {
        d.vendor_id() == vid
            && d.product_id() == pid
            && d.usage_page() == page
            && d.usage() == usage
    })?;
    api.open_path(info.path()).ok()
}

/// QMK/VIA raw HID. The GET command below only asks for the protocol version;
/// it changes no setting. Uses output+input reports because QMK raw HID has
/// zero-length feature reports (verified from the descriptor, see README).
mod via {
    use super::{Reading, hex};

    pub const PAGE: u16 = 0xff60;
    pub const USAGE: u16 = 0x0061;
    /// `id_get_protocol_version`. A query, not a mutation.
    const CMD_GET_PROTOCOL: u8 = 0x01;
    const TIMEOUT_MS: i32 = 200;

    pub fn read() -> Vec<Reading> {
        let Ok(api) = hidapi::HidApi::new() else {
            return Vec::new();
        };
        let Some(dev) = super::open(&api, 0x05ac, 0x024f, PAGE, USAGE) else {
            return Vec::new();
        };
        // Both raw-HID interfaces are probed; only the version query is sent.
        // Classic VIA uses 32-byte payloads, newer builds 64; the dongle exposes
        // both, and only one of them is actually answered.
        let mut out = Vec::new();
        for size in [32usize, 64] {
            let mut msg = vec![0u8; size + 1]; // +1 = report id 0x00
            msg[1] = CMD_GET_PROTOCOL;
            if dev.write(&msg).is_err() {
                continue;
            }
            let mut buf = vec![0u8; size + 1];
            let Ok(n) = dev.read_timeout(&mut buf, TIMEOUT_MS) else {
                continue;
            };
            // hidapi keeps the report id at index 0 when the device uses ids.
            let raw = &buf[..n];
            let body = match raw {
                [0x00, rest @ ..] => rest,
                _ => raw,
            };
            // Only claim VIA when the reply echoes our command with a plausible
            // version. Anything else is reported as bytes, never as a value
            // (plan §6: no interpretation without verified provenance).
            let value = match protocol_version(body) {
                Some(v) if valid_version(v) => format!("VIA protocol v{v} — raw {}", hex(raw)),
                _ => format!("0xff60 replied, not a VIA version reply: {}", hex(raw)),
            };
            out.push(Reading::new(format!("raw HID ({size}-byte)"), value));
        }
        out
    }

    /// Plausible VIA protocol versions are small; anything else is a misparse.
    fn valid_version(v: u16) -> bool {
        (1..=0x00ff).contains(&v)
    }

    /// Parse an `id_get_protocol_version` reply body: `[0x01, hi, lo]`.
    pub(super) fn protocol_version(body: &[u8]) -> Option<u16> {
        match body {
            [CMD_GET_PROTOCOL, hi, lo, ..] => Some(u16::from_be_bytes([*hi, *lo])),
            _ => None,
        }
    }
}

/// MSI Mystic Light (motherboard RGB). Publicly documented by OpenRGB.
/// Read-only: request the large state report and show its size. Writes are out
/// of scope while MSI Center may own the controller.
mod msi {
    use super::{Reading, hex};

    const FEATURE_ID: u8 = 0x52; // 82, 184-byte state report

    pub fn read() -> Vec<Reading> {
        let Ok(api) = hidapi::HidApi::new() else {
            return Vec::new();
        };
        let Some(dev) = super::open(&api, 0x1462, 0x7d99, 0x0001, 0x0000) else {
            return Vec::new();
        };
        let mut buf = vec![0u8; 200];
        buf[0] = FEATURE_ID;
        match dev.get_feature_report(&mut buf) {
            Ok(n) => vec![Reading::new(
                format!("Mystic Light feature 0x{FEATURE_ID:02x}"),
                format!("{n} bytes: {}", hex(&buf[1..n.min(buf.len())])),
            )],
            Err(e) => vec![Reading::new("Mystic Light feature 0x52", format!("{e}"))],
        }
    }
}

/// VXE mouse dongle. Two channels on one composite device:
///
/// - `0xff02:0x02` carries the 0x55-checksummed 16-byte frame over output/input
///   reports. The dongle answers only the commands it handles locally; anything it
///   must forward to the mouse over RF comes back silent on this receiver.
/// - `0xff04:0x02` exposes feature report 0x06 and nothing writable at any report
///   size, so it is a status surface, not a configuration channel.
///
/// Read-only: no command sent here mutates the device.
mod vxe {
    use super::{Reading, hex};
    use crate::atk;
    use peripheral_core::{Device, DpiCapability};

    const FEATURE_ID: u8 = 0x06;

    pub fn apply(device: &mut Device) {
        let Ok(api) = hidapi::HidApi::new() else {
            return;
        };
        let mut out = Vec::new();
        if let Some(dev) = super::open(&api, 0x373b, 0x1085, 0xff02, 0x0002) {
            if atk::awake(&dev) {
                framed(&dev, &mut out);
                settings(&dev, device, &mut out);
            } else {
                // A dozing mouse costs nine retry sets if every command is tried,
                // so say this once and stop. The next 2 s rescan finds it awake.
                out.push(Reading::new(
                    "receiver",
                    "mouse asleep or out of range — no settings read",
                ));
            }
        }
        feature(&api, &mut out);
        super::apply(device, out);
    }

    /// Receiver-local state. Each `None` is reported, never hidden: a silent reply
    /// is the actual reason no settings can be shown (§6 — no guessing).
    fn framed(dev: &hidapi::HidDevice, out: &mut Vec<Reading>) {
        match atk::exchange(dev, atk::CMD_ONLINE, &[0; 4], atk::TIMEOUT) {
            // The reply carries only the state byte; the RF id lives in the pairing
            // reply, so do not print an empty one here.
            Some(d) if !d.is_empty() => {
                out.push(Reading::new("receiver", online_label(d[0])));
                if let Some(rf) = d.get(2..5).filter(|rf| rf.len() == 3) {
                    out.push(Reading::new("rf id", hex(rf)));
                }
            }
            _ => out.push(Reading::new("receiver", "no online reply")),
        }
        match atk::exchange(dev, atk::CMD_PAIRING, &[0; 4], atk::TIMEOUT) {
            Some(d) if d.len() >= 2 => out.push(Reading::new(
                "pairing",
                format!("status {}  {} s left", d[0], d[1]),
            )),
            _ => {}
        }
        match atk::exchange(dev, atk::CMD_CIDMID, &[0; 4], atk::TIMEOUT) {
            Some(d) if d.len() >= 2 => out.push(Reading::new(
                "mouse identity",
                format!("cid {}  mid {}", d[0], d[1]),
            )),
            _ => out.push(Reading::new(
                "mouse identity",
                "no CID/MID reply — the dongle did not forward the query, so no \
                 model-specific settings can be read",
            )),
        }
        if let Some(d) = atk::exchange(dev, atk::CMD_VERSION, &[0; 4], atk::TIMEOUT)
            && d.len() >= 2
        {
            out.push(Reading::new("firmware", format!("{}.{:02}", d[0], d[1])));
        }
        if let Some(d) = atk::exchange(dev, atk::CMD_BATTERY, &[0; 4], atk::TIMEOUT)
            && !d.is_empty()
        {
            let charging = d.get(1).is_some_and(|c| *c != 0);
            out.push(Reading::new(
                "battery",
                if charging {
                    format!("{}%  charging", d[0].min(100))
                } else {
                    format!("{}%", d[0].min(100))
                },
            ));
        }
    }

    /// EEPROM rows that are decoded here and now. Anything undecodable stays a
    /// hex string under `raw` rather than becoming a number nobody verified.
    fn settings(dev: &hidapi::HidDevice, device: &mut Device, out: &mut Vec<Reading>) {
        let Some(system) = atk::read_row(dev, atk::REG_SYSTEM, 10) else {
            return;
        };
        let stage_count = atk::pair(&system, 1).unwrap_or(1).clamp(1, 8);
        let active = atk::pair(&system, 2).unwrap_or(0).min(stage_count - 1);

        if let Some(hz) = atk::pair(&system, 0).and_then(atk::polling_hz) {
            out.push(Reading::new("polling rate", format!("{hz} Hz")));
        }
        if let Some(lod) = atk::read_row(dev, atk::REG_LOD, 2).and_then(|r| atk::pair(&r, 0)) {
            out.push(Reading::new(
                "lift-off distance",
                match lod {
                    1 => "1 mm".to_string(),
                    2 => "2 mm".to_string(),
                    other => format!("code {other}"),
                },
            ));
        }
        if let Some(adv) = atk::read_row(dev, atk::REG_ADVANCED, 10) {
            if let Some(ms) = atk::pair(&adv, 0) {
                out.push(Reading::new("debounce", format!("{ms} ms")));
            }
            if let Some(sync) = atk::pair(&adv, 1) {
                out.push(Reading::new("motion sync", if sync != 0 { "on" } else { "off" }));
            }
        }

        // DPI stages: four bytes each from 0x000c, `stage_count` of them.
        let mut stages = Vec::new();
        for index in 0..stage_count {
            let addr = atk::REG_DPI + index as u16 * 4;
            let Some(row) = atk::read_row(dev, addr, 4) else { break };
            match atk::dpi_stage(&row) {
                Some((x, y)) => {
                    stages.push(x);
                    if index == active {
                        // A real capability, so the detail pane's control is real.
                        device.dpi = Some(DpiCapability {
                            min: 200,
                            max: 18000,
                            step: 50,
                            current: x,
                        });
                        out.push(Reading::new(
                            "dpi",
                            if x == y {
                                format!("{x}")
                            } else {
                                format!("{x} × {y}  (separate axes)")
                            },
                        ));
                    }
                }
                None => break,
            }
        }
        if !stages.is_empty() {
            let list: Vec<String> = stages.iter().map(u16::to_string).collect();
            out.push(Reading::new(
                "dpi stages",
                format!("{}  (active {})", list.join(" / "), active + 1),
            ));
        }
    }

    /// Feature 0x06 on `0xff04`. Real bytes, but nothing here is a setting.
    fn feature(api: &hidapi::HidApi, out: &mut Vec<Reading>) {
        let Some(dev) = super::open(api, 0x373b, 0x1085, 0xff04, 0x0002) else {
            return;
        };
        let mut buf = vec![0u8; 32];
        buf[0] = FEATURE_ID;
        match dev.get_feature_report(&mut buf) {
            Ok(n) => out.push(Reading::new(
                format!("status feature 0x{FEATURE_ID:02x}"),
                format!("{n} bytes: {}", hex(&buf[1..n.min(buf.len())])),
            )),
            Err(e) => out.push(Reading::new("status feature 0x06", format!("{e}"))),
        }
    }

    fn online_label(status: u8) -> &'static str {
        match status {
            1 => "mouse online",
            0 => "mouse offline",
            _ => "unknown state",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{hex, via};

    #[test]
    fn via_reply_parsing() {
        assert_eq!(via::protocol_version(&[0x01, 0x00, 0x0c]), Some(12));
        assert_eq!(via::protocol_version(&[0x01, 0x00, 0x0c, 0xff]), Some(12));
        assert_eq!(via::protocol_version(&[0x02, 0x00, 0x0c]), None);
        assert_eq!(via::protocol_version(&[0x01]), None);
        assert_eq!(via::protocol_version(&[]), None);
    }

    #[test]
    fn hex_is_bounded() {
        assert_eq!(hex(&[0x01, 0xab]), "01 ab");
        assert_eq!(hex(&[]), "");
        let long = hex(&[0u8; 64]);
        assert!(long.ends_with('…'));
        assert!(long.len() < 100);
    }
}
