use crate::model::{
    BatteryReading, ChargingState, ConnectionMode, DeviceKind, DeviceStatus, MonitorSnapshot,
    SwitchProLevel, XInputLevel,
};
use crate::togran::{self, FLEX75_CABLE_PID, FLEX75_DONGLE_PID};
use hidapi::{BusType, HidApi};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};
use windows::Devices::Bluetooth::GenericAttributeProfile::GattCommunicationStatus;
use windows::Devices::Bluetooth::{
    BluetoothCacheMode, BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice,
};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Storage::Streams::DataReader;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_PRESENT, HDEVINFO, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDevicePropertyW,
};
use windows::Win32::Devices::Properties::{
    DEVPROP_TYPE_BYTE, DEVPROP_TYPE_STRING, DEVPROPTYPE, DEVPKEY_Device_InstanceId,
};
use windows::Win32::Foundation::{
    DEVPROPKEY, ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::Input::XboxController::{
    BATTERY_DEVTYPE_GAMEPAD, BATTERY_LEVEL, BATTERY_LEVEL_EMPTY, BATTERY_LEVEL_FULL,
    BATTERY_LEVEL_LOW, BATTERY_LEVEL_MEDIUM, BATTERY_TYPE_ALKALINE, BATTERY_TYPE_DISCONNECTED,
    BATTERY_TYPE_NIMH, BATTERY_TYPE_WIRED, XINPUT_BATTERY_INFORMATION, XINPUT_STATE,
    XInputGetBatteryInformation, XInputGetState,
};
use windows::core::GUID;

const BT_BATTERY_FMTID: GUID = GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5);
const KEY_BT_BATTERY_LEVEL: DEVPROPKEY = DEVPROPKEY {
    fmtid: BT_BATTERY_FMTID,
    pid: 2,
};
const UUID_BATTERY_SERVICE: GUID = GUID::from_u128(0x0000180f_0000_1000_8000_00805f9b34fb);
const UUID_BATTERY_LEVEL_CHAR: GUID = GUID::from_u128(0x00002a19_0000_1000_8000_00805f9b34fb);

const FLEX75_ID: &str = "dareu-flex-75";

const FAST_POLL_INTERVAL: Duration = Duration::from_secs(5);
const FULL_SCAN_EVERY_TICKS: u32 = 6; // every ~30s

pub enum MonitorCommand {
    RefreshNow,
    Stop,
}

#[derive(Clone, Debug)]
struct ConnectedBleInfo {
    mac: String,
    name: String,
    battery_pct: Option<u8>,
}

#[derive(Clone, Debug)]
struct ConnectedBtClassicInfo {
    mac: String,
    name: String,
    cod: u32,
}

#[derive(Default)]
struct MonitorState {
    last_flex75_ble_pct: Option<u8>,
    last_flex75_usb: bool,
    last_flex75_24g: bool,
    last_cm617_usb: bool,
    cached_ble: Vec<ConnectedBleInfo>,
    cached_bt_classic: Vec<ConnectedBtClassicInfo>,
    bt_cache_valid: bool,
    ticks_since_bt_scan: u32,
}

struct DevInfoSet(HDEVINFO);

