use anyhow::Result;
use std::time::{Duration, Instant};
use windows::Devices::Power::BatteryReport;
use windows::Gaming::Input::{Gamepad, RawGameController};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

pub fn scan() -> Result<()> {
    println!("--- [7] Windows.Gaming.Input (TryGetBatteryReport) ---");
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    // WGI populates Gamepads / RawGameControllers asynchronously after first access.
    let deadline = Instant::now() + Duration::from_millis(1800);
    loop {
        let gp_count = Gamepad::Gamepads()
            .and_then(|v| v.Size())
            .unwrap_or(0);
        let raw_count = RawGameController::RawGameControllers()
            .and_then(|v| v.Size())
            .unwrap_or(0);
        if gp_count > 0 || raw_count > 0 || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }

    match Gamepad::Gamepads() {
        Ok(list) => {
            let count = list.Size().unwrap_or(0);
            println!("  Gamepad count: {count}");
            for i in 0..count {
                if let Ok(gp) = list.GetAt(i) {
                    match gp.TryGetBatteryReport() {
                        Ok(report) => println!("  Gamepad[{i}]: {}", format_report(&report)),
                        Err(err) => println!("  Gamepad[{i}]: TryGetBatteryReport gagal: {err}"),
                    }
                }
            }
        }
        Err(err) => println!("  [WARN] Gamepad::Gamepads() gagal: {err}"),
    }

    match RawGameController::RawGameControllers() {
        Ok(list) => {
            let count = list.Size().unwrap_or(0);
            println!("  RawGameController count: {count}");
            for i in 0..count {
                if let Ok(raw) = list.GetAt(i) {
                    let vid = raw.HardwareVendorId().unwrap_or(0);
                    let pid = raw.HardwareProductId().unwrap_or(0);
                    let name = raw
                        .DisplayName()
                        .map(|s| s.display().to_string())
                        .unwrap_or_default();
                    let report_str = match raw.TryGetBatteryReport() {
                        Ok(report) => format_report(&report),
                        Err(err) => format!("TryGetBatteryReport gagal: {err}"),
                    };
                    println!(
                        "  Raw[{i}]: VID={vid:04X} PID={pid:04X} Name={name:?} | {report_str}"
                    );
                }
            }
        }
        Err(err) => println!("  [WARN] RawGameController::RawGameControllers() gagal: {err}"),
    }

    Ok(())
}

fn format_report(report: &BatteryReport) -> String {
    let status = report
        .Status()
        .map(|s| format!("{s:?}"))
        .unwrap_or_else(|_| "?".into());
    let rem = report
        .RemainingCapacityInMilliwattHours()
        .and_then(|r| r.Value())
        .ok();
    let full = report
        .FullChargeCapacityInMilliwattHours()
        .and_then(|r| r.Value())
        .ok();
    let rate = report
        .ChargeRateInMilliwatts()
        .and_then(|r| r.Value())
        .ok();
    let pct = match (rem, full) {
        (Some(r), Some(f)) if f > 0 => format!(" ({:.0}%)", (r as f64 / f as f64) * 100.0),
        _ => String::new(),
    };
    format!("Status={status}, Rem={rem:?} mWh, Full={full:?} mWh, Rate={rate:?} mW{pct}")
}
