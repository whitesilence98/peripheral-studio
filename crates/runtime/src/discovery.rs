//! Read-only HID enumeration. Never opens a handle, never writes (plan §6).
use std::collections::BTreeMap;

use peripheral_core::*;

/// Enumerate present HID devices, grouped to one row per VID:PID pair.
///
/// ponytail: grouping by VID:PID collapses a receiver's children and identical
/// models into one row. Real identity (serial/container/interface) is M2 work;
/// showing duplicate rows would be worse than showing one honest row.
pub fn enumerate() -> Vec<Device> {
    let Ok(api) = hidapi::HidApi::new() else {
        return Vec::new();
    };
    // Keep the most specific usage seen per VID:PID: a composite dongle usually
    // exposes keyboard + mouse + vendor collections on one USB device.
    let mut by_key: BTreeMap<(u16, u16), (DeviceKind, Option<String>)> = BTreeMap::new();
    for info in api.device_list() {
        let key = (info.vendor_id(), info.product_id());
        let kind = classify(info.usage_page(), info.usage());
        let product = info.product_string().map(str::to_owned);
        let slot = by_key.entry(key).or_insert((kind, product));
        if rank(kind) > rank(slot.0) {
            slot.0 = kind;
        }
    }
    let mut out = Vec::new();
    for ((vid, pid), (kind, product)) in by_key {
        if out.len() >= 32 {
            break;
        }
        let name = product.unwrap_or_else(|| "Unknown HID device".into());
        out.push(Device {
            // Stable across rescans and reboots: derived from the USB ids, not a
            // list index, so a device never appears to change identity.
            id: DeviceId(1000 + ((vid as u64) << 16 | pid as u64)),
            name: format!("{name}  ({vid:04x}:{pid:04x})"),
            kind,
            connection: Connection::Detected,
            source: Source::HidReadOnly,
            dpi: None,
            readings: Vec::new(),
            hardware: Some(HardwareId { vid, pid }),
        });
    }
    out
}

/// Only the two generic desktop usages that are actually unambiguous.
/// Anything else stays `Other` rather than guessing (plan §5).
fn classify(usage_page: u16, usage: u16) -> DeviceKind {
    match (usage_page, usage) {
        (0x0001, 0x0006) => DeviceKind::Keyboard,
        (0x0001, 0x0002) => DeviceKind::Mouse,
        _ => DeviceKind::Other,
    }
}

/// Composite devices report several usages; show the most specific one.
fn rank(kind: DeviceKind) -> u8 {
    match kind {
        DeviceKind::Keyboard => 2,
        DeviceKind::Mouse => 1,
        DeviceKind::Other => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::classify;
    use peripheral_core::DeviceKind;

    #[test]
    fn only_generic_desktop_keyboard_and_mouse_are_classified() {
        assert_eq!(classify(0x0001, 0x0006), DeviceKind::Keyboard);
        assert_eq!(classify(0x0001, 0x0002), DeviceKind::Mouse);
        assert_eq!(classify(0xff60, 0x0061), DeviceKind::Other);
        assert_eq!(classify(0x0001, 0x0080), DeviceKind::Other);
    }

    #[test]
    fn keyboard_outranks_mouse_on_a_composite_dongle() {
        assert!(super::rank(DeviceKind::Keyboard) > super::rank(DeviceKind::Mouse));
        assert!(super::rank(DeviceKind::Mouse) > super::rank(DeviceKind::Other));
    }
}