impl Drop for DevInfoSet {
    fn drop(&mut self) {
        unsafe {
            let _ = SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}

struct PnpSummary {
    /// Uppercase 12-hex MAC -> battery level (0..=100) from {104EA319..}, 2
    bt_battery_by_mac: HashMap<String, u8>,
    flex75_usb_wired: bool,
    flex75_24g_dongle: bool,
    xbox_usb_wired: bool,
}

pub struct MonitorHandle {
    pub cmd_tx: Sender<MonitorCommand>,
    pub snap_rx: Receiver<MonitorSnapshot>,
}

pub fn spawn_monitor(on_update: impl Fn() + Send + 'static) -> MonitorHandle {
    let (cmd_tx, cmd_rx) = mpsc::channel::<MonitorCommand>();
    let (snap_tx, snap_rx) = mpsc::channel::<MonitorSnapshot>();

    thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }

        let mut state = MonitorState::default();
        // Run initial full scan immediately so the tray icon shows live data fast.
        let first = collect_snapshot(&mut state, true);
        let _ = snap_tx.send(first);
        on_update();

        loop {
            match cmd_rx.recv_timeout(FAST_POLL_INTERVAL) {
                Ok(MonitorCommand::RefreshNow) => {
                    let snap = collect_snapshot(&mut state, true);
                    let _ = snap_tx.send(snap);
                    on_update();
                }
                Ok(MonitorCommand::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    state.ticks_since_bt_scan = state.ticks_since_bt_scan.saturating_add(1);
                    let force_bt = !state.bt_cache_valid
                        || state.ticks_since_bt_scan >= FULL_SCAN_EVERY_TICKS;
                    let snap = collect_snapshot(&mut state, force_bt);
                    let _ = snap_tx.send(snap);
                    on_update();
                }
            }
        }
    });

    MonitorHandle { cmd_tx, snap_rx }
}

