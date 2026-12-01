//! Read the HID report descriptor to learn what a device actually declares.
//!
//! This is the one capability a WebHID client cannot have. The browser exposes a
//! collection's *top-level* usage and nothing else, so a client must hard-code the
//! report size and hope. `HidP_GetCaps` answers with the numbers the device wrote
//! in its own descriptor, which turns "send 90 bytes and see what comes back" into
//! "send what was declared".
//!
//! That distinction is what made the Razer probe wrong for three iterations: the
//! vendor page is declared *inside* a feature report on one collection, so no
//! top-level usage ever mentions it, and the report is 91 bytes rather than the 90
//! every reference quotes.
//!
//! Read-only: opens each path `GENERIC_READ` and sends no reports.
use peripheral_core::Reading;

/// What one collection declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capability {
    /// Top-level collection usage page/usage, the only thing WebHID would show.
    pub usage_page: u16,
    pub usage: u16,
    pub input_bytes: u16,
    pub output_bytes: u16,
    pub feature_bytes: u16,
    /// First vendor-defined (`>= 0xff00`) usage found inside an output or feature
    /// report. `None` means this collection carries no vendor channel at all.
    pub vendor: Option<(u16, u16)>,
}

impl Capability {
    /// Can anything be sent through this collection?
    pub fn writable(&self) -> bool {
        self.output_bytes > 0 || self.feature_bytes > 0
    }
}

/// One line per declared collection: usage page/usage, the three report sizes,
/// and the vendor channel when there is one.
///
/// Read-only: every number here is the device's own descriptor, sent nothing.
/// A device with several channels shows several lines rather than one summary
/// that hides the rest — the whole reason a vendor page was missed on `1532:b007`
/// for three iterations is that only the top-level usage was visible.
pub fn lines(caps: &[Capability]) -> Vec<Reading> {
    caps.iter()
        .map(|c| {
            let mut value = format!(
                "top {:#06x}:{:#06x}  in {} out {} feature {}",
                c.usage_page, c.usage, c.input_bytes, c.output_bytes, c.feature_bytes
            );
            if let Some((page, usage)) = c.vendor {
                value.push_str(&format!("  vendor {page:#06x}:{usage:#04x}"));
            }
            Reading::new("collection", value)
        })
        .collect()
}

/// One honest line for the detail pane. `None` when the collection declares no
/// vendor channel, so a device without one produces no noise.
pub fn summary(caps: &[Capability]) -> Option<Reading> {
    if let Some(c) = caps.iter().find(|c| c.vendor.is_some()) {
        let (page, usage) = c.vendor?;
        let (kind, len) = if c.feature_bytes > 0 {
            ("feature", c.feature_bytes)
        } else {
            ("output", c.output_bytes)
        };
        return Some(Reading::new(
            "control channel",
            format!("{page:#06x}:{usage:#04x} {kind} {len} B"),
        ));
    }
    // No named vendor usage, but a report a caller could still write into. Saying
    // "read-only" here would be false: the device declares the channel, Windows
    // just does not attribute a usage to it. Report the size, claim no page.
    if let Some(c) = caps.iter().find(|c| c.writable()) {
        let (kind, len) = if c.feature_bytes > 0 {
            ("feature", c.feature_bytes)
        } else {
            ("output", c.output_bytes)
        };
        return Some(Reading::new(
            "control channel",
            format!("{kind} {len} B, page unattributed"),
        ));
    }
    // Truly no report to write into: that is why no settings can ever come from
    // it, and it is not a bug in the reader.
    caps.first()
        .map(|_| Reading::new("control channel", "none declared — read-only device"))
}

/// Every collection this `vid:pid` exposes.
pub fn describe_device(vid: u16, pid: u16) -> Vec<Capability> {
    let Ok(api) = hidapi::HidApi::new() else {
        return Vec::new();
    };
    api.device_list()
        .filter(|d| d.vendor_id() == vid && d.product_id() == pid)
        .filter_map(|d| describe(&d.path().to_string_lossy()))
        .collect()
}

