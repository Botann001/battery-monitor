use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Keyboard,
    Gamepad,
    Audio,
    Mouse,
    BluetoothOther,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionMode {
    BluetoothLe,
    BluetoothClassic,
    Wireless24G,
    UsbWired,
}

impl ConnectionMode {
    pub fn badge(self) -> &'static str {
        match self {
            ConnectionMode::BluetoothLe => "Bluetooth LE",
            ConnectionMode::BluetoothClassic => "Bluetooth",
            ConnectionMode::Wireless24G => "Dongle 2.4 GHz",
            ConnectionMode::UsbWired => "Kabel USB",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChargingState {
    Discharging,
    ChargingOrWired,
    Unknown,
}

impl ChargingState {
    pub fn is_charging_or_wired(self) -> bool {
        matches!(self, ChargingState::ChargingOrWired)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XInputLevel {
    Empty,
    Low,
    Medium,
    Full,
}

impl XInputLevel {
    pub fn label(self) -> &'static str {
        match self {
            XInputLevel::Empty => "Empty",
            XInputLevel::Low => "Low",
            XInputLevel::Medium => "Medium",
            XInputLevel::Full => "Full",
        }
    }

    pub fn approx_percent(self) -> u8 {
        match self {
            XInputLevel::Empty => 5,
            XInputLevel::Low => 20,
            XInputLevel::Medium => 55,
            XInputLevel::Full => 95,
        }
    }

    pub fn tray_char(self) -> &'static str {
        match self {
            XInputLevel::Empty => "E",
            XInputLevel::Low => "L",
            XInputLevel::Medium => "M",
            XInputLevel::Full => "F",
        }
    }

    pub fn is_low(self) -> bool {
        matches!(self, XInputLevel::Empty | XInputLevel::Low)
    }
}

/// Nintendo Switch Pro Controller (057E:2009) 5-tier battery status from input report byte 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchProLevel {
    Empty,
    Critical,
    Low,
    Medium,
    Full,
}

impl SwitchProLevel {
    pub fn label(self) -> &'static str {
        match self {
            SwitchProLevel::Empty => "Empty",
            SwitchProLevel::Critical => "Critical",
            SwitchProLevel::Low => "Low",
            SwitchProLevel::Medium => "Medium",
            SwitchProLevel::Full => "Full",
        }
    }

    pub fn approx_percent(self) -> u8 {
        match self {
            SwitchProLevel::Empty => 5,
            SwitchProLevel::Critical => 15,
            SwitchProLevel::Low => 30,
            SwitchProLevel::Medium => 60,
            SwitchProLevel::Full => 95,
        }
    }