fn collect_snapshot(state: &mut MonitorState, force_bt_refresh: bool) -> MonitorSnapshot {
    let mut errors = Vec::new();

    let pnp = match scan_pnp() {
        Ok(p) => p,
        Err(err) => {
            errors.push(format!("PnP: {err}"));
            PnpSummary {
                bt_battery_by_mac: HashMap::new(),
                flex75_usb_wired: false,
                flex75_24g_dongle: false,
                xbox_usb_wired: false,
            }
        }
    };

    let usb_topology_changed = pnp.flex75_usb_wired != state.last_flex75_usb
        || pnp.flex75_24g_dongle != state.last_flex75_24g
        || pnp.xbox_usb_wired != state.last_cm617_usb;
    state.last_flex75_usb = pnp.flex75_usb_wired;
    state.last_flex75_24g = pnp.flex75_24g_dongle;
    state.last_cm617_usb = pnp.xbox_usb_wired;

    if force_bt_refresh || usb_topology_changed || !state.bt_cache_valid {
        state.ticks_since_bt_scan = 0;
        match scan_connected_ble(&pnp.bt_battery_by_mac, force_bt_refresh) {
            Ok(ble) => state.cached_ble = ble,
            Err(err) => errors.push(format!("BLE: {err}")),
        }
        match scan_connected_bt_classic() {
            Ok(bt) => state.cached_bt_classic = bt,
            Err(err) => errors.push(format!("BT: {err}")),
        }
        state.bt_cache_valid = true;
    } else {
        // Refresh cached BLE devices' battery levels from instant PnP map
        for dev in &mut state.cached_ble {
            if let Some(&pct) = pnp.bt_battery_by_mac.get(&dev.mac) {
                dev.battery_pct = Some(pct);
            }
        }
    }

    let xinput_slots = scan_xinput();
    let mut devices: Vec<DeviceStatus> = Vec::new();
    let mut handled_macs: HashSet<String> = HashSet::new();

    // --- 1. Dareu FLEX 75 (unified across USB wired, BLE, and 2.4G dongle via Togran 0x0A) ---
    let flex_ble = state
        .cached_ble
        .iter()
        .find(|d| d.name.to_ascii_uppercase().contains("FLEX 75"));

    if let Some(ble) = flex_ble {
        if let Some(pct) = ble.battery_pct {
            state.last_flex75_ble_pct = Some(pct);
        }
    }

    // Query Dareu/Togran HID Feature Report 0x0A when USB cable or 2.4G dongle is present
    // (skip when BLE already provides live reading and cable isn't plugged in).
    let need_togran = pnp.flex75_usb_wired || (pnp.flex75_24g_dongle && flex_ble.is_none());
    let togran_readings = if need_togran {
        togran::scan_all()
    } else {
        Vec::new()
    };

    if pnp.flex75_usb_wired {
        if let Some(ble) = flex_ble {
            handled_macs.insert(ble.mac.clone());
        }
        let wired_togran = togran_readings
            .iter()
            .find(|r| r.transport_pid == FLEX75_CABLE_PID || r.device_pid == FLEX75_CABLE_PID);

        if let Some(tr) = wired_togran {
            state.last_flex75_ble_pct = Some(tr.percent);
            devices.push(DeviceStatus {
                id: FLEX75_ID.to_string(),
                name: "Dareu FLEX 75".to_string(),
                subtitle: Some(if tr.charging {
                    "Kabel USB · Charging (Togran)".to_string()
                } else {
                    "Kabel USB · Terhubung (Togran)".to_string()
                }),
                kind: DeviceKind::Keyboard,
                connection: ConnectionMode::UsbWired,
                charging: ChargingState::ChargingOrWired,
                battery: BatteryReading::ExactPercent(tr.percent),
            });
        } else {
            devices.push(DeviceStatus {
                id: FLEX75_ID.to_string(),
                name: "Dareu FLEX 75".to_string(),
                subtitle: state
                    .last_flex75_ble_pct
                    .map(|p| format!("USB / Charging · terakhir {p}%"))
                    .or_else(|| Some("Mode kabel USB / Charging".to_string())),
                kind: DeviceKind::Keyboard,
                connection: ConnectionMode::UsbWired,
                charging: ChargingState::ChargingOrWired,
                battery: BatteryReading::Unknown {
                    last_known_percent: state.last_flex75_ble_pct,
                },
            });
        }
    } else if let Some(ble) = flex_ble {
        handled_macs.insert(ble.mac.clone());
        let battery = ble
            .battery_pct
            .map(BatteryReading::ExactPercent)
            .unwrap_or(BatteryReading::Unknown {
                last_known_percent: state.last_flex75_ble_pct,
            });
        devices.push(DeviceStatus {
            id: FLEX75_ID.to_string(),
            name: "Dareu FLEX 75".to_string(),
            subtitle: Some("Bluetooth LE".to_string()),
            kind: DeviceKind::Keyboard,
            connection: ConnectionMode::BluetoothLe,
            charging: ChargingState::Discharging,
            battery,
        });
    } else if pnp.flex75_24g_dongle {
        let dongle_togran = togran_readings
            .iter()
            .find(|r| r.transport_pid == FLEX75_DONGLE_PID || r.is_receiver());

        if let Some(tr) = dongle_togran {
            state.last_flex75_ble_pct = Some(tr.percent);
            devices.push(DeviceStatus {
                id: FLEX75_ID.to_string(),
                name: "Dareu FLEX 75".to_string(),
                subtitle: Some(if tr.charging {
                    "Dongle 2.4 GHz · Charging (Togran)".to_string()
                } else {
                    "Dongle 2.4 GHz · Live (Togran)".to_string()
                }),
                kind: DeviceKind::Keyboard,
                connection: ConnectionMode::Wireless24G,
                charging: if tr.charging {
                    ChargingState::ChargingOrWired
                } else {
                    ChargingState::Discharging
                },
                battery: BatteryReading::ExactPercent(tr.percent),
            });
        } else {
            devices.push(DeviceStatus {
                id: FLEX75_ID.to_string(),
                name: "Dareu FLEX 75".to_string(),
                subtitle: Some("Dongle 2.4G · baterai tidak tersedia".to_string()),
                kind: DeviceKind::Keyboard,
                connection: ConnectionMode::Wireless24G,
                charging: ChargingState::Unknown,
                battery: BatteryReading::Unknown {
                    last_known_percent: state.last_flex75_ble_pct,
                },
            });
        }
    }

    // --- 2. XInput controllers (matched generically to connected BT Classic gamepads) ---
    let mut unmatched_bt_gamepads: Vec<&ConnectedBtClassicInfo> = state
        .cached_bt_classic
        .iter()
        .filter(|d| is_bt_gamepad(d.cod, &d.name))
        .collect();

    for slot in xinput_slots {
        let is_wired = slot.batt_type == BATTERY_TYPE_WIRED;
        let matched_bt = if !is_wired && !unmatched_bt_gamepads.is_empty() {
            Some(unmatched_bt_gamepads.remove(0))
        } else {
            None
        };

        if let Some(bt) = matched_bt {
            handled_macs.insert(bt.mac.clone());
        }

        let (id, name, subtitle, connection, charging, battery) = if is_wired {
            let label = if pnp.xbox_usb_wired {
                "Gamepad (Xbox USB)".to_string()
            } else {
                format!("Gamepad (Slot {})", slot.slot + 1)
            };
            (
                format!("xinput:wired:{}", slot.slot),
                label,
                Some("Mode kabel USB / Charging (XInput)".to_string()),
                ConnectionMode::UsbWired,
                ChargingState::ChargingOrWired,
                BatteryReading::Unknown {
                    last_known_percent: None,
                },
            )
        } else {
            let level = map_xinput_level(slot.batt_level);
            let conn = if matched_bt.is_some() {
                ConnectionMode::BluetoothClassic
            } else {
                ConnectionMode::Wireless24G
            };
            let batt_type_str = if slot.batt_type == BATTERY_TYPE_NIMH {
                "NiMH"
            } else if slot.batt_type == BATTERY_TYPE_ALKALINE {
                "Alkaline"
            } else {
                "Wireless"
            };
            let (id, name) = match matched_bt {
                Some(bt) => {
                    let clean_name = if bt.name.trim().is_empty() {
                        format!("Gamepad (Slot {})", slot.slot + 1)
                    } else {
                        bt.name.clone()
                    };
                    (format!("bt:{}", bt.mac), clean_name)
                }
                None => (
                    format!("xinput:{}", slot.slot),
                    format!("Gamepad (Slot {})", slot.slot + 1),
                ),
            };
            (
                id,
                name,
                Some(format!("XInput · {batt_type_str} (4-level)")),
                conn,
                ChargingState::Discharging,
                BatteryReading::CoarseXInput(level),
            )
        };

        devices.push(DeviceStatus {
            id,
            name,
            subtitle,
            kind: DeviceKind::Gamepad,
            connection,
            charging,
            battery,
        });
    }

    // --- 2b. Switch Pro Controller compatible gamepads via passive read-only HID (057E:2009) ---
    let switch_reports = scan_switch_pro_hid();
    for sw in switch_reports {
        let mac_key = sw.serial_upper.clone();
        if let Some(m) = mac_key.as_ref() {
            if handled_macs.contains(m) {
                continue;
            }
            handled_macs.insert(m.clone());
        }
        let bt_name = mac_key.as_ref().and_then(|m| {
            state
                .cached_bt_classic
                .iter()
                .find(|d| &d.mac == m && !d.name.trim().is_empty())
                .map(|d| d.name.clone())
        });
        let name = bt_name.unwrap_or_else(|| "Pro Controller".to_string());
        let id = mac_key
            .as_ref()
            .map(|m| format!("bt:{m}"))
            .unwrap_or_else(|| "switchpro:0".to_string());
        let connection = if sw.is_bt {
            ConnectionMode::BluetoothClassic
        } else {
            ConnectionMode::UsbWired
        };
        let charging = if sw.charging {
            ChargingState::ChargingOrWired
        } else {
            ChargingState::Discharging
        };
        devices.push(DeviceStatus {
            id,
            name,
            subtitle: Some(if sw.charging {
                format!("Switch Pro · Charging ({})", sw.level.label())
            } else {
                format!("Switch Pro · {} (~{}%)", sw.level.label(), sw.level.approx_percent())
            }),
            kind: DeviceKind::Gamepad,
            connection,
            charging,
            battery: BatteryReading::CoarseSwitchPro(sw.level),
        });
    }

    // --- 3. Other connected BLE devices ---
    for ble in &state.cached_ble {
        if handled_macs.contains(&ble.mac) {
            continue;
        }
        handled_macs.insert(ble.mac.clone());
        let name = if ble.name.trim().is_empty() {
            format!("Perangkat BLE ({})", short_mac(&ble.mac))
        } else {
            ble.name.clone()
        };
        let battery = ble
            .battery_pct
            .map(BatteryReading::ExactPercent)
            .unwrap_or(BatteryReading::Unknown {
                last_known_percent: None,
            });
        let kind = infer_kind_from_name(&name);
        devices.push(DeviceStatus {
            id: format!("ble:{}", ble.mac),
            name,
            subtitle: Some(if ble.battery_pct.is_some() {
                "Bluetooth LE".to_string()
            } else {
                "Bluetooth LE · tanpa info baterai".to_string()
            }),
            kind,
            connection: ConnectionMode::BluetoothLe,
            charging: if ble.battery_pct.is_some() {
                ChargingState::Discharging
            } else {
                ChargingState::Unknown
            },
            battery,
        });
    }

    // --- 4. Other connected Bluetooth Classic devices ---
    for bt in &state.cached_bt_classic {
        if handled_macs.contains(&bt.mac) {
            continue;
        }
        handled_macs.insert(bt.mac.clone());
        let pct = pnp.bt_battery_by_mac.get(&bt.mac).copied();
        let name = if bt.name.trim().is_empty() {
            format!("Perangkat Bluetooth ({})", short_mac(&bt.mac))
        } else {
            bt.name.clone()
        };
        let kind = infer_kind_from_cod_and_name(bt.cod, &name);
        let battery = pct
            .map(BatteryReading::ExactPercent)
            .unwrap_or(BatteryReading::Unknown {
                last_known_percent: None,
            });
        devices.push(DeviceStatus {
            id: format!("bt:{}", bt.mac),
            name,
            subtitle: Some(if pct.is_some() {
                "Bluetooth".to_string()
            } else {
                "Bluetooth · tanpa info baterai".to_string()
            }),
            kind,
            connection: ConnectionMode::BluetoothClassic,
            charging: if pct.is_some() {
                ChargingState::Discharging
            } else {
                ChargingState::Unknown
            },
            battery,
        });
    }

    devices.sort_by_key(|d| (d.sort_rank(), d.name.to_ascii_lowercase()));

    MonitorSnapshot {
        devices,
        updated_at: Instant::now(),
        last_error: if errors.is_empty() {
            None
        } else {
            Some(errors.join(" | "))
        },
    }
}

