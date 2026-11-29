//! Compiled-in read-only adapters (M2).
//!
//! Every function here may only *read*. There is no write path in this module,
//! and none may be added without explicit authorization (plan §6, §7).
//!
//! Matching is on exact vendor/product id plus the interface usage page the
//! protocol actually lives on. Never on a product or brand string (§5).
use peripheral_core::{Device, Reading, Source};

/// Full read-only scan: enumerate, then let any matching adapter read its values.
/// Safe to call repeatedly; it opens no exclusive handle and writes nothing.
pub fn scan() -> Vec<Device> {
    let mut devices = crate::discovery::enumerate();
    augment(&mut devices);
    devices
}

/// Attach readings to devices that have a compiled-in adapter.
pub fn augment(devices: &mut [Device]) {
    for device in devices.iter_mut() {
        let Some(hw) = device.hardware else { continue };
        let readings = match (hw.vid, hw.pid) {
            (0x05ac, 0x024f) => via::read(),
            (0x1462, 0x7d99) => msi::read(),
            (0x373b, 0x1085) => vxe::read(),
            _ => continue,
        };
        if !readings.is_empty() {
            device.readings = readings;
            device.source = Source::AdapterReadOnly;
        }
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

/// VXE mouse dongle. No public protocol: report the raw bytes and say so.
/// No field is interpreted, and no write is attempted (§6).
mod vxe {
    use super::{Reading, hex};

    const FEATURE_ID: u8 = 0x06;

    pub fn read() -> Vec<Reading> {
        let Ok(api) = hidapi::HidApi::new() else {
            return Vec::new();
        };
        let Some(dev) = super::open(&api, 0x373b, 0x1085, 0xff04, 0x0002) else {
            return Vec::new();
        };
        let mut buf = vec![0u8; 32];
        buf[0] = FEATURE_ID;
        match dev.get_feature_report(&mut buf) {
            Ok(n) => vec![
                Reading::new(
                    format!("raw feature 0x{FEATURE_ID:02x}"),
                    format!("{n} bytes: {}", hex(&buf[1..n.min(buf.len())])),
                ),
                Reading::new("protocol", "undocumented — values unverified"),
            ],
            Err(e) => vec![Reading::new("raw feature 0x06", format!("{e}"))],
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
