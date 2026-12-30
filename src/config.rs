//! User preferences, stored in `%APPDATA%\PodsControl\PodsControl\config\config.json`.

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keybind {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    #[serde(default)]
    pub win: bool,
    pub vk: u32,
}

impl Keybind {
    pub const fn new(ctrl: bool, alt: bool, shift: bool, vk: u32) -> Self {
        Self {
            ctrl,
            alt,
            shift,
            win: false,
            vk,
        }
    }

    pub fn is_bound(&self) -> bool {
        self.vk != 0
    }

    pub fn label(&self) -> String {
        if self.vk == 0 {
            return "None".to_string();
        }
        let mut parts: Vec<String> = Vec::with_capacity(5);
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.win {
            parts.push("Win".to_string());
        }
        let key_name = match self.vk {
            0x30..=0x39 | 0x41..=0x5A => ((self.vk as u8) as char).to_string(),
            0x70..=0x87 => format!("F{}", self.vk - 0x6F),
            0x20 => "Space".to_string(),
            0x25 => "Left".to_string(),
            0x26 => "Up".to_string(),
            0x27 => "Right".to_string(),
            0x28 => "Down".to_string(),
            0x2D => "Ins".to_string(),
            0x2E => "Del".to_string(),
            0x24 => "Home".to_string(),
            0x23 => "End".to_string(),
            0x21 => "PgUp".to_string(),
            0x22 => "PgDn".to_string(),
            0xBB => "=".to_string(),
            0xBD => "-".to_string(),
            0xDB => "[".to_string(),
            0xDD => "]".to_string(),
            0xBA => ";".to_string(),
            0xDE => "'".to_string(),
            0xBC => ",".to_string(),
            0xBE => ".".to_string(),
            0xBF => "/".to_string(),
            0xC0 => "`".to_string(),
            _ => format!("0x{:02X}", self.vk),
        };
        parts.push(key_name);
        parts.join("+")
    }
}

fn default_hk_toggle() -> Keybind {
    Keybind::new(true, true, false, 0x41) // Ctrl+Alt+A
}

fn default_hk_connect() -> Keybind {
    Keybind::new(true, true, false, 0x43) // Ctrl+Alt+C
}

fn default_hk_anc() -> Keybind {
    Keybind::new(true, true, false, 0x4E) // Ctrl+Alt+N
}

fn default_glass_transparency() -> f32 {
    0.90
}

fn default_glass_blur() -> f32 {
    0.55
}

fn default_glass_distortion() -> f32 {
    0.72
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GlassStyle {
    #[default]
    Clear,
    Frosted,
    Tinted,
    /// Native Windows 11 Fluent Acrylic (hardware DWM blur, 8px native rounded corners & shadow, subtle noise grain).
    Acrylic,
}

impl GlassStyle {
    pub fn as_index(self) -> usize {
        match self {
            GlassStyle::Clear => 0,
            GlassStyle::Frosted => 1,
            GlassStyle::Tinted => 2,
            GlassStyle::Acrylic => 3,
        }
    }

    pub fn from_index(i: usize) -> Self {
        match i {
            0 => GlassStyle::Clear,
            1 => GlassStyle::Frosted,
            2 => GlassStyle::Tinted,
            _ => GlassStyle::Acrylic,
        }
    }

    pub fn is_win11_acrylic(self) -> bool {
        matches!(self, GlassStyle::Acrylic)
    }
}

/// Performance/fidelity preset for the Liquid Glass compositor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GlassQuality {
    /// Lowest RAM/CPU/GPU: releases D3D11 entirely and uses OS Acrylic fallback.
    #[default]
    Eco,
    /// Full SDF bevel refraction & AA corners, captured only on show/move/change (0% idle).
    Balanced,
    /// Full SDF bevel refraction plus live background updates while open.
    Ultra,
}

impl GlassQuality {
    pub fn as_index(self) -> usize {
        match self {
            GlassQuality::Eco => 0,
            GlassQuality::Balanced => 1,
            GlassQuality::Ultra => 2,
        }
    }

