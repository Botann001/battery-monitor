mod hid_scan;
pub mod pnp;
mod wgi;
mod winrt_dev;
mod xinput;

pub fn run(args: &[String]) -> anyhow::Result<()> {
    let show_all = args.iter().any(|a| a == "--all");
    let fast = args.iter().any(|a| a == "--fast");
    let probe_togran = args.iter().any(|a| a == "--togran");

    println!("=== Battery Device Detector (Read-Only) ===");
    println!(
        "Mode: {}{}\n",
        if show_all {
            "ALL devices (--all)"
        } else {
            "Filtered (battery / Bluetooth / keyboard / gamepad / relevant HID; pakai --all untuk semua)"
        },
        if fast {
            " [--fast: skip DeviceContainer/AEP]"
        } else {
            ""
        }
    );

    if let Err(err) = pnp::scan(show_all) {
        eprintln!("[ERROR] PnP scan gagal: {err:#}");
    }
    println!();

    if let Err(err) = winrt_dev::scan(show_all, !fast) {
        eprintln!("[ERROR] WinRT/BLE scan gagal: {err:#}");
    }
    println!();

    if let Err(err) = xinput::scan() {
        eprintln!("[ERROR] XInput scan gagal: {err:#}");
    }
    println!();

    if let Err(err) = hid_scan::scan(show_all) {
        eprintln!("[ERROR] HID scan gagal: {err:#}");
    }
    println!();

    if let Err(err) = wgi::scan() {
        eprintln!("[ERROR] Windows.Gaming.Input scan gagal: {err:#}");
    }

    if probe_togran {
        println!();
        crate::togran::scan_verbose();
    }

    println!("\n=== Scan Selesai ===");
    Ok(())
}
