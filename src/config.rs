use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::PCWSTR;

const RUN_KEY_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE_NAME: &str = "BatteryMonitor";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppConfig {
    pub primary_device_id: Option<String>,
    #[serde(default = "default_threshold")]
    pub low_threshold: u8,
    #[serde(default = "default_true")]
    pub notifications_enabled: bool,
}

fn default_threshold() -> u8 {
    20
}

fn default_true() -> bool {
    true
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            primary_device_id: None,
            low_threshold: 20,
            notifications_enabled: true,
        }
    }
}

impl AppConfig {
    pub fn load() -> Self {
        let path = config_path();
        let Ok(content) = fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str(&content).unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let path = config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| format!("gagal membuat folder {parent:?}"))?;
        }
        let json = serde_json::to_string_pretty(self).context("gagal serialisasi config")?;
        fs::write(&path, json).with_context(|| format!("gagal menyimpan {path:?}"))?;
        Ok(())
    }
}

fn config_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("BatteryMonitor").join("config.json")
}

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_autostart_enabled() -> bool {
    let subkey = to_wide_null(RUN_KEY_PATH);
    let value_name = to_wide_null(RUN_VALUE_NAME);
    let mut hkey = HKEY::default();
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if rc != ERROR_SUCCESS {
        return false;
    }
    let _guard = RegKey(hkey);
    let rc = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            None,
            None,
            None,
        )
    };
    rc == ERROR_SUCCESS
}

pub fn set_autostart(enabled: bool) -> Result<()> {
    let subkey = to_wide_null(RUN_KEY_PATH);
    let value_name = to_wide_null(RUN_VALUE_NAME);
    let mut hkey = HKEY::default();
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if rc != ERROR_SUCCESS {
        anyhow::bail!("gagal membuka registry Run (code {})", rc.0);
    }
    let _guard = RegKey(hkey);

    if enabled {
        let exe = std::env::current_exe().context("gagal mendapatkan path executable")?;
        let quoted = format!("\"{}\"", exe.display());
        let wide = to_wide_null(&quoted);
        let bytes: &[u8] =
            unsafe { std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };
        let rc = unsafe {
            RegSetValueExW(hkey, PCWSTR(value_name.as_ptr()), Some(0), REG_SZ, Some(bytes))
        };
        if rc != ERROR_SUCCESS {
            anyhow::bail!("gagal menulis registry autostart (code {})", rc.0);
        }
    } else {
        let rc = unsafe { RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr())) };
        // ERROR_FILE_NOT_FOUND (2) is fine when removing a missing entry.
        if rc != ERROR_SUCCESS && rc.0 != 2 {
            anyhow::bail!("gagal menghapus registry autostart (code {})", rc.0);
        }
    }

    Ok(())
}