fn scan_pnp() -> windows::core::Result<PnpSummary> {
    let raw_set =
        unsafe { SetupDiGetClassDevsW(None, None, None, DIGCF_PRESENT | DIGCF_ALLCLASSES) }?;
    let dev_set = DevInfoSet(raw_set);

    let mut summary = PnpSummary {
        bt_battery_by_mac: HashMap::new(),
        flex75_usb_wired: false,
        flex75_24g_dongle: false,
        xbox_usb_wired: false,
    };

    let mut index = 0u32;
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

        let Some(instance_id) = get_prop_string(dev_set.0, &dev_data, &DEVPKEY_Device_InstanceId)
        else {
            continue;
        };
        let upper = instance_id.to_ascii_uppercase();

        if upper.starts_with("USB\\") {
            if upper.contains("VID_260D&PID_0202") {
                summary.flex75_usb_wired = true;
            }
            if upper.contains("VID_260D&PID_0042") {
                summary.flex75_24g_dongle = true;
            }
            if upper.contains("VID_045E&PID_028E") {
                summary.xbox_usb_wired = true;
            }
        }

        if let Some(pct) = get_prop_u8(dev_set.0, &dev_data, &KEY_BT_BATTERY_LEVEL) {
            if let Some(mac) = extract_mac_from_instance_id(&upper) {
                summary.bt_battery_by_mac.insert(mac, pct.min(100));
            }
        }
    }

    Ok(summary)
}

