use anyhow::{Context, Result};
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCommunicationStatus, GattDeviceServicesResult,
};
use windows::Devices::Bluetooth::{
    BluetoothCacheMode, BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice,
};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
use windows::Foundation::Collections::IIterable;
use windows::Foundation::{IPropertyValue, PropertyType};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{GUID, HSTRING, IInspectable, Interface};

/// Bluetooth SIG standard Battery Service (0x180F)
const UUID_BATTERY_SERVICE: GUID = GUID::from_u128(0x0000180f_0000_1000_8000_00805f9b34fb);
/// Bluetooth SIG standard Battery Level Characteristic (0x2A19)
const UUID_BATTERY_LEVEL_CHAR: GUID = GUID::from_u128(0x00002a19_0000_1000_8000_00805f9b34fb);

pub fn scan(show_all: bool, include_containers: bool) -> Result<()> {
    unsafe {
        // Ignore RPC_E_CHANGED_MODE if already initialized differently on this thread.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    if include_containers {
        println!("--- [2] WinRT Device Containers & Association Endpoints ---");
        if let Err(err) =
            scan_device_info(DeviceInformationKind::DeviceContainer, "DeviceContainer", show_all)
        {
            eprintln!("  [WARN] DeviceContainer scan gagal: {err:#}");
        }
        if let Err(err) = scan_device_info(
            DeviceInformationKind::AssociationEndpoint,
            "AssociationEndpoint",
            show_all,
        ) {
            eprintln!("  [WARN] AssociationEndpoint scan gagal: {err:#}");
        }
        println!();
    } else {
        println!("--- [2] WinRT Device Containers & Association Endpoints (dilewati: --fast) ---");
        println!();
    }
    println!("--- [3] WinRT Bluetooth Classic (Paired) ---");
    if let Err(err) = scan_bt_classic() {
        eprintln!("  [WARN] Bluetooth Classic scan gagal: {err:#}");
    }

    println!();
    println!("--- [4] WinRT Bluetooth LE & GATT Battery Service (0x180F / 0x2A19) ---");
    if let Err(err) = scan_ble_gatt() {
        eprintln!("  [WARN] BLE GATT scan gagal: {err:#}");
    }

    Ok(())
}

fn scan_device_info(kind: DeviceInformationKind, label: &str, show_all: bool) -> Result<()> {
    let prop_names = vec![
        HSTRING::from("System.Devices.BatteryLife"),
        HSTRING::from("System.Devices.BatteryPlusCharging"),
        HSTRING::from("System.Devices.BatteryPlusChargingText"),
        HSTRING::from("System.Devices.Aep.IsConnected"),
        HSTRING::from("System.Devices.Aep.Category"),
        HSTRING::from("System.Devices.Aep.ProtocolId"),
        HSTRING::from("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2"),
        HSTRING::from("{49CD1F76-5626-4B17-A4E8-18B4AA1A2213} 10"),
        HSTRING::from("{49CD1F76-5626-4B17-A4E8-18B4AA1A2213} 22"),
        HSTRING::from("{49CD1F76-5626-4B17-A4E8-18B4AA1A2213} 23"),
    ];
    let iterable: IIterable<HSTRING> = prop_names.into();
    let filter = HSTRING::new();
    let collection = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
        &filter,
        &iterable,
        kind,
    )?
    .join()
    .with_context(|| format!("FindAllAsync gagal untuk {label}"))?;

    let mut total = 0usize;
    let mut shown = 0usize;
    let mut battery_hits = 0usize;

    for info in collection {
        total += 1;
        let name = info.Name().unwrap_or_default().display().to_string();
        let id = info.Id().unwrap_or_default().display().to_string();

        let props = match info.Properties() {
            Ok(p) => p,
            Err(_) => continue,
        };

        let mut found_props = Vec::new();
        let mut has_battery = false;

        for key in [
            "System.Devices.BatteryLife",
            "System.Devices.BatteryPlusCharging",
            "System.Devices.BatteryPlusChargingText",
            "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2",
            "{49CD1F76-5626-4B17-A4E8-18B4AA1A2213} 10",
            "{49CD1F76-5626-4B17-A4E8-18B4AA1A2213} 22",
            "{49CD1F76-5626-4B17-A4E8-18B4AA1A2213} 23",
            "System.Devices.Aep.IsConnected",
            "System.Devices.Aep.Category",
            "System.Devices.Aep.ProtocolId",
        ] {
            let hkey = HSTRING::from(key);
            if let Ok(val) = props.Lookup(&hkey) {
                let s = format_inspectable(&val);
                if key.contains("Battery") || key.contains("104EA319") || key.contains("49CD1F76") {
                    has_battery = true;
                }
                found_props.push((key, s));
            }
        }

        if has_battery {
            battery_hits += 1;
        }

        let hay = format!("{name} {id}").to_ascii_lowercase();
        let relevant = has_battery
            || hay.contains("bluetooth")
            || hay.contains("bth")
            || hay.contains("dareu")
            || hay.contains("flex")
            || hay.contains("cm-617")
            || hay.contains("cm617")
            || hay.contains("gamepad")
            || hay.contains("controller")
            || hay.contains("xbox")
            || hay.contains("keyboard")
            || hay.contains("mouse")
            || hay.contains("head");

        if show_all || relevant {
            shown += 1;
            let tag = if has_battery { "[BATTERY] " } else { "" };
            println!("  [{label}] {tag}{name}");
            println!("      Id: {id}");
            for (k, v) in found_props {
                println!("      * {k} = {v}");
            }
        }
    }

    println!(
        "  Ringkasan {label}: {total} total, {shown} ditampilkan, {battery_hits} punya properti baterai."
    );
    Ok(())
}

