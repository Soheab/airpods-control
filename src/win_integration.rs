#![allow(non_snake_case)]
//! Safe User-Space Windows Media, Bluetooth Connection, Audio Output Switching & Volume Control.
//!
//! Uses standard WinRT (`GlobalSystemMediaTransportControlsSessionManager`, `BluetoothDevice`)
//! and standard Win32 CoreAudio (`IMMDeviceEnumerator`, `IAudioEndpointVolume`, `IPolicyConfig`).

use windows::core::{GUID, HRESULT, HSTRING, PCWSTR};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
    DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

#[derive(Debug, Clone)]
pub struct AudioEndpointInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone)]
pub struct PairedAirPodsStatus {
    pub name: String,
    pub is_connected: bool,
}

// ============================================================================
// Automatic Ear Detection -> Safe Windows Media Pause / Resume
// ============================================================================

/// Pauses active Windows media sessions if currently playing. Returns `true` if we paused media
/// (so we know whether to auto-resume when the AirPod is placed back in the ear).
pub fn pause_media_if_playing() -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    if let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() {
        if let Ok(manager) = op.get() {
            if let Ok(session) = manager.GetCurrentSession() {
                if let Ok(info) = session.GetPlaybackInfo() {
                    if let Ok(status) = info.PlaybackStatus() {
                        if status
                            == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
                        {
                            if let Ok(pause_op) = session.TryPauseAsync() {
                                if pause_op.get().unwrap_or(false) {
                                    return true;
                                }
                            }
                            send_media_play_pause_key();
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

/// Resumes Windows media playback only if it is currently paused.
pub fn resume_media_if_paused() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    if let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() {
        if let Ok(manager) = op.get() {
            if let Ok(session) = manager.GetCurrentSession() {
                if let Ok(info) = session.GetPlaybackInfo() {
                    if let Ok(status) = info.PlaybackStatus() {
                        if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused
                        {
                            if let Ok(play_op) = session.TryPlayAsync() {
                                if play_op.get().unwrap_or(false) {
                                    return;
                                }
                            }
                            send_media_play_pause_key();
                        }
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaSessionSnapshot {
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub position_secs: f32,
    pub duration_secs: f32,
    pub can_seek: bool,
}

/// Queries the active Windows GSMTC media session for play state, track title/artist, and timeline progress.
/// Uses ONE persistent parked worker thread (with cached `SessionManager` & throttled metadata RPC)
/// so polling never spawns OS threads, never freezes the STA UI thread, and uses 0.00% CPU when idle!
pub fn get_media_session_snapshot() -> MediaSessionSnapshot {
    use std::sync::{mpsc, Mutex, OnceLock};
    use std::time::{Duration, Instant};

    type ReqSender = mpsc::SyncSender<mpsc::SyncSender<MediaSessionSnapshot>>;
    static WORKER: OnceLock<Mutex<ReqSender>> = OnceLock::new();

    let lock = WORKER.get_or_init(|| {
        let (req_tx, req_rx) = mpsc::sync_channel::<mpsc::SyncSender<MediaSessionSnapshot>>(1);
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let mut cached_mgr: Option<GlobalSystemMediaTransportControlsSessionManager> = None;
            let mut cached_title = String::new();
            let mut cached_artist = String::new();
            let mut last_props_fetch: Option<Instant> = None;
            let mut last_playing: Option<bool> = None;

            while let Ok(reply_tx) = req_rx.recv() {
                if cached_mgr.is_none() {
                    cached_mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                        .ok()
                        .and_then(|op| op.get().ok());
                }
                let mut snap = MediaSessionSnapshot::default();
                if let Some(ref manager) = cached_mgr {
                    if let Ok(session) = manager.GetCurrentSession() {
                        if let Ok(info) = session.GetPlaybackInfo() {
                            if let Ok(status) = info.PlaybackStatus() {
                                snap.playing = status
                                    == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
                            }
                            if let Ok(controls) = info.Controls() {
                                snap.can_seek =
                                    controls.IsPlaybackPositionEnabled().unwrap_or(false);
                            }
                        }

                        // Only cross-process RPC-fetch Title/Artist every 2.5s or when play state flips!
                        let need_props = last_playing != Some(snap.playing)
                            || last_props_fetch
                                .map(|t| t.elapsed() >= Duration::from_millis(2500))
                                .unwrap_or(true);
                        if need_props {
                            if let Ok(props_op) = session.TryGetMediaPropertiesAsync() {
                                if let Ok(props) = props_op.get() {
                                    cached_title = props
                                        .Title()
                                        .map(|s| s.to_string().trim().to_string())
                                        .unwrap_or_default();
                                    cached_artist = props
                                        .Artist()
                                        .map(|s| s.to_string().trim().to_string())
                                        .unwrap_or_default();
                                    last_props_fetch = Some(Instant::now());
                                    last_playing = Some(snap.playing);
                                }
                            }
                        }
                        snap.title = cached_title.clone();
                        snap.artist = cached_artist.clone();

                        if let Ok(tl) = session.GetTimelineProperties() {
                            if let (Ok(start), Ok(end), Ok(pos)) =
                                (tl.StartTime(), tl.EndTime(), tl.Position())
                            {
                                let dur_ticks = (end.Duration - start.Duration).max(0);
                                let pos_ticks =
                                    (pos.Duration - start.Duration).clamp(0, dur_ticks);
                                snap.duration_secs = (dur_ticks as f64 / 10_000_000.0) as f32;
                                snap.position_secs = (pos_ticks as f64 / 10_000_000.0) as f32;
                            }
                        }
                    } else {
                        cached_title.clear();
                        cached_artist.clear();
                        last_playing = None;
                    }
                }
                let _ = reply_tx.send(snap);
            }
        });
        Mutex::new(req_tx)
    });

    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    if let Ok(guard) = lock.lock() {
        if guard.try_send(reply_tx).is_ok() {
            return reply_rx
                .recv_timeout(Duration::from_millis(350))
                .unwrap_or_default();
        }
    }
    MediaSessionSnapshot::default()
}

/// Returns `true` if Windows currently has an active media session in the `Playing` state.
pub fn is_media_playing() -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    if let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() {
        if let Ok(manager) = op.get() {
            if let Ok(session) = manager.GetCurrentSession() {
                if let Ok(info) = session.GetPlaybackInfo() {
                    if let Ok(status) = info.PlaybackStatus() {
                        return status
                            == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
                    }
                }
            }
        }
    }
    false
}

/// Toggles Windows media Play/Pause cleanly via GSMTC (with media-key fallback).
pub fn toggle_media_play_pause() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    if let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() {
        if let Ok(manager) = op.get() {
            if let Ok(session) = manager.GetCurrentSession() {
                if let Ok(toggle_op) = session.TryTogglePlayPauseAsync() {
                    if toggle_op.get().unwrap_or(false) {
                        return;
                    }
                }
            }
        }
    }
    send_media_key(VK_MEDIA_PLAY_PAUSE);
}

/// Skips to the next track via GSMTC (with `VK_MEDIA_NEXT_TRACK` fallback).
pub fn media_next_track() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    if let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() {
        if let Ok(manager) = op.get() {
            if let Ok(session) = manager.GetCurrentSession() {
                if let Ok(skip_op) = session.TrySkipNextAsync() {
                    if skip_op.get().unwrap_or(false) {
                        return;
                    }
                }
            }
        }
    }
    send_media_key(VK_MEDIA_NEXT_TRACK);
}

/// Skips to the previous track via GSMTC (with `VK_MEDIA_PREV_TRACK` fallback).
pub fn media_previous_track() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    if let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() {
        if let Ok(manager) = op.get() {
            if let Ok(session) = manager.GetCurrentSession() {
                if let Ok(skip_op) = session.TrySkipPreviousAsync() {
                    if skip_op.get().unwrap_or(false) {
                        return;
                    }
                }
            }
        }
    }
    send_media_key(VK_MEDIA_PREV_TRACK);
}

/// Seeks the active GSMTC media session to `fraction` (`0.0..=1.0`) of its track duration.
pub fn media_seek_fraction(fraction: f32) {
    let frac = fraction.clamp(0.0, 1.0) as f64;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    if let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() {
        if let Ok(manager) = op.get() {
            if let Ok(session) = manager.GetCurrentSession() {
                if let Ok(tl) = session.GetTimelineProperties() {
                    if let (Ok(start), Ok(end)) = (tl.StartTime(), tl.EndTime()) {
                        let dur = (end.Duration - start.Duration).max(0);
                        if dur > 0 {
                            let target = start.Duration + ((dur as f64) * frac).round() as i64;
                            if let Ok(seek_op) = session.TryChangePlaybackPositionAsync(target) {
                                let _ = seek_op.get();
                            }
                        }
                    }
                }
            }
        }
    }
}

fn send_media_play_pause_key() {
    send_media_key(VK_MEDIA_PLAY_PAUSE);
}

fn send_media_key(vk: VIRTUAL_KEY) {
    unsafe {
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: Default::default(),
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
        ];
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

// ============================================================================
// Paired Bluetooth AirPods Status & One-Click Audio Connect / Switch
// ============================================================================

/// Queries Windows DeviceInformation for paired Bluetooth Classic AirPods devices (`BluetoothDevice`).
/// Runs on a short-lived worker thread with a strict timeout so a slow/busy Bluetooth stack
/// can **never** deadlock or freeze the Win32 UI thread!
pub fn query_paired_airpods(name_filter: &str) -> Option<PairedAirPodsStatus> {
    let filter = name_filter.to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let _ = tx.send(query_paired_airpods_inner(&filter));
    });
    rx.recv_timeout(std::time::Duration::from_millis(800))
        .ok()
        .flatten()
}

fn query_paired_airpods_inner(name_filter: &str) -> Option<PairedAirPodsStatus> {
    let selector = BluetoothDevice::GetDeviceSelectorFromPairingState(true).ok()?;
    let devices = DeviceInformation::FindAllAsyncAqsFilter(&selector)
        .ok()?
        .get()
        .ok()?;

    let filter_lower = name_filter.trim().to_lowercase();
    let count = devices.Size().unwrap_or(0);

    for i in 0..count {
        if let Ok(dev_info) = devices.GetAt(i) {
            let name = dev_info.Name().map(|s| s.to_string()).unwrap_or_default();
            let name_lower = name.to_lowercase();

            let matches_filter = if !filter_lower.is_empty() {
                name_lower.contains(&filter_lower)
            } else {
                name_lower.contains("airpods") || name_lower.contains("beats")
            };

            if matches_filter {
                if let Ok(id) = dev_info.Id() {
                    if let Ok(bt_dev) = BluetoothDevice::FromIdAsync(&id).and_then(|op| op.get()) {
                        let connected = bt_dev
                            .ConnectionStatus()
                            .map(|s| s == BluetoothConnectionStatus::Connected)
                            .unwrap_or(false);
                        return Some(PairedAirPodsStatus {
                            name,
                            is_connected: connected,
                        });
                    }
                }
            }
        }
    }
    None
}

/// Keeps a `ConnectionStatusChanged` subscription on the paired AirPods alive.
pub struct ConnectionWatch {
    device: BluetoothDevice,
    token: windows::Foundation::EventRegistrationToken,
}

impl Drop for ConnectionWatch {
    fn drop(&mut self) {
        let _ = self.device.RemoveConnectionStatusChanged(self.token);
    }
}

/// Subscribes to connect/disconnect events of the paired AirPods matching `name_filter`.
/// Each change posts `msg` to `hwnd` with `wparam` = 1 when connected, 0 when not.
pub fn watch_airpods_connection(
    name_filter: &str,
    hwnd: isize,
    msg: u32,
) -> Option<ConnectionWatch> {
    use windows::Foundation::TypedEventHandler;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

    let device = find_paired_airpods_device(name_filter)?;
    let handler =
        TypedEventHandler::<BluetoothDevice, windows::core::IInspectable>::new(move |sender, _| {
            if let Some(dev) = sender.as_ref() {
                let connected = dev
                    .ConnectionStatus()
                    .map(|s| s == BluetoothConnectionStatus::Connected)
                    .unwrap_or(false);
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd as *mut _),
                        msg,
                        WPARAM(connected as usize),
                        LPARAM(0),
                    );
                }
            }
            Ok(())
        });
    let token = device.ConnectionStatusChanged(&handler).ok()?;
    Some(ConnectionWatch { device, token })
}

fn find_paired_airpods_device(name_filter: &str) -> Option<BluetoothDevice> {
    let selector = BluetoothDevice::GetDeviceSelectorFromPairingState(true).ok()?;
    let devices = DeviceInformation::FindAllAsyncAqsFilter(&selector)
        .ok()?
        .get()
        .ok()?;
    let filter_lower = name_filter.trim().to_lowercase();
    for dev_info in devices {
        let name_lower = dev_info
            .Name()
            .map(|s| s.to_string().to_lowercase())
            .unwrap_or_default();
        let matches = if !filter_lower.is_empty() {
            name_lower.contains(&filter_lower)
        } else {
            name_lower.contains("airpods") || name_lower.contains("beats")
        };
        if matches {
            if let Ok(dev) = dev_info
                .Id()
                .and_then(|id| BluetoothDevice::FromIdAsync(&id))
                .and_then(|op| op.get())
            {
                return Some(dev);
            }
        }
    }
    None
}

/// Lists active Windows audio render endpoints and marks which one is currently default.
pub fn list_audio_render_endpoints() -> Vec<AudioEndpointInfo> {
    let mut results = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return results;
        };

        let default_id = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()
            .and_then(|dev| dev.GetId().ok())
            .and_then(|pwstr| pwstr.to_string().ok())
            .unwrap_or_default();

        let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
            return results;
        };

        let count = collection.GetCount().unwrap_or(0);
        for i in 0..count {
            if let Ok(device) = collection.Item(i) {
                let id = device
                    .GetId()
                    .ok()
                    .and_then(|p| p.to_string().ok())
                    .unwrap_or_default();
                let mut name = String::from("Audio Output");
                if let Ok(store) = device.OpenPropertyStore(STGM_READ) {
                    if let Ok(prop) = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME) {
                        let s = prop.to_string();
                        if !s.is_empty() {
                            name = s;
                        }
                    }
                }
                let is_default = !default_id.is_empty() && id == default_id;
                results.push(AudioEndpointInfo {
                    id,
                    name,
                    is_default,
                });
            }
        }
    }
    results
}

