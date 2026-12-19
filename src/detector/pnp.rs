use anyhow::{Context, Result};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_PRESENT, HDEVINFO, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDevicePropertyKeys,
    SetupDiGetDevicePropertyW,
};
use windows::Win32::Devices::Properties::{
    DEVPROP_TYPE_BOOLEAN, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_GUID, DEVPROP_TYPE_STRING,
    DEVPROP_TYPE_UINT16, DEVPROP_TYPE_UINT32, DEVPROP_TYPE_UINT64, DEVPROPTYPE,
    DEVPKEY_Device_BusReportedDeviceDesc, DEVPKEY_Device_Class, DEVPKEY_Device_ContainerId,
    DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_EnumeratorName, DEVPKEY_Device_FriendlyName,
    DEVPKEY_Device_InstanceId, DEVPKEY_Device_Manufacturer,
};
use windows::Win32::Foundation::{DEVPROPKEY, ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS};
use windows::core::GUID;

/// Bluetooth Battery Level family: {104EA319-6EE2-4701-BD47-8DDBF425BBE5}
const BT_BATTERY_FMTID: GUID = GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5);

/// Shell System.Devices.* battery family: {49CD1F76-5626-4B17-A4E8-18B4AA1A2213}
const SHELL_DEVICES_FMTID: GUID = GUID::from_u128(0x49cd1f76_5626_4b17_a4e8_18b4aa1a2213);

const KEY_BT_BATTERY_LEVEL: DEVPROPKEY = DEVPROPKEY {
    fmtid: BT_BATTERY_FMTID,
    pid: 2,
};
const KEY_SYS_BATTERY_LIFE: DEVPROPKEY = DEVPROPKEY {
    fmtid: SHELL_DEVICES_FMTID,
    pid: 10,
};
const KEY_SYS_BATTERY_PLUS_CHARGING: DEVPROPKEY = DEVPROPKEY {
    fmtid: SHELL_DEVICES_FMTID,
    pid: 22,
};
const KEY_SYS_BATTERY_PLUS_CHARGING_TEXT: DEVPROPKEY = DEVPROPKEY {
    fmtid: SHELL_DEVICES_FMTID,
    pid: 23,
};

struct DevInfoSet(HDEVINFO);