fn scan_connected_ble(
    pnp_battery_by_mac: &HashMap<String, u8>,
    force_gatt: bool,
) -> windows::core::Result<Vec<ConnectedBleInfo>> {
    let selector = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?;
    let devices = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.join()?;
    let mut result = Vec::new();

    for info in devices {
        let Ok(id) = info.Id() else {
            continue;
        };
        let name = info.Name().unwrap_or_default().display().to_string();
        let Ok(ble) = BluetoothLEDevice::FromIdAsync(&id).and_then(|op| op.join()) else {
            continue;
        };
        let connected = ble
            .ConnectionStatus()
            .map(|s| s == BluetoothConnectionStatus::Connected)
            .unwrap_or(false);
        if !connected {
            continue;
        }
        let mac = format!("{:012X}", ble.BluetoothAddress().unwrap_or(0) & 0xFFFF_FFFF_FFFF);
        let mut battery_pct = pnp_battery_by_mac.get(&mac).copied();

        if battery_pct.is_none() || force_gatt {
            if let Some(live) = read_ble_gatt_battery(&ble, force_gatt) {
                battery_pct = Some(live);
            }
        }

        result.push(ConnectedBleInfo {
            mac,
            name,
            battery_pct,
        });
    }

    Ok(result)
}

fn read_ble_gatt_battery(ble: &BluetoothLEDevice, uncached: bool) -> Option<u8> {
    let services_res = ble
        .GetGattServicesForUuidWithCacheModeAsync(UUID_BATTERY_SERVICE, BluetoothCacheMode::Cached)
        .and_then(|op| op.join())
        .ok()?;
    if services_res.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let services = services_res.Services().ok()?;
    let svc = services.GetAt(0).ok()?;
    let chars_res = svc
        .GetCharacteristicsForUuidWithCacheModeAsync(
            UUID_BATTERY_LEVEL_CHAR,
            BluetoothCacheMode::Cached,
        )
        .and_then(|op| op.join())
        .ok()?;
    if chars_res.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let chars = chars_res.Characteristics().ok()?;
    let ch = chars.GetAt(0).ok()?;

    let mode = if uncached {
        BluetoothCacheMode::Uncached
    } else {
        BluetoothCacheMode::Cached
    };
    let val_res = ch
        .ReadValueWithCacheModeAsync(mode)
        .and_then(|op| op.join())
        .or_else(|_| {
            ch.ReadValueWithCacheModeAsync(BluetoothCacheMode::Cached)
                .and_then(|op| op.join())
        })
        .ok()?;
    if val_res.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let buf = val_res.Value().ok()?;
    if buf.Length().unwrap_or(0) < 1 {
        return None;
    }
    let reader = DataReader::FromBuffer(&buf).ok()?;
    reader.ReadByte().ok().map(|b| b.min(100))
}