// COM interface definition for Windows PolicyConfigClient (`IPolicyConfigVista` / `IPolicyConfig`)
// Used by standard Windows audio switchers (EarTrumpet, SoundSwitch, MagicPods) in user-space.
#[windows_core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: windows_core::IUnknown {
    unsafe fn GetMixFormat(
        &self,
        psz_device_name: PCWSTR,
        pp_format: *mut *mut std::ffi::c_void,
    ) -> HRESULT;
    unsafe fn GetDeviceFormat(
        &self,
        psz_device_name: PCWSTR,
        b_default: i32,
        pp_format: *mut *mut std::ffi::c_void,
    ) -> HRESULT;
    unsafe fn ResetDeviceFormat(&self, psz_device_name: PCWSTR) -> HRESULT;
    unsafe fn SetDeviceFormat(
        &self,
        psz_device_name: PCWSTR,
        p_endpoint_format: *const std::ffi::c_void,
        mix_format: *const std::ffi::c_void,
    ) -> HRESULT;
    unsafe fn GetProcessingPeriod(
        &self,
        psz_device_name: PCWSTR,
        b_default: i32,
        pmft_default_period: *mut i64,
        pmft_minimum_period: *mut i64,
    ) -> HRESULT;
    unsafe fn SetProcessingPeriod(
        &self,
        psz_device_name: PCWSTR,
        pmft_period: *const i64,
    ) -> HRESULT;
    unsafe fn GetShareMode(
        &self,
        psz_device_name: PCWSTR,
        p_mode: *mut std::ffi::c_void,
    ) -> HRESULT;
    unsafe fn SetShareMode(
        &self,
        psz_device_name: PCWSTR,
        mode: *const std::ffi::c_void,
    ) -> HRESULT;
    unsafe fn GetPropertyValue(
        &self,
        psz_device_name: PCWSTR,
        b_fx_store: i32,
        key: *const PROPERTYKEY,
        pv: *mut std::ffi::c_void,
    ) -> HRESULT;
    unsafe fn SetPropertyValue(
        &self,
        psz_device_name: PCWSTR,
        b_fx_store: i32,
        key: *const PROPERTYKEY,
        pv: *const std::ffi::c_void,
    ) -> HRESULT;
    unsafe fn SetDefaultEndpoint(&self, psz_device_name: PCWSTR, role: u32) -> HRESULT;
    unsafe fn SetEndpointVisibility(&self, psz_device_name: PCWSTR, b_visible: i32) -> HRESULT;
}

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Switches the default Windows audio output endpoint (Console, Multimedia, and Communications)
/// to the given CoreAudio endpoint ID, and activates Bluetooth A2DP connection if idle.
pub fn set_default_audio_endpoint(endpoint_id: &str) -> bool {
    invalidate_cached_endpoint_volume();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(policy) =
            CoCreateInstance::<_, IPolicyConfig>(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)
        else {
            return false;
        };

        let wide_id = HSTRING::from(endpoint_id);
        let pcwstr = PCWSTR(wide_id.as_ptr());

        let r1 = policy.SetDefaultEndpoint(pcwstr, eConsole.0 as u32);
        let r2 = policy.SetDefaultEndpoint(pcwstr, eMultimedia.0 as u32);
        let _ = policy.SetDefaultEndpoint(pcwstr, eCommunications.0 as u32);
        r1.is_ok() || r2.is_ok()
    }
}

