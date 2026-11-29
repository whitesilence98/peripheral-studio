//! ATK/VXE configuration transport. Read-only: no command here mutates the device.
//!
//! Framing inherited from Endgame Gear WE: report id `0x08`, 16-byte payload, every
//! frame sums to `0x55`. Sent as output reports and answered on input reports —
//! NOT feature reports. `hidapi` keeps the report id at index 0, so a reply's data
//! starts at index 6 (WebHID drops the id, hence OpenMouse's offset of 5).
//!
//! Re-derived independently from published wire captures; no AGPL source copied.
use std::time::Duration;

pub const REPORT_ID: u8 = 0x08;
pub const FRAME: usize = 16;
const CHECKSUM: u8 = 0x55;
pub const TIMEOUT: Duration = Duration::from_millis(700);
/// One retry set: a sleeping mouse needs a couple of frames before it answers.
const ATTEMPTS: usize = 3;

pub const CMD_ONLINE: u8 = 0x03;
pub const CMD_BATTERY: u8 = 0x04;
pub const CMD_PAIRING: u8 = 0x06;
pub const CMD_READ_EEPROM: u8 = 0x08;
pub const CMD_CIDMID: u8 = 0x10;
pub const CMD_VERSION: u8 = 0x12;

/// Build the 17 bytes handed to `write`: report id, then 16 payload bytes.
pub fn frame(cmd: u8, data: &[u8]) -> [u8; FRAME + 1] {
    let mut out = [0u8; FRAME + 1];
    out[0] = REPORT_ID;
    out[1] = cmd;
    for (slot, byte) in out[2..FRAME].iter_mut().zip(data) {
        *slot = *byte;
    }
    let sum = out[..FRAME].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    out[FRAME] = CHECKSUM.wrapping_sub(sum);
    out
}

/// A reply is valid only when the command matches, the status byte is 0 and the
/// whole frame sums to `0x55`. Anything else is some other device talking.
///
/// Returns the reported data slice, whose length is `reply[5]` capped at 10.
pub fn accept(reply: &[u8], cmd: u8) -> Option<&[u8]> {
    if reply.len() < FRAME + 1 || reply[1] != cmd || reply[2] != 0 {
        return None;
    }
    let sum = reply[..FRAME].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    if sum.wrapping_add(reply[FRAME]) != CHECKSUM {
        return None;
    }
    let len = (reply[5] as usize).min(10);
    reply.get(6..6 + len)
}

fn accept_len(reply: &[u8], cmd: u8) -> Option<usize> {
    accept(reply, cmd).map(|d| d.len())
}

pub const REG_SYSTEM: u16 = 0x0000;
pub const REG_LOD: u16 = 0x000a;
pub const REG_DPI: u16 = 0x000c;
pub const REG_ADVANCED: u16 = 0x00a9;
pub const REG_ANGLE: u16 = 0x00bd;
pub const REG_LIVE: u16 = 0x0070;

/// Read a run of EEPROM bytes. `None` when the mouse did not answer.
pub fn read_row(dev: &hidapi::HidDevice, addr: u16, len: u8) -> Option<Vec<u8>> {
    let data = [0, (addr >> 8) as u8, (addr & 0xff) as u8, len];
    exchange(dev, CMD_READ_EEPROM, &data, TIMEOUT)
}

/// One `(value, checksum)` pair. ATK stores settings as value/checksum pairs that
/// each sum to `0x55`, so a pair that does not add up is not a value.
pub fn pair(row: &[u8], index: usize) -> Option<u8> {
    let value = *row.get(index * 2)?;
    let check = *row.get(index * 2 + 1)?;
    (value.wrapping_add(check) == CHECKSUM).then_some(value)
}

/// Report-rate code → Hz. `None` for a code the table does not name.
pub fn polling_hz(code: u8) -> Option<u32> {
    Some(match code {
        0x08 => 125,
        0x04 => 250,
        0x02 => 500,
        0x01 => 1000,
        0x10 => 2000,
        0x20 => 4000,
        0x40 => 8000,
        _ => return None,
    })
}