    pub fn from_index(i: usize) -> Self {
        match i {
            0 => GlassQuality::Eco,
            1 => GlassQuality::Balanced,
            _ => GlassQuality::Ultra,
        }
    }
}

/// Missing fields (for example in a config written by an older version) take their value from
/// `AppConfig::default()` instead of making the whole file fail to load.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Automatically pause Windows media when removing an AirPod, and resume when putting back in.
    pub auto_ear_detection: bool,
    /// When enabled, only pause media when BOTH AirPods are out of your ears (disabled by default).
    pub single_airpod_mode: bool,
    /// When enabled, never auto-resume media that was already paused manually (enabled by default).
    pub stay_paused_if_manual: bool,
    /// Minimum time (in milliseconds, 0..=3000) an AirPod must stay out before pausing media.
    pub remove_to_pause_delay_ms: u32,
    /// Show the iOS-style animated case popup when opening the AirPods case or connecting.
    pub show_case_popup: bool,
    /// Duration in seconds before the case popup automatically dismisses.
    pub popup_duration_secs: f32,
    /// Show Windows toast notification when either AirPod drops at or below `low_battery_threshold`.
    pub low_battery_notifications: bool,
    pub low_battery_threshold: u8,
    /// Automatically unmute the active AirPods/PC audio endpoint on launch (enabled by default; opt out in Settings).
    #[serde(default = "default_true")]
    pub auto_unmute_on_start: bool,
    /// Automatically switch default Windows audio output to AirPods when connected.
    pub auto_switch_audio_output: bool,
    /// Automatically dip Windows system volume when Conversation Awareness detects speech (via AAP bridge).
    pub conversation_volume_ducking: bool,
    /// Minimum BLE RSSI signal threshold (in dBm, e.g., -72) so nearby strangers' AirPods are ignored.
    pub min_rssi_dbm: i16,
    /// Optional locked Bluetooth device name filter (e.g., "AirPods").
    pub preferred_device_name: String,
    /// Optional COM port for user-space ESP32 / USB-Serial AAP bridge (e.g., `"COM4"`, or empty for auto-detect).
    pub aap_serial_port: String,
    /// Enable global keyboard shortcuts.
    pub enable_global_hotkeys: bool,
    /// Customizable global shortcut to toggle the main UI.
    #[serde(default = "default_hk_toggle")]
    pub hotkey_toggle_ui: Keybind,
    /// Customizable global shortcut to connect / switch AirPods audio output.
    #[serde(default = "default_hk_connect")]
    pub hotkey_connect_audio: Keybind,
    /// Customizable global shortcut to cycle ANC / Transparency / Adaptive.
    #[serde(default = "default_hk_anc")]
    pub hotkey_cycle_anc: Keybind,
    /// Start automatically when logging into Windows.
    pub run_on_startup: bool,
    /// Keep the main window above other apps. Off by default.
    pub keep_on_top: bool,
    /// Moving waves, floating AirPods and gauge animations on the AirPods tab.
    pub home_animations: bool,
    /// AirPods settings changed in PodsControl (AAP control id -> value). They are sent again
    /// every time the AAP bridge connects, because Apple devices overwrite some of them
    /// (press-and-hold in particular) when the AirPods connect to them.
    pub aap_overrides: std::collections::BTreeMap<u8, [u8; 4]>,
    /// Liquid Glass visual preset (`Clear`, `Frosted`, or `Tinted`).
    #[serde(default)]
    pub glass_style: GlassStyle,
    /// User-controlled glass transparency (`0.0` = rich opaque-ish glass, `1.0` = pure plain glass).
    #[serde(default = "default_glass_transparency")]
    pub glass_transparency: f32,
    /// User-controlled frost blur amount (`0.0` = razor clear, `1.0` = heavy smooth blur).
    #[serde(default = "default_glass_blur")]
    pub glass_blur: f32,
    /// User-controlled curved-edge refraction & chromatic dispersion (`0.0` = flat, `1.0` = thick lens).
    #[serde(default = "default_glass_distortion")]
    pub glass_distortion: f32,
    /// Performance preset (`Eco` drops D3D11 for lowest RAM, `Balanced` smart-caches, `Ultra` live-updates).
    #[serde(default)]
    pub glass_quality: GlassQuality,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            auto_ear_detection: true,
            single_airpod_mode: false,
            stay_paused_if_manual: true,
            remove_to_pause_delay_ms: 0,
            show_case_popup: true,
            popup_duration_secs: 5.5,
            low_battery_notifications: true,
            low_battery_threshold: 20,
            auto_unmute_on_start: true,
            auto_switch_audio_output: true,
            conversation_volume_ducking: true,
            min_rssi_dbm: -75,
            preferred_device_name: String::from("AirPods"),
            aap_serial_port: String::new(),
            enable_global_hotkeys: true,
            hotkey_toggle_ui: default_hk_toggle(),
            hotkey_connect_audio: default_hk_connect(),
            hotkey_cycle_anc: default_hk_anc(),
            run_on_startup: false,
            keep_on_top: false,
            home_animations: true,
            aap_overrides: std::collections::BTreeMap::new(),
            glass_style: GlassStyle::Clear,
            glass_transparency: 0.90,
            glass_blur: 0.55,
            glass_distortion: 0.72,
            glass_quality: GlassQuality::Eco,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> Option<PathBuf> {
        ProjectDirs::from("com", "PodsControl", "PodsControl")
            .map(|dirs| dirs.config_dir().join("config.json"))
    }

    pub fn load() -> Self {
        let mut cfg = match Self::config_path() {
            Some(path) => match fs::read_to_string(&path) {
                Ok(raw) => Self::from_json(&raw).unwrap_or_else(|| {
                    // Keep the unreadable file instead of overwriting it on the next save.
                    let _ = fs::copy(&path, path.with_extension("json.bak"));
                    Self::default()
                }),
                Err(_) => Self::default(),
            },
            None => Self::default(),
        };
        // Always reflect the real Windows Startup registry state
        cfg.run_on_startup = Self::is_startup_registered();
        cfg
    }

    fn from_json(raw: &str) -> Option<Self> {
        serde_json::from_str(raw).ok()
    }

    pub fn is_startup_registered() -> bool {
        #[cfg(target_os = "windows")]
        {
            startup::read_value().is_some()
        }
        #[cfg(not(target_os = "windows"))]
        {
            false
        }
    }

    pub fn save(&self) {
        if let Some(path) = Self::config_path() {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Ok(json) = serde_json::to_string_pretty(self) {
                let _ = fs::write(path, json);
            }
        }
    }

    /// Updates the current-user `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` entry
    /// through the registry API directly (no `reg.exe` child process, no admin rights).
    ///
    /// Refuses to register an executable that lives in a temporary folder (for example when
    /// the exe was started straight from inside the downloaded ZIP), because Windows cleans
    /// those folders and the login entry would then point at a file that no longer exists.
    /// Also refuses a development build in a Cargo `target` folder, so trying out a build
    /// does not take over the login entry of the installed copy.
    pub fn sync_startup_registry(&self) {
        #[cfg(target_os = "windows")]
        {
            if self.run_on_startup {
                if let Ok(exe) = std::env::current_exe() {
                    if is_temporary_location(&exe) || is_dev_build_location(&exe) {
                        return;
                    }
                    let val = format!("\"{}\" --minimized", exe.display());
                    if startup::read_value().as_deref() != Some(val.as_str()) {
                        startup::write_value(&val);
                    }
                }
            } else if startup::read_value().is_some() {
                startup::delete_value();
            }
        }
    }
}