/// Finds an audio endpoint matching `filter` (e.g., "AirPods") and switches Windows audio output to it.
/// Also triggers a harmless CoreAudio `Activate` on the endpoint which tells Windows `btha2dp` to connect
/// paired Bluetooth headphones if they are currently in standby!
pub fn connect_and_switch_to_airpods(name_filter: &str) -> bool {
    let filter_lower = name_filter.trim().to_lowercase();
    let endpoints = list_audio_render_endpoints();

    for ep in &endpoints {
        let n = ep.name.to_lowercase();
        let is_match = if !filter_lower.is_empty() {
            n.contains(&filter_lower)
        } else {
            n.contains("airpods") || n.contains("beats")
        };

        if is_match {
            let switched = set_default_audio_endpoint(&ep.id);
            // Touching IAudioEndpointVolume on the endpoint wakes the Bluetooth A2DP link cleanly
            let _ = wake_audio_endpoint(&ep.id);
            return switched;
        }
    }

    // If not currently active in DEVICE_STATE_ACTIVE, check UNPLUGGED Bluetooth endpoints to trigger connect!
    try_wake_unplugged_bluetooth_endpoint(&filter_lower)
}

/// Switches away from AirPods to the next available speaker/headphone output endpoint.
pub fn switch_to_non_airpods_output(name_filter: &str) -> bool {
    let filter_lower = name_filter.trim().to_lowercase();
    for ep in list_audio_render_endpoints() {
        let n = ep.name.to_lowercase();
        let is_airpods = if !filter_lower.is_empty() {
            n.contains(&filter_lower)
        } else {
            n.contains("airpods") || n.contains("beats")
        };
        if !is_airpods {
            return set_default_audio_endpoint(&ep.id);
        }
    }
    false
}