/// PAW3395SE DPI codes: 1..=235 with a fixed set of invalid values skipped, so a
/// code maps to `(index + 1) * 50`. Nibble bit 1 doubles results above 5000.
pub fn dpi_paw3395se(byte: u8, nibble: u8) -> Option<u16> {
    const INVALID: [u8; 35] = [
        7, 13, 20, 26, 33, 40, 46, 53, 60, 66, 73, 80, 86, 93, 100, 106, 113, 120, 126, 133, 140,
        146, 153, 160, 166, 173, 180, 186, 193, 200, 206, 213, 220, 226, 233,
    ];
    if nibble & !2 != 0 || byte == 0 || byte > 235 || INVALID.contains(&byte) {
        return None;
    }
    let index = (1..=byte).filter(|c| !INVALID.contains(c)).count() - 1;
    let base = ((index + 1) * 50) as u16;
    if nibble & 2 != 0 {
        return (base > 5000).then_some(base * 2);
    }
    Some(base)
}

/// Decode one 4-byte DPI stage: `[x, y, packed nibbles, checksum]`.
pub fn dpi_stage(stage: &[u8]) -> Option<(u16, u16)> {
    if stage.len() < 4 {
        return None;
    }
    let sum = stage[..4].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    if sum != CHECKSUM {
        return None;
    }
    let x = dpi_paw3395se(stage[0], stage[2] & 0x0f)?;
    let y = dpi_paw3395se(stage[1], (stage[2] >> 4) & 0x0f)?;
    Some((x, y))
}

/// Send one command and wait for its matching reply. `None` = silent, which is a
/// real answer on some receivers and must not be papered over.
pub fn exchange(
    dev: &hidapi::HidDevice,
    cmd: u8,
    data: &[u8],
    timeout: Duration,
) -> Option<Vec<u8>> {
    exchange_n(dev, cmd, data, timeout, ATTEMPTS)
}

/// Is the mouse awake? Two short attempts, no more.
///
/// Every other command costs a full retry set when the mouse is asleep — measured
/// at ~2 s each, nine of them — so this gate has to be cheap. A dozing mouse must
/// cost about a second, not twenty seconds of nothing.
///
/// Why not one attempt: a freshly opened handle regularly misses the first reply,
/// and a gate that lies hides nine readings that would have worked.
pub fn awake(dev: &hidapi::HidDevice) -> bool {
    exchange_n(dev, CMD_ONLINE, &[0; 4], Duration::from_millis(500), 2)
        .is_some_and(|d| d.first() == Some(&1))
}