impl Drop for DevInfoSet {
    fn drop(&mut self) {
        unsafe {
            let _ = SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}

pub fn scan(show_all: bool) -> Result<()> {
    println!("--- [1] Win32 PnP / SetupAPI (Present Devices) ---");

    let raw_set = unsafe { SetupDiGetClassDevsW(None, None, None, DIGCF_PRESENT | DIGCF_ALLCLASSES) }
        .context("SetupDiGetClassDevsW gagal")?;
    let dev_set = DevInfoSet(raw_set);

    let mut index = 0u32;
    let mut matched = 0usize;
    let mut battery_hits = 0usize;

    loop {
        let mut dev_data = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };

        if let Err(err) = unsafe { SetupDiEnumDeviceInfo(dev_set.0, index, &mut dev_data) } {
            if err.code() == ERROR_NO_MORE_ITEMS.to_hresult() {
                break;
            }
            break;
        }
        index += 1;

        let friendly = get_prop_string(dev_set.0, &dev_data, &DEVPKEY_Device_FriendlyName);
        let desc = get_prop_string(dev_set.0, &dev_data, &DEVPKEY_Device_DeviceDesc);
        let bus_desc = get_prop_string(dev_set.0, &dev_data, &DEVPKEY_Device_BusReportedDeviceDesc);
        let class_name = get_prop_string(dev_set.0, &dev_data, &DEVPKEY_Device_Class);
        let enumerator = get_prop_string(dev_set.0, &dev_data, &DEVPKEY_Device_EnumeratorName);
        let manufacturer = get_prop_string(dev_set.0, &dev_data, &DEVPKEY_Device_Manufacturer);
        let instance_id = get_prop_string(dev_set.0, &dev_data, &DEVPKEY_Device_InstanceId)
            .unwrap_or_default();
        let container_id = get_prop_formatted(dev_set.0, &dev_data, &DEVPKEY_Device_ContainerId);

        let mut battery_props: Vec<(String, String)> = Vec::new();
        for (label, key) in [
            ("BT_BatteryLevel ({104EA319..}, 2)", &KEY_BT_BATTERY_LEVEL),
            ("Sys.BatteryLife ({49CD1F76..}, 10)", &KEY_SYS_BATTERY_LIFE),
            (
                "Sys.BatteryPlusCharging ({49CD1F76..}, 22)",
                &KEY_SYS_BATTERY_PLUS_CHARGING,
            ),
            (
                "Sys.BatteryPlusChargingText ({49CD1F76..}, 23)",
                &KEY_SYS_BATTERY_PLUS_CHARGING_TEXT,
            ),
        ] {
            if let Some(val) = get_prop_formatted(dev_set.0, &dev_data, key) {
                battery_props.push((label.to_string(), val));
            }
        }

        // Discover any extra PIDs under BT_BATTERY_FMTID beyond pid=2
        // Also inspect all properties on Bluetooth Xbox/gamepad nodes to catch vendor/custom battery keys.
        let dump_all_keys = instance_id.to_ascii_uppercase().contains("VID_045E&PID_02E0");
        for key in list_prop_keys(dev_set.0, &dev_data) {
            if key.fmtid == BT_BATTERY_FMTID && key.pid != 2 {
                if let Some(val) = get_prop_formatted(dev_set.0, &dev_data, &key) {
                    battery_props.push((format!("BT_BatteryFamilyExtra (pid={})", key.pid), val));
                }
            } else if dump_all_keys && key.fmtid == SHELL_DEVICES_FMTID {
                if let Some(val) = get_prop_formatted(dev_set.0, &dev_data, &key) {
                    battery_props.push((format!("ShellDevicesExtra (pid={})", key.pid), val));
                }
            }
        }

        let has_battery = !battery_props.is_empty();
        if has_battery {
            battery_hits += 1;
        }

        let display_name = friendly
            .as_deref()
            .or(bus_desc.as_deref())
            .or(desc.as_deref())
            .unwrap_or("<unnamed>");

        let hay = format!(
            "{} {} {} {} {} {} {}",
            display_name,
            desc.as_deref().unwrap_or(""),
            bus_desc.as_deref().unwrap_or(""),
            class_name.as_deref().unwrap_or(""),
            enumerator.as_deref().unwrap_or(""),
            manufacturer.as_deref().unwrap_or(""),
            instance_id
        )
        .to_ascii_lowercase();

        let is_bt = hay.contains("bth") || hay.contains("bluetooth");
        let is_target = hay.contains("dareu")
            || hay.contains("flex")
            || hay.contains("cm-617")
            || hay.contains("cm617")
            || hay.contains("260d")
            || hay.contains("gamepad")
            || hay.contains("controller")
            || hay.contains("xbox")
            || hay.contains("xinput")
            || hay.contains("dualsense")
            || hay.contains("dualshock")
            || hay.contains("hid_device_system_keyboard")
            || class_name
                .as_deref()
                .is_some_and(|c| matches!(c.to_ascii_lowercase().as_str(), "keyboard" | "bluetooth" | "battery"));

        if show_all || has_battery || is_bt || is_target {
            matched += 1;
            let tag = if has_battery { "[BATTERY] " } else { "" };
            println!(
                "  {tag}{display_name} | Class={:?} Enum={:?} Mfg={:?}",
                class_name.as_deref().unwrap_or("-"),
                enumerator.as_deref().unwrap_or("-"),
                manufacturer.as_deref().unwrap_or("-")
            );
            println!("      InstanceId: {instance_id}");
            if let Some(cid) = container_id {
                println!("      ContainerId: {cid}");
            }
            if let Some(bd) = bus_desc.as_deref() {
                if bd != display_name {
                    println!("      BusReportedDesc: {bd}");
                }
            }
            for (k, v) in battery_props {
                println!("      * {k} = {v}");
            }
        }
    }

    println!(
        "  Ringkasan PnP: {index} total present devices, {matched} ditampilkan, {battery_hits} punya properti baterai."
    );
    Ok(())
}

fn list_prop_keys(dev_set: HDEVINFO, dev_data: &SP_DEVINFO_DATA) -> Vec<DEVPROPKEY> {
    let mut required = 0u32;
    let res = unsafe { SetupDiGetDevicePropertyKeys(dev_set, dev_data, None, Some(&mut required), 0) };
    if required == 0 {
        return Vec::new();
    }
    if let Err(e) = res {
        if e.code() != ERROR_INSUFFICIENT_BUFFER.to_hresult() {
            return Vec::new();
        }
    }

    let mut keys = vec![DEVPROPKEY::default(); required as usize];
    if unsafe {
        SetupDiGetDevicePropertyKeys(dev_set, dev_data, Some(&mut keys), Some(&mut required), 0)
    }
    .is_ok()
    {
        keys.truncate(required as usize);
        keys
    } else {
        Vec::new()
    }
}

fn get_prop_raw(
    dev_set: HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<(DEVPROPTYPE, Vec<u8>)> {
    let mut prop_type = DEVPROPTYPE::default();
    let mut required = 0u32;
    let res = unsafe {
        SetupDiGetDevicePropertyW(
            dev_set,
            dev_data,
            key,
            &mut prop_type,
            None,
            Some(&mut required),
            0,
        )
    };
    if required == 0 {
        return None;
    }
    if let Err(e) = res {
        if e.code() != ERROR_INSUFFICIENT_BUFFER.to_hresult() {
            return None;
        }
    }

    let mut buf = vec![0u8; required as usize];
    unsafe {
        SetupDiGetDevicePropertyW(
            dev_set,
            dev_data,
            key,
            &mut prop_type,
            Some(&mut buf),
            Some(&mut required),
            0,
        )
        .ok()?;
    }
    buf.truncate(required as usize);
    Some((prop_type, buf))
}

fn get_prop_string(dev_set: HDEVINFO, dev_data: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
    let (ptype, buf) = get_prop_raw(dev_set, dev_data, key)?;
    if ptype == DEVPROP_TYPE_STRING {
        decode_utf16_bytes(&buf)
    } else {
        None
    }
}

fn get_prop_formatted(
    dev_set: HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<String> {
    let (ptype, buf) = get_prop_raw(dev_set, dev_data, key)?;
    let formatted = if ptype == DEVPROP_TYPE_BYTE && !buf.is_empty() {
        format!("{} (u8, 0x{:02X})", buf[0], buf[0])
    } else if ptype == DEVPROP_TYPE_UINT16 && buf.len() >= 2 {
        let v = u16::from_le_bytes([buf[0], buf[1]]);
        format!("{v} (u16)")
    } else if ptype == DEVPROP_TYPE_UINT32 && buf.len() >= 4 {
        let v = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
        format!("{v} (u32)")
    } else if ptype == DEVPROP_TYPE_UINT64 && buf.len() >= 8 {
        let mut arr = [0u8; 8];
        arr.copy_from_slice(&buf[..8]);
        let v = u64::from_le_bytes(arr);
        format!("{v} (u64)")
    } else if ptype == DEVPROP_TYPE_BOOLEAN && !buf.is_empty() {
        format!("{} (bool)", buf[0] != 0)
    } else if ptype == DEVPROP_TYPE_STRING {
        decode_utf16_bytes(&buf).unwrap_or_default()
    } else if ptype == DEVPROP_TYPE_GUID && buf.len() >= 16 {
        let g = GUID::from_values(
            u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]),
            u16::from_le_bytes([buf[4], buf[5]]),
            u16::from_le_bytes([buf[6], buf[7]]),
            buf[8..16].try_into().unwrap(),
        );
        format!("{g:?}")
    } else {
        let hex: Vec<String> = buf.iter().map(|b| format!("{b:02X}")).collect();
        format!("type=0x{:X} bytes=[{}]", ptype.0, hex.join(" "))
    };
    Some(formatted)
}

fn decode_utf16_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 2 {
        return None;
    }
    let u16s: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&w| w != 0)
        .collect();
    if u16s.is_empty() {
        None
    } else {
        Some(String::from_utf16_lossy(&u16s))
    }
}