fn wake_audio_endpoint(endpoint_id: &str) -> Option<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let wide = HSTRING::from(endpoint_id);
        let dev = enumerator.GetDevice(PCWSTR(wide.as_ptr())).ok()?;
        let _vol: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).ok()?;
        Some(())
    }
}

fn try_wake_unplugged_bluetooth_endpoint(filter_lower: &str) -> bool {
    use windows::Win32::Media::Audio::{DEVICE_STATE, DEVICE_STATEMASK_ALL};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return false;
        };
        let Ok(collection) =
            enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE(DEVICE_STATEMASK_ALL))
        else {
            return false;
        };
        let count = collection.GetCount().unwrap_or(0);
        for i in 0..count {
            if let Ok(device) = collection.Item(i) {
                if let Ok(store) = device.OpenPropertyStore(STGM_READ) {
                    if let Ok(prop) = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME) {
                        let name = prop.to_string().to_lowercase();
                        let matched = if !filter_lower.is_empty() {
                            name.contains(filter_lower)
                        } else {
                            name.contains("airpods") || name.contains("beats")
                        };
                        if matched {
                            if let Ok(id_pwstr) = device.GetId() {
                                if let Ok(id) = id_pwstr.to_string() {
                                    let _ = set_default_audio_endpoint(&id);
                                    let _: Result<IAudioEndpointVolume, _> =
                                        device.Activate(CLSCTX_ALL, None);
                                    return true;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    false
}

// ============================================================================
// Master System Volume Ducking (for Conversation Awareness)
// ============================================================================

pub fn get_master_volume() -> Option<f32> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()?;
        let ep_vol: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
        ep_vol.GetMasterVolumeLevelScalar().ok()
    }
}

pub fn set_master_volume(scalar: f32) {
    let clamped = scalar.clamp(0.0, 1.0);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        {
            if let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) {
                if let Ok(ep_vol) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let _ = ep_vol.SetMasterVolumeLevelScalar(clamped, std::ptr::null());
                }
            }
        }
    }
}

