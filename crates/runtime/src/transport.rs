//! Transport boundary. Fake now, real HID at M2 behind the same trait.
use peripheral_core::DeviceId;

pub trait Transport {
    /// Apply a DPI value; `Ok(None)` means the device cannot read back.
    fn write_dpi(&mut self, device: DeviceId, dpi: u16) -> Result<Option<u16>, String>;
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
    fn write_dpi(&mut self, _device: DeviceId, dpi: u16) -> Result<Option<u16>, String> {
        Ok(Some(dpi))
    }
}

/// Fails every write, like an unsupported/access-denied endpoint.
#[cfg(test)]
pub struct DeniedTransport;

#[cfg(test)]
impl Transport for DeniedTransport {
    fn write_dpi(&mut self, _device: DeviceId, _dpi: u16) -> Result<Option<u16>, String> {
        Err("access denied".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_echoes_write() {
        assert_eq!(
            FakeTransport::new().write_dpi(DeviceId(1), 1600).unwrap(),
            Some(1600)
        );
    }

    #[test]
    fn denied_transport_never_succeeds() {
        assert!(DeniedTransport.write_dpi(DeviceId(1), 1600).is_err());
    }
}
