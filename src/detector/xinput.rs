use anyhow::Result;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::UI::Input::XboxController::{
    BATTERY_DEVTYPE_GAMEPAD, BATTERY_DEVTYPE_HEADSET, BATTERY_LEVEL, BATTERY_LEVEL_EMPTY,
    BATTERY_LEVEL_FULL, BATTERY_LEVEL_LOW, BATTERY_LEVEL_MEDIUM, BATTERY_TYPE,
    BATTERY_TYPE_ALKALINE, BATTERY_TYPE_DISCONNECTED, BATTERY_TYPE_NIMH, BATTERY_TYPE_UNKNOWN,
    BATTERY_TYPE_WIRED, XINPUT_BATTERY_INFORMATION, XINPUT_STATE, XInputGetBatteryInformation,
    XInputGetState,
};

pub fn scan() -> Result<()> {
    println!("--- [5] XInput Controllers (Slots 0..3) ---");
    let mut connected = 0usize;

    for slot in 0..4u32 {
        let mut state = XINPUT_STATE::default();
        let rc = unsafe { XInputGetState(slot, &mut state) };
        if rc != ERROR_SUCCESS.0 {
            continue;
        }
        connected += 1;

        let mut gp_batt = XINPUT_BATTERY_INFORMATION::default();
        let gp_rc =
            unsafe { XInputGetBatteryInformation(slot, BATTERY_DEVTYPE_GAMEPAD, &mut gp_batt) };

        let mut hs_batt = XINPUT_BATTERY_INFORMATION::default();
        let hs_rc =
            unsafe { XInputGetBatteryInformation(slot, BATTERY_DEVTYPE_HEADSET, &mut hs_batt) };

        println!("  Slot {slot}: TERHUBUNG (packet #{})", state.dwPacketNumber);
        if gp_rc == ERROR_SUCCESS.0 {
            println!(
                "      Gamepad Battery: Type={}, Level={}",
                battery_type_name(gp_batt.BatteryType),
                battery_level_name(gp_batt.BatteryLevel)
            );
        } else {
            println!("      Gamepad Battery: error code {gp_rc}");
        }
        if hs_rc == ERROR_SUCCESS.0 && hs_batt.BatteryType != BATTERY_TYPE_DISCONNECTED {
            println!(
                "      Headset Battery: Type={}, Level={}",
                battery_type_name(hs_batt.BatteryType),
                battery_level_name(hs_batt.BatteryLevel)
            );
        }
    }

    if connected == 0 {
        println!("  (tidak ada controller XInput terhubung)");
    }
    Ok(())
}

fn battery_type_name(t: BATTERY_TYPE) -> &'static str {
    if t == BATTERY_TYPE_DISCONNECTED {
        "Disconnected"
    } else if t == BATTERY_TYPE_WIRED {
        "Wired"
    } else if t == BATTERY_TYPE_ALKALINE {
        "Alkaline"
    } else if t == BATTERY_TYPE_NIMH {
        "NiMH"
    } else if t == BATTERY_TYPE_UNKNOWN {
        "Unknown"
    } else {
        "Other"
    }
}

fn battery_level_name(l: BATTERY_LEVEL) -> &'static str {
    if l == BATTERY_LEVEL_EMPTY {
        "Empty"
    } else if l == BATTERY_LEVEL_LOW {
        "Low"
    } else if l == BATTERY_LEVEL_MEDIUM {
        "Medium"
    } else if l == BATTERY_LEVEL_FULL {
        "Full"
    } else {
        "Other"
    }
}