/// True when `path` is a build in a Cargo output folder: `target\{debug,release}\…` or
/// `target\<triple>\{debug,release}\…`.
pub fn is_dev_build_location(path: &std::path::Path) -> bool {
    let dirs: Vec<String> = path
        .parent()
        .into_iter()
        .flat_map(|p| p.components())
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    let Some(profile) = dirs.last() else {
        return false;
    };
    if profile != "debug" && profile != "release" {
        return false;
    }
    let n = dirs.len();
    (n >= 2 && dirs[n - 2] == "target") || (n >= 3 && dirs[n - 3] == "target")
}

/// True when `path` is inside the user's or the system's temp directory.
pub fn is_temporary_location(path: &std::path::Path) -> bool {
    let lower = path.to_string_lossy().to_lowercase();
    let temp = std::env::temp_dir().to_string_lossy().to_lowercase();
    (!temp.is_empty() && lower.starts_with(temp.trim_end_matches('\\')))
        || lower.contains("\\appdata\\local\\temp\\")
        || lower.contains("\\windows\\temp\\")
}

#[cfg(target_os = "windows")]
mod startup {
    use windows::core::{w, PCWSTR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SAM_FLAGS, REG_SZ,
    };

    const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    const VALUE_NAME: PCWSTR = w!("PodsControl");

