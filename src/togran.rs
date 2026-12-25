//! Clean-room Rust implementation of the Dareu/Togran HID Feature Report 0x0A
//! battery query protocol used on Consumer Control collections (UP=0x000C, U=0x0001).

use hidapi::HidApi;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::time::Duration;
use windows::Win32::Devices::HumanInterfaceDevice::{
    HIDP_CAPS, HidD_FreePreparsedData, HidD_GetFeature, HidD_GetPreparsedData, HidD_SetFeature,
    HidP_GetCaps, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::core::PCWSTR;

pub const DAREU_VID: u16 = 0x260D;
pub const FLEX75_CABLE_PID: u16 = 0x0202;
pub const FLEX75_DONGLE_PID: u16 = 0x0042;

const SUPPORTED_PIDS: &[u16] = &[FLEX75_DONGLE_PID, FLEX75_CABLE_PID, 0x0046, 0x1131, 0x1148];
const CONSUMER_USAGE_PAGE: u16 = 0x000C;
const CONSUMER_USAGE: u16 = 0x0001;
const FEATURE_REPORT_ID: u8 = 0x0A;
const FEATURE_LEN: usize = 65;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TogranBatteryReading {
    pub transport_pid: u16,
    pub device_pid: u16,
    pub slot: u8,
    pub percent: u8,
    pub charging: bool,
    pub raw_status: u8,
}

impl TogranBatteryReading {
    pub fn is_receiver(&self) -> bool {
        matches!(self.transport_pid, FLEX75_DONGLE_PID | 0x1131)
    }
}

struct HidHandle(HANDLE);

impl Drop for HidHandle {
    fn drop(&mut self) {
        if self.0 != INVALID_HANDLE_VALUE && !self.0.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Queries all connected Dareu/Togran receivers and USB-wired devices for battery status.
pub fn scan_all() -> Vec<TogranBatteryReading> {
    let Ok(api) = HidApi::new() else {
        return Vec::new();
    };

    let mut readings = Vec::new();
    for info in api.device_list() {
        let vid = info.vendor_id();
        let pid = info.product_id();
        if vid != DAREU_VID || !SUPPORTED_PIDS.contains(&pid) {
            continue;
        }
        if info.usage_page() != CONSUMER_USAGE_PAGE || info.usage() != CONSUMER_USAGE {
            continue;
        }

        let path_str = info.path().to_string_lossy();
        let Some(handle) = open_feature_handle(&path_str) else {
            continue;
        };
        if !has_feature_report_len(handle.0, FEATURE_LEN as u16) {
            continue;
        }

        if matches!(pid, FLEX75_CABLE_PID | 0x0046 | 0x1148) {
            if let Some(reading) = query_battery(handle.0, 0, pid, pid) {
                readings.push(reading);
            }
        } else if let Some(list_reply) = query_feature(handle.0, 0, 6, 0x00, 0xA0) {
            for (slot, dev_pid) in parse_paired_slots(&list_reply) {
                if let Some(reading) = query_battery(handle.0, slot, pid, dev_pid) {
                    readings.push(reading);
                }
            }
        }
    }
    readings
}

/// Diagnostic helper used by `detect --togran` to log every step on 260D Consumer collections.
pub fn scan_verbose() {
    println!("--- [8] Dareu/Togran Feature Report 0x0A Probe ---");
    let api = match HidApi::new() {
        Ok(a) => a,
        Err(err) => {
            println!("  [WARN] HidApi::new gagal: {err}");
            return;
        }
    };

    let mut matched = 0usize;
    for info in api.device_list() {
        let vid = info.vendor_id();
        let pid = info.product_id();
        if vid != DAREU_VID || !SUPPORTED_PIDS.contains(&pid) {
            continue;
        }
        if info.usage_page() != CONSUMER_USAGE_PAGE || info.usage() != CONSUMER_USAGE {
            continue;
        }

        let path_str = info.path().to_string_lossy();
        let Some(handle) = open_feature_handle(&path_str) else {
            println!("  VID={vid:04X} PID={pid:04X} IF={} -> gagal CreateFileW", info.interface_number());
            continue;
        };
        let feat_len = get_feature_report_len(handle.0).unwrap_or(0);
        println!(
            "  VID={vid:04X} PID={pid:04X} IF={} FeatureReportByteLength={feat_len}",
            info.interface_number()
        );
        if feat_len != FEATURE_LEN as u16 {
            continue;
        }
        matched += 1;

        if matches!(pid, FLEX75_CABLE_PID | 0x0046 | 0x1148) {
            match query_feature(handle.0, 0, 4, 0x07, 0x80) {
                Some(reply) => print_battery_reply(pid, 0, pid, &reply),
                None => println!("      slot=0 battery query: tidak ada balasan valid"),
            }
        } else {
            match query_feature(handle.0, 0, 6, 0x00, 0xA0) {
                Some(list_reply) => {
                    let slots = parse_paired_slots(&list_reply);
                    println!(
                        "      paired slots count={} entries={:?}",
                        list_reply[7], slots
                    );
                    for (slot, dev_pid) in slots {
                        match query_feature(handle.0, slot, 4, 0x07, 0x80) {
                            Some(reply) => print_battery_reply(pid, slot, dev_pid, &reply),
                            None => println!("      slot={slot} dev={dev_pid:04X} battery query: tidak ada balasan"),
                        }
                    }
                }
                None => println!("      slot=0 list-paired query (00/A0): tidak ada balasan valid"),
            }
        }
    }

    if matched == 0 {
        println!("  (tidak ditemukan collection Consumer Control dengan FeatureReportByteLength=65)");
    }
}

fn print_battery_reply(transport_pid: u16, slot: u8, dev_pid: u16, reply: &[u8; FEATURE_LEN]) {
    let hex: Vec<String> = reply[..12].iter().map(|b| format!("{b:02X}")).collect();
    match parse_battery_reply(reply) {
        Some((pct, charging, raw_status)) => println!(
            "      transport={transport_pid:04X} slot={slot} dev={dev_pid:04X} -> {pct}% charging={charging} (status={raw_status}) raw=[{}]",
            hex.join(" ")
        ),
        None => println!(
            "      transport={transport_pid:04X} slot={slot} dev={dev_pid:04X} -> balasan tidak valid raw=[{}]",
            hex.join(" ")
        ),
    }
}

fn open_feature_handle(path: &str) -> Option<HidHandle> {
    let wide: Vec<u16> = OsStr::new(path).encode_wide().chain(std::iter::once(0)).collect();
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .ok()?
    };
    if handle == INVALID_HANDLE_VALUE || handle.0.is_null() {
        return None;
    }
    Some(HidHandle(handle))
}

fn get_feature_report_len(handle: HANDLE) -> Option<u16> {
    let mut preparsed = PHIDP_PREPARSED_DATA::default();
    if unsafe { HidD_GetPreparsedData(handle, &mut preparsed) } == 0 {
        return None;
    }
    let mut caps = HIDP_CAPS::default();
    let status = unsafe { HidP_GetCaps(preparsed, &mut caps) };
    unsafe {
        let _ = HidD_FreePreparsedData(preparsed);
    }
    if status.0 >= 0 {
        Some(caps.FeatureReportByteLength)
    } else {
        None
    }
}

fn has_feature_report_len(handle: HANDLE, expected: u16) -> bool {
    get_feature_report_len(handle) == Some(expected)
}

fn build_query(slot: u8, len: u8, cls: u8, cmd: u8) -> [u8; FEATURE_LEN] {
    let mut req = [0u8; FEATURE_LEN];
    req[0] = FEATURE_REPORT_ID;
    req[1] = slot << 4;
    req[2] = len;
    req[3] = cls;
    req[4] = cmd;
    req
}

fn query_feature(handle: HANDLE, slot: u8, len: u8, cls: u8, cmd: u8) -> Option<[u8; FEATURE_LEN]> {
    let req = build_query(slot, len, cls, cmd);
    if unsafe { HidD_SetFeature(handle, req.as_ptr() as *const _, req.len() as u32) } == 0 {
        return None;
    }

    for _ in 0..15 {
        std::thread::sleep(Duration::from_millis(30));
        let mut resp = [0u8; FEATURE_LEN];
        resp[0] = FEATURE_REPORT_ID;
        if unsafe { HidD_GetFeature(handle, resp.as_mut_ptr() as *mut _, resp.len() as u32) } == 0 {
            return None;
        }
        if (resp[1] & 0x0F) == 0x02 && resp[3] == cls && resp[4] == cmd {
            return Some(resp);
        }
    }
    None
}

fn query_battery(
    handle: HANDLE,
    slot: u8,
    transport_pid: u16,
    device_pid: u16,
) -> Option<TogranBatteryReading> {
    let reply = query_feature(handle, slot, 4, 0x07, 0x80)?;
    let (percent, charging, raw_status) = parse_battery_reply(&reply)?;
    Some(TogranBatteryReading {
        transport_pid,
        device_pid,
        slot,
        percent,
        charging,
        raw_status,
    })
}

fn parse_paired_slots(reply: &[u8]) -> Vec<(u8, u16)> {
    if reply.len() < 8 {
        return Vec::new();
    }
    let count = (reply[7] as usize).min(5);
    let mut out = Vec::new();
    for i in 0..count {
        let off = 8 + i * 3;
        if off + 2 >= reply.len() {
            break;
        }
        if reply[off] != 0 {
            let dev_pid = ((reply[off + 1] as u16) << 8) | (reply[off + 2] as u16);
            out.push(((i + 1) as u8, dev_pid));
        }
    }
    out
}

fn parse_battery_reply(reply: &[u8]) -> Option<(u8, bool, u8)> {
    if reply.len() < 10 {
        return None;
    }
    let max = if reply[9] == 0 { 100u16 } else { reply[9] as u16 };
    let level = reply[8] as u16;
    if level > max {
        return None;
    }
    let percent = (level * 100 / max) as u8;
    let raw_status = reply[7];
    let charging = raw_status == 1;
    Some((percent, charging, raw_status))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_query_sets_header_bytes() {
        let req = build_query(2, 4, 0x07, 0x80);
        assert_eq!(req[0], 0x0A);
        assert_eq!(req[1], 0x20);
        assert_eq!(req[2], 4);
        assert_eq!(req[3], 0x07);
        assert_eq!(req[4], 0x80);
        assert!(req[5..].iter().all(|&b| b == 0));
    }

    #[test]
    fn parse_paired_slots_reads_active_entries() {
        let mut r = [0u8; FEATURE_LEN];
        r[7] = 2;
        r[8] = 1;
        r[9] = 0x02;
        r[10] = 0x02;
        r[11] = 0;
        r[12] = 0x11;
        r[13] = 0x48;
        assert_eq!(parse_paired_slots(&r), vec![(1, 0x0202)]);
    }

    #[test]
    fn parse_battery_reply_handles_scale_and_charging() {
        let mut r = [0u8; FEATURE_LEN];
        r[7] = 1;
        r[8] = 75;
        r[9] = 100;
        assert_eq!(parse_battery_reply(&r), Some((75, true, 1)));

        r[7] = 0;
        r[8] = 8;
        r[9] = 10;
        assert_eq!(parse_battery_reply(&r), Some((80, false, 0)));

        r[8] = 120;
        r[9] = 100;
        assert_eq!(parse_battery_reply(&r), None);
    }
}