fn scan_connected_bt_classic() -> windows::core::Result<Vec<ConnectedBtClassicInfo>> {
    let selector = BluetoothDevice::GetDeviceSelectorFromPairingState(true)?;
    let devices = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.join()?;
    let mut result = Vec::new();

    for info in devices {
        let Ok(id) = info.Id() else {
            continue;
        };
        let name = info.Name().unwrap_or_default().display().to_string();
        let Ok(bt) = BluetoothDevice::FromIdAsync(&id).and_then(|op| op.join()) else {
            continue;
        };
        let connected = bt
            .ConnectionStatus()
            .map(|s| s == BluetoothConnectionStatus::Connected)
            .unwrap_or(false);
        if !connected {
            continue;
        }
        let mac = format!("{:012X}", bt.BluetoothAddress().unwrap_or(0) & 0xFFFF_FFFF_FFFF);
        let cod = bt.ClassOfDevice().and_then(|c| c.RawValue()).unwrap_or(0);
        result.push(ConnectedBtClassicInfo { mac, name, cod });
    }

    Ok(result)
}

struct RawXInput {
    slot: u32,
    batt_type: windows::Win32::UI::Input::XboxController::BATTERY_TYPE,
    batt_level: BATTERY_LEVEL,
}

fn scan_xinput() -> Vec<RawXInput> {
    let mut out = Vec::new();
    for slot in 0..4u32 {
        let mut state = XINPUT_STATE::default();
        if unsafe { XInputGetState(slot, &mut state) } != ERROR_SUCCESS.0 {
            continue;
        }
        let mut batt = XINPUT_BATTERY_INFORMATION::default();
        if unsafe { XInputGetBatteryInformation(slot, BATTERY_DEVTYPE_GAMEPAD, &mut batt) }
            != ERROR_SUCCESS.0
        {
            continue;
        }
        if batt.BatteryType == BATTERY_TYPE_DISCONNECTED {
            continue;
        }
        out.push(RawXInput {
            slot,
            batt_type: batt.BatteryType,
            batt_level: batt.BatteryLevel,
        });
    }
    out
}

