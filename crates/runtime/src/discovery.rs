//! Read-only HID enumeration. Never opens a handle, never writes (plan §6).
use std::collections::BTreeMap;

use peripheral_core::*;

const GENERIC_DESKTOP: u16 = 0x0001;

/// Enumerate present HID devices, grouped to one row per VID:PID pair.
///
/// ponytail: grouping by VID:PID collapses a receiver's children and identical
/// models into one row. Real identity (serial/container/interface) is M2 work;
/// showing duplicate rows would be worse than showing one honest row.
pub fn enumerate() -> Vec<Device> {
    let Ok(api) = hidapi::HidApi::new() else {
        return Vec::new();
    };
    // One candidate per VID:PID, kept by precedence: a composite device exposes
    // several collections and only one of them is the device's primary one.
    let mut by_key: BTreeMap<(u16, u16), (Score, DeviceKind, Option<String>)> = BTreeMap::new();
    for info in api.device_list() {
        let key = (info.vendor_id(), info.product_id());
        let kind = classify(info.usage_page(), info.usage());
        let score = score(
            info.usage_page() == GENERIC_DESKTOP,
            info.interface_number(),
            kind,
        );
        // Windows reports an empty string rather than `None` for the built-in
        // devices, which would otherwise render as a bare "  (045e:0000)".
        let name = clean(info.product_string()).or_else(|| clean(info.manufacturer_string()));
        match by_key.get_mut(&key) {
            Some(slot) => {
                if score > slot.0 {
                    slot.0 = score;
                    slot.1 = kind;
                }
                if slot.2.is_none() {
                    slot.2 = name;
                }
            }
            None => {
                by_key.insert(key, (score, kind, name));
            }
        }
    }
    let mut out = Vec::new();
    for ((vid, pid), (_, kind, name)) in by_key {
        if out.len() >= 32 {
            break;
        }
        let name = name.unwrap_or_else(|| "Unknown HID device".into());
        out.push(Device {
            // Stable across rescans and reboots: derived from the USB ids, not a
            // list index, so a device never appears to change identity.
            id: DeviceId(1000 + ((vid as u64) << 16 | pid as u64)),
            name: format!("{name}  ({vid:04x}:{pid:04x})"),
            kind,
            connection: Connection::Detected,
            source: Source::HidReadOnly,
            dpi: None,
            writable: false,
            readings: Vec::new(),
            hardware: Some(HardwareId { vid, pid }),
        });
    }
    out
}

/// Sort key for "is this the device's primary collection"; higher wins.
type Score = (u8, i32, u8);

/// Pick the primary collection: the lowest-numbered generic-desktop interface.
///
/// Measured, not guessed: a Razer DeathAdder (`1532:b007`) reports `MI_00` usage 2
/// (mouse) and `MI_01`/`MI_02` usage 6 (keyboard emulation), and the Firefly
/// (`1532:0c08`) has the same shape. Ranking by usage alone labelled both mice as
/// keyboards. Ordering by interface number instead follows the vendor's own
/// "interface 0 is the device" convention.
///
/// Windows "converted devices" report interface `-1`, which cannot be ordered, so
/// they fall back to the usage rank.
fn score(generic_desktop: bool, iface: i32, kind: DeviceKind) -> Score {
    let primary = if iface >= 0 { -iface } else { i32::MIN };
    (generic_desktop as u8, primary, rank(kind))
}

/// `None` for absent *and* empty, so a blank product string never becomes a name.
fn clean(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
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

/// Tie-break when no interface can be ordered. A keyboard outranks a mouse only
/// because a keyboard reports one collection where a dongle reports several.
fn rank(kind: DeviceKind) -> u8 {
    match kind {
        DeviceKind::Keyboard => 2,
        DeviceKind::Mouse => 1,
        DeviceKind::Other => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::{clean, classify, score};
    use peripheral_core::DeviceKind;

    #[test]
    fn only_generic_desktop_keyboard_and_mouse_are_classified() {
        assert_eq!(classify(0x0001, 0x0006), DeviceKind::Keyboard);
        assert_eq!(classify(0x0001, 0x0002), DeviceKind::Mouse);
        assert_eq!(classify(0xff60, 0x0061), DeviceKind::Other);
        assert_eq!(classify(0x0001, 0x0080), DeviceKind::Other);
    }

    /// The real shapes measured with `examples/hid_dump`.
    #[test]
    fn primary_interface_beats_usage_rank() {
        // DeathAdder V4: iface 0 mouse, iface 1 and 2 keyboard emulation.
        let mouse = score(true, 0, DeviceKind::Mouse);
        let kbd = score(true, 1, DeviceKind::Keyboard);
        assert!(mouse > kbd, "the mouse's own collection must win");
        // Firefly V2 Pro has the identical layout.
        assert!(score(true, 0, DeviceKind::Mouse) > score(true, 1, DeviceKind::Keyboard));
        // BlackWidow: iface 0 is the keyboard.
        assert!(score(true, 0, DeviceKind::Keyboard) > score(true, 1, DeviceKind::Other));
    }

    #[test]
    fn vendor_collection_at_interface_zero_does_not_win() {
        // A vendor page at iface 0 must not outrank the real mouse at iface 1.
        assert!(
            score(true, 1, DeviceKind::Mouse) > score(false, 0, DeviceKind::Other),
            "generic desktop beats a vendor collection whatever its interface"
        );
    }

    #[test]
    fn unorderable_interfaces_fall_back_to_usage_rank() {
        // Windows "converted devices": every collection reports -1.
        assert!(
            score(true, -1, DeviceKind::Keyboard) > score(true, -1, DeviceKind::Mouse),
            "with no interface to order by, the usage rank decides"
        );
        // A numbered interface always beats an unnumbered one.
        assert!(score(true, 0, DeviceKind::Other) > score(true, -1, DeviceKind::Keyboard));
    }

    #[test]
    fn blank_product_string_is_not_a_name() {
        assert_eq!(clean(Some("")), None);
        assert_eq!(clean(Some("   ")), None);
        assert_eq!(clean(None), None);
        assert_eq!(clean(Some(" Razer ")).as_deref(), Some("Razer"));
    }
}
