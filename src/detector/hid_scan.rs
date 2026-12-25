use anyhow::{Context, Result};
use hidapi::{BusType, HidApi};
use std::collections::HashSet;

pub fn scan(show_all: bool) -> Result<()> {
    println!("--- [6] HID Enumeration (Read-Only, tanpa kirim perintah) ---");
    let api = HidApi::new().context("HidApi::new gagal")?;
    let devices: Vec<_> = api.device_list().collect();

    // Track VID:PID pairs that expose keyboard, gamepad, battery, or known brand interfaces
    // so we also display companion vendor-defined interfaces (0xFF00+) on the same dongle/device.
    let mut interesting_pairs: HashSet<(u16, u16)> = HashSet::new();

    for d in &devices {
        let up = d.usage_page();
        let u = d.usage();
        let is_kbd = up == 0x0001 && u == 0x0006;
        let is_pad = up == 0x0001 && matches!(u, 0x0004 | 0x0005 | 0x0008);
        let is_battery = matches!(up, 0x0084 | 0x0085) || (up == 0x0006 && u == 0x0020);
        let is_bt = matches!(d.bus_type(), BusType::Bluetooth);

        let text = format!(
            "{} {}",
            d.manufacturer_string().unwrap_or(""),
            d.product_string().unwrap_or("")
        )
        .to_ascii_lowercase();

        let is_known_vid = matches!(
            d.vendor_id(),
            0x260D // Dareu
            | 0x054C // Sony
            | 0x045E // Microsoft
            | 0x057E // Nintendo
            | 0x2DC8 // 8BitDo
            | 0x3537 // GameSir
            | 0x0C45 // Sonix (commonly used in keyboards/wireless dongles)
            | 0x3151 // Royuan/RK/etc.
            | 0x25A7 // Areson/Beken wireless dongles
            | 0x1D57 // Xenta wireless
        );
        let is_named = text.contains("dareu")
            || text.contains("flex")
            || text.contains("cm-617")
            || text.contains("cm617")
            || text.contains("gamepad")
            || text.contains("controller")
            || text.contains("xbox")
            || text.contains("wireless")
            || text.contains("2.4g")
            || text.contains("keyboard")
            || text.contains("receiver")
            || text.contains("dongle");

        if is_kbd || is_pad || is_battery || is_bt || is_known_vid || is_named {
            interesting_pairs.insert((d.vendor_id(), d.product_id()));
        }
    }

    let mut shown = 0usize;
    let mut seen_rows: HashSet<(u16, u16, u16, u16, i32, u8)> = HashSet::new();

    for d in &devices {
        let vid = d.vendor_id();
        let pid = d.product_id();
        let up = d.usage_page();
        let u = d.usage();
        let iface = d.interface_number();
        let bus_key = match d.bus_type() {
            BusType::Usb => 1,
            BusType::Bluetooth => 2,
            BusType::I2c => 3,
            BusType::Spi => 4,
            BusType::Unknown => 0,
        };

        if !show_all && !interesting_pairs.contains(&(vid, pid)) {
            continue;
        }

        // Deduplicate exact duplicate collections when not in --all mode
        if !show_all && !seen_rows.insert((vid, pid, up, u, iface, bus_key)) {
            continue;
        }

        shown += 1;
        let tags = usage_tags(up, u);
        let bus = match d.bus_type() {
            BusType::Usb => "USB",
            BusType::Bluetooth => "BT",
            BusType::I2c => "I2C",
            BusType::Spi => "SPI",
            BusType::Unknown => "?",
        };
        println!(
            "  [{bus}] VID={vid:04X} PID={pid:04X} IF={iface} UP=0x{up:04X} U=0x{u:04X} {tags}"
        );
        println!(
            "      Mfg={:?} Product={:?} Serial={:?}",
            d.manufacturer_string().unwrap_or("-"),
            d.product_string().unwrap_or("-"),
            d.serial_number().unwrap_or("-")
        );
        if show_all {
            println!("      Path={}", d.path().to_string_lossy());
        }

        // Safe read-only passive input report sniff for Switch Pro Controller (057E:2009)
        if vid == 0x057E && pid == 0x2009 {
            match d.open_device(&api) {
                Ok(dev) => {
                    let mut buf = [0u8; 64];
                    match dev.read_timeout(&mut buf, 500) {
                        Ok(n) if n > 0 => {
                            let hex: Vec<String> = buf[..n.min(16)].iter().map(|b| format!("{b:02X}")).collect();
                            println!("      [READ-ONLY] InputReport len={n} bytes[..16]=[{}]", hex.join(" "));
                            if matches!(buf[0], 0x30 | 0x21 | 0x31 | 0x32 | 0x33) && n >= 3 {
                                let b2 = buf[2];
                                let lvl_nibble = (b2 >> 4) & 0x0F;
                                let charging = (b2 & 0x10) != 0; // wait: check raw nibble!
                                println!(
                                    "      [SWITCH PRO] ReportID=0x{:02X} byte2=0x{:02X} (hi=0x{:X}, lo=0x{:X}, bit4={})",
                                    buf[0], b2, lvl_nibble, b2 & 0x0F, charging
                                );
                            }
                        }
                        Ok(_) => println!("      [READ-ONLY] Timeout (tidak ada input report pasif dalam 500ms)"),
                        Err(err) => println!("      [READ-ONLY] read_timeout gagal: {err}"),
                    }
                }
                Err(err) => println!("      [READ-ONLY] open_device gagal: {err}"),
            }
        }
    }

    println!(
        "  Ringkasan HID: {} total interfaces, {shown} ditampilkan.",
        devices.len()
    );
    Ok(())
}

fn usage_tags(up: u16, u: u16) -> String {
    let mut tags = Vec::new();
    match (up, u) {
        (0x0001, 0x0002) => tags.push("Mouse"),
        (0x0001, 0x0004) => tags.push("Joystick"),
        (0x0001, 0x0005) => tags.push("Gamepad"),
        (0x0001, 0x0006) => tags.push("Keyboard"),
        (0x0001, 0x0008) => tags.push("MultiAxis"),
        (0x0006, 0x0020) => tags.push("BATTERY_STRENGTH"),
        (0x000C, 0x0001) => tags.push("Consumer"),
        (0x0084, _) => tags.push("POWER_DEVICE"),
        (0x0085, _) => tags.push("BATTERY_SYSTEM"),
        (0xFF00..=0xFFFF, _) => tags.push("VENDOR_DEFINED"),
        _ => {}
    }
    if tags.is_empty() {
        String::new()
    } else {
        format!("[{}]", tags.join(","))
    }
}