thread_local! {
    static CACHED_EP_VOL: std::cell::RefCell<Option<(String, std::time::Instant, IAudioEndpointVolume)>> =
        const { std::cell::RefCell::new(None) };
}

pub fn invalidate_cached_endpoint_volume() {
    CACHED_EP_VOL.with(|c| {
        *c.borrow_mut() = None;
    });
}

/// Finds the active AirPods `IAudioEndpointVolume` (or falls back to default render endpoint),
/// caching the COM interface for 4s so periodic volume checks take microseconds instead of
/// re-enumerating every audio device property store on the system!
fn open_airpods_endpoint_volume(name_filter: &str) -> Option<IAudioEndpointVolume> {
    let filter_lower = name_filter.trim().to_lowercase();
    if let Some(hit) = CACHED_EP_VOL.with(|c| {
        let borrow = c.borrow();
        if let Some((ref f, ts, ref vol)) = *borrow {
            if f == &filter_lower && ts.elapsed() < std::time::Duration::from_secs(4) {
                return Some(vol.clone());
            }
        }
        None
    }) {
        return Some(hit);
    }

    let endpoints = list_audio_render_endpoints();
    let target_id = endpoints
        .iter()
        .find(|ep| {
            let n = ep.name.to_lowercase();
            if !filter_lower.is_empty() {
                n.contains(&filter_lower)
            } else {
                n.contains("airpods") || n.contains("beats")
            }
        })
        .map(|ep| ep.id.clone());

    let resolved = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = if let Some(id) = target_id {
            let wide = HSTRING::from(id);
            enumerator
                .GetDevice(PCWSTR(wide.as_ptr()))
                .or_else(|_| enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia))
                .ok()?
        } else {
            enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .ok()?
        };
        device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .ok()
    }?;

    CACHED_EP_VOL.with(|c| {
        *c.borrow_mut() = Some((filter_lower, std::time::Instant::now(), resolved.clone()));
    });
    Some(resolved)
}