fn scan_bt_classic() -> Result<()> {
    let selector = BluetoothDevice::GetDeviceSelectorFromPairingState(true)?;
    let devices = DeviceInformation::FindAllAsyncAqsFilter(&selector)?
        .join()
        .context("FindAllAsync Bluetooth classic gagal")?;

    let mut count = 0usize;
    for info in devices {
        count += 1;
        let id = info.Id()?;
        let name = info.Name().unwrap_or_default().display().to_string();
        match BluetoothDevice::FromIdAsync(&id).and_then(|op| op.join()) {
            Ok(bt) => {
                let addr = bt.BluetoothAddress().unwrap_or(0);
                let connected = bt
                    .ConnectionStatus()
                    .map(|s| s == BluetoothConnectionStatus::Connected)
                    .unwrap_or(false);
                let cod = bt
                    .ClassOfDevice()
                    .and_then(|c| c.RawValue())
                    .unwrap_or(0);
                println!(
                    "  {name} | MAC={} | Connected={connected} | CoD=0x{cod:06X}",
                    format_mac(addr)
                );
            }
            Err(err) => {
                println!("  {name} | gagal membuka BluetoothDevice: {err}");
            }
        }
    }

    if count == 0 {
        println!("  (tidak ada perangkat Bluetooth Classic yang dipair)");
    }
    Ok(())
}

