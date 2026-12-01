//! In-memory authoritative device state. No OS access, so it is unit-testable.
use peripheral_core::*;

pub struct Store {
    revision: Revision,
    devices: Vec<Device>,
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

impl Store {
    /// Starts empty. The runtime never invents devices: everything here came from
    /// a scan (plan §5).
    pub fn new() -> Self {
        Self {
            revision: 1,
            devices: Vec::new(),
        }
    }

    /// Merge a fresh scan into the store.
    ///
    /// Devices that disappeared are kept rather than deleted, so a replug keeps its
    /// identity instead of looking like a new device.
    ///
    /// The revision only moves when the visible set actually changed: a rescan every
    /// couple of seconds must not invalidate a client's in-flight DPI request.
    pub fn apply_scan(&mut self, fresh: Vec<Device>) {
        let mut changed = false;
        for scanned in fresh {
            match self.devices.iter_mut().find(|d| d.id == scanned.id) {
                Some(existing) => {
                    // Keep the value the device was set to; take new readings/kind.
                    let current = existing.dpi.map(|c| c.current);
                    let mut merged = scanned;
                    if let (Some(value), Some(mut cap)) = (current, merged.dpi) {
                        cap.current = value;
                        merged.dpi = Some(cap);
                    }
                    if *existing != merged {
                        *existing = merged;
                        changed = true;
                    }
                }
                None => {
                    self.devices.push(scanned);
                    changed = true;
                }
            }
        }
        // Declaration order is display order: keyboards first, then the rest.
        self.devices.sort_by_key(|d| (d.kind as u8, d.name.clone()));
        if changed {
            self.revision += 1;
        }
    }

    pub fn revision(&self) -> Revision {
        self.revision
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            revision: self.revision,
            devices: self.devices.clone(),
        }
    }

    pub fn device(&self, id: DeviceId) -> Option<&Device> {
        self.devices.iter().find(|d| d.id == id)
    }

    /// The hardware ids a write must be dispatched on. `None` for a device that
    /// did not come from enumeration, which therefore has no write path.
    pub fn hardware(&self, id: DeviceId) -> Option<HardwareId> {
        self.device(id).and_then(|d| d.hardware)
    }

    /// Validate a write without touching state. Call this *before* the transport write,
    /// so a rejected request never leaves a half-applied value behind.
    pub fn resolve(
        &self,
        id: DeviceId,
        field: SettingField,
        value: u16,
        expected: Revision,
    ) -> Result<u16, String> {
        if expected != self.revision {
            return Err(format!(
                "conflict: expected revision {expected}, current {}",
                self.revision
            ));
        }
        let device = self.device(id).ok_or("unknown device")?;
        if !matches!(device.connection, Connection::Ready) {
            return Err(format!("device not ready: {}", device.connection));
        }
        match field {
            SettingField::Dpi => Ok(device
                .dpi
                .ok_or("device has no DPI capability")?
                .clamp(value)),
        }
    }

    /// Commit an already-validated and transport-confirmed value.
    pub fn commit(
        &mut self,
        id: DeviceId,
        field: SettingField,
        value: u16,
    ) -> Result<Device, String> {
        let device = self
            .devices
            .iter_mut()
            .find(|d| d.id == id)
            .ok_or("unknown device")?;
        match field {
            SettingField::Dpi => {
                if let Some(mut cap) = device.dpi {
                    cap.current = value;
                    device.dpi = Some(cap);
                }
            }
        }
        self.revision += 1;
        Ok(device.clone())
    }
}

#[cfg(test)]
pub fn fixture(id: u64, name: &str, current: u16) -> Device {
    Device {
        id: DeviceId(id),
        name: name.into(),
        kind: DeviceKind::Mouse,
        connection: Connection::Ready,
        source: Source::HidReadOnly,
        dpi: Some(DpiCapability {
            min: 400,
            max: 3200,
            step: 100,
            current,
        }),
        readings: Vec::new(),
        // The one adapter that has a verified write frame.
        writable: true,
        hardware: Some(HardwareId {
            vid: 0x373b,
            pid: 0x1085,
        }),
    }
}

#[cfg(test)]
impl Store {
    fn seeded() -> Self {
        let mut store = Self::new();
        store.devices = vec![
            fixture(1, "Seed Mouse", 800),
            Device {
                id: DeviceId(2),
                name: "Seed Keyboard".into(),
                kind: DeviceKind::Keyboard,
                connection: Connection::Ready,
                source: Source::HidReadOnly,
                dpi: None,
                writable: false,
                readings: Vec::new(),
                hardware: None,
            },
        ];
        store
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_store_contains_no_invented_devices() {
        let s = Store::new();
        assert!(s.snapshot().devices.is_empty());
    }

    #[test]
    fn stale_revision_is_rejected_and_writes_nothing() {
        let s = Store::seeded();
        let before = s.snapshot();
        let err = s
            .resolve(DeviceId(1), SettingField::Dpi, 1600, 999)
            .unwrap_err();
        assert!(err.starts_with("conflict"), "{err}");
        assert_eq!(s.snapshot(), before);
    }

    #[test]
    fn dpi_clamped_before_commit() {
        let mut s = Store::seeded();
        let rev = s.revision();
        let dpi = s
            .resolve(DeviceId(1), SettingField::Dpi, u16::MAX, rev)
            .unwrap();
        assert_eq!(dpi, 3200);
        s.commit(DeviceId(1), SettingField::Dpi, dpi).unwrap();
        assert_eq!(s.device(DeviceId(1)).unwrap().dpi.unwrap().current, 3200);
        assert_eq!(s.revision(), rev + 1);
    }

    #[test]
    fn device_without_capability_receives_no_write() {
        let s = Store::seeded();
        let rev = s.revision();
        assert!(
            s.resolve(DeviceId(2), SettingField::Dpi, 800, rev)
                .is_err()
        );
        assert_eq!(s.revision(), rev);
    }

    #[test]
    fn unknown_device_rejected() {
        let s = Store::seeded();
        let rev = s.revision();
        assert!(
            s.resolve(DeviceId(99), SettingField::Dpi, 800, rev)
                .is_err()
        );
        assert_eq!(s.revision(), rev);
    }

    #[test]
    fn revision_monotonic_across_writes() {
        let mut s = Store::seeded();
        let mut last = s.revision();
        for v in [1200u16, 1600, 2400] {
            let d = s
                .resolve(DeviceId(1), SettingField::Dpi, v, last)
                .unwrap();
            s.commit(DeviceId(1), SettingField::Dpi, d).unwrap();
            assert!(s.revision() > last);
            last = s.revision();
        }
    }

    #[test]
    fn rescan_replaces_readings_but_keeps_the_set_value() {
        let mut s = Store::seeded();
        s.commit(DeviceId(1), SettingField::Dpi, 2400).unwrap();
        let mut again = fixture(1, "Seed Mouse", 800);
        again.readings = vec![Reading::new("dpi", "2400")];
        s.apply_scan(vec![again]);
        let d = s.device(DeviceId(1)).unwrap();
        assert_eq!(d.readings.len(), 1, "new readings taken from the scan");
        assert_eq!(
            d.dpi.unwrap().current,
            2400,
            "local value survives a rescan"
        );
    }

    #[test]
    fn rescan_adds_new_devices_and_never_deletes() {
        let mut s = Store::seeded();
        s.apply_scan(vec![fixture(7, "Plugged in", 1000)]);
        assert!(s.device(DeviceId(7)).is_some());
        assert!(
            s.device(DeviceId(1)).is_some(),
            "a device missing from a scan is kept, not silently dropped"
        );
    }
}