#[cfg(windows)]
pub fn describe(path: &str) -> Option<Capability> {
    use windows::Win32::Devices::HumanInterfaceDevice::{
        HIDP_CAPS, HIDP_REPORT_TYPE, HIDP_VALUE_CAPS, HidD_FreePreparsedData,
        HidD_GetPreparsedData, HidP_Feature, HidP_GetCaps, HidP_GetValueCaps, HidP_Output,
        PHIDP_PREPARSED_DATA,
    };
    use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE, NTSTATUS};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    /// `HIDP_STATUS_SUCCESS`
    const HIDP_OK: NTSTATUS = NTSTATUS(0x0011_0000);

    fn open_read(path: &str) -> Option<HANDLE> {
        let w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            CreateFileW(
                windows::core::PCWSTR(w.as_ptr()),
                GENERIC_READ.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
            .ok()
            .filter(|h| !h.is_invalid())
        }
    }

    unsafe fn value_caps(pd: PHIDP_PREPARSED_DATA, kind: HIDP_REPORT_TYPE) -> Vec<HIDP_VALUE_CAPS> {
        let mut len: u16 = 0;
        unsafe {
            // Sizing call: a null buffer still reports the needed count in `len`.
            let _ = HidP_GetValueCaps(kind, std::ptr::null_mut(), &mut len, pd);
            if len == 0 {
                return Vec::new();
            }
            let mut buf = vec![HIDP_VALUE_CAPS::default(); len as usize];
            if HidP_GetValueCaps(kind, buf.as_mut_ptr(), &mut len, pd) != HIDP_OK {
                return Vec::new();
            }
            buf.truncate(len as usize);
            buf
        }
    }

    unsafe fn vendor_usage(
        pd: PHIDP_PREPARSED_DATA,
        caps: &HIDP_CAPS,
    ) -> Option<(u16, u16)> {
        unsafe {
            // Feature first: a channel written as a feature report cannot also be
            // an output report, so the order is not a preference.
            for kind in [HidP_Feature, HidP_Output] {
                for c in value_caps(pd, kind) {
                    if c.UsagePage >= 0xff00 {
                        let usage = if c.IsRange {
                            c.Anonymous.Range.UsageMin
                        } else {
                            c.Anonymous.NotRange.Usage
                        };
                        return Some((c.UsagePage, usage));
                    }
                }
            }
            // Some devices declare the vendor page as the collection's own top-level
            // usage and give its fields no usage caps at all — the ITE embedded
            // controller (`048d:5702`, top `0xff89:0x0010`, 17-byte feature report)
            // does exactly this. Without this branch its whole control channel is
            // reported as absent.
            (caps.UsagePage >= 0xff00 && caps.FeatureReportByteLength > 0)
                .then_some((caps.UsagePage, caps.Usage))
        }
    }

    let handle = open_read(path)?;
    unsafe {
        let mut pd = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(handle, &mut pd) {
            let _ = CloseHandle(handle);
            return None;
        }
        let mut caps = HIDP_CAPS::default();
        let ok = HidP_GetCaps(pd, &mut caps) == HIDP_OK;
        let out = ok.then(|| Capability {
            usage_page: caps.UsagePage,
            usage: caps.Usage,
            input_bytes: caps.InputReportByteLength,
            output_bytes: caps.OutputReportByteLength,
            feature_bytes: caps.FeatureReportByteLength,
            vendor: vendor_usage(pd, &caps),
        });
        let _ = HidD_FreePreparsedData(pd);
        let _ = CloseHandle(handle);
        out
    }
}

#[cfg(not(windows))]
pub fn describe(_path: &str) -> Option<Capability> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cap(usage_page: u16, feature: u16, vendor: Option<(u16, u16)>) -> Capability {
        Capability {
            usage_page,
            usage: 0x0001,
            input_bytes: 0,
            output_bytes: 0,
            feature_bytes: feature,
            vendor,
        }
    }

    #[test]
    fn every_collection_gets_its_own_line() {
        let caps = [
            cap(0x0001, 0, None),
            cap(0x000c, 90, Some((0xff00, 0x0002))),
        ];
        let lines = lines(&caps);
        assert_eq!(lines.len(), 2, "a second channel must not be hidden");
        assert_eq!(lines[0].value, "top 0x0001:0x0001  in 0 out 0 feature 0");
        assert_eq!(
            lines[1].value,
            "top 0x000c:0x0001  in 0 out 0 feature 90  vendor 0xff00:0x02"
        );
    }

    #[test]
    fn no_collections_means_no_lines() {
        assert!(lines(&[]).is_empty());
    }

    #[test]
    fn a_vendor_page_inside_a_feature_report_is_the_control_channel() {
        // The measured shape of 1532:b007 MI_03: top-level 0x000c:0x0001, but the
        // vendor page lives inside a 90-byte feature report.
        let caps = [
            cap(0x0001, 0, None),
            cap(0x000c, 90, Some((0xff00, 0x0002))),
        ];
        let line = summary(&caps).unwrap();
        assert_eq!(line.label, "control channel");
        assert_eq!(line.value, "0xff00:0x02 feature 90 B");
    }

    #[test]
    fn an_unattributed_report_is_not_called_read_only() {
        // Measured on 1532:0c08 and 1532:0f21: a 91-byte feature report with no
        // vendor usage anywhere, because the payload is an unlabelled array.
        let caps = [cap(0x000c, 91, None)];
        let line = summary(&caps).unwrap();
        assert_eq!(line.value, "feature 91 B, page unattributed");
    }

    #[test]
    fn a_device_without_a_vendor_page_says_so() {
        let caps = [cap(0x0001, 0, None)];
        assert_eq!(
            summary(&caps).unwrap().value,
            "none declared — read-only device"
        );
    }

    #[test]
    fn nothing_described_produces_no_reading() {
        assert!(summary(&[]).is_none());
    }

    #[test]
    fn feature_beats_output_when_both_are_declared() {
        let mut c = cap(0x000c, 90, Some((0xff00, 0x0002)));
        c.output_bytes = 32;
        assert_eq!(summary(&[c]).unwrap().value, "0xff00:0x02 feature 90 B");
    }

    #[test]
    fn declared_length_is_not_rounded_or_assumed() {
        assert!(cap(0x000c, 91, None).writable());
        assert!(!cap(0x0001, 0, None).writable());
    }

    /// Measured on `048d:5702`: the vendor page is the collection's own top-level
    /// usage and its fields carry no usage caps, so a search over value caps finds
    /// nothing and the channel would be reported as absent.
    #[test]
    fn a_vendor_page_as_the_top_level_usage_is_still_a_channel() {
        let c = Capability {
            usage_page: 0xff89,
            usage: 0x0010,
            input_bytes: 0,
            output_bytes: 0,
            feature_bytes: 17,
            vendor: Some((0xff89, 0x0010)),
        };
        assert!(c.writable());
        assert_eq!(summary(&[c]).unwrap().value, "0xff89:0x10 feature 17 B");
    }
}