fn scan_ble_gatt() -> Result<()> {
    let selector = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?;
    let devices = DeviceInformation::FindAllAsyncAqsFilter(&selector)?
        .join()
        .context("FindAllAsync BLE gagal")?;

    let mut count = 0usize;
    for info in devices {
        count += 1;
        let id = info.Id()?;
        let name = info.Name().unwrap_or_default().display().to_string();

        let ble = match BluetoothLEDevice::FromIdAsync(&id).and_then(|op| op.join()) {
            Ok(d) => d,
            Err(err) => {
                println!("  {name} | gagal membuka BluetoothLEDevice: {err}");
                continue;
            }
        };

        let addr = ble.BluetoothAddress().unwrap_or(0);
        let connected = ble
            .ConnectionStatus()
            .map(|s| s == BluetoothConnectionStatus::Connected)
            .unwrap_or(false);

        println!(
            "  {name} | MAC={} | Connected={connected}",
            format_mac(addr)
        );

        if !connected {
            println!("      (tidak sedang terhubung — skip GATT query live agar tidak timeout)");
            continue;
        }

        // First try cached GATT services (fast & non-intrusive), fallback to uncached if needed.
        let services_res: GattDeviceServicesResult = match ble
            .GetGattServicesWithCacheModeAsync(BluetoothCacheMode::Cached)
            .and_then(|op| op.join())
        {
            Ok(r) if r.Status().ok() == Some(GattCommunicationStatus::Success) => r,
            _ => match ble
                .GetGattServicesWithCacheModeAsync(BluetoothCacheMode::Uncached)
                .and_then(|op| op.join())
            {
                Ok(r) => r,
                Err(err) => {
                    println!("      GetGattServices gagal: {err}");
                    continue;
                }
            },
        };

        let status = services_res.Status()?;
        if status != GattCommunicationStatus::Success {
            println!("      GetGattServices status: {status:?}");
            continue;
        }

        let services = services_res.Services()?;
        for svc in services {
            let uuid = svc.Uuid().unwrap_or_default();
            let note = describe_gatt_service(&uuid);
            println!("      Service: {uuid:?}{note}");

            if uuid == UUID_BATTERY_SERVICE {
                match svc
                    .GetCharacteristicsForUuidWithCacheModeAsync(
                        UUID_BATTERY_LEVEL_CHAR,
                        BluetoothCacheMode::Cached,
                    )
                    .and_then(|op| op.join())
                {
                    Ok(chars_res)
                        if chars_res.Status().ok() == Some(GattCommunicationStatus::Success) =>
                    {
                        for ch in chars_res.Characteristics()? {
                            let val_res = ch
                                .ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)
                                .and_then(|op| op.join())
                                .or_else(|_| {
                                    ch.ReadValueWithCacheModeAsync(BluetoothCacheMode::Cached)
                                        .and_then(|op| op.join())
                                });
                            match val_res {
                                Ok(vr) if vr.Status().ok() == Some(GattCommunicationStatus::Success) => {
                                    let buf = vr.Value()?;
                                    let reader = DataReader::FromBuffer(&buf)?;
                                    let len = buf.Length().unwrap_or(0);
                                    if len >= 1 {
                                        let pct = reader.ReadByte()?;
                                        println!("        * Battery Level (0x2A19) = {pct}%");
                                    } else {
                                        println!("        * Battery Level (0x2A19) kosong");
                                    }
                                }
                                Ok(vr) => {
                                    println!(
                                        "        * ReadValue 0x2A19 status: {:?}",
                                        vr.Status()
                                    );
                                }
                                Err(err) => {
                                    println!("        * ReadValue 0x2A19 gagal: {err}");
                                }
                            }
                        }
                    }
                    Ok(chars_res) => {
                        println!("        * GetCharacteristics 0x2A19 status: {:?}", chars_res.Status());
                    }
                    Err(err) => {
                        println!("        * GetCharacteristics 0x2A19 gagal: {err}");
                    }
                }
            }
        }
    }

    if count == 0 {
        println!("  (tidak ada perangkat Bluetooth LE yang dipair)");
    }
    Ok(())
}

fn describe_gatt_service(uuid: &GUID) -> &'static str {
    // Check Bluetooth SIG Base UUID: 0000XXXX-0000-1000-8000-00805F9B34FB
    if uuid.data2 == 0x0000 && uuid.data3 == 0x1000 && uuid.data4 == [0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB] {
        match uuid.data1 {
            0x1800 => " (Generic Access)",
            0x1801 => " (Generic Attribute)",
            0x180A => " (Device Information)",
            0x180F => " (BATTERY SERVICE)",
            0x1812 => " (Human Interface Device)",
            _ => " (SIG Service)",
        }
    } else {
        " (Vendor-specific)"
    }
}

fn format_mac(addr: u64) -> String {
    let b = addr.to_be_bytes();
    format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        b[2], b[3], b[4], b[5], b[6], b[7]
    )
}

fn format_inspectable(val: &IInspectable) -> String {
    let Ok(pv) = val.cast::<IPropertyValue>() else {
        return format!("{val:?}");
    };
    let Ok(ty) = pv.Type() else {
        return format!("{val:?}");
    };
    match ty {
        PropertyType::UInt8 => pv
            .GetUInt8()
            .map(|v| format!("{v} (u8)"))
            .unwrap_or_else(|_| "?".into()),
        PropertyType::Int32 => pv
            .GetInt32()
            .map(|v| format!("{v} (i32)"))
            .unwrap_or_else(|_| "?".into()),
        PropertyType::UInt32 => pv
            .GetUInt32()
            .map(|v| format!("{v} (u32)"))
            .unwrap_or_else(|_| "?".into()),
        PropertyType::Boolean => pv
            .GetBoolean()
            .map(|v| format!("{v} (bool)"))
            .unwrap_or_else(|_| "?".into()),
        PropertyType::String => pv
            .GetString()
            .map(|v| format!("\"{}\"", v.display()))
            .unwrap_or_else(|_| "?".into()),
        PropertyType::Guid => pv
            .GetGuid()
            .map(|v| format!("{v:?}"))
            .unwrap_or_else(|_| "?".into()),
        other => format!("PropertyType({other:?})"),
    }
}
