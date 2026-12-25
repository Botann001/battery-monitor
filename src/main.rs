#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod config;
mod console;
mod detector;
mod icons;
mod model;
mod monitor;
mod notify;
mod theme;
mod togran;
mod tray_icon_gen;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::w;

struct SingleInstanceGuard(#[allow(dead_code)] HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    let handle = unsafe { CreateMutexW(None, false, w!("Local\\BatteryMonitorSingleInstance")) }.ok()?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(handle);
        }
        return None;
    }
    Some(SingleInstanceGuard(handle))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.first().map(|s| s.as_str()) == Some("detect") {
        console::attach_parent_console_if_needed();
        if let Err(err) = detector::run(&args[1..]) {
            eprintln!("[ERROR] {err:#}");
            std::process::exit(1);
        }
        return;
    }

    if args.iter().any(|a| a == "--help" || a == "-h") {
        console::attach_parent_console_if_needed();
        println!("Battery Monitor");
        println!("  (tanpa argumen)        Jalankan aplikasi system tray + popup");
        println!("  detect [--fast] [--all] Jalankan detektor perangkat read-only");
        return;
    }

    let Some(_guard) = acquire_single_instance() else {
        return;
    };

    if let Err(err) = app::run() {
        console::attach_parent_console_if_needed();
        eprintln!("[ERROR] Gagal menjalankan GUI: {err}");
        std::process::exit(1);
    }
}
