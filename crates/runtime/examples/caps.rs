//! Report-descriptor capability dump via Windows HidP APIs.
//!
//! Read-only: opens each path with GENERIC_READ and sends no reports. This is how you
//! learn which usages a device declares without guessing packet formats (plan §6).
//!
//! Usage: cargo run --release --example caps [vid:pid]
#![cfg(windows)]

use windows::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_REPORT_TYPE, HIDP_VALUE_CAPS, HidD_FreePreparsedData,
    HidD_GetAttributes, HidD_GetPreparsedData, HidP_Feature, HidP_GetCaps, HidP_GetValueCaps,
    HidP_Input, HidP_Output, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE, NTSTATUS};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};

/// `HIDP_STATUS_SUCCESS`
const HIDP_OK: NTSTATUS = NTSTATUS(0x0011_0000);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open_read(path: &str) -> Option<HANDLE> {
    let w = wide(path);
    unsafe {
        let h = CreateFileW(
            windows::core::PCWSTR(w.as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        );
        match h {
            Ok(h) if !h.is_invalid() => Some(h),
            _ => None,
        }
    }
}

fn value_caps(pd: PHIDP_PREPARSED_DATA, kind: HIDP_REPORT_TYPE) -> Vec<HIDP_VALUE_CAPS> {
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

fn describe(path: &str) {
    println!("\n{}", &path[..path.len().min(96)]);

    let Some(handle) = open_read(path) else {
        println!("  open(GENERIC_READ) failed — run as your normal user, not elevated");
        return;
    };

    unsafe {
        let mut attrs = HIDD_ATTRIBUTES {
            Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        if HidD_GetAttributes(handle, &mut attrs) {
            println!(
                "  vid:pid {:04x}:{:04x} device version {:#06x}",
                attrs.VendorID, attrs.ProductID, attrs.VersionNumber
            );
        }

        let mut pd = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(handle, &mut pd) {
            println!("  HidD_GetPreparsedData failed");
            let _ = CloseHandle(handle);
            return;
        }

        let mut caps = HIDP_CAPS::default();
        if HidP_GetCaps(pd, &mut caps) == HIDP_OK {
            println!(
                "  caps: page {:#06x} usage {:#06x}",
                caps.UsagePage, caps.Usage
            );
            println!(
                "  report bytes: in {} | out {} | feature {}",
                caps.InputReportByteLength,
                caps.OutputReportByteLength,
                caps.FeatureReportByteLength
            );
            println!(
                "  counts: in {}/{} v/b, out {}/{} , feature {}/{} , link nodes {}",
                caps.NumberInputValueCaps,
                caps.NumberInputButtonCaps,
                caps.NumberOutputValueCaps,
                caps.NumberOutputButtonCaps,
                caps.NumberFeatureValueCaps,
                caps.NumberFeatureButtonCaps,
                caps.NumberLinkCollectionNodes
            );
        } else {
            println!("  HidP_GetCaps failed");
        }

        for (label, kind) in [
            ("input", HidP_Input),
            ("output", HidP_Output),
            ("feature", HidP_Feature),
        ] {
            let list = value_caps(pd, kind);
            if list.is_empty() {
                println!("  {label:<7}: no value caps");
                continue;
            }
            for c in &list {
                let usage = if c.IsRange {
                    format!(
                        "{:#06x}..{:#06x}",
                        c.Anonymous.Range.UsageMin, c.Anonymous.Range.UsageMax
                    )
                } else {
                    format!("{:#06x}", c.Anonymous.NotRange.Usage)
                };
                println!(
                    "  {label:<7}: page {:#06x} usage {usage} id {} bits {} count {} logical {}..{}",
                    c.UsagePage, c.ReportID, c.BitSize, c.ReportCount, c.LogicalMin, c.LogicalMax
                );
            }
        }

        let _ = HidD_FreePreparsedData(pd);
        let _ = CloseHandle(handle);
    }
}

fn main() {
    let filter = std::env::args().nth(1);
    println!("HID CAPABILITY DUMP — read-only (GENERIC_READ), no reports sent");

    let api = hidapi::HidApi::new().expect("hidapi");
    let mut paths: Vec<String> = api
        .device_list()
        .filter(|d| {
            filter.as_ref().is_none_or(|f| {
                f.eq_ignore_ascii_case(&format!("{:04x}:{:04x}", d.vendor_id(), d.product_id()))
            })
        })
        .map(|d| d.path().to_string_lossy().to_string())
        .collect();
    paths.sort();
    paths.dedup();

    for p in &paths {
        describe(p);
    }
    println!("\n{} path(s) inspected, nothing written", paths.len());
}