fn map_xinput_level(level: BATTERY_LEVEL) -> XInputLevel {
    if level == BATTERY_LEVEL_EMPTY {
        XInputLevel::Empty
    } else if level == BATTERY_LEVEL_LOW {
        XInputLevel::Low
    } else if level == BATTERY_LEVEL_MEDIUM {
        XInputLevel::Medium
    } else if level == BATTERY_LEVEL_FULL {
        XInputLevel::Full
    } else {
        XInputLevel::Medium
    }
}

fn extract_mac_from_instance_id(upper: &str) -> Option<String> {
    // Match patterns like BTHLE\DEV_AABBCCDDEEFF\... or BTHENUM\DEV_112233445566\...
    if let Some(pos) = upper.find("DEV_") {
        let rest = &upper[pos + 4..];
        let cand: String = rest.chars().take(12).collect();
        if cand.len() == 12 && cand.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(cand);
        }
    }
    // Match Bluetooth LE/Classic suffixes like _AABBCCDDEEFF
    for token in upper.split(&['\\', '&', '_'][..]) {
        if token.len() == 12 && token.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(token.to_string());
        }
    }
    None
}

fn is_bt_gamepad(cod: u32, name: &str) -> bool {
    matches!(infer_kind_from_cod_and_name(cod, name), DeviceKind::Gamepad)
}

struct SwitchProReading {
    serial_upper: Option<String>,
    is_bt: bool,
    level: SwitchProLevel,
    charging: bool,
}

/// Passively reads standard Nintendo Switch Pro Controller (057E:2009) input reports
/// without sending any output commands or subcommands.
fn scan_switch_pro_hid() -> Vec<SwitchProReading> {
    let Ok(api) = HidApi::new() else {
        return Vec::new();
    };
    let mut results = Vec::new();
    for info in api.device_list() {
        if info.vendor_id() != 0x057E || info.product_id() != 0x2009 {
            continue;
        }
        let is_bt = matches!(info.bus_type(), BusType::Bluetooth);
        let serial_upper = info
            .serial_number()
            .map(|s| s.trim().to_ascii_uppercase())
            .filter(|s| !s.is_empty());

        let Ok(dev) = info.open_device(&api) else {
            continue;
        };
        let mut buf = [0u8; 64];
        // Read up to 3 packets in case an unrelated report arrives first.
        for _ in 0..3 {
            match dev.read_timeout(&mut buf, 180) {
                Ok(n) if n >= 3 && matches!(buf[0], 0x30 | 0x21 | 0x31 | 0x32 | 0x33) => {
                    let (level, charging) = parse_switch_pro_battery_byte(buf[2]);
                    results.push(SwitchProReading {
                        serial_upper,
                        is_bt,
                        level,
                        charging,
                    });
                    break;
                }
                Ok(0) => break,
                Ok(_) => continue,
                Err(_) => break,
            }
        }
    }
    results
}

/// Decodes Switch Pro input report byte 2 high nibble:
/// bits 5..7 = level (4=Full, 3=Medium, 2=Low, 1=Critical, 0=Empty),
/// bit 4 = charging flag.
fn parse_switch_pro_battery_byte(byte2: u8) -> (SwitchProLevel, bool) {
    let hi = (byte2 >> 4) & 0x0F;
    let charging = (hi & 0x01) != 0;
    let level = match (hi & 0x0E) >> 1 {
        4 => SwitchProLevel::Full,
        3 => SwitchProLevel::Medium,
        2 => SwitchProLevel::Low,
        1 => SwitchProLevel::Critical,
        _ => SwitchProLevel::Empty,
    };
    (level, charging)
}

fn short_mac(mac: &str) -> String {
    if mac.len() >= 4 {
        mac[mac.len() - 4..].to_string()
    } else {
        mac.to_string()
    }
}