pub fn get_airpods_volume_and_mute(name_filter: &str) -> Option<(f32, bool)> {
    let ep_vol = open_airpods_endpoint_volume(name_filter)?;
    unsafe {
        let vol = ep_vol.GetMasterVolumeLevelScalar().ok()?;
        let muted = ep_vol.GetMute().ok()?.as_bool();
        Some((vol.clamp(0.0, 1.0), muted))
    }
}

pub fn set_airpods_volume(name_filter: &str, scalar: f32) {
    if let Some(ep_vol) = open_airpods_endpoint_volume(name_filter) {
        unsafe {
            let _ = ep_vol.SetMasterVolumeLevelScalar(scalar.clamp(0.0, 1.0), std::ptr::null());
        }
    }
}

pub fn set_airpods_mute(name_filter: &str, muted: bool) {
    if let Some(ep_vol) = open_airpods_endpoint_volume(name_filter) {
        unsafe {
            let _ = ep_vol.SetMute(muted, std::ptr::null());
        }
    }
}

// ============================================================================
// Native Windows Toast Notification & DWM Mica Backdrop Helpers
// ============================================================================

/// AppUserModelID that PodsControl's notifications are shown under.
const APP_USER_MODEL_ID: &str = "Soheab.PodsControl";

/// Registers PodsControl's own notification identity for this user, so toasts show as
/// "PodsControl" in Action Center and Settings > Notifications instead of borrowing another
/// app's identity. Unpackaged apps register under `HKCU\Software\Classes\AppUserModelId`.
pub fn register_notification_identity() {
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
        REG_OPTION_NON_VOLATILE, REG_SZ,
    };
    let key_path = HSTRING::from(format!(
        "Software\\Classes\\AppUserModelId\\{APP_USER_MODEL_ID}"
    ));
    unsafe {
        let mut key = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &key_path,
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .is_ok()
        {
            let name: Vec<u16> = "PodsControl\0".encode_utf16().collect();
            let bytes = std::slice::from_raw_parts(name.as_ptr() as *const u8, name.len() * 2);
            let _ = RegSetValueExW(
                key,
                windows::core::w!("DisplayName"),
                0,
                REG_SZ,
                Some(bytes),
            );
            let _ = RegCloseKey(key);
        }
    }
}