    pub fn tray_char(self) -> &'static str {
        match self {
            SwitchProLevel::Empty => "E",
            SwitchProLevel::Critical => "C",
            SwitchProLevel::Low => "L",
            SwitchProLevel::Medium => "M",
            SwitchProLevel::Full => "F",
        }
    }

    pub fn is_low(self) -> bool {
        matches!(self, SwitchProLevel::Empty | SwitchProLevel::Critical)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatteryReading {
    ExactPercent(u8),
    CoarseXInput(XInputLevel),
    CoarseSwitchPro(SwitchProLevel),
    Unknown { last_known_percent: Option<u8> },
}

#[derive(Clone, Debug)]
pub struct DeviceStatus {
    pub id: String,
    pub name: String,
    pub subtitle: Option<String>,
    pub kind: DeviceKind,
    pub connection: ConnectionMode,
    pub charging: ChargingState,
    pub battery: BatteryReading,
}

impl DeviceStatus {
    pub fn is_low(&self, threshold: u8) -> bool {
        if self.charging.is_charging_or_wired() {
            return false;
        }
        match self.battery {
            BatteryReading::ExactPercent(pct) => pct < threshold,
            BatteryReading::CoarseXInput(level) => level.is_low(),
            BatteryReading::CoarseSwitchPro(level) => level.is_low(),
            BatteryReading::Unknown { .. } => false,
        }
    }

    pub fn is_recovered(&self, threshold: u8) -> bool {
        if self.charging.is_charging_or_wired() {
            return true;
        }
        match self.battery {
            BatteryReading::ExactPercent(pct) => pct >= threshold.saturating_add(5),
            BatteryReading::CoarseXInput(level) => !level.is_low(),
            BatteryReading::CoarseSwitchPro(level) => !level.is_low(),
            BatteryReading::Unknown { .. } => false,
        }
    }

    pub fn bar_fraction(&self) -> Option<f32> {
        match self.battery {
            BatteryReading::ExactPercent(pct) => Some((pct.min(100) as f32) / 100.0),
            BatteryReading::CoarseXInput(level) => Some((level.approx_percent() as f32) / 100.0),
            BatteryReading::CoarseSwitchPro(level) => Some((level.approx_percent() as f32) / 100.0),
            BatteryReading::Unknown { last_known_percent } => {
                if self.charging.is_charging_or_wired() {
                    Some(last_known_percent.map(|p| (p.min(100) as f32) / 100.0).unwrap_or(1.0))
                } else {
                    None
                }
            }
        }
    }

    pub fn tray_badge_text(&self) -> String {
        if self.charging.is_charging_or_wired() {
            return match self.battery {
                BatteryReading::ExactPercent(pct) => pct.min(100).to_string(),
                _ => "CH".to_string(),
            };
        }
        match self.battery {
            BatteryReading::ExactPercent(pct) => pct.min(100).to_string(),
            BatteryReading::CoarseXInput(level) => level.tray_char().to_string(),
            BatteryReading::CoarseSwitchPro(level) => level.tray_char().to_string(),
            BatteryReading::Unknown { .. } => "--".to_string(),
        }
    }

    pub fn sort_rank(&self) -> u8 {
        match (self.battery, self.charging) {
            (BatteryReading::ExactPercent(_), _) => 0,
            (BatteryReading::CoarseXInput(_) | BatteryReading::CoarseSwitchPro(_), _) => 1,
            (_, ChargingState::ChargingOrWired) => 2,
            _ => 3,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MonitorSnapshot {
    pub devices: Vec<DeviceStatus>,
    pub updated_at: Instant,
    pub last_error: Option<String>,
}

impl MonitorSnapshot {
    pub fn empty() -> Self {
        Self {
            devices: Vec::new(),
            updated_at: Instant::now(),
            last_error: None,
        }
    }

    pub fn pick_primary<'a>(&'a self, preferred_id: Option<&str>) -> Option<&'a DeviceStatus> {
        if let Some(pref) = preferred_id {
            if let Some(found) = self.devices.iter().find(|d| d.id == pref) {
                return Some(found);
            }
        }
        self.devices
            .iter()
            .find(|d| matches!(d.battery, BatteryReading::ExactPercent(_)))
            .or_else(|| {
                self.devices.iter().find(|d| {
                    matches!(
                        d.battery,
                        BatteryReading::CoarseXInput(_) | BatteryReading::CoarseSwitchPro(_)
                    )
                })
            })
            .or_else(|| self.devices.first())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_exact(id: &str, pct: u8, charging: ChargingState) -> DeviceStatus {
        DeviceStatus {
            id: id.into(),
            name: id.into(),
            subtitle: None,
            kind: DeviceKind::Keyboard,
            connection: ConnectionMode::BluetoothLe,
            charging,
            battery: BatteryReading::ExactPercent(pct),
        }
    }

    fn sample_xinput(id: &str, level: XInputLevel) -> DeviceStatus {
        DeviceStatus {
            id: id.into(),
            name: id.into(),
            subtitle: None,
            kind: DeviceKind::Gamepad,
            connection: ConnectionMode::BluetoothClassic,
            charging: ChargingState::Discharging,
            battery: BatteryReading::CoarseXInput(level),
        }
    }

    #[test]
    fn low_and_recovery_hysteresis() {
        let low = sample_exact("k", 19, ChargingState::Discharging);
        assert!(low.is_low(20));
        assert!(!low.is_recovered(20));

        let charging = sample_exact("k", 10, ChargingState::ChargingOrWired);
        assert!(!charging.is_low(20));
        assert!(charging.is_recovered(20));

        let mid = sample_exact("k", 22, ChargingState::Discharging);
        assert!(!mid.is_low(20));
        assert!(!mid.is_recovered(20));

        let recovered = sample_exact("k", 25, ChargingState::Discharging);
        assert!(recovered.is_recovered(20));

        assert!(sample_xinput("g", XInputLevel::Low).is_low(20));
        assert!(sample_xinput("g", XInputLevel::Empty).is_low(20));
        assert!(!sample_xinput("g", XInputLevel::Medium).is_low(20));
    }

    #[test]
    fn pick_primary_prefers_configured_then_exact() {
        let snap = MonitorSnapshot {
            devices: vec![
                sample_xinput("pad", XInputLevel::Medium),
                sample_exact("kbd", 75, ChargingState::Discharging),
            ],
            updated_at: Instant::now(),
            last_error: None,
        };
        assert_eq!(snap.pick_primary(None).unwrap().id, "kbd");
        assert_eq!(snap.pick_primary(Some("pad")).unwrap().id, "pad");
        assert_eq!(snap.pick_primary(Some("missing")).unwrap().id, "kbd");
    }

    #[test]
    fn tray_badges_are_concise() {
        assert_eq!(
            sample_exact("k", 75, ChargingState::Discharging).tray_badge_text(),
            "75"
        );
        assert_eq!(
            sample_exact("k", 100, ChargingState::Discharging).tray_badge_text(),
            "100"
        );
        assert_eq!(
            sample_xinput("g", XInputLevel::Medium).tray_badge_text(),
            "M"
        );
        let usb = DeviceStatus {
            id: "u".into(),
            name: "u".into(),
            subtitle: None,
            kind: DeviceKind::Keyboard,
            connection: ConnectionMode::UsbWired,
            charging: ChargingState::ChargingOrWired,
            battery: BatteryReading::Unknown {
                last_known_percent: Some(75),
            },
        };
        assert_eq!(usb.tray_badge_text(), "CH");
    }
}
