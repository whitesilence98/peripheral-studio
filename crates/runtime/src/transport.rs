//! Transport boundary. The real HID implementation is the only writer in the
//! runtime, and it is verified: a write is only reported as applied when the
//! device reads back the value that was written (plan §7).
use peripheral_core::{DeviceId, HardwareId, SettingField};

pub trait Transport {
    /// Apply one setting; `Ok(None)` means the device cannot read back.
    fn write_setting(
        &mut self,
        hardware: HardwareId,
        device: DeviceId,
        field: SettingField,
        value: u16,
    ) -> Result<Option<u16>, String>;
}

/// Deterministic in-memory transport: echoes the write as the read-back.
#[derive(Default)]
pub struct FakeTransport;

impl FakeTransport {
    pub fn new() -> Self {
        Self
    }
}

impl Transport for FakeTransport {
    fn write_setting(
        &mut self,
        _hardware: HardwareId,
        _device: DeviceId,
        _field: SettingField,
        value: u16,
    ) -> Result<Option<u16>, String> {
        Ok(Some(value))
    }
}

/// Fails every write, like an unsupported/access-denied endpoint.
#[cfg(test)]
pub struct DeniedTransport;

#[cfg(test)]
impl Transport for DeniedTransport {
    fn write_setting(
        &mut self,
        _hardware: HardwareId,
        _device: DeviceId,
        _field: SettingField,
        _value: u16,
    ) -> Result<Option<u16>, String> {
        Err("access denied".into())
    }
}

/// Real HID writes. Dispatches on the same `(vid, pid)` pairs `adapters` uses to
/// read, so a device that cannot be read can never be written.
pub struct HidTransport;

impl Transport for HidTransport {
    fn write_setting(
        &mut self,
        hardware: HardwareId,
        _device: DeviceId,
        field: SettingField,
        value: u16,
    ) -> Result<Option<u16>, String> {
        match (hardware.vid, hardware.pid) {
            (0x373b, 0x1085) => crate::atk::write_setting(field, value),
            (vid, pid) => Err(format!("no write path for {vid:04x}:{pid:04x}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hw() -> HardwareId {
        HardwareId {
            vid: 0x373b,
            pid: 0x1085,
        }
    }

    #[test]
    fn fake_echoes_write() {
        assert_eq!(
            FakeTransport::new()
                .write_setting(hw(), DeviceId(1), SettingField::Dpi, 1600)
                .unwrap(),
            Some(1600)
        );
    }

    #[test]
    fn denied_transport_never_succeeds() {
        assert!(
            DeniedTransport
                .write_setting(hw(), DeviceId(1), SettingField::Dpi, 1600)
                .is_err()
        );
    }

    /// The dispatch table must reject anything the read adapters do not cover,
    /// rather than falling through to a generic write.
    #[test]
    fn unknown_hardware_is_refused_before_any_hid_call() {
        let err = HidTransport
            .write_setting(
                HardwareId {
                    vid: 0x1532,
                    pid: 0xb007,
                },
                DeviceId(1),
                SettingField::Dpi,
                1600,
            )
            .unwrap_err();
        assert!(err.contains("no write path"), "{err}");
    }
}