/// Shows a Windows toast notification under PodsControl's own identity.
pub fn send_toast(title: &str, body: &str) {
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

    let escaped_title = title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let escaped_body = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");

    let xml = format!(
        r#"<toast><visual><binding template="ToastGeneric"><text>{escaped_title}</text><text>{escaped_body}</text></binding></visual></toast>"#
    );

    if let Ok(doc) = XmlDocument::new() {
        if doc.LoadXml(&HSTRING::from(xml)).is_ok() {
            if let Ok(toast) = ToastNotification::CreateToastNotification(&doc) {
                let app_id = HSTRING::from(APP_USER_MODEL_ID);
                if let Ok(notifier) = ToastNotificationManager::CreateToastNotifierWithId(&app_id) {
                    let _ = notifier.Show(&toast);
                }
            }
        }
    }
}

/// Applies native Windows 11 Fluent Dark Acrylic (`DWMWCP_ROUND` 8px hardware-AA corners +
/// native DWM outer drop shadow + subtle Fluent surface border + `ACCENT_ENABLE_ACRYLICBLURBEHIND`).
/// Uses 0 MB D3D11/refraction buffers and 0.00% app CPU even over live 144Hz video!
pub fn apply_win11_acrylic_window_style(hwnd_isize: isize, alpha: u8, r: u8, g: u8, b: u8) {
    use windows::Win32::Foundation::{BOOL, HWND};
    use windows::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_BORDER_COLOR,
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    };
    use windows::Win32::Graphics::Gdi::{SetWindowRgn, HRGN};
    use windows::Win32::UI::Controls::MARGINS;

    unsafe {
        let hwnd = HWND(hwnd_isize as *mut std::ffi::c_void);
        // Clear any GDI region clip so Windows 11 renders native AA 8px corners & native drop shadow!
        let _ = SetWindowRgn(hwnd, HRGN::default(), true);

        let dark_mode = BOOL(1);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_mode as *const _ as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );

        let corner_pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_pref as *const _ as *const _,
            std::mem::size_of_val(&corner_pref) as u32,
        );

        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

        // Subtle Windows 11 Fluent dark surface border (0x00BBGGRR -> #383A3E)
        let fluent_border: u32 = 0x003E3A38;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &fluent_border as *const _ as *const _,
            std::mem::size_of::<u32>() as u32,
        );

        set_acrylic_blur_behind(hwnd_isize, alpha, r, g, b);
    }
}