fn exchange_n(
    dev: &hidapi::HidDevice,
    cmd: u8,
    data: &[u8],
    timeout: Duration,
    attempts: usize,
) -> Option<Vec<u8>> {
    for _ in 0..attempts {
        if dev.write(&frame(cmd, data)).is_err() {
            continue;
        }
        let mut buf = [0u8; 65];
        let deadline = std::time::Instant::now() + timeout;
        while std::time::Instant::now() < deadline {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let Ok(n) = dev.read_timeout(&mut buf, left.as_millis().max(1) as i32) else {
                break;
            };
            if n == 0 {
                continue;
            }
            if let Some(len) = accept_len(&buf[..n], cmd) {
                return Some(buf[6..6 + len].to_vec());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_matches_the_vendor_capture() {
        // 3554:f58a, id=8, CID/MID query, exactly as captured on the wire.
        assert_eq!(
            frame(CMD_CIDMID, &[0; 4]),
            [0x08, 0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x3d]
        );
        // Online query from the same capture.
        assert_eq!(
            frame(CMD_ONLINE, &[0; 4]),
            [0x08, 0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x4a]
        );
    }

    #[test]
    fn every_frame_sums_to_0x55() {
        for cmd in [CMD_ONLINE, CMD_BATTERY, CMD_PAIRING, CMD_READ_EEPROM, CMD_CIDMID] {
            let f = frame(cmd, &[1, 2, 3, 4]);
            let sum = f[..FRAME].iter().fold(0u8, |a, b| a.wrapping_add(*b));
            assert_eq!(sum.wrapping_add(f[FRAME]), CHECKSUM);
        }
    }

    #[test]
    fn replies_need_a_valid_checksum() {
        // Live reply to the online query on this machine.
        let good = [
            0x08, 0x03, 0, 0, 0, 1, 0, 0x5a, 0xf1, 0xe7, 0, 0, 0, 0, 0, 0, 0x17,
        ];
        assert_eq!(accept(&good, CMD_ONLINE), Some(&[0u8][..]));
        let mut bad = good;
        bad[7] = 0xff;
        assert!(accept(&bad, CMD_ONLINE).is_none(), "bad checksum");
        assert!(accept(&good, CMD_CIDMID).is_none(), "wrong command");
        assert!(accept(&good[..8], CMD_ONLINE).is_none(), "short frame");
    }

    #[test]
    fn status_byte_must_be_zero() {
        let mut reply = [
            0x08, 0x03, 0, 0, 0, 1, 0, 0x5a, 0xf1, 0xe7, 0, 0, 0, 0, 0, 0, 0x17,
        ];
        // Change the status byte and repair the checksum: still rejected.
        reply[2] = 1;
        let sum = reply[..FRAME].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        reply[FRAME] = CHECKSUM.wrapping_sub(sum);
        assert!(accept(&reply, CMD_ONLINE).is_none());
    }

    /// Rows below were read from a VXE R1 SE+ (`373b:1085`, CID/MID `2,32`) on this
    /// machine, so these assert against hardware rather than a transcription.
    #[test]
    fn system_row_decodes_to_1000_hz_with_one_active_stage() {
        let row = [0x01, 0x54, 0x01, 0x54, 0x00, 0x55, 0x00, 0x55, 0x00, 0x55];
        assert_eq!(pair(&row, 0).and_then(polling_hz), Some(1000));
        assert_eq!(pair(&row, 1), Some(1), "one DPI stage");
        assert_eq!(pair(&row, 2), Some(0), "stage 0 active");
    }

    #[test]
    fn a_pair_that_does_not_sum_to_0x55_is_not_a_value() {
        assert_eq!(pair(&[0x02, 0x53], 0), Some(2));
        assert_eq!(pair(&[0x02, 0x52], 0), None, "sum 0x54");
    }

    #[test]
    fn advanced_row_decodes_debounce_and_motion_sync() {
        let row = [0x04, 0x51, 0x01, 0x54, 0x5a, 0xfb, 0x00, 0x55, 0x00, 0x55];
        assert_eq!(pair(&row, 0), Some(4), "4 ms debounce");
        assert_eq!(pair(&row, 1), Some(1), "motion sync on");
    }

    #[test]
    fn dpi_stage_decodes_both_axes() {
        // Read from the mouse: stage 1 = 1800 DPI, stage 2 = 2000 DPI.
        assert_eq!(dpi_stage(&[0x2a, 0x2a, 0x00, 0x01]), Some((1800, 1800)));
        assert_eq!(dpi_stage(&[0x2f, 0x2f, 0x00, 0xf7]), Some((2000, 2000)));
        // A stage whose bytes do not sum to 0x55 is refused, not guessed.
        assert_eq!(dpi_stage(&[0x2a, 0x2a, 0x00, 0x02]), None);
        // Separate axes: x nibble in bits 0-3, y nibble in bits 4-7.
        assert_eq!(dpi_stage(&[0x2a, 0x2f, 0x00, 0xfc]), Some((1800, 2000)));
    }

    #[test]
    fn paw3395se_code_table_skips_the_documented_invalid_values() {
        assert_eq!(dpi_paw3395se(1, 0), Some(50));
        assert_eq!(dpi_paw3395se(6, 0), Some(300), "6 valid codes up to here");
        assert_eq!(dpi_paw3395se(7, 0), None, "7 is not a valid code");
        assert_eq!(dpi_paw3395se(42, 0), Some(1800), "the measured active stage");
        assert_eq!(dpi_paw3395se(47, 0), Some(2000));
        assert_eq!(dpi_paw3395se(0, 0), None);
    }

    #[test]
    fn doubling_flag_only_applies_above_5000_dpi() {
        // Base 300 doubled is refused; base 6000 doubled is 12000.
        assert_eq!(dpi_paw3395se(6, 2), None);
        let base_6000 = dpi_paw3395se(141, 0).unwrap();
        assert_eq!(base_6000, 6000);
        assert_eq!(dpi_paw3395se(141, 2), Some(12000));
        // Unknown extension bits are not a DPI value.
        assert_eq!(dpi_paw3395se(42, 4), None);
    }

    #[test]
    fn polling_table_covers_the_1k_receiver_ceiling() {
        assert_eq!(polling_hz(0x01), Some(1000));
        assert_eq!(polling_hz(0x08), Some(125));
        assert_eq!(polling_hz(0x40), Some(8000), "8K exists on other transports");
        assert_eq!(polling_hz(0x03), None);
    }
}
