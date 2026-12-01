//! Typed, versioned IPC contract shared by runtime and desktop.
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 2;
/// Per-user named pipe. M1: a single GUI client. Real access policy at M3 (plan §11).
pub const PIPE_NAME: &str = r"\\.\pipe\peripheral-studio-m1";
/// Hard cap on a single framed message. Plan §11: bound lengths before parsing.
pub const MAX_FRAME: usize = 64 * 1024;

pub type Revision = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DeviceId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceKind {
    Keyboard,
    Mouse,
    Headset,
    /// A mousepad with lighting, not a mouse. Its firmware declares a mouse
    /// collection for the surface, so usage alone cannot tell them apart.
    Mousepad,
    Dock,
    /// HID device whose usage is none of the above (embedded controller,
    /// receiver vendor collection, RGB).
    Other,
    /// A component with no device protocol of its own (motherboard, CPU, RAM,
    /// GPU, disk). Read from Windows, never talked to directly.
    System,
}

/// Stable hardware identity for adapter matching. Never a brand claim (plan §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareId {
    pub vid: u16,
    pub pid: u16,
}

/// Connection/access state. Separate from per-feature support status (plan §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Connection {
    Detected,
    Ready,
    Busy,
    Degraded,
    Disconnected,
}

impl std::fmt::Display for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Self::Detected => "detected",
            Self::Ready => "ready",
            Self::Busy => "busy",
            Self::Degraded => "degraded",
            Self::Disconnected => "disconnected",
        };
        f.write_str(s)
    }
}

/// Where a row came from. Every row is real hardware; there are no demo devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// Real device seen by enumeration only. No adapter, so no settings.
    HidReadOnly,
    /// Real device with a compiled-in adapter that could be queried successfully.
    AdapterReadOnly,
    /// No device protocol exists; the values are what Windows reports about it.
    SystemInventory,
}

/// One value a device actually reported. Read-only in M2: no write path exists yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub label: String,
    pub value: String,
}

impl Reading {
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: DeviceId,
    pub name: String,
    pub kind: DeviceKind,
    pub connection: Connection,
    pub source: Source,
    /// `None` = this device has no DPI capability at all (not "0 dpi").
    pub dpi: Option<DpiCapability>,
    /// `true` only when a compiled-in adapter has a write path whose frame was
    /// verified against this device. Read-only devices keep it `false`, so the
    /// UI never shows a control that cannot work.
    #[serde(default)]
    pub writable: bool,
    /// Values read from the device by a compiled-in adapter. Empty when no adapter exists.
    #[serde(default)]
    pub readings: Vec<Reading>,
    /// USB ids, when the device came from enumeration.
    #[serde(default)]
    pub hardware: Option<HardwareId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DpiCapability {
    pub min: u16,
    pub max: u16,
    pub step: u16,
    pub current: u16,
}

/// The writable settings this contract can carry. One variant per control that
/// has a verified write frame; adding one here is the only way to widen the API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettingField {
    Dpi,
}

impl std::fmt::Display for SettingField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Dpi => "DPI",
        })
    }
}

impl DpiCapability {
    pub fn clamp(&self, v: u16) -> u16 {
        let v = v.clamp(self.min, self.max);
        let n = (v - self.min) / self.step;
        self.min + n * self.step
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub revision: Revision,
    pub devices: Vec<Device>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestId(pub u64);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    Snapshot,
    Set {
        request: RequestId,
        device: DeviceId,
        field: SettingField,
        value: u16,
        /// Optimistic concurrency: reject if the device moved past this revision.
        expected_revision: Revision,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Reply {
    Snapshot(Snapshot),
    Applied {
        request: RequestId,
        device: DeviceId,
        field: SettingField,
        value: u16,
        /// Read back after the write. `None` = unsupported, so unverified (plan §7).
        verified: Option<u16>,
        /// New server revision after the committed write.
        revision: Revision,
    },
    Rejected {
        request: RequestId,
        reason: String,
    },
}

/// Runtime → client push. Revision increases monotonically within a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Event {
    DeviceChanged(Device),
    DeviceRemoved(DeviceId),
    Resync { revision: Revision },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ServerMsg {
    Hello { protocol: u32 },
    Reply(Reply),
    Event(Event),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ClientMsg {
    Hello { protocol: u32 },
    Request(Request),
}

/// Encode `value` as a length-prefixed JSON frame.
pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    let body = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    if body.len() > MAX_FRAME {
        return Err(format!("frame too large: {} > {MAX_FRAME}", body.len()));
    }
    let mut out = Vec::with_capacity(4 + body.len());
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

/// Decode one frame from `buf`, returning the value and bytes consumed.
pub fn decode<T: for<'de> Deserialize<'de>>(buf: &[u8]) -> Result<Option<(T, usize)>, String> {
    let Some(head) = buf.get(..4) else {
        return Ok(None);
    };
    let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
    if len > MAX_FRAME {
        return Err(format!("declared frame too large: {len} > {MAX_FRAME}"));
    }
    let end = 4 + len;
    let Some(body) = buf.get(4..end) else {
        return Ok(None);
    };
    let value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    Ok(Some((value, end)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_partial_frame() {
        let msg = ClientMsg::Request(Request::Snapshot);
        let bytes = encode(&msg).unwrap();
        // Every prefix shorter than a full frame must decode as "need more".
        for cut in 0..bytes.len() {
            assert!(decode::<ClientMsg>(&bytes[..cut]).unwrap().is_none());
        }
        let (got, used) = decode::<ClientMsg>(&bytes).unwrap().unwrap();
        assert_eq!(got, msg);
        assert_eq!(used, bytes.len());
    }

    #[test]
    fn oversized_declared_length_rejected_before_alloc() {
        let mut buf = ((MAX_FRAME + 1) as u32).to_be_bytes().to_vec();
        buf.extend_from_slice(b"{}");
        assert!(decode::<ClientMsg>(&buf).is_err());
    }

    #[test]
    fn malformed_body_rejected() {
        let mut buf = 2u32.to_be_bytes().to_vec();
        buf.extend_from_slice(b"[]");
        assert!(decode::<ClientMsg>(&buf).is_err());
    }

    #[test]
    fn dpi_clamps_to_step() {
        let cap = DpiCapability {
            min: 400,
            max: 3200,
            step: 100,
            current: 800,
        };
        assert_eq!(cap.clamp(0), 400);
        assert_eq!(cap.clamp(9999), 3200);
        assert_eq!(cap.clamp(857), 800);
    }
}