/// Applies Windows 11 Dark Mode + crisp rounded corners (`DWMWCP_ROUND`) + real-time always-on
/// floating Acrylic blur (`SetWindowCompositionAttribute` -> `ACCENT_ENABLE_ACRYLICBLURBEHIND`)
/// so frameless `WS_POPUP` windows stay genuinely blurry and translucent even when unfocused.
pub fn apply_fluent_mica_window_style(hwnd_isize: isize, transient_acrylic: bool) {
    use windows::Win32::Foundation::{BOOL, HWND};
    use windows::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_BORDER_COLOR,
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    };
    use windows::Win32::UI::Controls::MARGINS;

    unsafe {
        let hwnd = HWND(hwnd_isize as *mut std::ffi::c_void);
        let dark_mode = BOOL(1);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_mode as *const _ as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );

        let corner_pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_pref as *const _ as *const _,
            std::mem::size_of_val(&corner_pref) as u32,
        );

        // Extend glass sheet across entire client area so translucent RGBA pixels show the blurred backdrop
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

        // Remove Windows' opaque DWM border so our Direct2D specular rim + dark outer hairline
        // cleanly frame the Liquid Glass sheet (matching liquid-glass-navbar's crisp edge separation).
        let border_none: u32 = 0xFFFFFFFE; // DWMWA_COLOR_NONE
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_none as *const _ as *const _,
            std::mem::size_of::<u32>() as u32,
        );

        if transient_acrylic {
            // Neutral ultra-clear smoky glass tint: 0xAABBGGRR
            set_acrylic_blur_behind(hwnd_isize, 0x0C, 0x16, 0x18, 0x1E);
        }
        apply_rounded_window_region(hwnd_isize, 24.0);
    }
}

/// Clips an `HWND` to a true super-rounded iPhone/iOS-style glass sheet (bypassing
/// Windows 11's `DWMWCP_ROUND` 8px ceiling) while preserving live Acrylic blur inside.
pub fn apply_rounded_window_region(hwnd_isize: isize, radius_dip: f32) {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

    unsafe {
        let hwnd = HWND(hwnd_isize as *mut std::ffi::c_void);
        let mut rc = RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_err() {
            return;
        }
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);
        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let diam = (radius_dip * 2.0 * (dpi / 96.0)).round() as i32;
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, diam, diam);
        if !rgn.is_invalid() {
            let _ = SetWindowRgn(hwnd, rgn, true);
        }
    }
}

/// Calls undocumented-but-standard `user32!SetWindowCompositionAttribute` with
/// `ACCENT_ENABLE_ACRYLICBLURBEHIND` so frameless `WS_POPUP` windows get true real-time
/// desktop blur even when unfocused. `alpha` is `0..=255` (e.g. `0x1A` ≈ 10% tint).
pub fn set_acrylic_blur_behind(hwnd_isize: isize, alpha: u8, r: u8, g: u8, b: u8) {
    use windows::core::s;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

    #[repr(C)]
    struct AccentPolicy {
        accent_state: u32,
        accent_flags: u32,
        gradient_color: u32, // 0xAABBGGRR
        animation_id: u32,
    }

    #[repr(C)]
    struct WindowCompositionAttribData {
        attrib: u32,
        pv_data: *mut std::ffi::c_void,
        cb_data: usize,
    }

    type SetWindowCompositionAttributeFn =
        unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> i32;

    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

    unsafe {
        let Ok(user32) = GetModuleHandleA(s!("user32.dll")) else {
            return;
        };
        let Some(proc_addr) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else {
            return;
        };
        let set_wca: SetWindowCompositionAttributeFn = std::mem::transmute(proc_addr);

        // ABGR packing required by AccentPolicy.GradientColor
        let abgr = ((alpha as u32) << 24) | ((b as u32) << 16) | ((g as u32) << 8) | (r as u32);
        let mut policy = AccentPolicy {
            accent_state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
            accent_flags: 0,
            gradient_color: abgr,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attrib: WCA_ACCENT_POLICY,
            pv_data: &mut policy as *mut _ as *mut std::ffi::c_void,
            cb_data: std::mem::size_of::<AccentPolicy>(),
        };
        let hwnd = HWND(hwnd_isize as *mut std::ffi::c_void);
        let _ = set_wca(hwnd, &mut data);
    }
}

/// Releases unused initialization/UI pages back to the OS when minimized to tray for ultra-low (<10 MB) RAM.
pub fn trim_process_working_set() {
    use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
    use windows::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}

/// `true` while the Windows Snipping Tool (or its older clipping host) is the active window.
pub fn is_snipping_tool_foreground() -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(process);
        if !ok {
            return false;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
        path.ends_with("\\snippingtool.exe") || path.ends_with("\\screenclippinghost.exe")
    }
}