    fn open(access: REG_SAM_FLAGS) -> Option<HKEY> {
        let mut key = HKEY::default();
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, 0, access, &mut key) }
            .ok()
            .ok()?;
        Some(key)
    }

    pub fn read_value() -> Option<String> {
        let key = open(KEY_QUERY_VALUE)?;
        let mut buf = [0u16; 1024];
        let mut size = std::mem::size_of_val(&buf) as u32;
        let res = unsafe {
            RegQueryValueExW(
                key,
                VALUE_NAME,
                None,
                None,
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut size),
            )
        };
        unsafe {
            let _ = RegCloseKey(key);
        }
        res.ok().ok()?;
        let len = (size as usize / 2).min(buf.len());
        let s = String::from_utf16_lossy(&buf[..len]);
        Some(s.trim_end_matches('\0').to_string())
    }

    pub fn write_value(value: &str) {
        let Some(key) = open(KEY_SET_VALUE) else {
            return;
        };
        let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes =
            unsafe { std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };
        unsafe {
            let _ = RegSetValueExW(key, VALUE_NAME, 0, REG_SZ, Some(bytes));
            let _ = RegCloseKey(key);
        }
    }

    pub fn delete_value() {
        let Some(key) = open(KEY_SET_VALUE) else {
            return;
        };
        unsafe {
            let _ = RegDeleteValueW(key, VALUE_NAME);
            let _ = RegCloseKey(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AppConfig;

    #[test]
    fn missing_fields_keep_the_rest() {
        let cfg = AppConfig::from_json(r#"{ "low_battery_threshold": 35 }"#).expect("parses");
        assert_eq!(cfg.low_battery_threshold, 35);
        assert!(cfg.stay_paused_if_manual);
        assert_eq!(cfg.min_rssi_dbm, AppConfig::default().min_rssi_dbm);
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let cfg = AppConfig::from_json(r#"{ "single_airpod_mode": true, "removed": 1 }"#);
        assert!(cfg.expect("parses").single_airpod_mode);
    }

    #[test]
    fn aap_overrides_round_trip() {
        let mut cfg = AppConfig::default();
        cfg.aap_overrides.insert(0x1A, [0x06, 0, 0, 0]);
        let json = serde_json::to_string(&cfg).expect("serializes");
        let back = AppConfig::from_json(&json).expect("parses");
        assert_eq!(back.aap_overrides.get(&0x1A), Some(&[0x06, 0, 0, 0]));
    }

    #[test]
    fn recognises_dev_builds() {
        use super::is_dev_build_location as dev;
        use std::path::Path;
        assert!(dev(Path::new(
            r"C:\src\pods\target\debug\airpods-control.exe"
        )));
        assert!(dev(Path::new(
            r"C:\src\pods\target\release\airpods-control.exe"
        )));
        assert!(dev(Path::new(
            r"C:\src\pods\target\x86_64-pc-windows-gnullvm\release\airpods-control.exe"
        )));
        assert!(!dev(Path::new(
            r"C:\Users\me\AppData\Local\PodsControl\airpods-control.exe"
        )));
        assert!(!dev(Path::new(
            r"D:\Apps\release\PodsControl-windows-x64.exe"
        )));
    }

    #[test]
    fn invalid_json_is_rejected() {
        assert!(AppConfig::from_json("{ not json").is_none());
    }
}