fn infer_kind_from_name(name: &str) -> DeviceKind {
    let lower = name.to_ascii_lowercase();
    if lower.contains("keyboard") || lower.contains("kbd") || lower.contains("flex 75") {
        DeviceKind::Keyboard
    } else if lower.contains("mouse") {
        DeviceKind::Mouse
    } else if lower.contains("controller")
        || lower.contains("gamepad")
        || lower.contains("xbox")
        || lower.contains("purevo")
        || lower.contains("cm-617")
        || lower.contains("cm617")
    {
        DeviceKind::Gamepad
    } else if lower.contains("head")
        || lower.contains("earbud")
        || lower.contains("buds")
        || lower.contains("pods")
        || lower.contains("tws")
        || lower.contains("speaker")
        || lower.contains("audio")
    {
        DeviceKind::Audio
    } else {
        DeviceKind::BluetoothOther
    }
}

fn infer_kind_from_cod_and_name(cod: u32, name: &str) -> DeviceKind {
    let major = (cod >> 8) & 0x1F;
    let minor = (cod >> 2) & 0x3F;
    match major {
        0x04 => DeviceKind::Audio,
        0x05 => {
            if minor & 0x10 != 0 {
                DeviceKind::Keyboard
            } else if minor & 0x20 != 0 {
                DeviceKind::Mouse
            } else if matches!(minor & 0x0F, 0x01 | 0x02) {
                DeviceKind::Gamepad
            } else {
                infer_kind_from_name(name)
            }
        }
        _ => infer_kind_from_name(name),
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
    if ptype != DEVPROP_TYPE_STRING || buf.len() < 2 {
        return None;
    }
    let u16s: Vec<u16> = buf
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

fn get_prop_u8(dev_set: HDEVINFO, dev_data: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<u8> {
    let (ptype, buf) = get_prop_raw(dev_set, dev_data, key)?;
    if ptype == DEVPROP_TYPE_BYTE && !buf.is_empty() {
        Some(buf[0])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_mac_handles_ble_and_classic_ids() {
        assert_eq!(
            extract_mac_from_instance_id("BTHLE\\DEV_AABBCCDDEEFF\\9&12345678&0&AABBCCDDEEFF"),
            Some("AABBCCDDEEFF".to_string())
        );
        assert_eq!(
            extract_mac_from_instance_id(
                "BTHENUM\\DEV_112233445566\\9&ABCDEF01&0&BLUETOOTHDEVICE_112233445566"
            ),
            Some("112233445566".to_string())
        );
        assert_eq!(extract_mac_from_instance_id("USB\\VID_260D&PID_0202\\1234"), None);
    }

    #[test]
    fn infer_kind_recognizes_user_devices() {
        assert_eq!(infer_kind_from_name("Dareu FLEX 75"), DeviceKind::Keyboard);
        assert_eq!(infer_kind_from_name("CM-617"), DeviceKind::Gamepad);
        assert_eq!(infer_kind_from_name("Purevo G6"), DeviceKind::Gamepad);
    }

    #[test]
    fn parse_switch_pro_battery_byte_decodes_tiers_and_charging() {
        assert_eq!(parse_switch_pro_battery_byte(0x80), (SwitchProLevel::Full, false));
        assert_eq!(parse_switch_pro_battery_byte(0x90), (SwitchProLevel::Full, true));
        assert_eq!(parse_switch_pro_battery_byte(0x60), (SwitchProLevel::Medium, false));
        assert_eq!(parse_switch_pro_battery_byte(0x70), (SwitchProLevel::Medium, true));
        assert_eq!(parse_switch_pro_battery_byte(0x40), (SwitchProLevel::Low, false));
        assert_eq!(parse_switch_pro_battery_byte(0x20), (SwitchProLevel::Critical, false));
        assert_eq!(parse_switch_pro_battery_byte(0x10), (SwitchProLevel::Empty, true));
        assert_eq!(parse_switch_pro_battery_byte(0x00), (SwitchProLevel::Empty, false));
    }
}
