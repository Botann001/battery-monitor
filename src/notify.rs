use crate::model::{BatteryReading, DeviceStatus};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW,
    RegSetValueExW,
};
use windows::core::{HSTRING, PCWSTR};

const AUMID: &str = "BatteryMonitor.App";
const DISPLAY_NAME: &str = "Battery Monitor";
const ALERT_COOLDOWN: Duration = Duration::from_secs(30 * 60);

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

pub struct AlertTracker {
    aumid_ready: bool,
    currently_low: HashSet<String>,
    last_alerted: HashMap<String, Instant>,
}

impl AlertTracker {
    pub fn new() -> Self {
        let aumid_ready = ensure_aumid_registered();
        Self {
            aumid_ready,
            currently_low: HashSet::new(),
            last_alerted: HashMap::new(),
        }
    }

    pub fn evaluate(&mut self, devices: &[DeviceStatus], threshold: u8, enabled: bool) {
        if !enabled {
            return;
        }
        let now = Instant::now();
        for dev in devices {
            if dev.is_low(threshold) {
                let first_time = self.currently_low.insert(dev.id.clone());
                let cooled_down = self
                    .last_alerted
                    .get(&dev.id)
                    .map(|t| now.duration_since(*t) >= ALERT_COOLDOWN)
                    .unwrap_or(true);

                if first_time || cooled_down {
                    self.last_alerted.insert(dev.id.clone(), now);
                    let detail = match dev.battery {
                        BatteryReading::ExactPercent(pct) => {
                            format!("Baterai tinggal {pct}% (di bawah {threshold}%). Segera isi daya.")
                        }
                        BatteryReading::CoarseXInput(level) => {
                            format!(
                                "Level baterai {} (XInput). Segera isi daya gamepad.",
                                level.label()
                            )
                        }
                        BatteryReading::CoarseSwitchPro(level) => {
                            format!(
                                "Level baterai {} (Switch Pro). Segera isi daya gamepad.",
                                level.label()
                            )
                        }
                        BatteryReading::Unknown { .. } => continue,
                    };
                    let title = format!("Baterai Lemah: {}", dev.name);
                    let _ = self.show_toast(&title, &detail);
                }
            } else if dev.is_recovered(threshold) {
                self.currently_low.remove(&dev.id);
                self.last_alerted.remove(&dev.id);
            }
        }
    }

    pub fn show_toast(&mut self, title: &str, body: &str) -> windows::core::Result<()> {
        if !self.aumid_ready {
            self.aumid_ready = ensure_aumid_registered();
        }
        let xml = format!(
            "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
            escape_xml(title),
            escape_xml(body)
        );
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(xml))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))?;
        notifier.Show(&toast)?;
        Ok(())
    }
}

fn ensure_aumid_registered() -> bool {
    let subkey: Vec<u16> = format!("Software\\Classes\\AppUserModelId\\{AUMID}")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut hkey = HKEY::default();
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            windows::Win32::System::Registry::KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
    };
    if rc != ERROR_SUCCESS {
        return false;
    }
    let _guard = RegKey(hkey);
    let name_val: Vec<u16> = "DisplayName"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let data: Vec<u16> = DISPLAY_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let bytes: &[u8] =
        unsafe { std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2) };
    let rc = unsafe {
        RegSetValueExW(
            hkey,
            PCWSTR(name_val.as_ptr()),
            Some(0),
            REG_SZ,
            Some(bytes),
        )
    };
    rc == ERROR_SUCCESS
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}
